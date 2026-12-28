//! The crash-safe migration journal: its types, reading and writing it, and reconciling the three file sets.

use canon_model::paths;
use canon_store::atomic::write_atomic;
use canon_store::git::GitCall;
use canon_store::sqlite_tier::SqliteTier;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::digests::fingerprint_sqlite_rows;
use super::digests::sha256_file;
use super::git_state::git_canon_tree_sha;
use super::git_state::git_head_sha;
use super::git_state::in_git_work_tree;
use crate::cli_error::refused;
use crate::cli_error::CliError;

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
    pub files: Vec<JournalFileIntent>,
    pub sqlite_before_rows: Vec<SqliteRowFingerprint>,
    pub sqlite_after_rows: Vec<SqliteRowFingerprint>,
    /// Map of `rel_path` -> relative backup path under `.canon/migrate/before/` for rollback.
    #[serde(default)]
    pub backup_map: BTreeMap<String, String>,
    /// The paths under `.canon/` with uncommitted changes when the layout stage began: a merge that is not committed yet is one.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub uncommitted: BTreeSet<String>,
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

pub(crate) fn write_journal(repo: &Path, journal: &MigrateJournal) -> Result<(), CliError> {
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
pub(crate) fn reconcile_three_sets(repo: &Path, journal: &MigrateJournal) -> Result<(), CliError> {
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
    if in_git_work_tree(repo) {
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
            for path in changed_under_canon(repo)? {
                let path = path.as_str();
                if is_excluded_control_path(path)
                    || owned.contains(path)
                    || is_unfinished_write(&owned, path)
                    || journal.uncommitted.contains(path)
                {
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

/// The paths under `.canon/` that git reports as changed, staged or untracked. A move counts as both of its paths.
pub(crate) fn changed_under_canon(repo: &Path) -> Result<Vec<String>, CliError> {
    let out = GitCall::new(repo)
        .args([
            "status",
            "--porcelain=v1",
            "--no-renames",
            "-uall",
            "--",
            ".canon",
        ])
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
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.get(3..))
        .map(|path| path.trim().trim_matches('"').to_string())
        .filter(|path| !path.is_empty())
        .collect())
}

/// Whether `rel_path` is what a write of an owned file left when it was killed.
fn is_unfinished_write(owned: &BTreeSet<&str>, rel_path: &str) -> bool {
    canon_store::atomic::finished_name(rel_path).is_some_and(|finished| owned.contains(finished))
}

/// Remove what killed writes left of the files `journal` owns: a run that is finished or taken back leaves none.
pub(crate) fn remove_unfinished_writes(
    repo: &Path,
    journal: &MigrateJournal,
) -> Result<(), CliError> {
    let owned: BTreeSet<&str> = journal.files.iter().map(|f| f.rel_path.as_str()).collect();
    let folders: BTreeSet<&Path> = owned
        .iter()
        .filter_map(|path| Path::new(path).parent())
        .collect();
    let failed = |path: &Path, e: std::io::Error| {
        refused(
            "WRITE_FAILED",
            format!("cannot clear `{}`: {e}", path.display()),
        )
    };
    for folder in folders {
        let entries = match fs::read_dir(repo.join(folder)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(failed(folder, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| failed(folder, e))?;
            let below = folder.join(entry.file_name());
            let below = below.to_string_lossy().replace('\\', "/");
            if is_unfinished_write(&owned, &below) {
                let path = entry.path();
                fs::remove_file(&path).map_err(|e| failed(&path, e))?;
            }
        }
    }
    Ok(())
}

pub(crate) fn is_excluded_control_path(rel_path: &str) -> bool {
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
