//! `canon migrate --restore-progress`: the pre-migration progress rows put back.

use canon_model::paths;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::RowRekey;
use canon_store::tier::StoredRow;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

use super::digests::sha256_value;
use super::journal::SqliteRowFingerprint;
use super::Migrate058bReport;
use crate::cli_error::refused;
use crate::cli_error::CliErrorExt as _;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProgressRestoreManifest {
    pub(crate) plan_digest: String,
    pub(crate) before_rows: Vec<SqliteRowFingerprint>,
    pub(crate) after_rows: Vec<SqliteRowFingerprint>,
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
