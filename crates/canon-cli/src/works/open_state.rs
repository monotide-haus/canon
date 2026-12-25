//! The refusal of a call on a work that is no longer open.

use canon_model::work_event::WorkState;

use super::find::Found;
use crate::cli_error::{refused, CliError};

pub(crate) fn require_open(found: &Found) -> Result<(), CliError> {
    if found.state() == WorkState::Open {
        return Ok(());
    }
    let state = found.state().as_str();
    let why = match found.work.end().and_then(|end| end.reason) {
        Some(reason) => format!("{state}: {reason}"),
        None => state.to_string(),
    };
    Err(refused(
        "WORK_STATE_CONFLICT",
        format!("the work {} is {why}", found.id),
    )
    .hint(atip::Hint::text(format!(
        "`canon works get {}` shows what came of it; to go on, open a new work on its items",
        found.id
    ))))
}
