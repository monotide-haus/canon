//! 0.58b format cutover gate, crash-safe migration journal, and full 0.58 format migration (F1, F2, F3).
//!
//! - **F1 (Admission gate):** Ordinary commands refuse with `MIGRATION_REQUIRED` when `.canon/format`
//!   is absent/stale and any unmigrated item exists across the three surfaces (tracked ledger/archive/
//!   briefs/relay/strategies, local `.canon/progress.db`, or the remote records copy), and refuse
//!   with `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`) whenever `.canon/migrate/journal.json` records
//!   an unfinished migration or an unpublished remote migration commit. A clean repo lacking only
//!   `.canon/format` requires no migration and writes `.canon/format` on the next write.
//! - **F2 (Full migration):** Pre-checks git working-tree cleanliness, `_staging`, remote drafts,
//!   relayed quote validity, and record fixity; upgrades ledger, archive, and SQLite `progress.db`
//!   records to 0.58b generations; retires SSH approval artifacts across tracked, local-only, and
//!   bytes-unavailable sources; folds legacy `Approved:` lines and `approval-relay.json` into a
//!   deterministic `change_state` `supersedes` chain; runs transitive `old_to_new` reference closure;
//!   emits `fixity check` and `migration` `preservation_event` records stamped with the time of the run; verifies
//!   digests, counts, and pre/post approval equivalence (`APPROVAL_STATE_CHANGED`); and writes
//!   `.canon/format` last.
//! - **F3 (Crash-safe journal, resume, abort, backup cleanup, progress restore):** Persists atomic
//!   fsynced journal state in `.canon/migrate/journal.json`, reconciles the three file sets on every
//!   resume/abort (`PLAN_STALE` / `JOURNAL_MISMATCH` on external edits), supports `--abort`,
//!   `--prune-backup`, `--restore-progress`, and remote CAS publish via `canon remote publish`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_ingest::contract::Standing;
use canon_model::approval::RetiredApproval;
use canon_model::envelope::{Actor, Envelope, RecordActivity, RecordKind};
use canon_model::files::approval::ApprovalRelayEntry;
use canon_model::files::brief::BriefRead;
use canon_model::jcs::{canonicalize_value, record_jcs_digest};
use canon_model::paths;
use canon_model::provenance::{is_valid_authority, UNRECORDED_AUTHORITY};
use canon_model::records::{
    ChangeDecision, ChangeState, MigrationEventSummary, PreservationEvent, PreservationEventType,
    PreservationObject, PreservationOutcome,
};
use canon_model::{ChangeId, QuotedFrom, RoleId};
use canon_store::atomic::{sync_dir, write_atomic};
use canon_store::git::{GitCall, GitError};
use canon_store::partition::{content_digest, resolve_name};
use canon_store::sqlite_tier::SqliteTier;
use canon_store::storage::StorageConfig;
use canon_store::tier::{RowRekey, StoredRow};
use chrono::{TimeZone as _, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Typed JSON report for 0.58b migration operations (preview, commit, abort, prune-backup, restore-progress).
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Migrate058bReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aborted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_progress_rows: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pruned: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_upgrades: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief_approvals_folded: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_retirements: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sqlite_upgrades: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub references_rewritten: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_files_removed: Option<usize>,
}

impl crate::json_out::Report for Migrate058bReport {}
use sha2::{Digest as _, Sha256};

use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::migrate::RelayArgs;
use crate::safety::{self, Effect, Mode};

/// Commands permitted while a repo is unmigrated or has an unfinished migration journal.
const ALWAYS_ALLOWED_COMMANDS: &[&str] = &[
    "migrate",
    "gate promote",
    "init-check",
    "context",
    "selftest",
    "schema",
    "skills",
    "skills list",
    "skills get",
    "completion",
];

/// Commands that read and write no record: they run whatever format the records are in.
const NO_RECORD_COMMANDS: &[&str] = &[
    "selftest",
    "schema",
    "skills",
    "skills list",
    "skills get",
    "skills-check",
    "skills-doctor",
    "skills-install",
    "completion",
    "context",
    "regime-show",
];

/// Whether `path` (e.g. `"status"`, `"gate check"`) can be refused by the 0.58b admission gate.
pub fn refuses_in_unmigrated_repo(path: &str) -> bool {
    !ALWAYS_ALLOWED_COMMANDS.contains(&path)
}

// ============================================================================
// Part A: Format Marker & 3-Surface Admission Gate (F1)
// ============================================================================

/// Read `.canon/format` trimmed, returning `None` if absent, empty or unreadable.
pub fn read_format_marker(repo: &Path) -> Option<String> {
    let text = canon_store::eio::read_to_string(repo.join(paths::FORMAT_FILE)).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Refuse a `.canon/format` this canon does not know: anything but a version up to [`paths::FORMAT_VERSION`]. A missing
/// file passes; one that is empty or cannot be read is not a missing one, for the next write would put this canon's format
/// in its place.
fn check_known_format(repo: &Path) -> Result<(), CliError> {
    fn version(text: &str) -> Option<Vec<u64>> {
        text.split('.').map(|part| part.parse().ok()).collect()
    }
    const FILE: &str = paths::FORMAT_FILE;
    const UPGRADE: &str =
        "upgrade canon to a version that reads this format, then run the command again";
    const RESTORE: &str = "restore the file from git, or upgrade canon if a newer one wrote it, then run the command again";
    let (message, hint) = match canon_store::eio::read_to_string(repo.join(FILE)) {
        Ok(text) => {
            let marker = text.trim();
            if version(marker).is_some_and(|found| Some(found) <= version(paths::FORMAT_VERSION)) {
                return Ok(());
            }
            if marker.is_empty() {
                (
                    format!("`{FILE}` is empty: it does not say which format these records have"),
                    RESTORE,
                )
            } else {
                (
                    format!(
                        "`{FILE}` reads `{marker}`, a format this canon does not know (it reads `{}` and older): a newer canon wrote these records",
                        paths::FORMAT_VERSION
                    ),
                    UPGRADE,
                )
            }
        }
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(())
        }
        Err(err) => (
            format!(
                "`{FILE}` cannot be read ({err}): it does not say which format these records have"
            ),
            RESTORE,
        ),
    };
    Err(refused("MIGRATION_REQUIRED", message).hint(atip::Hint::text(hint)))
}

/// Entry-point gate called in `main.rs` before anything reads the repository: a command that reads or writes records stops
/// at a format this canon does not know.
pub fn refuse_if_newer_format(matches: &clap::ArgMatches) -> Option<ExitCode> {
    let cmd = command_path_from_matches(matches);
    if NO_RECORD_COMMANDS.contains(&cmd.as_str()) {
        return None;
    }
    let err = check_known_format(&repo_root_from_matches(matches)).err()?;
    let json = atip::argv_wants_json();
    Some(ExitCode::from(err.emit(&format!("canon {cmd}"), json)))
}

/// Atomically write `.canon/format` with `"0.58\n"`.
pub fn write_format_marker(repo: &Path) -> Result<(), CliError> {
    // Also for `init`, which may write into another folder than the one the entry gate looked at.
    check_known_format(repo)?;
    let target = repo.join(paths::FORMAT_FILE);
    let body = format!("{}\n", paths::FORMAT_VERSION);
    write_atomic(&target, body.as_bytes()).map_err(|e| {
        refused(
            "WRITE_FAILED",
            format!("failed to write `{}`: {e}", target.display()),
        )
    })
}

/// If a repo has no `.canon/format` yet and holds zero unmigrated items, write `.canon/format`
/// quietly on the next writing command (F1 self-healing clean repo rule). Also cleans up a
/// completed migration journal once HEAD has moved past `baseline_commit`.
pub fn ensure_format_marker_if_clean(repo: &Path) {
    // A command that reads no record runs at a format this canon does not know, and leaves that format as it is.
    if !repo.join("canon.yaml").is_file() || check_known_format(repo).is_err() {
        return;
    }
    // Auto-clear a `complete` migration journal only on writing commands once HEAD moved past baseline_commit.
    if let Ok(Some(journal)) = read_journal(repo) {
        if journal.state == JournalState::Complete
            && read_format_marker(repo).as_deref() == Some(paths::FORMAT_VERSION)
        {
            let head = git_head_sha(repo);
            if head.is_some() && head != journal.baseline_commit {
                let _ = fs::remove_file(repo.join(paths::MIGRATE_JOURNAL_FILE));
                let _ = fs::remove_file(repo.join(paths::MIGRATE_DIR).join("plan.json"));
            }
        }
    }
    if read_format_marker(repo).as_deref() == Some(paths::FORMAT_VERSION) {
        return;
    }
    if repo.join(paths::MIGRATE_JOURNAL_FILE).is_file() {
        return;
    }
    if matches!(find_unmigrated_item(repo), Ok(None)) {
        let _ = write_format_marker(repo);
    }
}

/// Self-healing `.canon/format` write for a clean repository on any successful write command (F1).
pub fn ensure_format_marker_if_clean_for_call(matches: &clap::ArgMatches) {
    let cmd = command_path_from_matches(matches);
    if matches!(
        cmd.as_str(),
        "migrate" | "migrate-revert" | "init" | "demo-init"
    ) {
        return;
    }
    let repo = repo_root_from_matches(matches);
    ensure_format_marker_if_clean(&repo);
}

/// Optional deterministic crash-injection hook for F3 migration resume/abort tests (debug builds only).
#[cfg(debug_assertions)]
fn maybe_fail_migrate_at(point: &str) -> Result<(), CliError> {
    if std::env::var("CANON_TEST_FAIL_MIGRATE_AT").ok().as_deref() == Some(point) {
        return Err(refused(
            "WRITE_FAILED",
            format!("injected migration crash stop at `{point}`"),
        ));
    }
    Ok(())
}

#[cfg(not(debug_assertions))]
fn maybe_fail_migrate_at(_point: &str) -> Result<(), CliError> {
    Ok(())
}

/// Extract leaf command path (e.g. `"gate check"`, `"remote publish"`) from clap matches.
fn command_path_from_matches(matches: &clap::ArgMatches) -> String {
    let mut parts = Vec::new();
    let mut cur = matches;
    while let Some((name, sub)) = cur.subcommand() {
        parts.push(name);
        cur = sub;
    }
    parts.join(" ")
}

/// Extract `--repo` path from clap matches, falling back to `resolve_repo_root` default.
fn repo_root_from_matches(matches: &clap::ArgMatches) -> PathBuf {
    let mut cur = matches;
    let mut repo_arg: Option<PathBuf> = None;
    loop {
        if let Ok(Some(p)) = cur.try_get_one::<PathBuf>("repo") {
            repo_arg = Some(p.clone());
        }
        match cur.subcommand() {
            Some((_, sub)) => cur = sub,
            None => break,
        }
    }
    match repo_arg {
        Some(p) => crate::context::resolve_repo_root(&p),
        None => crate::context::discover_repo_root(),
    }
}

/// Entry-point admission gate called in `main.rs` right after `refuse_without_config`.
/// Returns `Some(ExitCode)` when the call must be refused before running the command.
pub fn refuse_if_unmigrated(
    _command: &clap::Command,
    matches: &clap::ArgMatches,
) -> Option<ExitCode> {
    let cmd = command_path_from_matches(matches);
    if ALWAYS_ALLOWED_COMMANDS.contains(&cmd.as_str()) {
        return None;
    }
    let repo = repo_root_from_matches(matches);
    if !repo.join("canon.yaml").is_file() {
        return None;
    }
    let json = atip::argv_wants_json();
    match check_admission(&repo, &cmd) {
        Ok(()) => None,
        Err(err) => Some(ExitCode::from(err.emit(&format!("canon {cmd}"), json))),
    }
}

/// Check the 0.58b cutover gate for `repo` and `command` across all three surfaces.
pub fn check_admission(repo: &Path, command: &str) -> Result<(), CliError> {
    if ALWAYS_ALLOWED_COMMANDS.contains(&command) {
        return Ok(());
    }

    // Surface 0: unfinished migration journal takes precedence even if `.canon/format` already exists.
    if let Some(journal) = read_journal(repo)? {
        match journal.state {
            JournalState::PublishPending => {
                if command == "remote publish" {
                    return Ok(());
                }
                return Err(refused(
                    "MIGRATION_CONFLICT",
                    "a 0.58 migration commit is waiting to be published to the remote records repository; run `canon remote publish` or `canon migrate --abort`",
                )
                .reason("MIGRATION_IN_PROGRESS")
                .hint(atip::Hint::text(
                    "run `canon remote publish` to finish publishing the migration, or `canon migrate --abort` to roll it back",
                )));
            }
            JournalState::Complete => {}
            JournalState::Planned
            | JournalState::Writing
            | JournalState::SqliteMigrating
            | JournalState::SqliteWritten => {
                return Err(refused(
                    "MIGRATION_CONFLICT",
                    "an unfinished 0.58 migration journal exists at `.canon/migrate/journal.json`; resume with `canon migrate --commit --plan-digest <digest>` or roll back with `canon migrate --abort`",
                )
                .reason("MIGRATION_IN_PROGRESS")
                .hint(atip::Hint::text(
                    "run `canon migrate --commit --plan-digest <digest>` to resume, or `canon migrate --abort` to restore pre-migration state",
                )));
            }
        }
    }

    // If `.canon/format` already reads `0.58` (in remote mode, `<repo>/.canon` IS the copy root
    // whose `format` file is `<repo>/.canon/format`), pass admission.
    let local_ok = read_format_marker(repo).as_deref() == Some(paths::FORMAT_VERSION);
    if local_ok {
        return Ok(());
    }

    // `migrate-revert` reverts a pre-0.58b structural migration (0.29 -> 0.30) from
    // `.canon/migrate-backup/` when no 0.58b migration journal is active.
    if command == "migrate-revert" {
        return Ok(());
    }

    // Marker absent or outdated: scan all three surfaces (fail closed on I/O or SQLite read error).
    if let Some(offender) = find_unmigrated_item(repo)? {
        return Err(refused(
            "MIGRATION_REQUIRED",
            format!(
                "this repository holds pre-0.58b state ({offender}) and `.canon/format` is not `{}`; run `canon migrate` to preview and `canon migrate --commit --plan-digest <digest>` to migrate",
                paths::FORMAT_VERSION
            ),
        )
        .hint(atip::Hint::text(
            "run `canon migrate` to inspect the 0.58b migration plan, then commit it with `--commit --plan-digest <digest>`",
        )));
    }

    // Clean repository with no unmigrated items and missing `.canon/format`: allowed!
    Ok(())
}

/// Return the remote records copy root (`<repo>/.canon`) if `repo` is in remote mode and its copy exists on disk.
fn remote_copy_root(repo: &Path) -> Option<PathBuf> {
    let text = canon_store::eio::read_to_string(repo.join("canon.yaml")).ok()?;
    let storage = StorageConfig::from_yaml(&text).ok()?;
    if !storage.is_remote() {
        return None;
    }
    if !crate::remote::copy::Copy::exists(repo) {
        return None;
    }
    let _settings = crate::remote::require(repo).ok()?;
    Some(crate::remote::copy::Copy::new(repo, None).dir)
}

/// Open the remote records copy with stored credentials (if configured) so `copy.git()` is authenticated.
fn open_remote_copy(repo: &Path) -> Result<crate::remote::copy::Copy, CliError> {
    let settings = crate::remote::require(repo)?;
    let cred = crate::remote::credentials::get(&settings.url);
    Ok(crate::remote::copy::Copy::new(repo, cred.as_ref()))
}

/// Map a repo-relative path (e.g. `.canon/ledger/...`, `.canon/format`) to its path relative to
/// the remote records copy root (`<repo>/.canon`). Product-only files (`.gitignore`) and local
/// runtime/migration control paths return `None` so they are never staged into the remote copy.
fn remote_copy_rel(rel_path: &str) -> Option<&str> {
    let inner = rel_path.strip_prefix(".canon/")?;
    if inner.is_empty()
        || inner == "migrate"
        || inner.starts_with("migrate/")
        || inner.starts_with("migrate-backup/")
        || inner.starts_with("learn/")
        || inner.starts_with("index/")
        || inner.starts_with("audit/")
        || inner.starts_with("dashboard-snapshot/")
        || inner == "progress.db"
        || inner == "progress.db-wal"
        || inner == "progress.db-shm"
        || inner.ends_with(".lock")
    {
        return None;
    }
    Some(inner)
}

/// Inspect all local surfaces (ledger, archive, briefs, approval-relay.json, learn strategies,
/// and `.canon/progress.db`) for the first unmigrated item. Fails closed on I/O or SQLite errors.
pub fn find_unmigrated_item(repo: &Path) -> Result<Option<String>, CliError> {
    if let Some(found) = find_unmigrated_in_tree(repo)? {
        return Ok(Some(found));
    }
    // Surface 2: local `.canon/progress.db`
    let db_path = repo.join(paths::PROGRESS_DB_FILE);
    if db_path.is_file() {
        let tier = SqliteTier::connect_read_only(&db_path).map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot inspect `{}` for 0.58b format migration: {e}",
                db_path.display()
            ))
        })?;
        let rows = tier.all_rows().map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot read rows from `{}` for 0.58b format migration: {e}",
                db_path.display()
            ))
        })?;
        for row in rows {
            if row_needs_upgrade(&row) {
                return Ok(Some(format!(
                    "{} row ({}, {}) at legacy schema",
                    paths::PROGRESS_DB_FILE,
                    row.kind,
                    row.id
                )));
            }
        }
    }
    Ok(None)
}

/// Inspect a repository tree for unmigrated tracked/local-strategy files. Fails closed on I/O errors.
fn find_unmigrated_in_tree(root: &Path) -> Result<Option<String>, CliError> {
    // 1. Ledger + archive records
    let ledger = canon_gate::GateCtx::from_repo(root).ledger_root;
    let mut scan_roots = vec![(ledger.clone(), true)];
    if let Some(archive) = canon_store::archive::archive_root_of(&ledger) {
        scan_roots.push((archive, false));
    }
    for (dir, is_ledger) in scan_roots {
        for path in collect_json_files(&dir)? {
            if !is_ledger
                && path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    == Some("kind=change_state")
            {
                return Ok(Some(rel_slash(root, &path)));
            }
            if record_file_needs_migration(&path)? {
                return Ok(Some(rel_slash(root, &path)));
            }
        }
    }

    // 2. Briefs: `approval-relay.json` or `Approved:` lines without backing `change_state` approved record
    let changes_dir = root.join(paths::CHANGES_DIR);
    if changes_dir.is_dir() {
        let states = crate::change_state::local_states(root);
        let entries = fs::read_dir(&changes_dir).map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot inspect `{}` for 0.58b format migration: {e}",
                changes_dir.display()
            ))
        })?;
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for change_dir in dirs {
            let brief = change_dir.join("brief.md");
            let relay = crate::approval_relay::path(&brief);
            if relay.is_file() {
                return Ok(Some(rel_slash(root, &relay)));
            }
            if brief.is_file() {
                let text = canon_store::eio::read_to_string(&brief).map_err(|e| {
                    crate::read_cause::repo_error(format!(
                        "cannot read `{}` for 0.58b format migration: {e}",
                        brief.display()
                    ))
                })?;
                if !collect_approved_lines(&text).is_empty() {
                    let slug = change_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    let has_backing = states.iter().any(|s| {
                        s.change_id.as_str() == slug
                            && s.state == ChangeDecision::Approved
                            && s.envelope.schema >= RecordKind::ChangeState.schema_version()
                    });
                    if !has_backing {
                        return Ok(Some(rel_slash(root, &brief)));
                    }
                }
            }
        }
    }

    // 3. Learn strategy roots (legacy SSH promotion approval files)
    if let Some(strat_file) = collect_legacy_strategy_ssh_files(root)?.into_iter().next() {
        return Ok(Some(rel_slash(root, &strat_file)));
    }

    Ok(None)
}

fn record_file_needs_migration(path: &Path) -> Result<bool, CliError> {
    let text = canon_store::eio::read_to_string(path).map_err(|e| {
        crate::read_cause::repo_error(format!(
            "cannot read record `{}` during 0.58b format inspection: {e}",
            path.display()
        ))
    })?;
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return Ok(true);
    };
    Ok(value_needs_migration(&val))
}

fn value_needs_migration(val: &Value) -> bool {
    let Some(obj) = val.as_object() else {
        return true;
    };
    let Some(kind_str) = obj.get("kind").and_then(Value::as_str) else {
        return true;
    };
    let Some(kind) = parse_record_kind(kind_str) else {
        return false;
    };
    let schema = obj.get("schema").and_then(Value::as_u64).unwrap_or(0);
    if schema < u64::from(kind.schema_version()) {
        return true;
    }
    if obj.get("digest").and_then(Value::as_str).is_none() {
        return true;
    }
    // Check unretired legacy SSH signature on evidence or strategy approval
    if has_unretired_ssh_signature(obj) {
        return true;
    }
    false
}

fn row_needs_upgrade(row: &StoredRow) -> bool {
    value_needs_migration(&row.body)
}

fn has_unretired_ssh_signature(obj: &Map<String, Value>) -> bool {
    if let Some(approval) = obj.get("approval").and_then(Value::as_object) {
        let has_sig = approval
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let has_retired = approval.get("retired").is_some_and(|v| !v.is_null());
        if has_sig && !has_retired {
            return true;
        }
    }
    if let Some(promotion) = obj.get("promotion_approval").and_then(Value::as_object) {
        let has_sig = promotion
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let has_retired = promotion.get("retired").is_some_and(|v| !v.is_null());
        if has_sig && !has_retired {
            return true;
        }
    }
    for key in ["rollback", "rollback_approval"] {
        if let Some(rollback) = obj.get(key).and_then(Value::as_object) {
            let has_legacy = rollback
                .get("approval_digest")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            let has_retired = rollback.get("retired").is_some_and(|v| !v.is_null());
            if has_legacy && !has_retired {
                return true;
            }
        }
    }
    false
}

/// Collect detached `.sig` or SSH-signed files under configured learn strategy roots.
fn collect_legacy_strategy_ssh_files(repo: &Path) -> Result<Vec<PathBuf>, CliError> {
    let mut dirs = Vec::new();
    let canon_yaml = repo.join("canon.yaml");
    if let Ok(text) = canon_store::eio::read_to_string(&canon_yaml) {
        if let Ok(cfg) = canon_learn::LearnConfig::from_manifest(&text) {
            dirs.push(repo.join(&cfg.strategies_root));
            dirs.push(repo.join(&cfg.root).join("strategies"));
        }
    }
    if dirs.is_empty() {
        dirs.push(repo.join(paths::STRATEGIES_DIR));
        dirs.push(repo.join(paths::LEARN_DIR).join("strategies"));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        for file in collect_all_files(&dir)? {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            let is_ssh_sig = name.ends_with(".sig")
                || (name.ends_with(".json") && {
                    canon_store::eio::read_to_string(&file)
                        .ok()
                        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                        .and_then(|v| v.as_object().cloned())
                        .is_some_and(|o| {
                            o.get("signature")
                                .and_then(Value::as_str)
                                .is_some_and(|s| s.contains("BEGIN SSH SIGNATURE"))
                                || has_unretired_ssh_signature(&o)
                        })
                })
                || (name.ends_with(".md") && strategy_md_has_legacy_approval_digest(&file));
            if is_ssh_sig && seen.insert(file.clone()) {
                out.push(file);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Returns `Some(digest)` when a git-tier strategy `.md` file carries a legacy frontmatter
/// `approval_digest:` without a `retired_approval_digest:` marker (0.58b F2).
fn extract_strategy_md_legacy_approval_digest(text: &str) -> Option<String> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---\n")?;
    let front = &rest[..end];
    if front
        .lines()
        .any(|l| l.trim_start().starts_with("retired_approval_digest:"))
    {
        return None;
    }
    for line in front.lines() {
        if let Some(val) = line.trim_start().strip_prefix("approval_digest:") {
            let trimmed = val.trim().trim_matches('"').trim_matches('\'');
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn strategy_md_has_legacy_approval_digest(path: &Path) -> bool {
    canon_store::eio::read_to_string(path)
        .ok()
        .and_then(|t| extract_strategy_md_legacy_approval_digest(&t))
        .is_some()
}

// ============================================================================
// Part B: Crash-Safe Migration Journal, 3-Set Reconciliation & Recovery (F3)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    Planned,
    Writing,
    SqliteMigrating,
    SqliteWritten,
    PublishPending,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOpKind {
    CreateOrRewrite,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileIntentState {
    Pending,
    Applied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalFileIntent {
    pub rel_path: String,
    pub op: FileOpKind,
    pub before_sha256: Option<String>,
    pub after_sha256: Option<String>,
    pub state: FileIntentState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqliteRowFingerprint {
    pub kind: String,
    pub id: String,
    pub digest: String,
    pub body_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateJournal {
    pub schema: u32,
    pub plan_digest: String,
    pub state: JournalState,
    pub baseline_commit: Option<String>,
    pub baseline_tree: Option<String>,
    pub remote_base_sha: Option<String>,
    pub migration_commit_sha: Option<String>,
    pub files: Vec<JournalFileIntent>,
    pub sqlite_before_rows: Vec<SqliteRowFingerprint>,
    pub sqlite_after_rows: Vec<SqliteRowFingerprint>,
    /// Map of `rel_path` -> relative backup path under `.canon/migrate/before/` for rollback.
    #[serde(default)]
    pub backup_map: BTreeMap<String, String>,
}

pub fn read_journal(repo: &Path) -> Result<Option<MigrateJournal>, CliError> {
    let path = repo.join(paths::MIGRATE_JOURNAL_FILE);
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(refused(
                "MIGRATION_CONFLICT",
                format!("cannot read `{}`: {e}", path.display()),
            )
            .reason("JOURNAL_MISMATCH"));
        }
    };
    let journal: MigrateJournal = serde_json::from_str(&text).map_err(|e| {
        refused(
            "MIGRATION_CONFLICT",
            format!("migration journal `{}` is malformed: {e}", path.display()),
        )
        .reason("JOURNAL_MISMATCH")
    })?;
    Ok(Some(journal))
}

fn write_journal(repo: &Path, journal: &MigrateJournal) -> Result<(), CliError> {
    let path = repo.join(paths::MIGRATE_JOURNAL_FILE);
    let bytes = serde_json::to_vec_pretty(journal)
        .map_err(|e| refused("WRITE_FAILED", format!("cannot encode journal: {e}")))?;
    write_atomic(&path, &bytes).map_err(|e| {
        refused(
            "WRITE_FAILED",
            format!("cannot write `{}`: {e}", path.display()),
        )
    })
}

/// Three-set reconciliation (F3):
/// 1. Excluded control/runtime paths (`.canon/migrate/**`, locks, WAL/SHM, non-owned learn scratch).
/// 2. Journal-owned files & SQLite rows MUST match `before_sha256` OR `after_sha256`.
/// 3. Non-owned tracked/unignored files under `.canon/` MUST match `baseline_tree` unchanged,
///    and no unexpected untracked non-ignored files may exist under `.canon/`.
fn reconcile_three_sets(repo: &Path, journal: &MigrateJournal) -> Result<(), CliError> {
    let owned: BTreeSet<&str> = journal.files.iter().map(|f| f.rel_path.as_str()).collect();

    // Set 2a: every journal-owned file must equal its before_sha256 or after_sha256 (or absent if expected).
    for intent in &journal.files {
        let full = repo.join(&intent.rel_path);
        let current = sha256_file(&full)?;
        let matches_before = current == intent.before_sha256;
        let matches_after = match intent.op {
            FileOpKind::CreateOrRewrite => current == intent.after_sha256,
            FileOpKind::Remove => current.is_none(),
        };
        if !matches_before && !matches_after {
            return Err(refused(
                "PLAN_STALE",
                format!(
                    "external modification detected on journal-owned path `{}`",
                    intent.rel_path
                ),
            )
            .reason("JOURNAL_MISMATCH")
            .hint(atip::Hint::text(
                "revert the manual edit to that file, or inspect `.canon/migrate/journal.json` before retrying",
            )));
        }
    }

    // Set 2b: SQLite owned rows must match either before or after fingerprints.
    if journal.sqlite_before_rows.len() != journal.sqlite_after_rows.len() {
        return Err(refused(
            "PLAN_STALE",
            format!(
                "corrupt migration journal: sqlite_before_rows ({}) != sqlite_after_rows ({})",
                journal.sqlite_before_rows.len(),
                journal.sqlite_after_rows.len()
            ),
        )
        .reason("JOURNAL_MISMATCH"));
    }
    if !journal.sqlite_before_rows.is_empty() {
        let db_path = repo.join(paths::PROGRESS_DB_FILE);
        if !db_path.is_file() {
            return Err(refused(
                "PLAN_STALE",
                format!(
                    "`.canon/progress.db` was removed externally during migration ({} owned row(s) recorded in journal)",
                    journal.sqlite_before_rows.len()
                ),
            )
            .reason("JOURNAL_MISMATCH"));
        }
        let tier = SqliteTier::connect_read_only(&db_path).map_err(|e| {
            refused(
                "PLAN_STALE",
                format!(
                    "cannot inspect `{}` during reconciliation: {e}",
                    db_path.display()
                ),
            )
            .reason("JOURNAL_MISMATCH")
        })?;
        let current_rows = fingerprint_sqlite_rows(&tier.all_rows().map_err(|e| {
            refused("PLAN_STALE", format!("cannot read sqlite rows: {e}"))
                .reason("JOURNAL_MISMATCH")
        })?);
        let current_set: BTreeSet<(&str, &str, &str, &str)> = current_rows
            .iter()
            .map(|r| {
                (
                    r.kind.as_str(),
                    r.id.as_str(),
                    r.digest.as_str(),
                    r.body_sha256.as_str(),
                )
            })
            .collect();
        for (before, after) in journal
            .sqlite_before_rows
            .iter()
            .zip(journal.sqlite_after_rows.iter())
        {
            let has_before = current_set.contains(&(
                before.kind.as_str(),
                before.id.as_str(),
                before.digest.as_str(),
                before.body_sha256.as_str(),
            ));
            let has_after = current_set.contains(&(
                after.kind.as_str(),
                after.id.as_str(),
                after.digest.as_str(),
                after.body_sha256.as_str(),
            ));
            if !has_before && !has_after {
                return Err(refused(
                    "PLAN_STALE",
                    format!(
                        "external modification detected in `.canon/progress.db` on owned row ({}, {})",
                        before.kind, before.id
                    ),
                )
                .reason("JOURNAL_MISMATCH"));
            }
        }
    }

    // Set 3: non-owned tracked/unignored paths under `.canon/` must match `baseline_tree` unchanged.
    // In remote mode, reconcile against `.canon/.git` directly (since product `.gitignore` ignores `.canon/`).
    if let Some(copy_dir) = remote_copy_root(repo) {
        let copy_head = git_head_sha(&copy_dir);
        if journal.state == JournalState::PublishPending {
            if let Some(expected_mig) = &journal.migration_commit_sha {
                if copy_head.as_deref() != Some(expected_mig.as_str()) {
                    return Err(refused(
                        "PLAN_STALE",
                        format!(
                            "remote copy HEAD moved from migration commit `{expected_mig}` to `{}`",
                            copy_head.as_deref().unwrap_or("<none>")
                        ),
                    )
                    .reason("JOURNAL_MISMATCH"));
                }
            }
        } else if let Some(expected_base) = &journal.remote_base_sha {
            if copy_head.as_deref() != Some(expected_base.as_str()) {
                return Err(refused(
                    "PLAN_STALE",
                    format!(
                        "remote copy HEAD moved from migration baseline `{expected_base}` to `{}`",
                        copy_head.as_deref().unwrap_or("<none>")
                    ),
                )
                .reason("JOURNAL_MISMATCH"));
            }
        }
        let out = GitCall::new(&copy_dir)
            .args(["status", "--porcelain=v1", "-uall"])
            .run()
            .map_err(|e| {
                refused(
                    "PLAN_STALE",
                    format!(
                        "cannot inspect remote copy git status during reconciliation: {}",
                        e.stderr_text()
                    ),
                )
                .reason("JOURNAL_MISMATCH")
            })?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            if line.len() < 4 {
                continue;
            }
            let inner = line[3..].trim().trim_matches('"');
            let full_rel = format!(".canon/{inner}");
            if is_excluded_control_path(&full_rel) || owned.contains(full_rel.as_str()) {
                continue;
            }
            return Err(refused(
                "PLAN_STALE",
                format!(
                    "unexpected non-owned change in remote copy `.canon/` during migration reconciliation: `{full_rel}`"
                ),
            )
            .reason("JOURNAL_MISMATCH"));
        }
    } else if in_git_work_tree(repo) {
        if let Some(baseline_commit) = &journal.baseline_commit {
            let head = git_head_sha(repo);
            let head_moved = head.as_deref() != Some(baseline_commit.as_str());
            if head_moved {
                let current_canon_tree = git_canon_tree_sha(repo);
                if journal.baseline_tree.is_some() && current_canon_tree != journal.baseline_tree {
                    return Err(refused(
                        "PLAN_STALE",
                        format!(
                            "git HEAD moved from migration baseline `{baseline_commit}` to `{}` and altered `.canon/` tree",
                            head.as_deref().unwrap_or("<none>")
                        ),
                    )
                    .reason("JOURNAL_MISMATCH"));
                }
            }
            let out = GitCall::new(repo)
                .args(["status", "--porcelain=v1", "-uall", "--", ".canon"])
                .run()
                .map_err(|e| {
                    refused(
                        "PLAN_STALE",
                        format!(
                            "cannot inspect git status under `.canon/` during reconciliation: {}",
                            e.stderr_text()
                        ),
                    )
                    .reason("JOURNAL_MISMATCH")
                })?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                if line.len() < 4 {
                    continue;
                }
                let path = line[3..].trim().trim_matches('"');
                if is_excluded_control_path(path) || owned.contains(path) {
                    continue;
                }
                return Err(refused(
                    "PLAN_STALE",
                    format!(
                        "unexpected non-owned change under `.canon/` during migration reconciliation: `{path}`"
                    ),
                )
                .reason("JOURNAL_MISMATCH"));
            }
        }
    }

    Ok(())
}

fn is_excluded_control_path(rel_path: &str) -> bool {
    rel_path == paths::MIGRATE_DIR
        || rel_path.starts_with(".canon/migrate/")
        || rel_path.starts_with(".canon/migrate-backup/")
        || rel_path.starts_with(".canon/index/")
        || rel_path.starts_with(".canon/audit/")
        || rel_path.starts_with(".canon/dashboard-snapshot/")
        || rel_path == paths::PROGRESS_DB_FILE
        || rel_path == ".canon/progress.db-wal"
        || rel_path == ".canon/progress.db-shm"
        || rel_path == paths::SCENARIO_INDEX_LOCK_FILE
        || rel_path == paths::ARTIFACT_STORE_LOCK_FILE
        || rel_path == paths::REPO_WRITE_LOCK_FILE
}

/// Execute `canon migrate --abort` (F3): reconciles three sets, refuses if remote already
/// published, restores all backed-up owned files and SQLite rows, deletes created owned files,
/// and removes `.canon/migrate/journal.json`.
pub fn run_abort(repo: &Path, json: bool) -> u8 {
    let journal = match read_journal(repo) {
        Ok(Some(j)) => j,
        Ok(None) => {
            return refused(
                "MIGRATION_CONFLICT",
                "no active migration journal exists at `.canon/migrate/journal.json`",
            )
            .reason("NO_ACTIVE_MIGRATION")
            .emit("canon migrate", json);
        }
        Err(e) => return e.emit("canon migrate", json),
    };

    // Remote PublishPending: verify remote tip did NOT already land `migration_commit_sha` (fail closed on unreachable remote).
    if journal.state == JournalState::PublishPending {
        if let (Some(mig_sha), Some(_copy_path)) =
            (&journal.migration_commit_sha, remote_copy_root(repo))
        {
            let copy = match open_remote_copy(repo) {
                Ok(c) => c,
                Err(e) => return e.emit("canon migrate", json),
            };
            let branch = copy
                .text(&["symbolic-ref", "--short", "HEAD"])
                .unwrap_or_else(|_| "main".to_string());
            match fetch_remote_branch_tip(&copy, &branch) {
                Ok(Some(tip)) if tip == *mig_sha => {
                    return refused(
                        "MIGRATION_CONFLICT",
                        format!(
                            "remote records branch already points to migration commit `{mig_sha}`; cannot abort an already-published migration"
                        ),
                    )
                    .reason("REMOTE_ALREADY_PUBLISHED")
                    .emit("canon migrate", json);
                }
                Ok(_) => {}
                Err(e) => return e.emit("canon migrate", json),
            }
        }
    }

    if let Err(e) = reconcile_three_sets(repo, &journal) {
        return e.emit("canon migrate", json);
    }

    if let Err(e) = rollback_journal(repo, &journal) {
        return e.emit("canon migrate", json);
    }

    let mut log = crate::json_out::Log::new(json);
    log.line("canon migrate --abort: restored all pre-migration files and cleared `.canon/migrate/journal.json`");
    if json {
        crate::json_out::data(
            "migrate",
            &Migrate058bReport {
                aborted: Some(true),
                plan_digest: Some(journal.plan_digest),
                restored_files: Some(journal.files.len()),
                ..Migrate058bReport::default()
            },
        );
    }
    0
}

fn rollback_journal(repo: &Path, journal: &MigrateJournal) -> Result<(), CliError> {
    // 1. Restore ONLY owned rows in SQLite `.canon/progress.db` from `.canon/migrate/progress.db.before`
    //    inside one SQLite transaction, preserving any unrelated rows added later (F3).
    let db_backup = repo.join(paths::MIGRATE_PROGRESS_BEFORE_FILE);
    let db_target = repo.join(paths::PROGRESS_DB_FILE);
    if db_backup.is_file() && db_target.is_file() && !journal.sqlite_before_rows.is_empty() {
        let current_tier = SqliteTier::connect(&db_target).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!(
                    "failed to open `{}` for owned-row rollback: {e}",
                    db_target.display()
                ),
            )
        })?;
        let backup_tier = SqliteTier::connect_read_only(&db_backup).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!(
                    "failed to open `{}` for owned-row rollback: {e}",
                    db_backup.display()
                ),
            )
        })?;
        let current_rows = current_tier
            .all_rows()
            .map_err(|e| refused("WRITE_FAILED", format!("cannot read progress.db: {e}")))?;
        let backup_rows = backup_tier.all_rows().map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("cannot read backup progress.db: {e}"),
            )
        })?;
        let current_map: BTreeMap<(String, String, String), StoredRow> = current_rows
            .into_iter()
            .map(|r| ((r.kind.clone(), r.id.clone(), r.digest.clone()), r))
            .collect();
        let backup_map: BTreeMap<(String, String, String), StoredRow> = backup_rows
            .into_iter()
            .map(|r| ((r.kind.clone(), r.id.clone(), r.digest.clone()), r))
            .collect();
        let mut rekeys = Vec::new();
        for (before, after) in journal
            .sqlite_before_rows
            .iter()
            .zip(journal.sqlite_after_rows.iter())
        {
            let after_key = (after.kind.clone(), after.id.clone(), after.digest.clone());
            if current_map.contains_key(&after_key) {
                let before_key = (
                    before.kind.clone(),
                    before.id.clone(),
                    before.digest.clone(),
                );
                let Some(orig_row) = backup_map.get(&before_key) else {
                    return Err(refused(
                        "WRITE_FAILED",
                        format!(
                            "pre-migration row ({}, {}) missing from `{}`",
                            before.kind,
                            before.id,
                            db_backup.display()
                        ),
                    ));
                };
                rekeys.push(RowRekey {
                    from: after_key,
                    to: before_key,
                    body: orig_row.body.clone(),
                });
            }
        }
        if !rekeys.is_empty() {
            current_tier.rekey(&rekeys).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to restore owned progress.db rows: {e}"),
                )
            })?;
        }
    } else if db_backup.is_file() && !db_target.is_file() {
        let bytes = fs::read(&db_backup).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("failed to read `{}`: {e}", db_backup.display()),
            )
        })?;
        write_atomic(&db_target, &bytes).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("failed to restore `{}`: {e}", db_target.display()),
            )
        })?;
    }

    // 2. Restore modified/removed owned files from `.canon/migrate/before/` or pinned `baseline_commit`,
    //    and delete newly created files.
    let mut synced_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for intent in journal.files.iter().rev() {
        let target = repo.join(&intent.rel_path);
        if let Some(backup_rel) = journal.backup_map.get(&intent.rel_path) {
            let backup_full = repo.join(backup_rel);
            let bytes = fs::read(&backup_full).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to read backup `{}`: {e}", backup_full.display()),
                )
            })?;
            write_atomic(&target, &bytes).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to restore `{}`: {e}", target.display()),
                )
            })?;
        } else if intent.before_sha256.is_some() {
            if sha256_file(&target)?.as_deref() != intent.before_sha256.as_deref() {
                let Some(base_sha) = journal.baseline_commit.as_deref() else {
                    return Err(refused(
                        "WRITE_FAILED",
                        format!(
                            "cannot restore `{}`: missing backup and baseline_commit",
                            intent.rel_path
                        ),
                    ));
                };
                let spec = format!("{base_sha}:{}", intent.rel_path);
                let out = GitCall::new(repo)
                    .args(["show", &spec])
                    .run()
                    .map_err(|e| {
                        refused(
                            "WRITE_FAILED",
                            format!(
                                "failed to restore `{}` from baseline commit `{base_sha}`: {}",
                                intent.rel_path,
                                e.stderr_text()
                            ),
                        )
                    })?;
                write_atomic(&target, &out.stdout).map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!("failed to restore `{}`: {e}", target.display()),
                    )
                })?;
            }
        } else if intent.before_sha256.is_none() && target.exists() {
            fs::remove_file(&target).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to remove created file `{}`: {e}", target.display()),
                )
            })?;
            if let Some(parent) = target.parent() {
                synced_dirs.insert(parent.to_path_buf());
            }
        }
    }
    for dir in synced_dirs {
        let _ = sync_dir(&dir);
    }

    // 2b. Remote PublishPending abort: reset `.canon` copy HEAD back to pinned `remote_base_sha`.
    if journal.state == JournalState::PublishPending {
        if let (Some(base_sha), Some(_)) = (&journal.remote_base_sha, remote_copy_root(repo)) {
            let copy = open_remote_copy(repo)?;
            copy.git()
                .args(["reset", "--mixed", base_sha])
                .run()
                .map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!(
                            "failed to reset remote copy HEAD to `{base_sha}`: {}",
                            e.stderr_text()
                        ),
                    )
                })?;
        }
    }

    // 3. Remove journal, persisted plan, batch tmp staging dir, and before backups.
    let journal_path = repo.join(paths::MIGRATE_JOURNAL_FILE);
    if journal_path.exists() {
        let _ = fs::remove_file(&journal_path);
        sync_parent_dir(&journal_path);
    }
    let plan_path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    if plan_path.exists() {
        let _ = fs::remove_file(&plan_path);
    }
    let tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    let before_dir = repo.join(paths::MIGRATE_DIR).join("before");
    if before_dir.exists() {
        let _ = fs::remove_dir_all(&before_dir);
    }
    Ok(())
}

/// Execute `canon migrate --prune-backup` (F3): deletes `.canon/migrate/progress.db.before`,
/// `.canon/migrate/progress.before.json`, and `.canon/migrate/before/`.
pub fn run_prune_backup(repo: &Path, json: bool) -> u8 {
    let mut removed = Vec::new();
    for rel in [
        paths::MIGRATE_PROGRESS_BEFORE_FILE,
        paths::MIGRATE_PROGRESS_MANIFEST_FILE,
    ] {
        let path = repo.join(rel);
        if path.is_file() {
            if let Err(e) = fs::remove_file(&path) {
                return refused(
                    "WRITE_FAILED",
                    format!("failed to remove `{}`: {e}", path.display()),
                )
                .emit("canon migrate", json);
            }
            removed.push(rel.to_string());
        }
    }
    let before_dir = repo.join(paths::MIGRATE_DIR).join("before");
    if before_dir.is_dir() {
        if let Err(e) = fs::remove_dir_all(&before_dir) {
            return refused(
                "WRITE_FAILED",
                format!("failed to remove `{}`: {e}", before_dir.display()),
            )
            .emit("canon migrate", json);
        }
        removed.push(".canon/migrate/before".to_string());
    }
    let plan_path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    if plan_path.is_file() {
        if let Ok(Some(j)) = read_journal(repo) {
            if j.state == JournalState::Complete {
                let _ = fs::remove_file(&plan_path);
                removed.push(".canon/migrate/plan.json".to_string());
            }
        } else {
            let _ = fs::remove_file(&plan_path);
            removed.push(".canon/migrate/plan.json".to_string());
        }
    }
    let tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    if tmp_dir.is_dir() {
        let _ = fs::remove_dir_all(&tmp_dir);
        removed.push(".canon/migrate/tmp".to_string());
    }
    if removed.is_empty() {
        crate::json_out::mark_unchanged();
    }
    if json {
        crate::json_out::data(
            "migrate",
            &Migrate058bReport {
                pruned: removed,
                ..Migrate058bReport::default()
            },
        );
    } else if removed.is_empty() {
        println!("canon migrate --prune-backup: no migration backup files found");
    } else {
        println!(
            "canon migrate --prune-backup: removed {}",
            removed.join(", ")
        );
    }
    0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProgressRestoreManifest {
    plan_digest: String,
    before_rows: Vec<SqliteRowFingerprint>,
    after_rows: Vec<SqliteRowFingerprint>,
}

/// Execute `canon migrate --restore-progress` (F3): verifies no post-migration writes modified
/// owned rows in `.canon/progress.db`, then restores ONLY the owned pre-migration rows from
/// `.canon/migrate/progress.db.before` in one SQLite transaction.
pub fn run_restore_progress(repo: &Path, json: bool) -> u8 {
    let backup_db = repo.join(paths::MIGRATE_PROGRESS_BEFORE_FILE);
    let manifest_path = repo.join(paths::MIGRATE_PROGRESS_MANIFEST_FILE);
    if !backup_db.is_file() || !manifest_path.is_file() {
        return refused(
            "MIGRATION_CONFLICT",
            "no pre-migration progress backup exists at `.canon/migrate/progress.db.before`",
        )
        .reason("BACKUP_MISSING")
        .emit("canon migrate", json);
    }
    let manifest_text = match canon_store::eio::read_to_string(&manifest_path) {
        Ok(t) => t,
        Err(e) => {
            return refused(
                "PLAN_STALE",
                format!("cannot read `{}`: {e}", manifest_path.display()),
            )
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
        }
    };
    let manifest: ProgressRestoreManifest = match serde_json::from_str(&manifest_text) {
        Ok(m) => m,
        Err(e) => {
            return refused(
                "PLAN_STALE",
                format!("malformed `{}`: {e}", manifest_path.display()),
            )
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
        }
    };

    let db_path = repo.join(paths::PROGRESS_DB_FILE);
    let current_tier = match SqliteTier::connect(&db_path) {
        Ok(t) => t,
        Err(e) => {
            return refused(
                "WRITE_FAILED",
                format!("cannot open `{}`: {e}", db_path.display()),
            )
            .emit("canon migrate", json);
        }
    };
    let backup_tier = match SqliteTier::connect_read_only(&backup_db) {
        Ok(t) => t,
        Err(e) => {
            return refused(
                "PLAN_STALE",
                format!("cannot open `{}`: {e}", backup_db.display()),
            )
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
        }
    };

    let current_rows = match current_tier.all_rows() {
        Ok(r) => r,
        Err(e) => {
            return refused("WRITE_FAILED", format!("cannot read progress.db: {e}"))
                .emit("canon migrate", json);
        }
    };
    let backup_rows = match backup_tier.all_rows() {
        Ok(r) => r,
        Err(e) => {
            return refused("PLAN_STALE", format!("cannot read backup progress.db: {e}"))
                .reason("JOURNAL_MISMATCH")
                .emit("canon migrate", json);
        }
    };

    // Verify EVERY owned after-row is still present and unchanged in current `progress.db`.
    let current_map: BTreeMap<(String, String, String), StoredRow> = current_rows
        .into_iter()
        .map(|r| ((r.kind.clone(), r.id.clone(), r.digest.clone()), r))
        .collect();
    let backup_map: BTreeMap<(String, String, String), StoredRow> = backup_rows
        .into_iter()
        .map(|r| ((r.kind.clone(), r.id.clone(), r.digest.clone()), r))
        .collect();

    if manifest.before_rows.len() != manifest.after_rows.len() {
        return refused("PLAN_STALE", "progress restore manifest row count mismatch")
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
    }

    let mut rekeys = Vec::new();
    for (before, after) in manifest.before_rows.iter().zip(manifest.after_rows.iter()) {
        let after_key = (after.kind.clone(), after.id.clone(), after.digest.clone());
        let Some(cur_row) = current_map.get(&after_key) else {
            return refused(
                "PLAN_STALE",
                format!(
                    "owned progress row ({}, {}) was modified or deleted after migration",
                    after.kind, after.id
                ),
            )
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
        };
        if sha256_value(&cur_row.body) != after.body_sha256 {
            return refused(
                "PLAN_STALE",
                format!(
                    "owned progress row ({}, {}) body changed after migration",
                    after.kind, after.id
                ),
            )
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
        }
        let before_key = (
            before.kind.clone(),
            before.id.clone(),
            before.digest.clone(),
        );
        let Some(orig_row) = backup_map.get(&before_key) else {
            return refused(
                "PLAN_STALE",
                format!(
                    "pre-migration row ({}, {}) missing from backup",
                    before.kind, before.id
                ),
            )
            .reason("JOURNAL_MISMATCH")
            .emit("canon migrate", json);
        };
        rekeys.push(RowRekey {
            from: after_key,
            to: before_key,
            body: orig_row.body.clone(),
        });
    }

    if let Err(e) = current_tier.rekey(&rekeys) {
        return refused(
            "WRITE_FAILED",
            format!(
                "failed to restore owned rows in `{}`: {e}",
                db_path.display()
            ),
        )
        .emit("canon migrate", json);
    }

    if json {
        crate::json_out::data(
            "migrate",
            &Migrate058bReport {
                restored_progress_rows: Some(rekeys.len()),
                plan_digest: Some(manifest.plan_digest),
                ..Migrate058bReport::default()
            },
        );
    } else {
        println!(
            "canon migrate --restore-progress: restored {} owned row(s) in `{}`",
            rekeys.len(),
            paths::PROGRESS_DB_FILE
        );
    }
    0
}

/// Complete a pending remote migration publish from `.canon/migrate/journal.json` using a single
/// CAS push (`--force-with-lease`). Called from `canon remote publish` when journal is
/// `PublishPending`.
pub fn publish_pending_remote_migration(
    repo: &Path,
) -> Result<Option<crate::remote::sync::RemotePublishReport>, CliError> {
    let Some(mut journal) = read_journal(repo)? else {
        return Ok(None);
    };
    if journal.state != JournalState::PublishPending {
        return Ok(None);
    }
    let copy = open_remote_copy(repo)?;
    let branch = copy
        .text(&["symbolic-ref", "--short", "HEAD"])
        .unwrap_or_else(|_| "main".to_string());
    let mig_sha = journal.migration_commit_sha.clone().ok_or_else(|| {
        refused(
            "MIGRATION_CONFLICT",
            "migration journal is `publish_pending` without `migration_commit_sha`",
        )
        .reason("JOURNAL_MISMATCH")
    })?;
    let base_sha = journal.remote_base_sha.clone().unwrap_or_default();

    // Check remote tip first (fail closed if remote cannot be queried): if it already equals
    // `mig_sha`, the earlier push succeeded — advance local tracking ref and mark complete!
    let tip = fetch_remote_branch_tip(&copy, &branch)?;
    if let Some(tip) = tip {
        if tip == mig_sha {
            let _ = copy
                .git()
                .args([
                    "update-ref",
                    &format!("refs/remotes/origin/{branch}"),
                    &mig_sha,
                ])
                .run();
            journal.state = JournalState::Complete;
            write_journal(repo, &journal)?;
            cleanup_completed_migrate_scratch(repo);
            return Ok(Some(crate::remote::sync::RemotePublishReport {
                id: mig_sha,
                files: journal.files.iter().map(|f| f.rel_path.clone()).collect(),
                pushed: false,
            }));
        }
        if !base_sha.is_empty() && tip != base_sha {
            return Err(refused(
                "MIGRATION_CONFLICT",
                format!(
                    "remote records branch `{branch}` moved from `{base_sha}` to `{tip}` before the 0.58 migration commit could be pushed"
                ),
            )
            .reason("REMOTE_DIVERGED")
            .hint(atip::Hint::text(
                "run `canon migrate --abort`, sync the remote copy, and run `canon migrate` again",
            )));
        }
    }

    // Single CAS push with `--force-with-lease` via authenticated `copy.git()`.
    let lease = format!("--force-with-lease=refs/heads/{branch}:{base_sha}");
    let refspec = format!("{mig_sha}:refs/heads/{branch}");
    if let Err(e) = copy.git().args(["push", &lease, "origin", &refspec]).run() {
        return Err(refused(
            "MIGRATION_CONFLICT",
            format!(
                "remote CAS push of 0.58 migration commit failed: {}",
                e.stderr_text()
            ),
        )
        .reason("REMOTE_DIVERGED")
        .hint(atip::Hint::text(
            "run `canon remote publish` again if transient, or `canon migrate --abort` if the remote branch moved",
        )));
    }
    let _ = copy
        .git()
        .args([
            "update-ref",
            &format!("refs/remotes/origin/{branch}"),
            &mig_sha,
        ])
        .run();

    journal.state = JournalState::Complete;
    write_journal(repo, &journal)?;
    cleanup_completed_migrate_scratch(repo);
    Ok(Some(crate::remote::sync::RemotePublishReport {
        id: mig_sha,
        files: journal.files.iter().map(|f| f.rel_path.clone()).collect(),
        pushed: true,
    }))
}

fn fetch_remote_branch_tip(
    copy: &crate::remote::copy::Copy,
    branch: &str,
) -> Result<Option<String>, CliError> {
    let out = copy
        .git()
        .args(["ls-remote", "origin", &format!("refs/heads/{branch}")])
        .run()
        .map_err(|e| {
            refused(
                "REMOTE_UNAVAILABLE",
                format!(
                    "cannot query remote records branch `{branch}`: {}",
                    e.stderr_text()
                ),
            )
            .hint(atip::Hint::text(
                "check remote connectivity and credentials, then retry",
            ))
        })?;
    let Some(line) = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .map(str::to_string)
    else {
        return Ok(None);
    };
    Ok(line.split_whitespace().next().map(str::to_string))
}

// ============================================================================
// Part C: Full 0.58b Planner & Executor (F2)
// ============================================================================

/// Planned file mutation.
#[derive(Debug, Clone)]
pub struct PlannedWrite {
    pub rel_path: String,
    pub bytes: Vec<u8>,
}

/// Complete deterministic 0.58b migration plan.
#[derive(Debug, Clone)]
pub struct Plan058b {
    pub plan_digest: String,
    pub needs_work: bool,
    pub record_upgrades: usize,
    pub brief_approvals_folded: usize,
    pub ssh_retirements: usize,
    pub sqlite_upgrades: usize,
    pub relay_files_removed: usize,
    pub references_rewritten: usize,
    pub format_marker_needed: bool,
    pub gitignore_needed: bool,
    pub writes: Vec<PlannedWrite>,
    pub removals: Vec<String>,
    pub sqlite_rekeys: Vec<RowRekey>,
    pub sqlite_before_rows: Vec<SqliteRowFingerprint>,
    pub sqlite_after_rows: Vec<SqliteRowFingerprint>,
    pub pre_approval_states: BTreeMap<String, EffectiveApprovalState>,
    pub summary_effects: Vec<Effect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectiveApprovalState {
    Missing,
    Bound(String),
    Changed(String),
    Unbound,
    Reopened,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedWrite {
    rel_path: String,
    payload_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedRowRekey {
    from: (String, String, String),
    to: (String, String, String),
    body: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedPlan058b {
    schema: u32,
    plan_digest: String,
    needs_work: bool,
    record_upgrades: usize,
    brief_approvals_folded: usize,
    ssh_retirements: usize,
    sqlite_upgrades: usize,
    relay_files_removed: usize,
    references_rewritten: usize,
    format_marker_needed: bool,
    gitignore_needed: bool,
    writes: Vec<PersistedWrite>,
    removals: Vec<String>,
    sqlite_rekeys: Vec<PersistedRowRekey>,
    sqlite_before_rows: Vec<SqliteRowFingerprint>,
    sqlite_after_rows: Vec<SqliteRowFingerprint>,
    pre_approval_states: BTreeMap<String, EffectiveApprovalState>,
}

fn save_persisted_plan(repo: &Path, plan: &Plan058b) -> Result<(), CliError> {
    let persisted = PersistedPlan058b {
        schema: 1,
        plan_digest: plan.plan_digest.clone(),
        needs_work: plan.needs_work,
        record_upgrades: plan.record_upgrades,
        brief_approvals_folded: plan.brief_approvals_folded,
        ssh_retirements: plan.ssh_retirements,
        sqlite_upgrades: plan.sqlite_upgrades,
        relay_files_removed: plan.relay_files_removed,
        references_rewritten: plan.references_rewritten,
        format_marker_needed: plan.format_marker_needed,
        gitignore_needed: plan.gitignore_needed,
        writes: plan
            .writes
            .iter()
            .map(|w| PersistedWrite {
                rel_path: w.rel_path.clone(),
                payload_base64: BASE64_STANDARD.encode(&w.bytes),
            })
            .collect(),
        removals: plan.removals.clone(),
        sqlite_rekeys: plan
            .sqlite_rekeys
            .iter()
            .map(|r| PersistedRowRekey {
                from: r.from.clone(),
                to: r.to.clone(),
                body: r.body.clone(),
            })
            .collect(),
        sqlite_before_rows: plan.sqlite_before_rows.clone(),
        sqlite_after_rows: plan.sqlite_after_rows.clone(),
        pre_approval_states: plan.pre_approval_states.clone(),
    };
    let bytes = serde_json::to_vec(&persisted)
        .map_err(|e| refused("WRITE_FAILED", format!("cannot encode migration plan: {e}")))?;
    let path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    write_atomic(&path, &bytes).map_err(|e| {
        refused(
            "WRITE_FAILED",
            format!("cannot write `{}`: {e}", path.display()),
        )
    })
}

fn load_persisted_plan(repo: &Path, expected_digest: &str) -> Result<Plan058b, CliError> {
    let path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    let bytes = fs::read(&path).map_err(|e| {
        refused(
            "PLAN_STALE",
            format!(
                "cannot read persisted migration plan `{}` for resume: {e}",
                path.display()
            ),
        )
        .reason("JOURNAL_MISMATCH")
    })?;
    let persisted: PersistedPlan058b = serde_json::from_slice(&bytes).map_err(|e| {
        refused(
            "PLAN_STALE",
            format!(
                "persisted migration plan `{}` is corrupt: {e}",
                path.display()
            ),
        )
        .reason("JOURNAL_MISMATCH")
    })?;
    if persisted.plan_digest != expected_digest {
        return Err(refused(
            "PLAN_STALE",
            format!(
                "persisted plan digest `{}` does not match journal plan digest `{expected_digest}`",
                persisted.plan_digest
            ),
        )
        .reason("JOURNAL_MISMATCH"));
    }
    let mut writes = Vec::with_capacity(persisted.writes.len());
    for w in persisted.writes {
        let decoded = BASE64_STANDARD.decode(&w.payload_base64).map_err(|e| {
            refused(
                "PLAN_STALE",
                format!(
                    "corrupt base64 payload for `{}` in persisted plan: {e}",
                    w.rel_path
                ),
            )
            .reason("JOURNAL_MISMATCH")
        })?;
        writes.push(PlannedWrite {
            rel_path: w.rel_path,
            bytes: decoded,
        });
    }
    let mut summary_effects = Vec::new();
    for w in &writes {
        summary_effects.push(Effect::path("write", w.rel_path.clone()));
    }
    for r in &persisted.removals {
        summary_effects.push(Effect::path("delete", r.clone()));
    }
    if persisted.sqlite_upgrades > 0 {
        summary_effects.push(
            Effect::record("rewrite", format!("sqlite:{}", paths::PROGRESS_DB_FILE)).detail(
                format!(
                    "{} legacy progress row(s) upgraded to 0.58b",
                    persisted.sqlite_upgrades
                ),
            ),
        );
    }
    Ok(Plan058b {
        plan_digest: persisted.plan_digest,
        needs_work: persisted.needs_work,
        record_upgrades: persisted.record_upgrades,
        brief_approvals_folded: persisted.brief_approvals_folded,
        ssh_retirements: persisted.ssh_retirements,
        sqlite_upgrades: persisted.sqlite_upgrades,
        relay_files_removed: persisted.relay_files_removed,
        references_rewritten: persisted.references_rewritten,
        format_marker_needed: persisted.format_marker_needed,
        gitignore_needed: persisted.gitignore_needed,
        writes,
        removals: persisted.removals,
        sqlite_rekeys: persisted
            .sqlite_rekeys
            .into_iter()
            .map(|r| RowRekey {
                from: r.from,
                to: r.to,
                body: r.body,
            })
            .collect(),
        sqlite_before_rows: persisted.sqlite_before_rows,
        sqlite_after_rows: persisted.sqlite_after_rows,
        pre_approval_states: persisted.pre_approval_states,
        summary_effects,
    })
}

impl Plan058b {
    pub fn is_empty(&self) -> bool {
        !self.needs_work
    }
}

/// Entry point wired from `migrate::run` when running 0.58b cutover migration.
/// Returns `Some(exit_code)` when 0.58b migration handled the call (including preview/commit/resume),
/// or `None` when the repo is already on `0.58` with zero unmigrated items and no active journal.
/// If an unfinished 0.58b migration journal exists on disk, resume/preview it immediately
/// before any earlier pre-0.58b migration step runs.
pub fn maybe_resume_active_journal(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    json: bool,
) -> Option<u8> {
    if let Ok(Some(journal)) = read_journal(repo) {
        if journal.state != JournalState::Complete {
            return Some(run_with_058b(repo, mode, relay_args, Some(journal), json));
        }
    }
    None
}

/// Entry point from `canon migrate` (after pre-0.58b structural steps have no work): if
/// `.canon/format` is missing/stale or any unmigrated item exists, run the 0.58b migration
/// flow and return `Some(exit_code)`. Otherwise return `None`.
pub fn maybe_run(repo: &Path, mode: &Mode, relay_args: &RelayArgs, json: bool) -> Option<u8> {
    if let Some(code) = maybe_resume_active_journal(repo, mode, relay_args, json) {
        return Some(code);
    }

    // A clean repo lacking only `.canon/format` needs no migration (F1): the next
    // writing command creates `.canon/format`, and `canon migrate` stays a no-op.
    match find_unmigrated_item(repo) {
        Ok(Some(_)) => {}
        Ok(None) => return None,
        Err(err) => return Some(err.emit("canon migrate", json)),
    }

    Some(run_with_058b(repo, mode, relay_args, None, json))
}

fn run_with_058b(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    existing_journal: Option<MigrateJournal>,
    json: bool,
) -> u8 {
    // 1. Validate relayed-commit args upfront if supplied
    if let Err(e) = validate_relay_args(relay_args) {
        return e.emit("canon migrate", json);
    }

    // 2. If resuming an existing journal, reconcile 3 sets and load the exact persisted plan
    //    (NEVER re-run `build_plan` against a partially mutated tree!).
    let plan = if let Some(journal) = &existing_journal {
        if let Err(e) = reconcile_three_sets(repo, journal) {
            return e.emit("canon migrate", json);
        }
        if let Mode::Commit(plan_digest) = mode {
            if plan_digest != &journal.plan_digest {
                return refused(
                    "PLAN_STALE",
                    format!(
                        "active migration journal has plan digest `{}`; `--commit` named plan digest `{plan_digest}`",
                        journal.plan_digest
                    ),
                )
                .reason("JOURNAL_MISMATCH")
                .emit("canon migrate", json);
            }
        }
        match load_persisted_plan(repo, &journal.plan_digest) {
            Ok(p) => p,
            Err(e) => return e.emit("canon migrate", json),
        }
    } else {
        // 3. Build deterministic plan (runs fixity pre-check, approval-relay schema check, etc.)
        match build_plan(repo, relay_args) {
            Ok(p) => p,
            Err(e) => return e.emit("canon migrate", json),
        }
    };

    if plan.is_empty() && existing_journal.is_none() {
        crate::json_out::mark_unchanged();
        if json {
            crate::json_out::data(
                "migrate",
                &Migrate058bReport {
                    format: Some(paths::FORMAT_VERSION.to_string()),
                    changed: Some(false),
                    plan_digest: Some(plan.plan_digest),
                    ..Migrate058bReport::default()
                },
            );
        } else {
            println!(
                "canon migrate: repository is already at format {}",
                paths::FORMAT_VERSION
            );
        }
        return 0;
    }

    match mode {
        Mode::Preview => {
            if json {
                crate::json_out::data(
                    "migrate",
                    &Migrate058bReport {
                        format: Some(paths::FORMAT_VERSION.to_string()),
                        plan_digest: Some(plan.plan_digest.clone()),
                        effects: plan
                            .summary_effects
                            .iter()
                            .map(safety::effect_line)
                            .collect(),
                        record_upgrades: Some(plan.record_upgrades),
                        brief_approvals_folded: Some(plan.brief_approvals_folded),
                        ssh_retirements: Some(plan.ssh_retirements),
                        sqlite_upgrades: Some(plan.sqlite_upgrades),
                        references_rewritten: Some(plan.references_rewritten),
                        relay_files_removed: Some(plan.relay_files_removed),
                        ..Migrate058bReport::default()
                    },
                );
            } else {
                println!(
                    "canon migrate (0.58b preview, planDigest={}):",
                    plan.plan_digest
                );
                for effect in &plan.summary_effects {
                    println!("  {}", safety::effect_line(effect));
                }
                println!(
                    "Run `canon migrate --commit --plan-digest {}` to apply.",
                    plan.plan_digest
                );
            }
            0
        }
        Mode::Commit(plan_digest) => {
            if plan_digest != &plan.plan_digest && existing_journal.is_none() {
                return refused(
                    "PLAN_STALE",
                    format!(
                        "plan digest mismatch: this repository has plan digest `{}`, not the plan digest `{plan_digest}`; re-run `canon migrate` to refresh",
                        plan.plan_digest
                    ),
                )
                .emit("canon migrate", json);
            }
            if let Err(e) = commit_prechecks(repo, existing_journal.is_some()) {
                return e.emit("canon migrate", json);
            }
            match execute_plan(repo, &plan, existing_journal) {
                Ok(report) => {
                    if json {
                        crate::json_out::data("migrate", &report);
                    } else {
                        println!(
                            "canon migrate: migrated repository to format {} (records={}, approvals={}, sqlite={}, refs={})",
                            paths::FORMAT_VERSION,
                            plan.record_upgrades,
                            plan.brief_approvals_folded,
                            plan.sqlite_upgrades,
                            plan.references_rewritten
                        );
                    }
                    0
                }
                Err(e) => e.emit("canon migrate", json),
            }
        }
    }
}

fn validate_relay_args(relay: &RelayArgs) -> Result<(), CliError> {
    let Some(via) = relay.via.as_deref() else {
        return Ok(());
    };
    let note = relay.note.as_deref().map_or("", str::trim);
    if note.is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires non-empty `--note` quoting the human's approval",
        )
        .reason("QUOTE_REQUIRED")
        .field("/note"));
    }
    let Some(rref) = relay.relay_ref.as_deref().map(str::trim) else {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires `--relay-ref` pointing to where the human answered",
        )
        .reason("QUOTE_REQUIRED")
        .field("/relayRef"));
    };
    if rref.is_empty() {
        return Err(refused("INPUT_INVALID", "`--relay-ref` must not be empty")
            .reason("QUOTE_REQUIRED")
            .field("/relayRef"));
    }
    let quoted = QuotedFrom {
        source: rref.to_string(),
        via: via.to_string(),
        exact: note.to_string(),
        prefix: None,
        suffix: None,
    };
    if !quoted.is_well_formed() {
        return Err(refused(
            "INPUT_INVALID",
            format!("malformed `--relay-ref` `{rref}` for `--relayed-via {via}`: it is `GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>` or an `https://` URL"),
        )
        .reason("QUOTE_INVALID")
        .field("/relayRef"));
    }
    if relay.approver.as_deref().map_or("", str::trim).is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires `--approver` naming the human who approved",
        )
        .reason("MISSING_ARGUMENT")
        .field("/approver"));
    }
    if relay.actor.as_deref().map_or("", str::trim).is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires `--actor` naming the relaying actor",
        )
        .reason("MISSING_ARGUMENT")
        .field("/actor"));
    }
    Ok(())
}

/// Commit-time operational pre-checks (F2): clean `.canon/` working tree, empty `_staging/`,
/// and no unpublished remote drafts.
fn commit_prechecks(repo: &Path, resuming: bool) -> Result<(), CliError> {
    // 1. No records in `_staging` or `_staging_divergence`
    let ledger = canon_gate::GateCtx::from_repo(repo).ledger_root;
    for staging in [ledger.join("_staging"), ledger.join("_staging_divergence")] {
        let files = collect_all_files(&staging)?;
        if !files.is_empty() {
            return Err(refused(
                "MIGRATION_CONFLICT",
                format!(
                    "staged records exist under `{}`; run `canon gate promote` first",
                    rel_slash(repo, &staging)
                ),
            )
            .reason("STAGED_RECORDS")
            .hint(atip::Hint::text(
                "run `canon gate promote` to clear staged records, then run `canon migrate` again",
            )));
        }
    }

    // 2. Clean git status under `.canon/` (excluding `.canon/migrate/` when resuming)
    if !resuming && in_git_work_tree(repo) {
        if let Ok(out) = GitCall::new(repo)
            .args(["status", "--porcelain=v1", "-uall", "--", ".canon"])
            .run()
        {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let dirty: Vec<&str> = stdout
                .lines()
                .filter(|line| {
                    let path = line.get(3..).unwrap_or("").trim().trim_matches('"');
                    !is_excluded_control_path(path)
                })
                .collect();
            if !dirty.is_empty() {
                return Err(refused(
                    "MIGRATION_CONFLICT",
                    format!(
                        "uncommitted or untracked files exist under `.canon/`; commit or stash them before running `canon migrate --commit`:\n{}",
                        dirty.join("\n")
                    ),
                )
                .hint(atip::Hint::text(
                    "commit or stash changes under `.canon/`, then run `canon migrate` again",
                )));
            }
        }
    }

    // 3. No unpublished remote drafts in remote mode (skipped on resume: Set 3 verifies every
    //    change inside `.canon/.git` is journal-owned).
    if !resuming && crate::remote::require(repo).is_ok() {
        let copy = crate::remote::copy::Copy::new(repo, None);
        if let Ok(drafts) = copy.drafts() {
            let real_drafts: Vec<_> = drafts
                .into_iter()
                .filter(|d| !is_excluded_control_path(&format!(".canon/{}", d.path)))
                .collect();
            if !real_drafts.is_empty() {
                return Err(refused(
                    "MIGRATION_CONFLICT",
                    format!(
                        "{} unpublished draft(s) exist in the remote records copy; publish or discard them before migrating",
                        real_drafts.len()
                    ),
                )
                .reason("REMOTE_DRAFTS")
                .hint(atip::Hint::text(
                    "run `canon remote publish` first, then run `canon migrate` again",
                )));
            }
        }
    }

    Ok(())
}

/// Build the complete deterministic 0.58b migration plan without mutating disk.
pub fn build_plan(repo: &Path, relay_args: &RelayArgs) -> Result<Plan058b, CliError> {
    let ledger = canon_gate::GateCtx::from_repo(repo).ledger_root;
    let archive = canon_store::archive::archive_root_of(&ledger);

    let mut writes_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut removals_set: BTreeSet<String> = BTreeSet::new();
    let mut summary_effects: Vec<Effect> = Vec::new();
    let mut input_sha256s: Vec<String> = Vec::new();
    let mut history_copies: Vec<(String, String)> = Vec::new();
    let mut unavailable_retirement_digests: Vec<String> = Vec::new();
    let mut unmatched_relay_entries: Vec<String> = Vec::new();
    let mut local_only_retired_count: usize = 0;

    // Track `old_rel_path -> (new_rel_path, new_digest)`,
    // `(old_key, old_digest8) -> (new_key, new_digest)` (disambiguating multi-version records),
    // AND `old_digest -> new_digest`.
    let mut path_map: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut key_map: BTreeMap<(String, String), (String, String)> = BTreeMap::new();
    let mut digest_map: BTreeMap<String, String> = BTreeMap::new();
    // All candidate record JSON values indexed by their current (or planned) relative path
    let mut planned_records: BTreeMap<String, (RecordKind, Value, String)> = BTreeMap::new();
    let mut fixity_checked_objects: Vec<PreservationObject> = Vec::new();

    // The record files this run upgrades and the approval records it folds, for the migration event's counts.
    let mut upgraded_rels: Vec<String> = Vec::new();
    let mut ssh_retirements = 0usize;
    let mut folded_rels: Vec<String> = Vec::new();
    let mut relay_files_removed = 0usize;

    // ------------------------------------------------------------------------
    // Step 1: Fixity pre-check + record generation upgrade (ledger & archive)
    // ------------------------------------------------------------------------
    let mut scan_roots = vec![(ledger.clone(), true)];
    if let Some(arch) = &archive {
        scan_roots.push((arch.clone(), false));
    }

    let mut fixity_failures: Vec<String> = Vec::new();
    let mut existing_files: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    for (root_dir, is_ledger) in &scan_roots {
        for path in collect_json_files(root_dir)? {
            existing_files.push((root_dir.clone(), path, *is_ledger));
        }
    }
    existing_files.sort_by(|a, b| a.1.cmp(&b.1));

    for (tier_root, path, is_ledger) in &existing_files {
        let rel = rel_slash(repo, path);
        let raw_bytes = fs::read(path).map_err(|e| {
            refused("MIGRATION_INVALID", format!("cannot read `{rel}`: {e}"))
                .reason("FIXITY_FAILED")
        })?;
        let raw_hash = sha256_prefixed(&raw_bytes);
        let val: Value = match serde_json::from_slice(&raw_bytes) {
            Ok(v) => v,
            Err(e) => {
                fixity_failures.push(format!("{rel}: invalid JSON ({e})"));
                continue;
            }
        };

        let parsed_kind = val
            .get("kind")
            .and_then(Value::as_str)
            .and_then(parse_record_kind);

        // Fixity check (F2): every 0.58a/0.58b record (carries `digest` or post-0.58a generation,
        // including all 10 schema-2 0.58a kinds!) verifies RFC 8785 JCS `digest`; pre-0.58a records
        // verify their legacy filename digest8.
        let schema = val.get("schema").and_then(Value::as_u64).unwrap_or(0);
        let is_post_058a = val.get("digest").is_some()
            || parsed_kind.is_some_and(|k| {
                !canon_store::envelope_check::is_pre_058a_generation(
                    k,
                    u32::try_from(schema).unwrap_or(u32::MAX),
                )
            });
        if is_post_058a {
            if let Err(e) = verify_jcs_digest(&val) {
                fixity_failures.push(format!("{rel}: {e}"));
                continue;
            }
        } else if let Some(expected_suffix) = extract_filename_digest8(path) {
            let computed = content_digest(&val);
            let raw_digest8 = raw_hash
                .strip_prefix("sha256:")
                .map_or("", |h| &h[..8.min(h.len())]);
            if expected_suffix != computed && expected_suffix != raw_digest8 {
                fixity_failures.push(format!(
                    "{rel}: filename digest `{expected_suffix}` does not match content"
                ));
                continue;
            }
        }

        fixity_checked_objects.push(PreservationObject {
            r#ref: rel.clone(),
            digest: raw_hash.clone(),
        });

        let Some(kind) = parsed_kind else {
            continue;
        };

        let archived_change_state = !is_ledger && kind == RecordKind::ChangeState;
        if !value_needs_migration(&val) && !archived_change_state {
            let dig = val
                .get("digest")
                .and_then(Value::as_str)
                .unwrap_or(&raw_hash)
                .to_string();
            planned_records.insert(rel, (kind, val, dig));
            continue;
        }

        let old_digest = val
            .get("digest")
            .and_then(Value::as_str)
            .map(str::to_string);
        let old_digest8 = extract_filename_digest8(path).or_else(|| {
            old_digest.as_deref().map(|d| {
                let hex = d.strip_prefix("sha256:").unwrap_or(d);
                hex[..8.min(hex.len())].to_string()
            })
        });
        let v029_evidence_key_digest = (kind == RecordKind::Evidence).then(|| {
            let mut v029_val = val.clone();
            if let Some(obj) = v029_val.as_object_mut() {
                obj.insert(
                    "kind".to_string(),
                    Value::String(crate::migrate_names::v029::EVIDENCE_KIND.to_string()),
                );
            }
            (
                crate::migrate_names::v029::evidence_key(&v029_val),
                crate::migrate_names::v029::digest12(&v029_val),
            )
        });
        let mut upgraded = if value_needs_migration(&val) {
            upgrade_record_value(kind, &val)
        } else {
            val
        };

        // Handle SSH retirement on evidence / strategy records
        if let Some(ret_info) = retire_record_ssh(repo, &rel, &raw_bytes, &mut upgraded) {
            ssh_retirements += 1;
            match ret_info {
                SshRetireAction::Tracked {
                    history_rel,
                    raw_sha,
                    bytes,
                } => {
                    writes_map.insert(history_rel.clone(), bytes);
                    history_copies.push((history_rel, raw_sha));
                }
                SshRetireAction::LocalOnly {
                    local_rel,
                    raw_sha,
                    bytes,
                } => {
                    writes_map.insert(local_rel, bytes);
                    local_only_retired_count += 1;
                    let _ = raw_sha; // Never written to tracked preservation event!
                }
                SshRetireAction::UnavailableBytes { legacy_digest } => {
                    unavailable_retirement_digests.push(legacy_digest);
                }
            }
        }

        let old_key = extract_filename_key(path);
        let new_digest = seal_value_digest(&mut upgraded)?;
        let new_resolved = resolve_name(kind, &upgraded).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot name upgraded record `{rel}`: {e}"),
            )
        })?;
        let new_key = new_resolved.key.clone();
        let new_tier_rel = new_resolved.relative_path(kind.as_str(), "json");
        // `change_state` is never archived in 0.58b: move any archived `change_state` into the ledger.
        let dest_root = if kind == RecordKind::ChangeState {
            &ledger
        } else {
            tier_root
        };
        let new_full = dest_root.join(&new_tier_rel);
        let new_rel = rel_slash(repo, &new_full);

        input_sha256s.push(format!("{rel}={raw_hash}"));
        path_map.insert(rel.clone(), (new_rel.clone(), new_digest.clone()));
        if let Some(ok) = old_key {
            if let Some(od8) = old_digest8 {
                key_map.insert((ok.clone(), od8), (new_key.clone(), new_digest.clone()));
            }
            if let Some(ref od) = old_digest {
                key_map.insert((ok, od.clone()), (new_key.clone(), new_digest.clone()));
            }
        }
        if let Some((v029_key, v029_dig12)) = v029_evidence_key_digest {
            key_map.insert((v029_key, v029_dig12), (new_key, new_digest.clone()));
        }
        if let Some(od) = old_digest {
            digest_map.insert(od, new_digest.clone());
        }
        if new_rel != rel {
            removals_set.insert(rel.clone());
        }
        upgraded_rels.push(new_rel.clone());
        planned_records.insert(new_rel, (kind, upgraded, new_digest));
    }
    let record_upgrades = upgraded_rels.len();

    if !fixity_failures.is_empty() {
        return Err(refused(
            "MIGRATION_INVALID",
            format!(
                "fixity pre-check failed on {} file(s); nothing was modified:\n{}",
                fixity_failures.len(),
                fixity_failures.join("\n")
            ),
        )
        .reason("FIXITY_FAILED")
        .hint(atip::Hint::text(
            "repair or restore the corrupted record files before running `canon migrate`",
        )));
    }

    // ------------------------------------------------------------------------
    // Step 2: Retire standalone SSH files in learn strategy roots (visibility-preserving)
    // ------------------------------------------------------------------------
    let mut local_manifest_entries: BTreeMap<String, String> = BTreeMap::new();
    for strat_file in collect_legacy_strategy_ssh_files(repo)? {
        let rel = rel_slash(repo, &strat_file);
        if path_map.contains_key(&rel) {
            continue;
        }
        if strat_file.extension().and_then(|e| e.to_str()) == Some("md") {
            let text = canon_store::eio::read_to_string(&strat_file)
                .map_err(|e| refused("MIGRATION_INVALID", format!("cannot read `{rel}`: {e}")))?;
            if let Some(legacy_dig) = extract_strategy_md_legacy_approval_digest(&text) {
                // Active git-tier strategy markdown with digest-only legacy `approval_digest`
                // (`bytes_unavailable: true` per F2): retire frontmatter digest in place.
                let retired_text = text.replacen("approval_digest:", "retired_approval_digest:", 1);
                writes_map.insert(rel, retired_text.into_bytes());
                unavailable_retirement_digests.push(legacy_dig);
                ssh_retirements += 1;
            }
            continue;
        }
        let raw_bytes = fs::read(&strat_file)
            .map_err(|e| refused("MIGRATION_INVALID", format!("cannot read `{rel}`: {e}")))?;
        let raw_hash = sha256_prefixed(&raw_bytes);
        let tracked = is_git_tracked(repo, &strat_file) && !is_git_ignored(repo, &strat_file);
        if tracked {
            let hist_rel = format!("{}/{rel}", paths::HISTORY_057_DIR);
            writes_map.insert(hist_rel.clone(), raw_bytes);
            history_copies.push((hist_rel, raw_hash));
        } else {
            let local_rel = format!("{}/{rel}", paths::LEARN_HISTORY_057_DIR);
            writes_map.insert(local_rel.clone(), raw_bytes);
            local_manifest_entries.insert(local_rel, raw_hash);
            local_only_retired_count += 1;
        }
        removals_set.insert(rel);
        ssh_retirements += 1;
    }
    if !local_manifest_entries.is_empty() {
        let manifest_bytes = serde_json::to_vec_pretty(&local_manifest_entries).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot encode learn history manifest: {e}"),
            )
        })?;
        writes_map.insert(
            paths::LEARN_HISTORY_057_MANIFEST.to_string(),
            manifest_bytes,
        );
    }

    // ------------------------------------------------------------------------
    // Step 3: Fold legacy `Approved:` lines & `approval-relay.json` into `change_state` chain
    // ------------------------------------------------------------------------
    let mut pre_approval_states: BTreeMap<String, EffectiveApprovalState> = BTreeMap::new();
    let mut chained_changes: BTreeSet<ChangeId> = BTreeSet::new();
    let changes_dir = repo.join(paths::CHANGES_DIR);
    if changes_dir.is_dir() {
        let mut change_dirs: Vec<PathBuf> = fs::read_dir(&changes_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        change_dirs.sort();

        for change_dir in change_dirs {
            let Some(slug) = change_dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let brief_path = change_dir.join("brief.md");
            let relay_path = crate::approval_relay::path(&brief_path);

            // Validate `approval-relay.json` if present
            let relay_entries = if relay_path.is_file() {
                match crate::approval_relay::read(&brief_path) {
                    Ok(entries) => {
                        let rel = rel_slash(repo, &relay_path);
                        removals_set.insert(rel);
                        relay_files_removed += 1;
                        entries
                    }
                    Err(e) => {
                        return Err(refused(
                            "MIGRATION_INVALID",
                            format!("malformed approval-relay.json: {e}"),
                        )
                        .reason("RECORD_MALFORMED"));
                    }
                }
            } else {
                Vec::new()
            };

            if !brief_path.is_file() {
                continue;
            }
            let brief_text = canon_store::eio::read_to_string(&brief_path).map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot read `{}`: {e}", brief_path.display()),
                )
            })?;

            // Capture pre-migration effective approval state (F2 equivalence check!)
            let pre_state = compute_pre_migration_approval_state(repo, slug, &brief_text);
            pre_approval_states.insert(slug.to_string(), pre_state);

            let lines = collect_approved_lines(&brief_text);
            if lines.is_empty() {
                continue;
            }
            let Ok(change_id) = ChangeId::parse(slug) else {
                continue;
            };

            // Collect existing `change_state` records for this change from planned_records
            let mut existing_for_change: Vec<(String, ChangeState)> = Vec::new();
            for (rpath, (kind, val, _)) in &planned_records {
                if *kind == RecordKind::ChangeState {
                    if let Ok(cs) = serde_json::from_value::<ChangeState>(val.clone()) {
                        if cs.change_id == change_id {
                            existing_for_change.push((rpath.clone(), cs));
                        }
                    }
                }
            }

            // Skip folding if this change ALREADY has a schema>=3 `approved` record matching the selected line
            let already_folded = existing_for_change.iter().any(|(_, cs)| {
                cs.state == ChangeDecision::Approved
                    && cs.envelope.schema >= RecordKind::ChangeState.schema_version()
            });
            if already_folded {
                continue;
            }

            let selected_line = legacy_approval_line(&brief_text).map(str::to_string);
            let mut matched_relay_indices: BTreeSet<usize> = BTreeSet::new();

            // Partition into historical lines (file order) and selected line
            let mut historical_states: Vec<ChangeState> = Vec::new();
            let mut selected_state: Option<ChangeState> = None;

            for line in &lines {
                let parsed = parse_legacy_approved_line(
                    &change_id,
                    line,
                    &relay_entries,
                    &mut matched_relay_indices,
                )?;
                let is_selected =
                    selected_line.as_deref() == Some(line.as_str()) && selected_state.is_none();
                if is_selected {
                    selected_state = Some(parsed);
                } else {
                    historical_states.push(parsed);
                }
            }

            for (idx, entry) in relay_entries.iter().enumerate() {
                if !matched_relay_indices.contains(&idx) {
                    unmatched_relay_entries.push(format!(
                        "{slug}:{} ({})",
                        entry.digest(),
                        entry.reference()
                    ));
                }
            }

            // Build deterministic linear chain:
            //   1. historical Approved lines (in file order, strictly BEFORE selected)
            //   2. selected Approved line + existing deferred/dropped/reopened records sorted by
            //      `(at, kind_tie_rank)` where Approved < Reopened < Deferred < Dropped at equal `at`
            let mut tail_events: Vec<(Option<String>, ChangeState)> = Vec::new();
            if let Some(sel) = selected_state {
                tail_events.push((None, sel));
            }
            for (old_rel, cs) in existing_for_change {
                tail_events.push((Some(old_rel), cs));
            }
            tail_events.sort_by(|(_, a), (_, b)| {
                a.envelope
                    .at
                    .cmp(&b.envelope.at)
                    .then_with(|| decision_tie_rank(a.state).cmp(&decision_tie_rank(b.state)))
            });

            let mut chain: Vec<(Option<String>, ChangeState)> =
                historical_states.into_iter().map(|cs| (None, cs)).collect();
            chain.extend(tail_events);

            // Seal chain sequentially so each `supersedes` points to previous record's JCS digest
            let mut prev_digest: Option<String> = None;
            for (old_rel, mut cs) in chain {
                cs.supersedes.clone_from(&prev_digest);
                cs.envelope.schema = RecordKind::ChangeState.schema_version();
                let mut val = serde_json::to_value(&cs).map_err(|e| {
                    refused(
                        "MIGRATION_INVALID",
                        format!("cannot serialize change_state: {e}"),
                    )
                })?;
                let dig = seal_value_digest(&mut val)?;
                let tier_rel = resolve_name(RecordKind::ChangeState, &val)
                    .map_err(|e| {
                        refused(
                            "MIGRATION_INVALID",
                            format!("cannot name change_state: {e}"),
                        )
                    })?
                    .relative_path(RecordKind::ChangeState.as_str(), "json");
                let new_rel = rel_slash(repo, &ledger.join(&tier_rel));
                if let Some(old_path) = old_rel {
                    if old_path != new_rel {
                        removals_set.insert(old_path.clone());
                        planned_records.remove(&old_path);
                    }
                    path_map.insert(old_path, (new_rel.clone(), dig.clone()));
                } else {
                    folded_rels.push(new_rel.clone());
                }
                planned_records.insert(new_rel, (RecordKind::ChangeState, val, dig.clone()));
                prev_digest = Some(dig);
            }
            chained_changes.insert(change_id);
        }
    }
    let brief_approvals_folded = folded_rels.len();

    // Step 3b: Chain `supersedes` for every change that has `change_state` records (e.g. deferred/
    // dropped/reopened or moved from `.canon/archive/kind=change_state/`) even without `Approved:`
    // lines or a `brief.md`, so 0.58b never leaves disconnected roots (`change-state-fork`).
    let mut unchained_by_change: BTreeMap<ChangeId, Vec<(String, ChangeState)>> = BTreeMap::new();
    for (rpath, (kind, val, _)) in &planned_records {
        if *kind == RecordKind::ChangeState {
            if let Ok(cs) = serde_json::from_value::<ChangeState>(val.clone()) {
                if !chained_changes.contains(&cs.change_id) {
                    unchained_by_change
                        .entry(cs.change_id.clone())
                        .or_default()
                        .push((rpath.clone(), cs));
                }
            }
        }
    }
    for (change_id, mut group) in unchained_by_change {
        let refs: Vec<&ChangeState> = group.iter().map(|(_, cs)| cs).collect();
        if canon_gate::set_aside::resolve_chain_head(&change_id, &refs).is_ok() {
            continue;
        }
        // Preserve existing `supersedes` topological depth (resolving pre-Step-1 digests through
        // `digest_map`) so equal-timestamp 0.58a chains (e.g. Deferred -> Reopened) never invert.
        let mut parent_by_dig: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (_, cs) in &group {
            if let Some(ref d) = cs.envelope.digest {
                let sup = cs
                    .supersedes
                    .as_ref()
                    .map(|s| digest_map.get(s).cloned().unwrap_or_else(|| s.clone()));
                parent_by_dig.insert(d.clone(), sup);
            }
        }
        let depth_of = |cs: &ChangeState| -> usize {
            let mut depth = 0usize;
            let mut cur = cs
                .supersedes
                .as_ref()
                .map(|s| digest_map.get(s).cloned().unwrap_or_else(|| s.clone()));
            let mut seen = BTreeSet::new();
            while let Some(d) = cur {
                if !seen.insert(d.clone()) || !parent_by_dig.contains_key(&d) {
                    break;
                }
                depth += 1;
                cur = parent_by_dig.get(&d).and_then(Clone::clone);
            }
            depth
        };
        group.sort_by(|(pa, a), (pb, b)| {
            a.envelope
                .at
                .cmp(&b.envelope.at)
                .then_with(|| depth_of(a).cmp(&depth_of(b)))
                .then_with(|| decision_tie_rank(a.state).cmp(&decision_tie_rank(b.state)))
                .then_with(|| pa.cmp(pb))
        });
        let mut prev_digest: Option<String> = None;
        for (old_path, mut cs) in group {
            let old_dig = cs.envelope.digest.clone();
            cs.supersedes.clone_from(&prev_digest);
            cs.envelope.schema = RecordKind::ChangeState.schema_version();
            let mut val = serde_json::to_value(&cs).map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot serialize change_state: {e}"),
                )
            })?;
            let dig = seal_value_digest(&mut val)?;
            let tier_rel = resolve_name(RecordKind::ChangeState, &val)
                .map_err(|e| {
                    refused(
                        "MIGRATION_INVALID",
                        format!("cannot name change_state: {e}"),
                    )
                })?
                .relative_path(RecordKind::ChangeState.as_str(), "json");
            let new_rel = rel_slash(repo, &ledger.join(&tier_rel));
            if old_path != new_rel {
                removals_set.insert(old_path.clone());
                planned_records.remove(&old_path);
            }
            path_map.insert(old_path, (new_rel.clone(), dig.clone()));
            if let Some(od) = old_dig {
                digest_map.insert(od, dig.clone());
            }
            planned_records.insert(new_rel, (RecordKind::ChangeState, val, dig.clone()));
            prev_digest = Some(dig);
        }
    }

    // ------------------------------------------------------------------------
    // Step 4: Transitive `old_to_new` reference closure (fixed-point loop)
    // ------------------------------------------------------------------------
    let mut references_rewritten = 0usize;
    let max_rounds = planned_records.len().saturating_add(4);
    for round in 0..max_rounds {
        let mut changed_this_round: Vec<(String, String, RecordKind, Value, String)> = Vec::new();
        for (cur_rel, (kind, val, cur_dig)) in &planned_records {
            if val.get("pointer").is_none()
                && val.get("checks").is_none()
                && val.get("pins").is_none()
                && val.get("status").is_none()
                && val.get("supersedes").is_none()
            {
                continue;
            }
            let mut cloned = val.clone();
            let touched =
                rewrite_references_in_value(&mut cloned, &path_map, &key_map, &digest_map);
            if touched {
                let new_dig = seal_value_digest(&mut cloned)?;
                if new_dig != *cur_dig {
                    let tier_base = if *kind != RecordKind::ChangeState
                        && (cur_rel.contains("/archive/") || cur_rel.starts_with(".canon/archive/"))
                    {
                        archive.clone().unwrap_or_else(|| ledger.clone())
                    } else {
                        ledger.clone()
                    };
                    let tier_rel = resolve_name(*kind, &cloned)
                        .map_err(|e| {
                            refused(
                                "MIGRATION_INVALID",
                                format!("cannot rename referrer `{cur_rel}`: {e}"),
                            )
                        })?
                        .relative_path(kind.as_str(), "json");
                    let new_rel = rel_slash(repo, &tier_base.join(&tier_rel));
                    changed_this_round.push((cur_rel.clone(), new_rel, *kind, cloned, new_dig));
                }
            }
        }
        if changed_this_round.is_empty() {
            break;
        }
        if round + 1 == max_rounds {
            return Err(refused(
                "MIGRATION_INVALID",
                "reference rewrite cycle detected during transitive old_to_new closure",
            )
            .reason("REFERENCE_UNRESOLVED"));
        }
        for (old_rel, new_rel, kind, new_val, new_dig) in changed_this_round {
            let old_dig = planned_records
                .remove(&old_rel)
                .map_or_default(|(_, _, d)| d);
            if old_rel != new_rel {
                removals_set.insert(old_rel.clone());
            }
            path_map.insert(old_rel, (new_rel.clone(), new_dig.clone()));
            if !old_dig.is_empty() {
                digest_map.insert(old_dig, new_dig.clone());
            }
            planned_records.insert(new_rel, (kind, new_val, new_dig));
            references_rewritten += 1;
        }
    }

    // Build planned evidence `(key, digest)` lookup set for `pins.evidence` validation.
    let mut planned_evidence_pins: BTreeSet<(String, String)> = BTreeSet::new();
    for (kind, val, dig) in planned_records.values() {
        if *kind == RecordKind::Evidence {
            if let Ok(name) = resolve_name(RecordKind::Evidence, val) {
                planned_evidence_pins.insert((name.key.clone(), dig.clone()));
                let hex = dig.strip_prefix("sha256:").unwrap_or(dig.as_str());
                let dig8 = &hex[..8.min(hex.len())];
                planned_evidence_pins.insert((name.key, dig8.to_string()));
            }
        }
    }

    // Verify every finding `pointer` and legacy `pins.evidence` in `planned_records` resolves cleanly
    // to a planned record with matching digest (`REFERENCE_UNRESOLVED` on dangling or mismatched targets per F2).
    for (cur_rel, (_kind, val, _cur_dig)) in &planned_records {
        if let Some(ptr) = val.get("pointer").and_then(Value::as_object) {
            if let Some(target_path) = ptr.get("path").and_then(Value::as_str) {
                if target_path.starts_with(".canon/ledger/")
                    || target_path.starts_with(".canon/archive/")
                {
                    let Some((_tk, _tv, target_dig)) = planned_records.get(target_path) else {
                        return Err(refused(
                            "MIGRATION_INVALID",
                            format!(
                                "finding `{cur_rel}` pointer references unresolved record `{target_path}`"
                            ),
                        )
                        .reason("REFERENCE_UNRESOLVED"));
                    };
                    if let Some(expected_dig) = ptr.get("digest").and_then(Value::as_str) {
                        if expected_dig != target_dig {
                            return Err(refused(
                                "MIGRATION_INVALID",
                                format!(
                                    "finding `{cur_rel}` pointer digest `{expected_dig}` does not match `{target_path}` (`{target_dig}`)"
                                ),
                            )
                            .reason("REFERENCE_UNRESOLVED"));
                        }
                    }
                }
            }
        }
        if let Some(ev_pins) = val
            .get("pins")
            .and_then(Value::as_object)
            .and_then(|p| p.get("evidence"))
            .and_then(Value::as_array)
        {
            for item in ev_pins {
                if let Some(eobj) = item.as_object() {
                    if let (Some(k), Some(d)) = (
                        eobj.get("key").and_then(Value::as_str),
                        eobj.get("digest").and_then(Value::as_str),
                    ) {
                        let d_hex = d.strip_prefix("sha256:").unwrap_or(d);
                        let d_short = &d_hex[..8.min(d_hex.len())];
                        if !planned_evidence_pins.contains(&(k.to_string(), d.to_string()))
                            && !planned_evidence_pins
                                .contains(&(k.to_string(), d_short.to_string()))
                        {
                            return Err(refused(
                                "MIGRATION_INVALID",
                                format!(
                                    "record `{cur_rel}` pins.evidence references unresolved evidence (`{k}`, `{d}`)"
                                ),
                            )
                            .reason("REFERENCE_UNRESOLVED"));
                        }
                    }
                }
            }
        }
    }

    // Materialize all modified/new records into `writes_map`. What this loop writes is what the run leaves on disk,
    // so it is also where the migration event's output list comes from: each record written, at its final digest.
    let mut written_records: Vec<(&str, &str)> = Vec::new();
    for (rel, (_kind, val, dig)) in &planned_records {
        let on_disk = repo.join(rel);
        let bytes = pretty_json_bytes(val)?;
        let unchanged =
            on_disk.is_file() && fs::read(&on_disk).ok().as_deref() == Some(bytes.as_slice());
        if !unchanged {
            writes_map.insert(rel.clone(), bytes);
            removals_set.remove(rel);
            written_records.push((rel, dig));
        }
    }

    // ------------------------------------------------------------------------
    // Step 5: SQLite `.canon/progress.db` row upgrade plan
    // ------------------------------------------------------------------------
    let mut sqlite_rekeys: Vec<RowRekey> = Vec::new();
    let mut sqlite_before_rows: Vec<SqliteRowFingerprint> = Vec::new();
    let mut sqlite_after_rows: Vec<SqliteRowFingerprint> = Vec::new();
    let db_path = repo.join(paths::PROGRESS_DB_FILE);
    if db_path.is_file() {
        let tier = SqliteTier::connect_read_only(&db_path).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot open `{}`: {e}", db_path.display()),
            )
        })?;
        for row in tier
            .all_rows()
            .map_err(|e| refused("MIGRATION_INVALID", format!("cannot read progress.db: {e}")))?
        {
            if !row_needs_upgrade(&row) {
                continue;
            }
            let Some(kind) = parse_record_kind(&row.kind) else {
                continue;
            };
            let mut upgraded = upgrade_record_value(kind, &row.body);
            let new_digest = seal_value_digest(&mut upgraded)?;
            let new_dig_short = new_digest
                .strip_prefix("sha256:")
                .map_or_else(|| new_digest.clone(), |h| h[..8.min(h.len())].to_string());
            sqlite_before_rows.push(SqliteRowFingerprint {
                kind: row.kind.clone(),
                id: row.id.clone(),
                digest: row.digest.clone(),
                body_sha256: sha256_value(&row.body),
            });
            sqlite_after_rows.push(SqliteRowFingerprint {
                kind: row.kind.clone(),
                id: row.id.clone(),
                digest: new_dig_short.clone(),
                body_sha256: sha256_value(&upgraded),
            });
            sqlite_rekeys.push(RowRekey {
                from: (row.kind.clone(), row.id.clone(), row.digest.clone()),
                to: (row.kind, row.id, new_dig_short),
                body: upgraded,
            });
        }
    }
    let sqlite_upgrades = sqlite_rekeys.len();

    // ------------------------------------------------------------------------
    // Step 6: `.gitignore` entry for `.canon/migrate/` (+ preservation_event allowlist) & `.canon/format`
    // ------------------------------------------------------------------------
    let mut gitignore_needed = false;
    if let Some(copy_dir) = remote_copy_root(repo) {
        // Remote mode: ensure `/migrate/` is ignored inside the remote records copy `.canon/.gitignore`
        // (preserving existing remote copy `.gitignore` lines and never overwriting with product `.gitignore`).
        let copy_ignore_path = copy_dir.join(".gitignore");
        let existing = canon_store::eio::read_to_string(&copy_ignore_path).unwrap_or_default();
        let has_migrate_ignore = existing.lines().any(|l| l.trim() == "/migrate/");
        if !has_migrate_ignore {
            let mut updated = existing;
            if !updated.is_empty() && !updated.ends_with('\n') {
                updated.push('\n');
            }
            updated.push_str("/migrate/\n");
            writes_map.insert(".canon/.gitignore".to_string(), updated.into_bytes());
            gitignore_needed = true;
        }
    } else {
        let gitignore_path = repo.join(".gitignore");
        let gitignore_existing =
            canon_store::eio::read_to_string(&gitignore_path).unwrap_or_default();
        let needs_migrate_ignore = !gitignore_existing
            .lines()
            .any(|l| l.trim() == paths::MIGRATE_GITIGNORE);
        let ignores_ledger_star = gitignore_existing
            .lines()
            .any(|l| l.trim() == ".canon/ledger/*");
        let needs_preservation_reinclude = ignores_ledger_star
            && !gitignore_existing
                .lines()
                .any(|l| l.trim() == "!.canon/ledger/kind=preservation_event/");
        gitignore_needed = needs_migrate_ignore || needs_preservation_reinclude;
        if gitignore_needed {
            let mut updated = gitignore_existing;
            if needs_preservation_reinclude {
                if updated.contains("!.canon/ledger/kind=change_state/\n") {
                    updated = updated.replacen(
                        "!.canon/ledger/kind=change_state/\n",
                        "!.canon/ledger/kind=change_state/\n!.canon/ledger/kind=preservation_event/\n",
                        1,
                    );
                } else {
                    if !updated.is_empty() && !updated.ends_with('\n') {
                        updated.push('\n');
                    }
                    updated.push_str("!.canon/ledger/kind=preservation_event/\n");
                }
            }
            if needs_migrate_ignore {
                if !updated.is_empty() && !updated.ends_with('\n') {
                    updated.push('\n');
                }
                updated.push_str("# canon's crash-safe migration journal and pre-migration backups -- local, never committed.\n");
                updated.push_str(paths::MIGRATE_GITIGNORE);
                updated.push('\n');
            }
            writes_map.insert(".gitignore".to_string(), updated.into_bytes());
        }
    }

    let format_marker_needed = read_format_marker(repo).as_deref() != Some(paths::FORMAT_VERSION);

    let has_data_changes = record_upgrades > 0
        || brief_approvals_folded > 0
        || ssh_retirements > 0
        || sqlite_upgrades > 0
        || relay_files_removed > 0
        || references_rewritten > 0;

    let needs_work = has_data_changes || format_marker_needed || gitignore_needed;

    // ------------------------------------------------------------------------
    // Step 7: Compute the deterministic plan_digest BEFORE building the preservation events (their time is not hashed)
    // ------------------------------------------------------------------------
    let mut hasher = Sha256::new();
    hasher.update(b"canon-migrate-0.58b-v1\n");
    for (rel, bytes) in &writes_map {
        hasher.update(b"W:");
        hasher.update(rel.as_bytes());
        hasher.update(b":");
        hasher.update(sha256_prefixed(bytes).as_bytes());
        hasher.update(b"\n");
    }
    for rel in &removals_set {
        hasher.update(b"R:");
        hasher.update(rel.as_bytes());
        hasher.update(b"\n");
    }
    for r in &sqlite_after_rows {
        hasher.update(b"S:");
        hasher.update(r.kind.as_bytes());
        hasher.update(b":");
        hasher.update(r.id.as_bytes());
        hasher.update(b":");
        hasher.update(r.body_sha256.as_bytes());
        hasher.update(b"\n");
    }
    let plan_digest = format!("sha256:{:x}", hasher.finalize());

    // Emit the two `preservation_event` records (`fixity check` + `migration`) when migrating. Their `at` is the time of
    // this run (0.60.1 #316): a commit writes the events its own run built, and a resumed run writes the persisted bytes.
    if has_data_changes || format_marker_needed {
        let at = Utc::now();
        let fixity_op_id = deterministic_ulid_from_seed(&format!("fixity:{plan_digest}"));
        let migration_op_id = deterministic_ulid_from_seed(&format!("migration:{plan_digest}"));

        // The migration event lists and counts only what git keeps: an ignored file is migrated and left out.
        let ignored = ignored_record_paths(
            repo,
            written_records
                .iter()
                .map(|(rel, _)| *rel)
                .chain(history_copies.iter().map(|(rel, _)| rel.as_str())),
        )?;
        let kept = |rel: &str| !ignored.contains(final_rel(&path_map, rel));

        // Event 1: fixity check
        let fixity_actor = match RoleId::parse("system") {
            Ok(r) => Actor::new("canon-migrate", r),
            Err(_) => Actor::new_unattributed("canon-migrate"),
        };
        let mut fixity_env = Envelope::current(RecordKind::PreservationEvent, at, fixity_actor);
        fixity_env.authority = Some("decision:direct".to_string());
        let mut fixity_event = PreservationEvent::new(
            fixity_env,
            PreservationEventType::FixityCheck,
            PreservationOutcome::Success,
            format!(
                "pre-migration fixity check passed across {} record file(s)",
                fixity_checked_objects.len()
            ),
            fixity_checked_objects,
            fixity_op_id,
        );
        fixity_event.idempotency_key = Some(format!("fixity:{plan_digest}"));
        let mut fixity_val = serde_json::to_value(&fixity_event).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot encode fixity event: {e}"),
            )
        })?;
        let _ = seal_value_digest(&mut fixity_val)?;
        let fixity_tier_rel = resolve_name(RecordKind::PreservationEvent, &fixity_val)
            .map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot name fixity event: {e}"),
                )
            })?
            .relative_path(RecordKind::PreservationEvent.as_str(), "json");
        writes_map.insert(
            rel_slash(repo, &ledger.join(&fixity_tier_rel)),
            pretty_json_bytes(&fixity_val)?,
        );

        // Event 2: migration
        let mig_actor_id = relay_args.actor.as_deref().unwrap_or("canon-migrate");
        let mig_actor = match RoleId::parse("operator") {
            Ok(r) => Actor::new(mig_actor_id, r),
            Err(_) => Actor::new_unattributed(mig_actor_id),
        };
        let mut mig_env = Envelope::current(RecordKind::PreservationEvent, at, mig_actor);
        mig_env.authority = Some(match relay_args.via.as_deref() {
            Some(_) => {
                crate::authority::for_decision(relay_args.relay_ref.as_deref().map(str::trim))
            }
            None => crate::authority::for_decision(None),
        });
        let mut mig_event = PreservationEvent::new(
            mig_env,
            PreservationEventType::Migration,
            PreservationOutcome::Success,
            format!(
                "migrated repository to format {}: {} record(s), {} brief approval(s), {} SSH retirement(s), {} SQLite row(s)",
                paths::FORMAT_VERSION,
                upgraded_rels.iter().filter(|rel| kept(rel)).count(),
                folded_rels.iter().filter(|rel| kept(rel)).count(),
                ssh_retirements,
                sqlite_upgrades
            ),
            Vec::new(),
            migration_op_id,
        );
        mig_event.idempotency_key = Some(format!("migration:{plan_digest}"));
        if let (Some(via), Some(rref), Some(note), Some(approver)) = (
            relay_args.via.as_deref(),
            relay_args.relay_ref.as_deref(),
            relay_args.note.as_deref(),
            relay_args.approver.as_deref(),
        ) {
            mig_event.on_behalf_of = Some(approver.to_string());
            mig_event.quoted_from = Some(QuotedFrom {
                source: rref.to_string(),
                via: via.to_string(),
                exact: note.to_string(),
                prefix: None,
                suffix: None,
            });
        }
        input_sha256s.sort();
        let output_digests = written_records
            .iter()
            .filter(|(rel, _)| !ignored.contains(*rel))
            .map(|(rel, dig)| format!("{rel}={dig}"))
            .collect();
        let mut history_copies: Vec<String> = history_copies
            .into_iter()
            .filter(|(rel, _)| !ignored.contains(rel))
            .map(|(rel, raw_sha)| format!("{rel} ({raw_sha})"))
            .collect();
        history_copies.sort();
        unavailable_retirement_digests.sort();
        unmatched_relay_entries.sort();
        mig_event.migration_summary = Some(MigrationEventSummary {
            input_sha256s,
            output_digests,
            history_copies,
            unavailable_retirement_digests,
            unmatched_relay_entries,
            local_only_retired_count,
        });
        let mut mig_val = serde_json::to_value(&mig_event).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("cannot encode migration event: {e}"),
            )
        })?;
        let _ = seal_value_digest(&mut mig_val)?;
        let mig_tier_rel = resolve_name(RecordKind::PreservationEvent, &mig_val)
            .map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!("cannot name migration event: {e}"),
                )
            })?
            .relative_path(RecordKind::PreservationEvent.as_str(), "json");
        writes_map.insert(
            rel_slash(repo, &ledger.join(&mig_tier_rel)),
            pretty_json_bytes(&mig_val)?,
        );
    }

    // `.canon/format` is written LAST!
    if format_marker_needed {
        writes_map.insert(
            paths::FORMAT_FILE.to_string(),
            format!("{}\n", paths::FORMAT_VERSION).into_bytes(),
        );
    }

    // Build ordered writes: everything except `.canon/format` first, `.canon/format` strictly last.
    let mut writes: Vec<PlannedWrite> = writes_map
        .iter()
        .filter(|(k, _)| k.as_str() != paths::FORMAT_FILE)
        .map(|(k, v)| PlannedWrite {
            rel_path: k.clone(),
            bytes: v.clone(),
        })
        .collect();
    if let Some(fmt_bytes) = writes_map.get(paths::FORMAT_FILE) {
        writes.push(PlannedWrite {
            rel_path: paths::FORMAT_FILE.to_string(),
            bytes: fmt_bytes.clone(),
        });
    }
    // Only include paths in `plan.removals` that actually existed on disk before migration and
    // are not also being written (never synthetic intermediate paths from multi-step rewrites).
    let removals: Vec<String> = removals_set
        .into_iter()
        .filter(|r| !writes_map.contains_key(r) && repo.join(r).exists())
        .collect();

    for w in &writes {
        summary_effects.push(Effect::path("write", w.rel_path.clone()));
    }
    for r in &removals {
        summary_effects.push(Effect::path("delete", r.clone()));
    }
    if sqlite_upgrades > 0 {
        summary_effects.push(
            Effect::record("rewrite", format!("sqlite:{}", paths::PROGRESS_DB_FILE)).detail(
                format!("{sqlite_upgrades} legacy progress row(s) upgraded to 0.58b"),
            ),
        );
    }

    Ok(Plan058b {
        plan_digest,
        needs_work,
        record_upgrades,
        brief_approvals_folded,
        ssh_retirements,
        sqlite_upgrades,
        relay_files_removed,
        references_rewritten,
        format_marker_needed,
        gitignore_needed,
        writes,
        removals,
        sqlite_rekeys,
        sqlite_before_rows,
        sqlite_after_rows,
        pre_approval_states,
        summary_effects,
    })
}

/// Execute the 0.58b plan under the crash-safe journal with pre/post verification and automatic
/// rollback on post-migration equivalence mismatch (`APPROVAL_STATE_CHANGED`).
fn execute_plan(
    repo: &Path,
    plan: &Plan058b,
    existing_journal: Option<MigrateJournal>,
) -> Result<Migrate058bReport, CliError> {
    let mut journal = if let Some(j) = existing_journal {
        j
    } else {
        let baseline_commit = git_head_sha(repo);
        let baseline_canon_tracked = baseline_commit
            .as_deref()
            .map_or_default(|sha| git_tree_paths_under_canon(repo, sha));
        let mut intents = Vec::new();
        let mut backup_map = BTreeMap::new();
        for w in &plan.writes {
            let full = repo.join(&w.rel_path);
            let before_sha = sha256_file(&full)?;
            if before_sha.is_some() && !baseline_canon_tracked.contains(&w.rel_path) {
                let backup_rel = format!(".canon/migrate/before/{}", w.rel_path);
                let orig = fs::read(&full).map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!("cannot back up `{}`: {e}", w.rel_path),
                    )
                })?;
                write_atomic(&repo.join(&backup_rel), &orig).map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!("cannot save backup `{backup_rel}`: {e}"),
                    )
                })?;
                backup_map.insert(w.rel_path.clone(), backup_rel);
            }
            intents.push(JournalFileIntent {
                rel_path: w.rel_path.clone(),
                op: FileOpKind::CreateOrRewrite,
                before_sha256: before_sha,
                after_sha256: Some(sha256_prefixed(&w.bytes)),
                state: FileIntentState::Pending,
            });
        }
        for r in &plan.removals {
            let full = repo.join(r);
            let before_sha = sha256_file(&full)?;
            if before_sha.is_some() && !baseline_canon_tracked.contains(r) {
                let backup_rel = format!(".canon/migrate/before/{r}");
                let orig = fs::read(&full)
                    .map_err(|e| refused("WRITE_FAILED", format!("cannot back up `{r}`: {e}")))?;
                write_atomic(&repo.join(&backup_rel), &orig).map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!("cannot save backup `{backup_rel}`: {e}"),
                    )
                })?;
                backup_map.insert(r.clone(), backup_rel);
            }
            intents.push(JournalFileIntent {
                rel_path: r.clone(),
                op: FileOpKind::Remove,
                before_sha256: before_sha,
                after_sha256: None,
                state: FileIntentState::Pending,
            });
        }
        let j = MigrateJournal {
            schema: 1,
            plan_digest: plan.plan_digest.clone(),
            state: JournalState::Planned,
            baseline_commit,
            baseline_tree: git_canon_tree_sha(repo),
            remote_base_sha: remote_copy_root(repo).and_then(|c| git_head_sha(&c)),
            migration_commit_sha: None,
            files: intents,
            sqlite_before_rows: plan.sqlite_before_rows.clone(),
            sqlite_after_rows: plan.sqlite_after_rows.clone(),
            backup_map,
        };
        save_persisted_plan(repo, plan)?;
        write_journal(repo, &j)?;
        maybe_fail_migrate_at("after_journal_planned")?;
        j
    };

    let intent_idx: BTreeMap<String, usize> = journal
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.rel_path.clone(), i))
        .collect();

    // Clean any leftover batch temp files from an earlier crashed Phase 1 run.
    let stage_tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    if stage_tmp_dir.exists() {
        let _ = fs::remove_dir_all(&stage_tmp_dir);
    }

    // Phase 1: Write all new/upgraded files (EXCEPT `.canon/format`, which goes LAST!)
    if matches!(journal.state, JournalState::Planned | JournalState::Writing) {
        journal.state = JournalState::Writing;
        write_journal(repo, &journal)?;
        maybe_fail_migrate_at("after_journal_writing")?;

        let batch_sync = plan.writes.len() > 256;
        let mut dirs_to_sync: BTreeSet<PathBuf> = BTreeSet::new();
        let mut staged_renames: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (idx, w) in plan.writes.iter().enumerate() {
            if w.rel_path == paths::FORMAT_FILE {
                continue;
            }
            let target = repo.join(&w.rel_path);
            let already =
                sha256_file(&target)?.as_deref() == Some(sha256_prefixed(&w.bytes).as_str());
            if !already {
                if batch_sync {
                    let tmp = write_staged_tmp(repo, &target, idx, &w.bytes, &mut dirs_to_sync)
                        .map_err(|e| {
                            for (t, _) in &staged_renames {
                                let _ = fs::remove_file(t);
                            }
                            refused(
                                "WRITE_FAILED",
                                format!("failed to stage `{}`: {e}", w.rel_path),
                            )
                        })?;
                    staged_renames.push((tmp, target));
                } else {
                    write_atomic(&target, &w.bytes).map_err(|e| {
                        refused(
                            "WRITE_FAILED",
                            format!("failed to write `{}`: {e}", w.rel_path),
                        )
                    })?;
                }
            }
            if let Some(&i) = intent_idx.get(&w.rel_path) {
                journal.files[i].state = FileIntentState::Applied;
            }
            if idx == 0 {
                maybe_fail_migrate_at("after_first_write")?;
            }
        }
        if !staged_renames.is_empty() {
            // Two-phase batch durability: flush every staged `.tmp` file's bytes to stable storage
            // BEFORE any `rename`, then atomically rename each `.tmp` over its target, then
            // `sync_dir` every touched/created directory before advancing `journal.json`.
            flush_staged_data(&staged_renames).map_err(|e| {
                for (t, _) in &staged_renames {
                    let _ = fs::remove_file(t);
                }
                refused(
                    "WRITE_FAILED",
                    format!("failed to sync staged migration files: {e}"),
                )
            })?;
            for (tmp, target) in &staged_renames {
                if let Err(e) = fs::rename(tmp, target) {
                    for (t, _) in &staged_renames {
                        let _ = fs::remove_file(t);
                    }
                    return Err(refused(
                        "WRITE_FAILED",
                        format!("failed to rename `{}`: {e}", target.display()),
                    ));
                }
            }
            let _ = fs::remove_dir_all(&stage_tmp_dir);
        }
        for dir in dirs_to_sync {
            sync_dir(&dir).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to sync `{}`: {e}", dir.display()),
                )
            })?;
        }
    }

    // Phase 2: SQLite backup + single-transaction rekey (idempotent across resume)
    if !plan.sqlite_rekeys.is_empty()
        && !matches!(
            journal.state,
            JournalState::SqliteWritten | JournalState::PublishPending | JournalState::Complete
        )
    {
        journal.state = JournalState::SqliteMigrating;
        write_journal(repo, &journal)?;
        maybe_fail_migrate_at("after_sqlite_migrating")?;

        let db_path = repo.join(paths::PROGRESS_DB_FILE);
        let backup_path = repo.join(paths::MIGRATE_PROGRESS_BEFORE_FILE);
        if !backup_path.is_file() {
            let db_bytes = fs::read(&db_path).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("cannot back up `{}`: {e}", db_path.display()),
                )
            })?;
            write_atomic(&backup_path, &db_bytes).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("cannot write `{}`: {e}", backup_path.display()),
                )
            })?;
        }
        let manifest = ProgressRestoreManifest {
            plan_digest: plan.plan_digest.clone(),
            before_rows: plan.sqlite_before_rows.clone(),
            after_rows: plan.sqlite_after_rows.clone(),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("cannot encode progress manifest: {e}"),
            )
        })?;
        write_atomic(
            &repo.join(paths::MIGRATE_PROGRESS_MANIFEST_FILE),
            &manifest_bytes,
        )
        .map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("cannot write progress manifest: {e}"),
            )
        })?;

        let tier = SqliteTier::connect(&db_path).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("cannot open `{}`: {e}", db_path.display()),
            )
        })?;
        let current_fps = tier
            .all_rows()
            .map_or_default(|rows| fingerprint_sqlite_rows(&rows));
        if current_fps != journal.sqlite_after_rows {
            tier.rekey(&plan.sqlite_rekeys).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to migrate progress.db rows: {e}"),
                )
            })?;
        }
        maybe_fail_migrate_at("after_sqlite_rekey")?;

        journal.state = JournalState::SqliteWritten;
        write_journal(repo, &journal)?;
        maybe_fail_migrate_at("after_sqlite_written")?;
    }

    // Phase 3: Remove replaced legacy files & approval-relay.json (AFTER new files landed)
    let mut removal_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for r in &plan.removals {
        let target = repo.join(r);
        if target.exists() {
            fs::remove_file(&target).map_err(|e| {
                refused(
                    "WRITE_FAILED",
                    format!("failed to remove legacy `{r}`: {e}"),
                )
            })?;
            if let Some(parent) = target.parent() {
                removal_dirs.insert(parent.to_path_buf());
            }
        }
        if let Some(&i) = intent_idx.get(r) {
            journal.files[i].state = FileIntentState::Applied;
        }
    }
    for dir in removal_dirs {
        let _ = sync_dir(&dir);
    }
    maybe_fail_migrate_at("after_removals")?;

    // Phase 4: Post-write verification (JCS digests + approval state equivalence!)
    if let Err(err) = verify_post_migration(repo, plan) {
        // Automatic clean rollback on APPROVAL_STATE_CHANGED or verification failure!
        let _ = rollback_journal(repo, &journal);
        return Err(err);
    }

    // Phase 5: Write `.canon/format` STRICTLY LAST!
    maybe_fail_migrate_at("before_format_marker")?;
    if let Some(fmt_write) = plan
        .writes
        .iter()
        .find(|w| w.rel_path == paths::FORMAT_FILE)
    {
        write_atomic(&repo.join(paths::FORMAT_FILE), &fmt_write.bytes).map_err(|e| {
            refused(
                "WRITE_FAILED",
                format!("failed to write `.canon/format`: {e}"),
            )
        })?;
        if let Some(intent) = journal
            .files
            .iter_mut()
            .find(|f| f.rel_path == paths::FORMAT_FILE)
        {
            intent.state = FileIntentState::Applied;
        }
    }

    // Phase 6 (remote mode): commit on top of pinned `remote_base_sha`, record `publish_pending`,
    // and execute a single journal-bound CAS push.
    // Note: in remote mode `copy.dir` IS `<repo>/.canon`, so Phases 1–5 already wrote and removed
    // every `.canon/...` path in place; stage ONLY the migrated paths inside `.canon/` (stripping
    // the `.canon/` prefix and skipping product-only files like `.gitignore` and local control dirs).
    if remote_copy_root(repo).is_some() {
        let copy = open_remote_copy(repo)?;
        if journal.state != JournalState::PublishPending {
            let base_sha = journal
                .remote_base_sha
                .clone()
                .or_else(|| copy.rev("HEAD"))
                .ok_or_else(|| {
                    refused(
                        "REMOTE_UNAVAILABLE",
                        "cannot determine remote copy HEAD SHA before migration commit",
                    )
                })?;
            let mut candidate_paths: Vec<String> = Vec::new();
            for w in &plan.writes {
                if let Some(inner) = remote_copy_rel(&w.rel_path) {
                    candidate_paths.push(inner.to_string());
                }
            }
            for r in &plan.removals {
                if let Some(inner) = remote_copy_rel(r) {
                    candidate_paths.push(inner.to_string());
                }
            }
            candidate_paths.sort();
            candidate_paths.dedup();
            // Filter out paths ignored by `.canon/.gitignore` (e.g. `RECORDS_GITIGNORE` entries)
            // and paths absent from both worktree and index so `git add -A -- ...` never fails.
            let mut copy_paths: Vec<String> = Vec::new();
            for chunk in candidate_paths.chunks(500) {
                let mut ignore_args: Vec<&str> = Vec::with_capacity(chunk.len() + 2);
                ignore_args.push("check-ignore");
                ignore_args.push("--");
                for p in chunk {
                    ignore_args.push(p.as_str());
                }
                let ignored: BTreeSet<String> =
                    copy.git().args(&ignore_args).run().map_or_default(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .map(|l| l.trim().trim_matches('"').to_string())
                            .filter(|l| !l.is_empty())
                            .collect()
                    });
                let mut tracked_args: Vec<&str> = Vec::with_capacity(chunk.len() + 2);
                tracked_args.push("ls-files");
                tracked_args.push("--");
                for p in chunk {
                    tracked_args.push(p.as_str());
                }
                let tracked: BTreeSet<String> =
                    copy.git().args(&tracked_args).run().map_or_default(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .map(|l| l.trim().trim_matches('"').to_string())
                            .filter(|l| !l.is_empty())
                            .collect()
                    });
                for p in chunk {
                    if ignored.contains(p) {
                        continue;
                    }
                    if copy.dir.join(p).exists() || tracked.contains(p) {
                        copy_paths.push(p.clone());
                    }
                }
            }
            // Stage explicitly in chunks to avoid OS argv limits and never stage local/untracked paths.
            for chunk in copy_paths.chunks(500) {
                let mut args: Vec<&str> = Vec::with_capacity(chunk.len() + 3);
                args.push("add");
                args.push("-A");
                args.push("--");
                for p in chunk {
                    args.push(p.as_str());
                }
                copy.git().args(&args).run().map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!(
                            "failed to stage migrated files in remote copy: {}",
                            e.stderr_text()
                        ),
                    )
                })?;
            }
            let msg = format!("canon migrate: 0.58b ({})", plan.plan_digest);
            copy.git()
                .args(["commit", "--allow-empty", "-m", &msg])
                .run()
                .map_err(|e| {
                    refused(
                        "WRITE_FAILED",
                        format!(
                            "failed to create remote migration commit: {}",
                            e.stderr_text()
                        ),
                    )
                })?;
            let mig_sha = copy.rev("HEAD").ok_or_else(|| {
                refused("WRITE_FAILED", "cannot read remote migration commit SHA")
            })?;
            journal.remote_base_sha = Some(base_sha);
            journal.migration_commit_sha = Some(mig_sha);
            journal.state = JournalState::PublishPending;
            write_journal(repo, &journal)?;
            maybe_fail_migrate_at("after_publish_pending")?;
        }
        publish_pending_remote_migration(repo)?;
    } else {
        journal.state = JournalState::Complete;
        write_journal(repo, &journal)?;
        cleanup_completed_migrate_scratch(repo);
    }

    Ok(Migrate058bReport {
        format: Some(paths::FORMAT_VERSION.to_string()),
        plan_digest: Some(plan.plan_digest.clone()),
        changed: Some(true),
        record_upgrades: Some(plan.record_upgrades),
        brief_approvals_folded: Some(plan.brief_approvals_folded),
        ssh_retirements: Some(plan.ssh_retirements),
        sqlite_upgrades: Some(plan.sqlite_upgrades),
        references_rewritten: Some(plan.references_rewritten),
        relay_files_removed: Some(plan.relay_files_removed),
        ..Migrate058bReport::default()
    })
}

fn verify_post_migration(repo: &Path, plan: &Plan058b) -> Result<(), CliError> {
    // 1. Verify every written record JSON passes JCS digest verification.
    for w in &plan.writes {
        if !w.rel_path.ends_with(".json")
            || w.rel_path.starts_with(paths::HISTORY_057_DIR)
            || w.rel_path.starts_with(paths::LEARN_HISTORY_057_DIR)
        {
            continue;
        }
        let val: Value = serde_json::from_slice(&w.bytes).map_err(|e| {
            refused(
                "MIGRATION_INVALID",
                format!("post-write check failed on `{}`: {e}", w.rel_path),
            )
            .reason("FIXITY_FAILED")
        })?;
        if let Some(kind_str) = val.get("kind").and_then(Value::as_str) {
            verify_jcs_digest(&val).map_err(|e| {
                refused(
                    "MIGRATION_INVALID",
                    format!(
                        "post-write digest verification failed on `{}`: {e}",
                        w.rel_path
                    ),
                )
                .reason("FIXITY_FAILED")
            })?;
            if let Some(kind) = parse_record_kind(kind_str) {
                canon_store::envelope_check::validate_record(
                    kind,
                    &canon_model::evidence::RawRecord(val),
                )
                .map_err(|e| {
                    refused(
                        "MIGRATION_INVALID",
                        format!("post-write validation failed on `{}`: {e}", w.rel_path),
                    )
                    .reason("RECORD_MALFORMED")
                })?;
            }
        }
    }

    // 2. Verify post-migration approval state matches pre-migration state for every change!
    for (slug, pre_state) in &plan.pre_approval_states {
        let Ok(change_id) = ChangeId::parse(slug) else {
            continue;
        };
        let brief_path = repo.join(paths::CHANGES_DIR).join(slug).join("brief.md");
        let Ok(text) = canon_store::eio::read_to_string(&brief_path) else {
            continue;
        };
        let post_state = compute_post_migration_approval_state(repo, &change_id, &text);
        if &post_state != pre_state {
            return Err(refused(
                "MIGRATION_INVALID",
                format!(
                    "post-migration approval state for `{slug}` diverged (before={pre_state:?}, after={post_state:?}); rolled back cleanly"
                ),
            )
            .reason("APPROVAL_STATE_CHANGED"));
        }
    }

    Ok(())
}

fn compute_pre_migration_approval_state(
    repo: &Path,
    slug: &str,
    brief_text: &str,
) -> EffectiveApprovalState {
    let states = crate::change_state::local_states(repo);
    let mut change_states: Vec<&ChangeState> = states
        .iter()
        .filter(|s| s.change_id.as_str() == slug)
        .collect();
    change_states.sort_by_key(|s| s.envelope.at);

    let line = legacy_approval_line(brief_text);
    let line_at = line.and_then(crate::brief::approved_at);

    if let Some(latest_cs) = change_states.last() {
        let cs_newer = line_at.is_none_or(|lat| latest_cs.envelope.at >= lat);
        if cs_newer {
            match latest_cs.state {
                ChangeDecision::Reopened => return EffectiveApprovalState::Reopened,
                ChangeDecision::Deferred | ChangeDecision::Dropped => {
                    return EffectiveApprovalState::Closed;
                }
                ChangeDecision::Approved => {}
            }
        }
    }

    let Some(line) = line else {
        return EffectiveApprovalState::Missing;
    };
    let Some(recorded) = crate::brief::recorded_digest(line) else {
        return EffectiveApprovalState::Unbound;
    };
    match ChangeId::parse(slug) {
        Ok(change) => judged_state(repo, &change, recorded, None, brief_text),
        Err(_) => EffectiveApprovalState::Changed(recorded.to_string()),
    }
}

/// The `Approved:` value this migration folds as the approval in force: canon's own line, else, for a line of before
/// 0.19 that no digest marks and text follows, the first one canon read then.
fn legacy_approval_line(brief_text: &str) -> Option<&str> {
    crate::brief::approval_value(brief_text)
        .or_else(|| canon_ingest::markdown::field(brief_text, "Approved:"))
}

/// Whether the approval holding `recorded` stands for `brief_text`, judged alike before the fold and after it.
fn judged_state(
    repo: &Path,
    change: &ChangeId,
    recorded: &str,
    read: Option<&BriefRead>,
    brief_text: &str,
) -> EffectiveApprovalState {
    let required = crate::brief_bind::required_now(repo).unwrap_or_default();
    let judge = crate::brief_bind::Judge::with_required(repo, change, required);
    match judge.standing(recorded, read, brief_text) {
        Standing::Stands { .. } => EffectiveApprovalState::Bound(recorded.to_string()),
        Standing::Changed(_) | Standing::Unrecoverable => {
            EffectiveApprovalState::Changed(recorded.to_string())
        }
    }
}

fn compute_post_migration_approval_state(
    repo: &Path,
    change: &ChangeId,
    brief_text: &str,
) -> EffectiveApprovalState {
    let states = crate::change_state::local_states(repo);
    let group: Vec<&ChangeState> = states.iter().filter(|s| &s.change_id == change).collect();
    let Ok(Some(head)) = canon_gate::set_aside::resolve_chain_head(change, &group) else {
        return EffectiveApprovalState::Missing;
    };
    match head.state {
        ChangeDecision::Deferred | ChangeDecision::Dropped => EffectiveApprovalState::Closed,
        ChangeDecision::Reopened => EffectiveApprovalState::Reopened,
        ChangeDecision::Approved => match head.brief_digest.as_deref() {
            Some(recorded) => {
                judged_state(repo, change, recorded, head.brief_read.as_ref(), brief_text)
            }
            None => EffectiveApprovalState::Unbound,
        },
    }
}

// ============================================================================
// Record Upgrade, Approval Folding & Reference Rewriting Helpers
// ============================================================================

fn parse_record_kind(s: &str) -> Option<RecordKind> {
    RecordKind::ALL.into_iter().find(|k| k.as_str() == s)
}

fn upgrade_record_value(kind: RecordKind, val: &Value) -> Value {
    let mut obj = val.as_object().cloned().unwrap_or_default();
    obj.insert("schema".to_string(), Value::from(kind.schema_version()));

    // Pre-0.58a records (or any without a valid authority) receive `authority: "unrecorded"`;
    // 0.58a records that already carry a valid authority keep theirs.
    let has_valid_authority = obj
        .get("authority")
        .and_then(Value::as_str)
        .is_some_and(is_valid_authority);
    if !has_valid_authority {
        obj.insert(
            "authority".to_string(),
            Value::String(UNRECORDED_AUTHORITY.to_string()),
        );
    }
    if !obj.contains_key("activity") {
        if let Some(act) = default_activity_for_kind(kind, &obj) {
            obj.insert("activity".to_string(), Value::String(act.to_string()));
        }
    }

    // Rename legacy `verdict` -> `verification` on Evidence and nested check pins
    // (`review.pins.checks[*]`, `divergence.status.accepted.checks[*]`).
    match kind {
        RecordKind::Evidence => {
            if let Some(v) = obj.remove("verdict") {
                obj.entry("verification".to_string()).or_insert(v);
            }
        }
        RecordKind::Review => {
            if let Some(checks) = obj
                .get_mut("pins")
                .and_then(Value::as_object_mut)
                .and_then(|p| p.get_mut("checks"))
                .and_then(Value::as_array_mut)
            {
                for pin in checks {
                    if let Some(pobj) = pin.as_object_mut() {
                        if let Some(v) = pobj.remove("verdict") {
                            pobj.entry("verification".to_string()).or_insert(v);
                        }
                    }
                }
            }
        }
        RecordKind::Divergence => {
            if let Some(checks) = obj
                .get_mut("status")
                .and_then(Value::as_object_mut)
                .and_then(|s| s.get_mut("accepted"))
                .and_then(Value::as_object_mut)
                .and_then(|a| a.get_mut("checks"))
                .and_then(Value::as_array_mut)
            {
                for pin in checks {
                    if let Some(pobj) = pin.as_object_mut() {
                        if let Some(v) = pobj.remove("verdict") {
                            pobj.entry("verification".to_string()).or_insert(v);
                        }
                    }
                }
            }
        }
        _ => {}
    }

    Value::Object(obj)
}

fn default_activity_for_kind(kind: RecordKind, obj: &Map<String, Value>) -> Option<&'static str> {
    match kind {
        RecordKind::Review => match obj.get("scope").and_then(Value::as_str) {
            Some("plan") => Some(RecordActivity::PlanReview.as_str()),
            Some("change") => Some(RecordActivity::ChangeReview.as_str()),
            _ => Some(RecordActivity::ScenarioReview.as_str()),
        },
        RecordKind::Evidence => {
            if obj.contains_key("audit") {
                Some(RecordActivity::Audit.as_str())
            } else if obj.contains_key("validation") {
                Some(RecordActivity::Validation.as_str())
            } else {
                Some(RecordActivity::Verification.as_str())
            }
        }
        RecordKind::Finding => match obj.get("disposition").and_then(Value::as_str) {
            Some("open") | None => Some(RecordActivity::FindingRaised.as_str()),
            Some(_) => Some(RecordActivity::FindingClosed.as_str()),
        },
        RecordKind::ChangeState => match obj.get("state").and_then(Value::as_str) {
            Some("deferred") => Some(RecordActivity::Deferral.as_str()),
            Some("dropped") => Some(RecordActivity::Drop.as_str()),
            Some("reopened") => Some(RecordActivity::Reopening.as_str()),
            _ => Some(RecordActivity::Approval.as_str()),
        },
        _ => None,
    }
}

enum SshRetireAction {
    Tracked {
        history_rel: String,
        raw_sha: String,
        bytes: Vec<u8>,
    },
    LocalOnly {
        local_rel: String,
        raw_sha: String,
        bytes: Vec<u8>,
    },
    UnavailableBytes {
        legacy_digest: String,
    },
}

fn retire_record_ssh(
    repo: &Path,
    rel_path: &str,
    raw_bytes: &[u8],
    val: &mut Value,
) -> Option<SshRetireAction> {
    let obj = val.as_object_mut()?;

    // Source 1: EvidenceRecord `approval.signature`
    if let Some(approval) = obj.get_mut("approval").and_then(Value::as_object_mut) {
        let has_sig = approval
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        if has_sig && approval.get("retired").is_none() {
            let raw_sha = sha256_prefixed(raw_bytes);
            let full = repo.join(rel_path);
            let tracked = is_git_tracked(repo, &full) && !is_git_ignored(repo, &full);
            approval.remove("signature");
            if tracked {
                let history_rel = format!("{}/{rel_path}", paths::HISTORY_057_DIR);
                let retired = RetiredApproval {
                    history_path: Some(history_rel.clone()),
                    raw_sha256: Some(raw_sha.clone()),
                    local_only: None,
                    legacy_approval_digest: None,
                    bytes_unavailable: None,
                };
                if let Ok(rv) = serde_json::to_value(retired) {
                    approval.insert("retired".to_string(), rv);
                }
                return Some(SshRetireAction::Tracked {
                    history_rel,
                    raw_sha,
                    bytes: raw_bytes.to_vec(),
                });
            }
            let local_rel = format!("{}/{rel_path}", paths::LEARN_HISTORY_057_DIR);
            let retired = RetiredApproval {
                history_path: None,
                raw_sha256: None,
                local_only: Some(true),
                legacy_approval_digest: None,
                bytes_unavailable: None,
            };
            if let Ok(rv) = serde_json::to_value(retired) {
                approval.insert("retired".to_string(), rv);
            }
            return Some(SshRetireAction::LocalOnly {
                local_rel,
                raw_sha,
                bytes: raw_bytes.to_vec(),
            });
        }
    }

    // Source 2: StrategyItem `promotion_approval.signature`
    if let Some(promo) = obj
        .get_mut("promotion_approval")
        .and_then(Value::as_object_mut)
    {
        let has_sig = promo
            .get("signature")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        if has_sig && promo.get("retired").is_none() {
            let raw_sha = sha256_prefixed(raw_bytes);
            let full = repo.join(rel_path);
            let tracked = is_git_tracked(repo, &full) && !is_git_ignored(repo, &full);
            promo.remove("signature");
            if tracked {
                let history_rel = format!("{}/{rel_path}", paths::HISTORY_057_DIR);
                let retired = RetiredApproval {
                    history_path: Some(history_rel.clone()),
                    raw_sha256: Some(raw_sha.clone()),
                    local_only: None,
                    legacy_approval_digest: None,
                    bytes_unavailable: None,
                };
                if let Ok(rv) = serde_json::to_value(retired) {
                    promo.insert("retired".to_string(), rv);
                }
                return Some(SshRetireAction::Tracked {
                    history_rel,
                    raw_sha,
                    bytes: raw_bytes.to_vec(),
                });
            }
            let local_rel = format!("{}/{rel_path}", paths::LEARN_HISTORY_057_DIR);
            let retired = RetiredApproval {
                history_path: None,
                raw_sha256: None,
                local_only: Some(true),
                legacy_approval_digest: None,
                bytes_unavailable: None,
            };
            if let Ok(rv) = serde_json::to_value(retired) {
                promo.insert("retired".to_string(), rv);
            }
            return Some(SshRetireAction::LocalOnly {
                local_rel,
                raw_sha,
                bytes: raw_bytes.to_vec(),
            });
        }
    }

    // Source 3: StrategyItem `rollback.approval_digest` (or legacy `rollback_approval.approval_digest`, bytes unavailable)
    let rollback_val = if obj.get("rollback").is_some() {
        obj.get_mut("rollback")
    } else if let Some(legacy_rb) = obj.remove("rollback_approval") {
        obj.insert("rollback".to_string(), legacy_rb);
        obj.get_mut("rollback")
    } else {
        None
    };
    if let Some(rollback) = rollback_val.and_then(Value::as_object_mut) {
        if let Some(legacy_dig) = rollback
            .get("approval_digest")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            if rollback.get("retired").is_none() {
                rollback.remove("approval_digest");
                let retired = RetiredApproval {
                    history_path: None,
                    raw_sha256: None,
                    local_only: None,
                    legacy_approval_digest: Some(legacy_dig.clone()),
                    bytes_unavailable: Some(true),
                };
                if let Ok(rv) = serde_json::to_value(retired) {
                    rollback.insert("retired".to_string(), rv);
                }
                return Some(SshRetireAction::UnavailableBytes {
                    legacy_digest: legacy_dig,
                });
            }
        }
    }

    None
}

/// Collect ALL `Approved:` lines in `brief.md` outside HTML comments and fenced code blocks.
fn collect_approved_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut in_comment = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.starts_with("<!--") {
            if !trimmed.contains("-->") {
                in_comment = true;
            }
            continue;
        }
        if in_comment {
            if trimmed.contains("-->") {
                in_comment = false;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Approved:") {
            let val = rest.trim();
            if !val.is_empty() {
                out.push(val.to_string());
            }
        }
    }
    out
}

fn parse_legacy_approved_line(
    change_id: &ChangeId,
    line: &str,
    relay_entries: &[ApprovalRelayEntry],
    matched_relay: &mut BTreeSet<usize>,
) -> Result<ChangeState, CliError> {
    let is_058a_line = crate::brief::has_approval_meaning(line);
    let at = crate::brief::approved_at(line).unwrap_or_else(|| Utc.timestamp_opt(0, 0).unwrap());
    let at_token = crate::brief::approved_at_token(line).unwrap_or("");
    let head = line
        .split_once(" — ")
        .or_else(|| line.split_once(" - "))
        .map_or(line, |(h, _)| h)
        .trim_end();
    let head_no_meaning = head
        .rsplit_once(' ')
        .and_then(|(rest, last)| {
            last.strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .filter(|m| canon_model::ApprovalMeaning::parse(m).is_some())
                .map(|_| rest.trim_end())
        })
        .unwrap_or(head);
    let approver = if at_token.is_empty() {
        head_no_meaning
            .split_whitespace()
            .next()
            .unwrap_or("unknown")
            .to_string()
    } else {
        head_no_meaning
            .strip_suffix(at_token)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                head_no_meaning
                    .split_whitespace()
                    .next()
                    .unwrap_or("unknown")
            })
            .to_string()
    };

    // Extract brief digest `(brief sha256:...)`
    let brief_digest = line
        .rsplit_once("(brief ")
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .filter(|d| d.starts_with("sha256:"))
        .map(str::to_string);

    // Extract code tree `(code tree <sha>)`
    let code_tree = crate::brief::approval_tree(line).map(str::to_string);

    // Extract quoted words `"..."`
    let words = extract_quoted_words(line).unwrap_or_else(|| line.to_string());

    // Detect delegation marker `(delegated to <role> <actor> under policy <digest> after review <id>)`
    let parsed_delegation = crate::delegation::parse_marker(line);
    // Detect relayed marker strictly outside the quoted note (never matching quoted text).
    let parsed_relay = if parsed_delegation.is_none() {
        crate::relay::parse_marker(line)
    } else {
        None
    };
    let trailing_markers = line.rfind('"').map_or(line, |i| &line[i + 1..]);
    let is_relayed = parsed_delegation.is_none()
        && (parsed_relay.is_some() || trailing_markers.contains("(relayed by "));

    let mut on_behalf_of: Option<String> = None;
    let mut quoted_from: Option<QuotedFrom> = None;
    let mut legacy_relay_ref: Option<String> = None;
    let mut relay_info: Option<canon_model::ApprovalRelay> = parsed_relay;
    let mut review_id: Option<canon_model::ReviewId> = None;
    let mut authority = UNRECORDED_AUTHORITY.to_string();
    let mut actor_id = approver.clone();
    let mut actor_role = if is_relayed { "orchestrator" } else { "human" }.to_string();

    if let Some(del) = parsed_delegation {
        review_id = del
            .review_id
            .as_deref()
            .and_then(|id| canon_model::ReviewId::parse(id).ok());
        actor_id = del.actor;
        actor_role = del.role;
        let candidate_auth = crate::authority::for_delegation(&del.policy_digest, &actor_role);
        if is_valid_authority(&candidate_auth) {
            authority = candidate_auth;
        }
    } else if is_relayed {
        // Fallback parse for legacy `(relayed by [<role>] <actor> via <tool>)` when `parse_marker` returned None
        if let Some(ref r) = relay_info {
            actor_role.clone_from(&r.role);
            actor_id.clone_from(&r.actor);
        } else if let Some(after) = trailing_markers.split_once("(relayed by ").map(|(_, r)| r) {
            if let Some(inner) = after.split_once(')').map(|(i, _)| i) {
                if let Some((who, via)) = inner.split_once(" via ") {
                    let tokens: Vec<&str> = who.split_whitespace().collect();
                    let (role_str, act_str) = match tokens.as_slice() {
                        [role, rest @ ..] if !rest.is_empty() && RoleId::parse(*role).is_ok() => {
                            ((*role).to_string(), rest.join(" "))
                        }
                        _ => ("orchestrator".to_string(), who.trim().to_string()),
                    };
                    actor_role.clone_from(&role_str);
                    actor_id.clone_from(&act_str);
                    relay_info = Some(canon_model::ApprovalRelay {
                        role: role_str,
                        actor: act_str,
                        tool: via.trim().to_string(),
                        approver: None,
                        answer: None,
                    });
                }
            }
        }

        if is_058a_line {
            // 0.58a relayed line MUST resolve a format-2 entry by `(digest, approved_at)`!
            let found = brief_digest.as_deref().and_then(|dig| {
                relay_entries
                    .iter()
                    .enumerate()
                    .find_map(|(idx, e)| match e {
                        ApprovalRelayEntry::V2(v2)
                            if v2.digest == dig && v2.approved_at == at_token =>
                        {
                            Some((idx, v2))
                        }
                        _ => None,
                    })
            });
            match found {
                Some((idx, v2)) => {
                    matched_relay.insert(idx);
                    authority = format!("decision:{}", v2.quoted_from.source);
                    on_behalf_of = Some(v2.on_behalf_of.clone());
                    quoted_from = Some(v2.quoted_from.clone());
                }
                None => {
                    return Err(refused(
                        "MIGRATION_INVALID",
                        format!(
                            "0.58a relayed `Approved:` line on `{}` is missing its matching format-2 `approval-relay.json` quote entry",
                            change_id.as_str()
                        ),
                    )
                    .reason("QUOTE_MISSING"));
                }
            }
        } else if let Some(dig) = brief_digest.as_deref() {
            // Pre-0.58a relayed line: match V1 entry by digest -> `legacy_relay_ref`, NO fabricated quote!
            // Because no quote was recorded at decision time, authority stays `unrecorded` (F2).
            authority = UNRECORDED_AUTHORITY.to_string();
            if let Some((idx, entry)) = relay_entries
                .iter()
                .enumerate()
                .find(|(_, e)| e.digest() == dig)
            {
                matched_relay.insert(idx);
                legacy_relay_ref = Some(entry.reference().to_string());
            }
        } else {
            authority = UNRECORDED_AUTHORITY.to_string();
        }
    }

    let actor = match RoleId::parse(&actor_role) {
        Ok(r) => Actor::new(actor_id, r),
        Err(_) => Actor::new_unattributed(actor_id),
    };
    let mut env = Envelope::current(RecordKind::ChangeState, at, actor);
    env.authority = Some(authority);
    env.activity = Some(RecordActivity::Approval);

    let mut cs = ChangeState::new(
        env,
        change_id.clone(),
        ChangeDecision::Approved,
        words.clone(),
        Vec::new(),
        approver,
    );
    cs.words = Some(words);
    cs.meaning = Some(canon_model::ApprovalMeaning::Approval);
    cs.brief_digest = brief_digest;
    cs.code_tree = code_tree;
    cs.review_id = review_id;
    cs.relay = relay_info;
    cs.on_behalf_of = on_behalf_of;
    cs.quoted_from = quoted_from;
    cs.legacy_line = Some(line.to_string());
    cs.legacy_relay_ref = legacy_relay_ref;
    Ok(cs)
}

fn extract_quoted_words(line: &str) -> Option<String> {
    let start = line.find('"')?;
    let rest = &line[start + 1..];
    let end = rest.rfind('"')?;
    Some(rest[..end].to_string())
}

fn decision_tie_rank(d: ChangeDecision) -> u8 {
    match d {
        ChangeDecision::Approved => 0,
        ChangeDecision::Reopened => 1,
        ChangeDecision::Deferred => 2,
        ChangeDecision::Dropped => 3,
    }
}

/// Rewrite legacy `checks` pins (`checks`, `pins.checks`, `status.accepted.checks`),
/// legacy `pins.evidence` (`EvidencePin`), `supersedes`, and `pointer` references in a record value.
/// Returns `true` if any field changed.
fn rewrite_references_in_value(
    val: &mut Value,
    path_map: &BTreeMap<String, (String, String)>,
    key_map: &BTreeMap<(String, String), (String, String)>,
    digest_map: &BTreeMap<String, String>,
) -> bool {
    let mut changed = false;

    // 0. `supersedes` digest reference (e.g. `change_state` chain)
    if let Some(old_sup) = val
        .get("supersedes")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        if let Some(new_sup) = digest_map.get(&old_sup) {
            if *new_sup != old_sup {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("supersedes".to_string(), Value::String(new_sup.clone()));
                    changed = true;
                }
            }
        }
    }

    // 1. Finding `pointer` object (`path`, `digest`, `pointer` JSON pointer)
    if let Some(ptr) = val.get_mut("pointer").and_then(Value::as_object_mut) {
        if let Some(old_path) = ptr.get("path").and_then(Value::as_str).map(str::to_string) {
            if let Some((new_path, new_dig)) = path_map.get(&old_path) {
                if *new_path != old_path {
                    ptr.insert("path".to_string(), Value::String(new_path.clone()));
                    changed = true;
                }
                if ptr.get("digest").and_then(Value::as_str) != Some(new_dig.as_str()) {
                    ptr.insert("digest".to_string(), Value::String(new_dig.clone()));
                    changed = true;
                }
            }
        }
        if let Some(old_dig) = ptr
            .get("digest")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            if let Some(new_dig) = digest_map.get(&old_dig) {
                if *new_dig != old_dig {
                    ptr.insert("digest".to_string(), Value::String(new_dig.clone()));
                    changed = true;
                }
            }
        }
        if let Some(jp) = ptr
            .get("pointer")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            if jp == "/verdict" || jp.starts_with("/verdict/") {
                let updated = jp.replacen("/verdict", "/verification", 1);
                ptr.insert("pointer".to_string(), Value::String(updated));
                changed = true;
            }
        }
    }

    // 2. Top-level `checks`, `pins.checks`, `status.accepted.checks`, and legacy `pins.evidence` (`EvidencePin`)
    if let Some(checks) = val.get_mut("checks").and_then(Value::as_array_mut) {
        if rewrite_checks_array(checks, path_map, digest_map) {
            changed = true;
        }
    }
    if let Some(pins) = val.get_mut("pins").and_then(Value::as_object_mut) {
        if let Some(checks) = pins.get_mut("checks").and_then(Value::as_array_mut) {
            if rewrite_checks_array(checks, path_map, digest_map) {
                changed = true;
            }
        }
        if let Some(ev_pins) = pins.get_mut("evidence").and_then(Value::as_array_mut) {
            for item in ev_pins {
                if let Some(eobj) = item.as_object_mut() {
                    if let (Some(old_key), Some(cur_dig)) = (
                        eobj.get("key").and_then(Value::as_str).map(str::to_string),
                        eobj.get("digest")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    ) {
                        let cur_hex = cur_dig.strip_prefix("sha256:").unwrap_or(cur_dig.as_str());
                        let cur_dig8 = &cur_hex[..8.min(cur_hex.len())];
                        let mapped = key_map
                            .get(&(old_key.clone(), cur_dig.clone()))
                            .or_else(|| key_map.get(&(old_key.clone(), cur_dig8.to_string())));
                        if let Some((new_key, new_dig)) = mapped {
                            if *new_key != old_key {
                                eobj.insert("key".to_string(), Value::String(new_key.clone()));
                                changed = true;
                            }
                            let new_hex =
                                new_dig.strip_prefix("sha256:").unwrap_or(new_dig.as_str());
                            let short_dig = &new_hex[..8.min(new_hex.len())];
                            let target_dig = if cur_dig.starts_with("sha256:") {
                                new_dig.as_str()
                            } else {
                                short_dig
                            };
                            if cur_dig != target_dig {
                                eobj.insert(
                                    "digest".to_string(),
                                    Value::String(target_dig.to_string()),
                                );
                                changed = true;
                            }
                        }
                    }
                    if let Some(old_dig) = eobj
                        .get("digest")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                    {
                        if let Some(new_dig) = digest_map.get(&old_dig) {
                            if *new_dig != old_dig {
                                eobj.insert("digest".to_string(), Value::String(new_dig.clone()));
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(accepted) = val
        .get_mut("status")
        .and_then(Value::as_object_mut)
        .and_then(|s| s.get_mut("accepted"))
        .and_then(Value::as_object_mut)
    {
        if let Some(checks) = accepted.get_mut("checks").and_then(Value::as_array_mut) {
            if rewrite_checks_array(checks, path_map, digest_map) {
                changed = true;
            }
        }
    }

    changed
}

fn rewrite_checks_array(
    checks: &mut [Value],
    path_map: &BTreeMap<String, (String, String)>,
    digest_map: &BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    for item in checks {
        if let Some(cobj) = item.as_object_mut() {
            if let Some(v) = cobj.remove("verdict") {
                cobj.entry("verification".to_string()).or_insert(v);
                changed = true;
            }
            if let Some(old_path) = cobj.get("path").and_then(Value::as_str).map(str::to_string) {
                if let Some((new_path, new_dig)) = path_map.get(&old_path) {
                    if *new_path != old_path {
                        cobj.insert("path".to_string(), Value::String(new_path.clone()));
                        changed = true;
                    }
                    if cobj.get("digest").and_then(Value::as_str) != Some(new_dig.as_str()) {
                        cobj.insert("digest".to_string(), Value::String(new_dig.clone()));
                        changed = true;
                    }
                }
            }
            if let Some(old_dig) = cobj
                .get("digest")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                if let Some(new_dig) = digest_map.get(&old_dig) {
                    if *new_dig != old_dig {
                        cobj.insert("digest".to_string(), Value::String(new_dig.clone()));
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

fn extract_filename_key(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let (key, suffix) = stem.rsplit_once('_')?;
    (suffix.len() == 8 && suffix.chars().all(|c| c.is_ascii_hexdigit()) && !key.is_empty())
        .then(|| key.to_string())
}

/// The path the record planned at `rel` ends the run at, after the renames that followed (Steps 3 and 4).
fn final_rel<'a>(path_map: &'a BTreeMap<String, (String, String)>, mut rel: &'a str) -> &'a str {
    for _ in 0..path_map.len() {
        match path_map.get(rel) {
            Some((next, _)) if next != rel => rel = next,
            _ => break,
        }
    }
    rel
}

// ============================================================================
// Low-Level Deterministic & FS/Git Utilities
// ============================================================================

fn verify_jcs_digest(val: &Value) -> Result<(), String> {
    let recorded = val
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing `digest` field".to_string())?;
    let expected = record_jcs_digest(val).map_err(|e| format!("cannot canonicalize JSON: {e}"))?;
    if recorded != expected {
        return Err(format!(
            "digest mismatch: recorded `{recorded}`, expected `{expected}`"
        ));
    }
    Ok(())
}

fn seal_value_digest(val: &mut Value) -> Result<String, CliError> {
    if let Some(obj) = val.as_object_mut() {
        obj.remove("digest");
    }
    let digest = record_jcs_digest(val).map_err(|e| {
        refused(
            "MIGRATION_INVALID",
            format!("cannot compute JCS digest: {e}"),
        )
    })?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("digest".to_string(), Value::String(digest.clone()));
    }
    Ok(digest)
}

fn pretty_json_bytes(val: &Value) -> Result<Vec<u8>, CliError> {
    let mut s = serde_json::to_string_pretty(val).map_err(|e| {
        refused(
            "MIGRATION_INVALID",
            format!("cannot format JSON record: {e}"),
        )
    })?;
    s.push('\n');
    Ok(s.into_bytes())
}

fn sha256_prefixed(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("sha256:{:x}", h.finalize())
}

fn sha256_value(val: &Value) -> String {
    let bytes = canonicalize_value(val).unwrap_or_default();
    sha256_prefixed(bytes.as_bytes())
}

fn sha256_file(path: &Path) -> Result<Option<String>, CliError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(sha256_prefixed(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(refused(
            "PLAN_STALE",
            format!("cannot read `{}`: {e}", path.display()),
        )
        .reason("JOURNAL_MISMATCH")),
    }
}

fn fingerprint_sqlite_rows(rows: &[StoredRow]) -> Vec<SqliteRowFingerprint> {
    rows.iter()
        .map(|r| SqliteRowFingerprint {
            kind: r.kind.clone(),
            id: r.id.clone(),
            digest: r.digest.clone(),
            body_sha256: sha256_value(&r.body),
        })
        .collect()
}

fn extract_filename_digest8(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let suffix = stem.rsplit('_').next()?;
    (suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit())).then(|| suffix.to_string())
}

/// Derive a deterministic 26-char Crockford Base32 ULID-shaped ID from a seed string.
fn deterministic_ulid_from_seed(seed: &str) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut h = Sha256::new();
    h.update(seed.as_bytes());
    let digest = h.finalize();
    let mut out = String::with_capacity(26);
    for i in 0..26 {
        let idx = usize::from(digest[i % 32] & 0x1F);
        out.push(char::from(ALPHABET[idx]));
    }
    out
}

fn collect_json_files(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    Ok(collect_all_files(dir)?
        .into_iter()
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect())
}

fn collect_all_files(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    walk_files(dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CliError> {
    let entries = fs::read_dir(dir).map_err(|e| {
        crate::read_cause::repo_error(format!(
            "cannot inspect `{}` for 0.58b format migration: {e}",
            dir.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot read directory entry under `{}`: {e}",
                dir.display()
            ))
        })?;
        let path = entry.path();
        let ft = entry.file_type().map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot inspect file type of `{}`: {e}",
                path.display()
            ))
        })?;
        if ft.is_dir() {
            let name = entry.file_name();
            if name == "_staging" || name == "_staging_divergence" {
                continue;
            }
            walk_files(&path, out)?;
        } else if ft.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Remove scratch files (`plan.json`, `tmp/`) once a 0.58b migration reaches `JournalState::Complete`.
fn cleanup_completed_migrate_scratch(repo: &Path) {
    let plan_path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    if plan_path.exists() {
        let _ = fs::remove_file(&plan_path);
    }
    let tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

fn rel_slash(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn in_git_work_tree(repo: &Path) -> bool {
    GitCall::new(repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .run()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true")
}

fn git_head_sha(repo: &Path) -> Option<String> {
    let out = GitCall::new(repo).args(["rev-parse", "HEAD"]).run().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn git_canon_tree_sha(repo: &Path) -> Option<String> {
    let out = GitCall::new(repo)
        .args(["rev-parse", "HEAD:.canon"])
        .run()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn is_git_tracked(repo: &Path, path: &Path) -> bool {
    if !in_git_work_tree(repo) {
        return true;
    }
    let rel = rel_slash(repo, path);
    GitCall::new(repo)
        .args(["ls-files", "--error-unmatch", "--", &rel])
        .run()
        .is_ok()
}

fn is_git_ignored(repo: &Path, path: &Path) -> bool {
    if !in_git_work_tree(repo) {
        return false;
    }
    let rel = rel_slash(repo, path);
    GitCall::new(repo)
        .args(["check-ignore", "-q", "--", &rel])
        .run()
        .is_ok()
}

/// Of the repo-relative `rels`, those git ignores in the repository the records are committed to: the remote records
/// copy in remote mode (the product repository ignores all of `.canon/` there), else the work tree. Outside git
/// nothing is ignored.
fn ignored_record_paths<'a>(
    repo: &Path,
    rels: impl Iterator<Item = &'a str>,
) -> Result<BTreeSet<String>, CliError> {
    let copy = remote_copy_root(repo);
    if copy.is_none() && !in_git_work_tree(repo) {
        return Ok(BTreeSet::new());
    }
    // A path in the copy starts below `.canon/`: the prefix comes off the question and goes back on the answer.
    let prefix = if copy.is_some() { ".canon/" } else { "" };
    let mut input = Vec::new();
    for rel in rels {
        input.extend_from_slice(rel.strip_prefix(prefix).unwrap_or(rel).as_bytes());
        input.push(0);
    }
    let asked = GitCall::new(copy.as_deref().unwrap_or(repo))
        .args(["check-ignore", "-z", "--stdin"])
        .stdin(&input)
        .tree_listing()
        .run();
    match asked {
        Ok(out) => Ok(out
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| format!("{prefix}{}", String::from_utf8_lossy(path)))
            .collect()),
        // Exit 1: git ignores none of them.
        Err(GitError::Exit { code: Some(1), .. }) => Ok(BTreeSet::new()),
        Err(e) => Err(refused(
            "MIGRATION_INVALID",
            format!("cannot ask git which migrated files it ignores: {e}"),
        )),
    }
}

fn git_tree_paths_under_canon(repo: &Path, commit: &str) -> BTreeSet<String> {
    let Ok(out) = GitCall::new(repo)
        .args(["ls-tree", "-r", "--name-only", commit, "--", ".canon"])
        .run()
    else {
        return BTreeSet::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Stage one file for two-phase batch write under `.canon/migrate/tmp/` (excluded by Set 1 so
/// a crash before rename never leaves untracked `.tmp` files inside `.canon/ledger/` or `.canon/archive/`).
fn write_staged_tmp(
    repo: &Path,
    path: &Path,
    idx: usize,
    bytes: &[u8],
    dirs_to_sync: &mut BTreeSet<PathBuf>,
) -> std::io::Result<PathBuf> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    if !dirs_to_sync.contains(dir) {
        let mut cursor = dir;
        loop {
            dirs_to_sync.insert(cursor.to_path_buf());
            if cursor.exists() {
                break;
            }
            match cursor.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => cursor = parent,
                _ => break,
            }
        }
        fs::create_dir_all(dir)?;
    }
    let tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    fs::create_dir_all(&tmp_dir)?;
    let tmp_path = tmp_dir.join(format!("stage-{}-{idx}.tmp", std::process::id()));
    fs::write(&tmp_path, bytes)?;
    Ok(tmp_path)
}

/// Durably flush every staged `.tmp` file via per-file `sync_all()` before renaming into place
/// (two-phase batch durability — never relies on async `sync(1)`).
fn flush_staged_data(staged: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
    if staged.len() <= 64 || workers == 1 {
        for (tmp, _) in staged {
            let f = fs::OpenOptions::new().write(true).open(tmp)?;
            f.sync_all()?;
        }
        return Ok(());
    }
    let chunk_size = staged.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in staged.chunks(chunk_size) {
            handles.push(scope.spawn(move || -> std::io::Result<()> {
                for (tmp, _) in chunk {
                    let f = fs::OpenOptions::new().write(true).open(tmp)?;
                    f.sync_all()?;
                }
                Ok(())
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => return Err(e),
                Err(_) => {
                    return Err(std::io::Error::other(
                        "staged file sync worker thread panicked",
                    ));
                }
            }
        }
        Ok(())
    })
}

fn sync_parent_dir(path: &Path) {
    if let Some(parent) = path.parent() {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}
