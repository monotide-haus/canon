//! Executing a plan under the journal, and verifying the repository afterwards.

use canon_model::paths;
use canon_model::ChangeId;
use canon_store::atomic::sync_dir;
use canon_store::atomic::write_atomic;
use canon_store::sqlite_tier::SqliteTier;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::abort::rollback_journal;
use super::approval_state::compute_post_migration_approval_state;
use super::digests::fingerprint_sqlite_rows;
use super::digests::sha256_file;
use super::digests::sha256_prefixed;
use super::digests::verify_jcs_digest;
use super::files::cleanup_completed_migrate_scratch;
use super::files::flush_staged_data;
use super::files::write_staged_tmp;
use super::git_state::git_canon_tree_sha;
use super::git_state::git_head_sha;
use super::git_state::git_tree_paths_under_canon;
use super::git_state::in_git_work_tree;
use super::journal::changed_under_canon;
use super::journal::write_journal;
use super::journal::FileIntentState;
use super::journal::FileOpKind;
use super::journal::JournalFileIntent;
use super::journal::JournalState;
use super::journal::MigrateJournal;
use super::plan::save_persisted_plan;
use super::plan::Plan058b;
use super::restore_progress::ProgressRestoreManifest;
use super::upgrade::parse_record_kind;
use super::Migrate058bReport;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::migrate_layout;
use crate::safety;

/// Execute the 0.58b plan under the crash-safe journal with pre/post verification and automatic
/// rollback on post-migration equivalence mismatch (`APPROVAL_STATE_CHANGED`).
pub(crate) fn execute_plan(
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
        // a server puts its folder back from the records' own history
        let served = crate::served::served();
        let uncommitted: BTreeSet<String> =
            if plan.layout.is_some() && !served && in_git_work_tree(repo) {
                changed_under_canon(repo)?.into_iter().collect()
            } else {
                BTreeSet::new()
            };
        // what git cannot give back is copied first
        let in_git = |rel: &str| {
            served || (baseline_canon_tracked.contains(rel) && !uncommitted.contains(rel))
        };
        let mut intents = Vec::new();
        let mut backup_map = BTreeMap::new();
        for w in &plan.writes {
            let full = repo.join(&w.rel_path);
            let before_sha = sha256_file(&full)?;
            if before_sha.is_some() && !in_git(&w.rel_path) {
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
            if before_sha.is_some() && !in_git(r) {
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
            files: intents,
            sqlite_before_rows: plan.sqlite_before_rows.clone(),
            sqlite_after_rows: plan.sqlite_after_rows.clone(),
            backup_map,
            uncommitted,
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
            JournalState::SqliteWritten | JournalState::Complete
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

    journal.state = JournalState::Complete;
    write_journal(repo, &journal)?;
    cleanup_completed_migrate_scratch(repo);

    Ok(Migrate058bReport {
        format: Some(plan.format().to_string()),
        plan_digest: Some(plan.plan_digest.clone()),
        changed: Some(true),
        effects: if plan.layout.is_some() {
            plan.summary_effects
                .iter()
                .map(safety::effect_line)
                .collect()
        } else {
            Vec::new()
        },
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
    if let Some(before) = &plan.layout {
        return if migrate_layout::fingerprint(repo)? == *before {
            Ok(())
        } else {
            Err(refused(
                "MIGRATION_INVALID",
                "the records after the move are not the records before it; everything was put back",
            )
            .reason("FIXITY_FAILED"))
        };
    }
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
                canon_model::envelope_check::validate_record(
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
