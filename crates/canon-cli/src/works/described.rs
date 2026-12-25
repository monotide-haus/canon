//! The refusal of a call on a work that was brought in and that nobody described.

use super::find::Found;
use crate::cli_error::{refused, CliError};

/// Refuses to give on or to end a work that was brought in before somebody says what it is about and delivers.
pub(crate) fn require_described(found: &Found) -> Result<(), CliError> {
    if !found.work.is_undescribed() {
        return Ok(());
    }
    let id = &found.id;
    let target = match found.work.for_repositories() {
        Some([]) => "directive:<id>",
        _ => "<item>",
    };
    Err(refused(
        "WORK_DESCRIPTION_REQUIRED",
        format!("the work {id} came from another tool, and nothing says what it is about and delivers"),
    )
    .hint(atip::Hint::text(format!(
        "`canon works describe {id} {target}` says it and compares the work with the others; then run this again"
    ))))
}
