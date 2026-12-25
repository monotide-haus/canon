//! What of an argument needs no repository, where its option has another meaning in another command and so no declared domain.

use super::open::answer_kind;
use crate::cli_error::{refused, CliError};

/// `error` about the argument `field`. A pointer names what is in the call, so an argument the call lacks is named by the hint alone.
pub(crate) fn at(error: CliError, field: &str) -> CliError {
    let name = field.trim_start_matches('/');
    if crate::call::get().is_some_and(|call| call.carried.contains_key(name)) {
        error.field(field)
    } else {
        error
    }
}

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
