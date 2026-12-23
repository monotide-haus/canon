//! The refusal of the progress database's pre-0.51 name (0.51 F9).
//!
//! Every path that would open the progress database (the store's `task`, `handoff` and `run` reads and writes, the
//! search and trace inputs, the report's roots, the write check and `init --check`) asks
//! [`canon_store::storage::require_current_progress_db`] first. A work tree that still holds only the old name is refused
//! with `STORAGE_MIGRATION_REQUIRED` (`canon migrate` moves the file); one that holds both names with
//! `STORAGE_FILE_CONFLICT` (the user keeps one). Nothing is opened, created or written. A command that reads only ledger
//! kinds never asks, so it is never refused.

use canon_store::storage::{ProgressDbRefusal, ProgressDbState, LEGACY_PROGRESS_DB, PROGRESS_DB};

use crate::cli_error::CliError;

/// The refusal for `refusal`: `STORAGE_MIGRATION_REQUIRED` with the old name received, the new one expected and `migrate`
/// as the hint's operation; or `STORAGE_FILE_CONFLICT` naming both.
pub fn refusal(refusal: &ProgressDbRefusal) -> CliError {
    let message = canon_store::tier::progress_renamed_text(refusal);
    match refusal.state {
        ProgressDbState::Both => crate::cli_error::refused("STORAGE_FILE_CONFLICT", message).received(LEGACY_PROGRESS_DB).expected([PROGRESS_DB]).hint(atip::Hint::text(format!(
            "keep one of the two: move the other out of `.canon/` (for example to `{LEGACY_PROGRESS_DB}.set-aside`), then run `canon migrate`; `{PROGRESS_DB}` is the file canon 0.51 writes, and `{LEGACY_PROGRESS_DB}` is the one canon 0.50 or earlier wrote"
        ))),
        _ => crate::cli_error::refused("STORAGE_MIGRATION_REQUIRED", message).received(LEGACY_PROGRESS_DB).expected([PROGRESS_DB]).hint(
            atip::Hint::operation("migrate", serde_json::Map::new()).with_text(format!(
                "run `canon migrate` to preview the move of `{LEGACY_PROGRESS_DB}` to `{PROGRESS_DB}`, then `canon migrate --commit --plan-digest <digest>`; every work folder of the repository runs it once, and the changed `.gitignore` is committed after all of them did"
            )),
        ),
    }
}

/// `Err` with the [`refusal`] when the work tree at `repo` holds the old name.
pub fn require_current(repo: &std::path::Path) -> Result<(), CliError> {
    canon_store::storage::require_current_progress_db(repo).map_err(|found| refusal(&found))
}

/// The refusal a command gives instead of `error` when it met the old name on its way: the error a site built from the
/// store's refusal (a read error, an index failure, a write failure) is replaced by the one refusal every path gives.
pub fn outranks(error: &CliError) -> Option<CliError> {
    let found = canon_store::storage::refused_progress_db()?;
    (!matches!(
        error.code(),
        "STORAGE_MIGRATION_REQUIRED" | "STORAGE_FILE_CONFLICT"
    ))
    .then(|| refusal(&found))
}
