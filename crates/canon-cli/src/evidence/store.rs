//! `canon artifacts store`: the bytes of records written before the artifact store existed.

use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;
use canon_gate::{GateContext, GateCtx};
use canon_policy::SchemaRegistry;
use canon_store::storage::Attachments;
use chrono::Utc;
use std::path::{Path, PathBuf};

/// `canon artifacts store` (0.14 D4): store the bytes for committed
/// evidence records written before the artifact store existed, and for
/// the files of current reviews whose blob was lost (0.18 D5).
///
/// Every distinct `(path, sha256)` attachment across the committed
/// ledger's evidence records, and every artifact of a current in-effect
/// review (`canon_gate::review_gate::current_reviews`, the set `canon
/// gate check` re-checks; a superseded or stale review's files are
/// neither checked nor vaulted): already stored intact → counted;
/// otherwise the working-tree file is stored when it still hashes to the
/// recorded digest and fits the size limit. Everything else is listed as
/// not stored, with why — those bytes are gone, and `canon gate check`
/// reports a LATEST record, or a current review, bound to them as
/// `stale-evidence` (re-attest to fix). Exit `0` when the pass ran,
/// whatever it could store: whether an unstored file matters is the
/// gate's question, and a superseded record's lost file never does. `2`
/// when the ledger cannot be read or a write fails.
pub fn run_store(repo: &Path, max_artifact_mib: u64, dry_run: bool, json: bool) -> u8 {
    use canon_gate::artifact_store::{
        ArtifactStoreError, MIB, StoreLock, StoreOutcome, blob_display, ensure_lfs_attributes,
        require_lfs, stored_blob, working_tree_path,
    };

    let repo = resolve_repo_root(repo);
    let attachments = match crate::artifacts::storage_of(&repo) {
        Ok(storage) => storage.attachments,
        Err(error) => return error.emit("canon artifacts store", json),
    };
    // The gate's own context, so the reviews vaulted are exactly the ones
    // it re-checks. Its evidence read is `validate_evidence_batch` over
    // every committed record, split into declared records and audits.
    let gate_context = match GateContext::load(
        GateCtx::from_repo(&repo),
        &SchemaRegistry::load(),
        Utc::now(),
    ) {
        Ok(mut ctx) => {
            // The index a refresh would write, in memory: the pass below refreshes it only once nothing refuses.
            crate::inventory::overlay_stale_index(&mut ctx);
            ctx
        }
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon artifacts store", json);
        }
    };
    let files: std::collections::BTreeSet<(String, String)> = gate_context
        .evidence
        .iter()
        .chain(&gate_context.audits)
        .flat_map(|r| {
            r.attachments
                .iter()
                .map(|a| (a.path.clone(), a.sha256.clone()))
        })
        .chain(
            canon_gate::review_gate::current_reviews(&gate_context)
                .into_iter()
                .flat_map(|r| {
                    r.artifacts
                        .iter()
                        .map(|a| (a.path.clone(), a.sha256.clone()))
                }),
        )
        .collect();

    let max_bytes = max_artifact_mib.saturating_mul(MIB);
    let (mut stored, mut already) = (Vec::new(), 0usize);
    let mut missing = Vec::new();
    // The lock and the blob directory must take a blob before the lock file is created: refused first, nothing changed.
    if !files.is_empty() && !dry_run {
        let targets = crate::artifacts::store_targets(&repo);
        let targets: Vec<&Path> = targets.iter().map(PathBuf::as_path).collect();
        if let Some(code) =
            crate::write_mode::refuse_unwritable(&targets, "canon artifacts store", json)
        {
            return code;
        }
        // `attachments: lfs` without git-lfs refuses before the lock file, a blob or the filter file is written.
        if attachments == Attachments::Lfs
            && let Err(e) = require_lfs(&repo)
        {
            return crate::artifacts::store_refusal(
                &e,
                format!("the artifact store cannot be used: {e}"),
            )
            .emit("canon artifacts store", json);
        }
    }
    // One hold of the store lock for the whole pass, so "already
    // stored" is never decided while another writer may still roll back.
    // Nothing to store takes no lock.
    let lock = match (!files.is_empty() && !dry_run)
        .then(|| StoreLock::acquire(&repo))
        .transpose()
    {
        Ok(lock) => lock,
        Err(e) => {
            return crate::artifacts::store_error(&e).emit("canon artifacts store", json);
        }
    };
    if lock.is_some()
        && attachments == Attachments::Lfs
        && let Err(e) = ensure_lfs_attributes(&repo)
    {
        return crate::artifacts::store_refusal(
            &e,
            format!("the artifact store cannot be used: {e}"),
        )
        .emit("canon artifacts store", json);
    }
    for (path, sha256) in &files {
        let observed = stored_blob(&repo, sha256);
        if observed.as_str() == sha256 {
            already += 1;
            continue;
        }
        let Some(source) = working_tree_path(&repo, path) else {
            missing.push(format!(
                "{path} (recorded sha256 {sha256}): the recorded path leaves the repository"
            ));
            continue;
        };
        let Ok(file) = std::fs::File::open(&source) else {
            missing.push(format!(
                "{path} (recorded sha256 {sha256}): working tree: missing"
            ));
            continue;
        };
        let size = file.metadata().map_or(0, |m| m.len());
        if size > max_bytes {
            missing.push(format!(
                "{path} (recorded sha256 {sha256}): {size} bytes, over the limit of {max_bytes} bytes; raise it with {} <MiB>",
                canon_gate::MAX_ARTIFACT_FLAG
            ));
            continue;
        }
        if dry_run {
            stored.push(format!("{} <- {path}", blob_display(sha256)));
            continue;
        }
        // `artifacts-store-second` (a debug build's test seam, `incomplete::injected_stop`): the write of the second blob fails once one was stored.
        let outcome = match crate::incomplete::injected_stop("artifacts-store-second")
            .filter(|_| !stored.is_empty())
        {
            Some(stop) => Err(ArtifactStoreError::from(stop)),
            None => lock
                .as_ref()
                .expect("the lock is taken whenever there is a file")
                .store(sha256, file),
        };
        match outcome {
            Ok(StoreOutcome::Stored) => stored.push(format!("{} <- {path}", blob_display(sha256))),
            Ok(StoreOutcome::AlreadyStored) => already += 1,
            Err(ArtifactStoreError::Changed { actual, .. }) => missing.push(format!(
                "{path} (recorded sha256 {sha256}): working tree: {actual}"
            )),
            Err(e) => {
                // Blobs this run stored stay: the call stopped part-way and the same call stores the rest. With none stored, nothing was kept.
                let code = if stored.is_empty() {
                    "ARTIFACTS_STORE_FAILED"
                } else {
                    "ARTIFACTS_STORE_INCOMPLETE"
                };
                if !stored.is_empty() {
                    crate::incomplete::read_first(
                        "canon artifacts verify --json",
                        "read which bound files the store holds now: the blobs this run stored stay, and the same call stores the rest",
                    );
                }
                let error = crate::cli_error::refused(
                    code,
                    format!("could not write {}: {e}", blob_display(sha256)),
                )
                .hint(atip::Hint::text(e.hint()));
                return if code == "ARTIFACTS_STORE_INCOMPLETE" {
                    error.reason("ARTIFACTS_STORE_FAILED")
                } else {
                    error
                }
                .emit("canon artifacts store", json);
            }
        }
    }
    // The pass is past every refusal: the index refresh this writer owes (`effectNote`) happens now. A preview reads only.
    if !dry_run {
        crate::inventory::refresh_stale_index(&repo, "canon artifacts store");
    }

    crate::say!(
        json,
        "canon artifacts store: {} bound file(s) — {} {}, already stored {already}, could not store {}",
        files.len(),
        if dry_run { "would store" } else { "stored" },
        stored.len(),
        missing.len()
    );
    for line in &stored {
        crate::say!(
            json,
            "  {} {line}",
            if dry_run { "would store" } else { "stored" }
        );
    }
    for line in &missing {
        crate::say!(json, "  not stored {line}");
    }
    if !stored.is_empty() && !dry_run && !crate::served::served() {
        crate::say!(
            json,
            "commit {}/ with the ledger",
            canon_model::paths::ARTIFACTS_SHA256_DIR
        );
    }
    if !missing.is_empty() {
        crate::say!(
            json,
            "the bytes behind a file not stored are gone; `canon gate check` reports a latest record bound to one as stale-evidence — re-run and re-attest it with `canon evidence add`"
        );
    }
    if stored.is_empty() && missing.is_empty() {
        crate::json_out::mark_unchanged();
    }
    if json {
        crate::json_out::data(
            "artifacts store",
            &ArtifactsStoreReport {
                dry_run,
                bound_files: files.len(),
                stored: &stored,
                already_stored: already,
                not_stored: &missing,
            },
        );
    }
    0
}

/// `canon artifacts store`: what the pass stored, or with `--dry-run` would store.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactsStoreReport<'a> {
    /// True when `--dry-run` previewed the pass without writing.
    pub dry_run: bool,
    /// Files the ledger's evidence binds.
    pub bound_files: usize,
    /// One line per file stored (`<store path> <- <file>`).
    pub stored: &'a [String],
    /// Files already in the store.
    pub already_stored: usize,
    /// One line per file that could not be stored; their bytes are gone or over the limit.
    pub not_stored: &'a [String],
}

impl crate::json_out::Report for ArtifactsStoreReport<'_> {}
