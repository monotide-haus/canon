//! Stage 5: the upgrade of the `.canon/progress.db` rows.

use canon_model::paths;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::RowRekey;
use std::path::Path;

use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::migrate_058b::digests::seal_value_digest;
use crate::migrate_058b::digests::sha256_value;
use crate::migrate_058b::journal::SqliteRowFingerprint;
use crate::migrate_058b::unmigrated::row_needs_upgrade;
use crate::migrate_058b::upgrade::parse_record_kind;
use crate::migrate_058b::upgrade::upgrade_record_value;

pub(crate) type ProgressRows = (
    Vec<RowRekey>,
    Vec<SqliteRowFingerprint>,
    Vec<SqliteRowFingerprint>,
);

/// The rows of `.canon/progress.db` to re-key, with their fingerprints before and after.
pub(crate) fn upgrade_progress_rows(repo: &Path) -> Result<ProgressRows, CliError> {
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

    Ok((sqlite_rekeys, sqlite_before_rows, sqlite_after_rows))
}
