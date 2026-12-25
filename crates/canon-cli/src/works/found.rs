//! The refusal of a work that is not there.

use super::find::{self, Found};
use super::place::Place;
use crate::cli_error::{refused, CliError};

fn none(argument: &str, given: &str, why: &str) -> CliError {
    refused("WORK_NOT_FOUND", format!("no work `{given}`{why}"))
        .field(argument)
        .hint(atip::Hint::text(
            "`canon works list` shows the works; pass one of those ids",
        ))
}

/// The work that `argument` of the call names as `given`, in any repository the caller may read.
pub(crate) fn readable(place: &Place, argument: &str, given: &str) -> Result<Found, CliError> {
    find::anywhere(place, given)?.ok_or_else(|| none(argument, given, ""))
}

/// The work that `argument` of the call names as `given`, in this repository, where its events are recorded.
pub(crate) fn here(place: &Place, argument: &str, given: &str) -> Result<Found, CliError> {
    if let Some(found) = find::here(place, given)? {
        return Ok(found);
    }
    let elsewhere = find::anywhere(place, given)?;
    Err(elsewhere.map_or_else(
        || none(argument, given, ""),
        |found| {
            none(
                argument,
                given,
                &format!(
                    " in {}: it was opened in {}, and its events are recorded there",
                    place.here, found.repository
                ),
            )
        },
    ))
}
