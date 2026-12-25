//! What of an argument needs no repository, where its option has another meaning in another command and so no declared domain.

use super::open::{answer_kind, deliverable};
use crate::cli::works::WorkCloseArgs;
use crate::cli_error::{refused, CliError};

fn malformed(field: &str, message: String, hint: &str) -> CliError {
    refused("INPUT_INVALID", message)
        .field(field)
        .hint(atip::Hint::text(hint))
}

fn is_work(text: &str) -> bool {
    (1..=128).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~:@-".contains(&b))
}

/// `--answer`: `<answer>:<work>`.
pub(crate) fn check_answers(given: &[String]) -> Result<(), CliError> {
    let is_answer = |given: &&String| {
        given
            .split_once(':')
            .is_some_and(|(kind, work)| answer_kind(kind).is_some() && is_work(work))
    };
    match given.iter().find(|given| !is_answer(given)) {
        None => Ok(()),
        Some(given) => Err(malformed(
            "/answer",
            format!("`{given}` is no answer to a work"),
            "write `join`, `use`, `rest`, `split` or `separately`, a colon and the id of the work: `--answer join:5ad569a6`",
        )),
    }
}

/// `--result`: `<row>=<place>`.
fn check_results(given: &[String]) -> Result<(), CliError> {
    let is_result = |given: &&String| {
        given.split_once('=').is_some_and(|(row, place)| {
            deliverable(row).is_some()
                && !place.trim().is_empty()
                && !place.chars().any(char::is_control)
        })
    };
    match given.iter().find(|given| !is_result(given)) {
        None => Ok(()),
        Some(given) => Err(malformed(
            "/result",
            format!("`{given}` is no result of a deliverable"),
            "write the deliverable, an equals sign and the place: `--result code=3f2a91bc`; `canon works get <work>` shows what it delivers",
        )),
    }
}

pub(crate) fn check_close(args: &WorkCloseArgs) -> Result<(), CliError> {
    crate::authors::check_arguments(
        args.author.actor.as_deref(),
        args.author.session_id.as_ref(),
    )?;
    check_results(&args.result)
}
