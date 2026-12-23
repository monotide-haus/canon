//! Persistent ATIP-0043 1 idempotency-key store (`.canon/migrate/idempotency/`).
//!
//! Every operation that accepts `--idempotency-key` (`idempotencyKey`) runs under `PLAN_LOCK`
//! (`crate::write_lock::hold_for_call`). Before the handler executes (and before any remote copy
//! sync), [`begin`] checks `.canon/migrate/idempotency/<key_hash>.json`:
//!
//! - **Replay** (same scope, same key, same normalized request fingerprint): prints the exact
//!   first JSON envelope verbatim (or a concise notice in human mode) and exits 0 with zero disk
//!   writes.
//! - **Conflict** (same scope, same key, different normalized request fingerprint): refuses with
//!   `IDEMPOTENCY_KEY_CONFLICT` at `/idempotencyKey` (exit 2) without entering the handler.
//! - **Start** (fresh key): lets the handler run while `PLAN_LOCK` is held; on `ExitCode::SUCCESS`,
//!   [`Pending::commit`] writes the receipt atomically before `PLAN_LOCK` is released so concurrent
//!   requests with the same fresh key serialize and receive the exact same answer.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::cli_error::CliErrorExt as _;

/// Repository-relative directory holding idempotency receipts (ignored by `.canon/migrate/`).
pub const IDEMPOTENCY_DIR_REL: &str = ".canon/migrate/idempotency";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IdempotencyReceipt {
    schema: u32,
    operation: String,
    key_hash: String,
    fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    json_envelope: Option<String>,
}

/// Reservation handle returned by [`begin`] when the request should run and record its receipt on
/// success.
#[derive(Debug)]
pub struct Pending {
    path: PathBuf,
    operation: String,
    key_hash: String,
    fingerprint: String,
}

impl Pending {
    /// Atomically persists the idempotency receipt while `PLAN_LOCK` is still held.
    pub fn commit(self, json_envelope: Option<String>) -> std::io::Result<()> {
        let receipt = IdempotencyReceipt {
            schema: 1,
            operation: self.operation,
            key_hash: self.key_hash,
            fingerprint: self.fingerprint,
            json_envelope,
        };
        let mut bytes = serde_json::to_vec_pretty(&receipt)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        bytes.push(b'\n');
        canon_store::write_atomic(&self.path, &bytes)
    }
}

/// Result of checking `--idempotency-key` before executing a command.
#[derive(Debug)]
pub enum Outcome {
    /// Call did not provide `--idempotency-key`, is a `--dry-run`, or targets no repository.
    Unused,
    /// Fresh key (or backfill of JSON envelope after a prior human-mode call): run the handler.
    Proceed(Pending),
    /// Repeated key with matching payload: response already printed, exit without side effects.
    Replay(ExitCode),
    /// Repeated key with a different payload (or corrupt receipt): refusal already printed.
    Refused(ExitCode),
}

fn scope_context(repo: &Path) -> Map<String, Value> {
    let mut context = Map::new();
    let canonical = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    context.insert(
        "repo".to_string(),
        Value::String(canonical.to_string_lossy().replace('\\', "/")),
    );
    if let Some(role) = crate::role::declared() {
        context.insert("as".to_string(), Value::String(role.as_str().to_string()));
    }
    context
}

/// Inspects the current parsed call for `idempotencyKey` under the caller's held `PLAN_LOCK`.
pub fn begin(command_tree: &clap::Command, parsed: &clap::ArgMatches) -> Outcome {
    // a child that makes the files of this one request: its parent holds the key and keeps the receipt once they landed
    if crate::remote::write::answer_mark().is_some() {
        return Outcome::Unused;
    }
    let Some(call) = crate::call::get() else {
        return Outcome::Unused;
    };
    let Some(key_str) = call.arguments.get("idempotencyKey").and_then(Value::as_str) else {
        return Outcome::Unused;
    };
    if call.arguments.get("dryRun") == Some(&Value::Bool(true)) {
        return Outcome::Unused;
    }

    let mut names = Vec::new();
    let mut leaf = parsed;
    while let Some((name, sub)) = leaf.subcommand() {
        names.push(name);
        leaf = sub;
    }
    if !crate::run::entry::leaf_takes_repo(command_tree, &names) {
        return Outcome::Unused;
    }
    let repo = leaf
        .get_one::<PathBuf>("repo")
        .map_or_else(|| Path::new("."), PathBuf::as_path);
    let root = crate::context::resolve_repo_root(repo);
    if !root.join("canon.yaml").is_file() {
        return Outcome::Unused;
    }

    let label = format!("canon {}", names.join(" "));
    let json = atip::json_mode();
    // the receipts a stopped command left answer for records that never reached the server: they go before one is read
    if let Err(error) = crate::remote::access::recover_receipts(&root) {
        return Outcome::Refused(ExitCode::from(error.emit(&label, json)));
    }
    let context = scope_context(&root);
    let key = match atip::idempotency::Key::new("canon", &call.operation, &context, None, key_str) {
        Ok(key) => key,
        Err(err) => {
            let code = crate::cli_error::failed(
                "INTERNAL",
                format!("cannot hash idempotency key scope: {err}"),
            )
            .emit(&label, json);
            return Outcome::Refused(ExitCode::from(code));
        }
    };
    let fingerprint = match atip::idempotency::fingerprint(&call.arguments) {
        Ok(fp) => fp,
        Err(err) => {
            let code = crate::cli_error::failed(
                "INTERNAL",
                format!("cannot fingerprint request arguments for idempotency key: {err}"),
            )
            .emit(&label, json);
            return Outcome::Refused(ExitCode::from(code));
        }
    };

    let receipt_path = root
        .join(IDEMPOTENCY_DIR_REL)
        .join(format!("{}.json", key.as_str()));

    match std::fs::read(&receipt_path) {
        Ok(bytes) => {
            let receipt: IdempotencyReceipt = match serde_json::from_slice(&bytes) {
                Ok(receipt) => receipt,
                Err(err) => {
                    let code = crate::cli_error::failed(
                        "WRITE_FAILED",
                        format!(
                            "corrupt idempotency receipt `{}`: {err}",
                            receipt_path.display()
                        ),
                    )
                    .hint(atip::Hint::text(
                        "remove or inspect the corrupt receipt under `.canon/migrate/idempotency/` before retrying",
                    ))
                    .emit(&label, json);
                    return Outcome::Refused(ExitCode::from(code));
                }
            };
            if receipt.fingerprint != fingerprint {
                let code = crate::cli_error::refused(
                    "IDEMPOTENCY_KEY_CONFLICT",
                    "this `--idempotency-key` was already used for a different request; nothing was written",
                )
                .field("/idempotencyKey")
                .hint(atip::Hint::text(
                    "reuse a key only for the identical request, or choose a fresh `--idempotency-key` for this one",
                ))
                .emit(&label, json);
                return Outcome::Refused(ExitCode::from(code));
            }
            if json {
                if let Some(envelope) = receipt.json_envelope {
                    atip::print_line(&envelope);
                    return Outcome::Replay(ExitCode::SUCCESS);
                }
                // Prior call succeeded in human mode without a JSON envelope; fall through so the
                // operation's own idempotency produces and caches the JSON envelope.
                return Outcome::Proceed(Pending {
                    path: receipt_path,
                    operation: call.operation.clone(),
                    key_hash: key.as_str().to_string(),
                    fingerprint,
                });
            }
            println!("{label}: unchanged (this request was already answered under its `--idempotency-key`)");
            Outcome::Replay(ExitCode::SUCCESS)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Outcome::Proceed(Pending {
            path: receipt_path,
            operation: call.operation.clone(),
            key_hash: key.as_str().to_string(),
            fingerprint,
        }),
        Err(err) => {
            let code = crate::cli_error::failed(
                "WRITE_FAILED",
                format!(
                    "cannot read idempotency receipt `{}`: {err}",
                    receipt_path.display()
                ),
            )
            .emit(&label, json);
            Outcome::Refused(ExitCode::from(code))
        }
    }
}
