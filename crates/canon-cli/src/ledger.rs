//! `canon ledger compact [--commit --plan-digest D] [--json]` (0.23 D2, preview and commit 0.28 D6): move every
//! superseded version of a natural-keyed record out of the ledger into
//! the archive, once.
//!
//! The ledger (`.canon/ledger`) then holds the current decision per key
//! and the archive (`.canon/archive`, same layout and file names, tracked
//! in git) holds the rest. Appends already do this for the key they write
//! ([`canon_store::git_tier::GitTier`]'s write path); compaction brings a
//! ledger written before 0.23 to the same state, and finishes any move a
//! crash interrupted. It is idempotent: a second run finds nothing to
//! move. `canon migrate` runs it.
//!
//! What counts as superseded, and why the gate and `canon status` read
//! the same after the move, is [`canon_store::archive`]'s one definition.
//! The bare run previews what would move and writes nothing; `--commit` moves it.
//!
//! Exit codes: `0` compacted (or nothing to do); `1` a move failed (what
//! moved stays moved, the rest is untouched, run it again); `2` refused
//! (the ledger has no archive: its root is not a `ledger` directory).

use std::path::{Path, PathBuf};

use canon_gate::GateCtx;
use canon_store::archive::KindCompaction;
use canon_store::git_tier::GitTier;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::safety::{Effect, Mode, Plan, Preview, Reads, path_digest};

/// One compaction pass over `repo`'s ledger: every archived kind's
/// outcome, in kind order. `Err` is the refusal or failure to report.
pub fn compact(repo: &Path, dry_run: bool) -> Result<Vec<KindCompaction>, CliError> {
    compact_ctx(crate::gate::checked_ctx(repo)?, dry_run)
}

/// [`compact`] for `canon migrate`, which runs before the storage step has rewritten an old `canon.yaml` and so must not refuse it.
fn compact_unchecked(repo: &Path, dry_run: bool) -> Result<Vec<KindCompaction>, CliError> {
    compact_ctx(canon_gate::GateCtx::from_repo(repo), dry_run)
}

fn compact_ctx(ctx: canon_gate::GateCtx, dry_run: bool) -> Result<Vec<KindCompaction>, CliError> {
    let tier = GitTier::new(&ctx.ledger_root);
    let mut kinds: Vec<KindCompaction> = Vec::new();
    let mut moved = 0usize;
    for kind in canon_store::archive::ARCHIVED_KINDS {
        // The kind is read first (a preview of its own): a failure there came before this kind moved anything.
        let scanned = match tier.compact_kind(kind, true) {
            Ok(report) => report,
            Err(e) => {
                return Err(compact_stop(
                    crate::read_cause::repo_error(e.to_string()),
                    moved,
                ));
            }
        };
        if dry_run {
            kinds.push(scanned);
            continue;
        }
        match tier.compact_kind(kind, false) {
            Ok(done) => {
                moved += done.moved;
                kinds.push(done);
            }
            Err(e) => {
                // The move failed: versions of this kind already moved when a recount finds fewer left than the scan did.
                let left = tier
                    .compact_kind(kind, true)
                    .map(|report| report.superseded)
                    .ok();
                let partial = if left.is_some_and(|left| left < scanned.superseded) {
                    moved + 1
                } else {
                    moved
                };
                return Err(compact_stop(
                    crate::cli_error::failed("WRITE_FAILED", e.to_string())
                        .hint(atip::Hint::text(MOVE_HINT)),
                    partial,
                ));
            }
        }
    }
    // `ledger-compact-after-move` (a debug build's test seam, `incomplete::injected_stop`): the compaction stops once the versions are moved.
    match crate::incomplete::injected_stop("ledger-compact-after-move")
        .filter(|_| !dry_run && moved > 0)
    {
        Some(stop) => Err(compact_stop(
            crate::cli_error::failed("WRITE_FAILED", stop.to_string())
                .hint(atip::Hint::text(MOVE_HINT)),
            moved,
        )),
        None => Ok(kinds),
    }
}

const MOVE_HINT: &str = "fix the file-system problem the message names (a read-only ledger or archive, a full disk), then run `canon ledger compact` again";

/// The answer of a compaction that stopped on `cause`, a refusal (a read that failed) or `WRITE_FAILED` (a move that failed), after `moved`
/// versions moved: with none moved the cause is the answer (no work was done, so nothing is incomplete); after one or more it is
/// `LEDGER_COMPACT_INCOMPLETE`, whose reason is the code of the step that failed, and what moved stays in the archive.
fn compact_stop(cause: CliError, moved: usize) -> CliError {
    if moved == 0 {
        return cause;
    }
    let reason = match cause.code() {
        "REPO_DENIED" | "REPO_UNAVAILABLE" | "WRITE_FAILED" => cause.code(),
        _ => "REPO_INVALID",
    };
    crate::cli_error::failed("LEDGER_COMPACT_INCOMPLETE", cause.message())
        .reason(reason).hint(atip::Hint::text(crate::served::operators("fix what the message names (a read-only ledger or archive, a full disk), then preview with `canon ledger compact` and move the rest with `--commit --plan-digest <PLAN_DIGEST>`; versions already moved stay in the archive")))
}

fn kib(bytes: u64) -> String {
    format!("{:.1} KiB", bytes as f64 / 1024.0)
}

/// The archive's path relative to `repo`, for messages.
fn archive_label(repo: &Path) -> String {
    let ctx = GateCtx::from_repo(repo);
    canon_store::archive::archive_root_of(&ctx.ledger_root).map_or_default(|root| {
        root.strip_prefix(repo)
            .unwrap_or(&root)
            .display()
            .to_string()
    })
}

/// One kind's row in a compaction report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LedgerKindRow {
    pub kind: &'static str,
    /// Files in the ledger before the move.
    pub files: usize,
    /// Files that stay.
    pub live: usize,
    pub superseded: usize,
    /// Files moved (0 in a preview).
    pub moved: usize,
    /// Total bytes of the superseded files.
    pub bytes: u64,
}

/// `canon ledger compact`'s `data`: the plan and what each kind held and moved.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LedgerCompactReport {
    /// The archive directory, relative to the repo.
    pub archive: String,
    pub kinds: Vec<LedgerKindRow>,
    pub files: usize,
    pub live: usize,
    pub superseded: usize,
    pub moved: usize,
    pub bytes: u64,
    #[serde(flatten)]
    pub plan: Preview,
}

impl Report for LedgerCompactReport {
    /// 1.1: the plan is `atip::plan::Preview` (`planDigest` is `sha256:` and 64 hex digits).
    const SCHEMA_VERSION: &'static str = "1.1";
}

fn report(repo: &Path, kinds: &[KindCompaction], plan: Preview) -> LedgerCompactReport {
    LedgerCompactReport {
        archive: archive_label(repo),
        kinds: kinds
            .iter()
            .map(|k| LedgerKindRow {
                kind: k.kind.as_str(),
                files: k.files,
                live: k.live,
                superseded: k.superseded,
                moved: k.moved,
                bytes: k.bytes,
            })
            .collect(),
        files: kinds.iter().map(|k| k.files).sum(),
        live: kinds.iter().map(|k| k.live).sum(),
        superseded: kinds.iter().map(|k| k.superseded).sum(),
        moved: kinds.iter().map(|k| k.moved).sum(),
        bytes: kinds.iter().map(|k| k.bytes).sum(),
        plan,
    }
}

/// One `move` per superseded file: from the ledger to the archive.
fn effects(repo: &Path, kinds: &[KindCompaction]) -> Vec<Effect> {
    let ctx = GateCtx::from_repo(repo);
    let archive = canon_store::archive::archive_root_of(&ctx.ledger_root);
    let (ledger, archive) = (Some(ctx.ledger_root), archive);
    let label = |root: &Option<std::path::PathBuf>, path: &Path| {
        root.as_ref().map_or_else(
            || path.display().to_string(),
            |root| {
                root.join(path)
                    .strip_prefix(repo)
                    .map_or_else(|_| root.join(path), Path::to_path_buf)
                    .display()
                    .to_string()
            },
        )
    };
    kinds
        .iter()
        .flat_map(|k| k.paths.iter())
        .map(|path| {
            Effect::path("move", label(&ledger, path))
                .detail(format!("to {}", label(&archive, path)))
        })
        .collect()
}

/// What a migration's compaction step would move, as plan effects; none when
/// the ledger has no archive ([`migrate_lines`]).
pub fn migrate_effects(repo: &Path) -> Result<Vec<Effect>, CliError> {
    compact_unchecked(repo, true).map(|kinds| effects(repo, &kinds))
}

/// The lines `canon ledger compact` (and `canon migrate`) print.
pub fn lines(repo: &Path, dry_run: bool, kinds: &[KindCompaction]) -> Vec<String> {
    let superseded: usize = kinds.iter().map(|k| k.superseded).sum();
    let archive = archive_label(repo);
    let mut out = Vec::new();
    for k in kinds.iter().filter(|k| k.superseded > 0) {
        let verb = if dry_run { "would move" } else { "moved" };
        let n = if dry_run { k.superseded } else { k.moved };
        out.push(format!(
            "  {:<16} {verb} {n} of {} file(s) ({}); {} stay",
            k.kind.as_str(),
            k.files,
            kib(k.bytes),
            k.live
        ));
    }
    if superseded == 0 {
        out.push(
            "canon ledger compact: nothing to move; the ledger already holds one file per key"
                .to_string(),
        );
    } else if dry_run {
        out.push(format!("canon ledger compact: {superseded} superseded version(s) would move to {archive}; nothing written"));
    } else {
        let moved: usize = kinds.iter().map(|k| k.moved).sum();
        out.push(format!("canon ledger compact: moved {moved} superseded version(s) to {archive}; `canon query --history` reads them"));
    }
    out
}

/// `canon ledger compact [--commit --plan-digest D]`: the bare run previews
/// what would move; `--commit` moves exactly that plan.
pub fn run_compact(repo: &crate::cli::RepoArgs, mode: &Mode, json: bool) -> u8 {
    const CMD: &str = "canon ledger compact";
    let repo_dir = resolve_repo_root(repo);
    let preview = match compact(&repo_dir, true) {
        Ok(kinds) => kinds,
        Err(e) => return e.emit(CMD, json),
    };
    // What the pass read to tell a superseded version from the live one: the ledger and its archive, file by file.
    let mut reads = Reads::new();
    {
        let ctx = GateCtx::from_repo(&repo_dir);
        reads = reads.digest("ledger", path_digest(&repo_dir, &ctx.ledger_root));
        if let Some(archive) = canon_store::archive::archive_root_of(&ctx.ledger_root) {
            reads = reads.digest("archive", path_digest(&repo_dir, &archive));
        }
    }
    let plan = match Plan::new("ledger compact", effects(&repo_dir, &preview), reads) {
        Ok(plan) => plan,
        Err(e) => return e.emit(CMD, json),
    };
    let commit = match plan.gate(mode) {
        Ok(commit) => commit,
        Err(e) => return e.emit(CMD, json),
    };
    if !commit {
        let report = report(&repo_dir, &preview, plan.preview());
        plan.finish_preview(
            "ledger compact",
            "the plan only lists what would move; moving takes its planDigest",
            json,
            &report,
        );
        return 0;
    }
    // Superseded versions move out of the ledger's `kind=` directories into the archive's: each must take the change before the first move. A pass with nothing to move writes nothing and is not refused.
    {
        let ctx = GateCtx::from_repo(&repo_dir);
        let archive = canon_store::archive::archive_root_of(&ctx.ledger_root);
        let mut targets: Vec<PathBuf> = Vec::new();
        for path in preview.iter().flat_map(|kind| &kind.paths) {
            for root in std::iter::once(&ctx.ledger_root).chain(archive.as_ref()) {
                if let Some(directory) = root
                    .join(path)
                    .parent()
                    .map(Path::to_path_buf)
                    .filter(|directory| !targets.contains(directory))
                {
                    targets.push(directory);
                }
            }
        }
        let targets: Vec<&Path> = targets.iter().map(PathBuf::as_path).collect();
        if let Some(code) = crate::write_mode::refuse_unwritable(&targets, CMD, json) {
            return code;
        }
    }
    let kinds = match compact(&repo_dir, false) {
        Ok(kinds) => kinds,
        Err(e) => {
            if e.code() == "LEDGER_COMPACT_INCOMPLETE" {
                crate::incomplete::read_status(
                    "read what the compaction moved before it stopped: versions already moved stay in the archive, the rest are still in the ledger",
                );
            }
            return e.emit(CMD, json);
        }
    };
    if kinds.iter().all(|k| k.moved == 0) {
        crate::json_out::mark_unchanged();
    }
    for line in lines(&repo_dir, false, &kinds) {
        crate::say!(json, "{line}");
    }
    if json {
        crate::json_out::data(
            "ledger compact",
            &report(&repo_dir, &kinds, plan.committed()),
        );
    }
    0
}

/// What `canon migrate` says about compaction: the lines of a pass that
/// moved (or, under `dry_run`, would move) something, and none when the
/// ledger is already one file per key or has no archive (a custom ledger
/// root keeps every version, and migrate is not refused over it).
pub fn migrate_lines(repo: &Path, dry_run: bool) -> Result<Vec<String>, CliError> {
    match compact_unchecked(repo, dry_run) {
        Ok(kinds) if kinds.iter().all(|k| k.superseded == 0) => Ok(Vec::new()),
        Ok(kinds) => Ok(lines(repo, dry_run, &kinds)),
        Err(e) if e.code() == "LEDGER_ARCHIVE_INVALID" => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// After a batch writer removed the records it wrote: put back the
/// archived versions those records had superseded, so the ledger holds
/// the current decision it held before the batch. A failure is reported
/// and left for `canon ledger compact`'s inverse to find on the next
/// append; it never turns the writer's own error into a different one.
pub(crate) fn restore_after_rollback(ledger_root: &Path, kind: canon_model::RecordKind) {
    if let Err(e) = GitTier::new(ledger_root).restore_unsuperseded(kind) {
        crate::warn_err!(
            "LEDGER_ROLLBACK_NOT_RESTORED",
            "canon: rolled back, but could not restore the archived {} version(s) the rolled-back records had replaced ({e}); {}",
            kind.as_str(),
            crate::served::or(
                "copy them back from the archive beside the ledger",
                "whoever runs the server restores them"
            )
        );
    }
}
