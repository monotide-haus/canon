//! `canon migrate --abort` (rollback from the journal) and `--prune-backup`.

use canon_model::paths;
use canon_store::atomic::sync_dir;
use canon_store::atomic::write_atomic;
use canon_store::git::GitCall;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::RowRekey;
use canon_store::tier::StoredRow;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::digests::sha256_file;
use super::files::sync_parent_dir;
use super::journal::read_journal;
use super::journal::reconcile_three_sets;
use super::journal::remove_unfinished_writes;
use super::journal::JournalState;
use super::journal::MigrateJournal;
use super::Migrate058bReport;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::cli_error::CliErrorExt as _;

/// Execute `canon migrate --abort` (F3): reconciles three sets,
/// restores all backed-up owned files and SQLite rows, deletes created owned files,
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

    if let Err(e) = reconcile_three_sets(repo, &journal) {
        return e.emit("canon migrate", json);
    }

    if let Err(e) =
        remove_unfinished_writes(repo, &journal).and_then(|()| rollback_journal(repo, &journal))
    {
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

pub(crate) fn rollback_journal(repo: &Path, journal: &MigrateJournal) -> Result<(), CliError> {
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
