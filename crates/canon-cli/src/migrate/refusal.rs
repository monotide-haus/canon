//! The refusals `canon migrate` and `canon migrate-revert` share.

use crate::cli_error::CliError;

/// A refusal of the plan or its preview, made before anything was changed: `MIGRATION_DENIED` when the system refused a call on a file the
/// plan reads, `MIGRATION_UNAVAILABLE` when it failed one in a way a repeat can pass, `MIGRATION_INVALID` otherwise, with `invalid_hint`.
pub(crate) fn preview_refusal(message: String, invalid_hint: &str) -> CliError {
    let code = crate::read_cause::migration_code_of_text(&message);
    let hint = match code {
        "MIGRATION_DENIED" => {
            "check that the repository's ledger and the system temp directory are readable and writable by this user, then run `canon migrate` again; nothing was changed"
        }
        "MIGRATION_UNAVAILABLE" => {
            "the system failed a call on the files the plan reads in a way a repeat can pass: wait a moment, then run `canon migrate` again; nothing was changed"
        }
        _ => invalid_hint,
    };
    crate::cli_error::refused(code, message).hint(atip::Hint::text(hint))
}

/// `canon migrate` stopped after it had begun changing the repo: `MIGRATION_INCOMPLETE`, whose `reason` says where it stopped (`STOPPED` while
/// moving, `INDEX` while rebuilding the scenario index, `PINS` while pinning the reviews). What it changed stays changed, and `meta.next` leads
/// with the read of what it did.
pub(crate) fn stopped(reason: &'static str, message: impl Into<String>, hint: &str) -> CliError {
    crate::incomplete::read_status(
        "read what `canon migrate` changed before it stopped (what changed stays changed; the originals are in .canon/migrate-backup/)",
    );
    crate::cli_error::failed("MIGRATION_INCOMPLETE", message)
        .reason(reason)
        .hint(atip::Hint::text(hint))
}
