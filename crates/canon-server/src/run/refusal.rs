//! The refusals the server gives itself.

use super::{log_problem, Repository, StoreError};
use crate::errors::error;

/// What to do about a write the git host did not confirm.
pub(crate) const AGAIN: &str =
    "run the same command again: a record that did arrive is not written twice";

/// What a client is told of a [`StoreError`]; the details stay in the log.
pub(crate) fn store_refusal(problem: &StoreError) -> atip::Error {
    log_problem("the repository cannot be used", problem);
    match problem {
        StoreError::NotFound => error("REPOSITORY_NOT_FOUND", "the server has no such repository"),
        StoreError::Invalid { what, .. } => {
            error("INPUT_INVALID", format!("{what} is not valid")).field("")
        }
        StoreError::Exists => error("INTERNAL", "the repository is there already"),
        StoreError::Unavailable(_) => error(
            "UPSTREAM_UNAVAILABLE",
            "the server cannot use the repository now; nothing was written",
        )
        .retry_after(5),
        StoreError::Awaited => error(
            "UPSTREAM_UNAVAILABLE",
            "the server is fetching the records of this repository from the git host and ran nothing",
        )
        .reason("RECORDS_FETCHING")
        .hint(atip::Hint::text(AGAIN))
        .retry_after(5),
        StoreError::FetchFailed => error(
            "UPSTREAM_UNAVAILABLE",
            "the server could not fetch the records of this repository from the git host and ran nothing; it tries again by itself",
        )
        .reason("RECORDS_FETCH_FAILED")
        .hint(atip::Hint::text(AGAIN))
        .retry_after(30),
        StoreError::Host(_) => error(
            "UPSTREAM_UNAVAILABLE",
            "the git host that keeps the records did not take this one; nothing was written",
        )
        .hint(atip::Hint::text(AGAIN))
        .retry_after(5),
        StoreError::Unconfirmed(_) => error(
            "WRITE_CONFIRMATION_TIMEOUT",
            "the git host did not say whether it took this record",
        )
        .hint(atip::Hint::text(AGAIN))
        .retry_after(5),
    }
}

/// The refusal of a call that needs a commit of a repository without code.
pub(crate) fn no_code(repository: &Repository) -> atip::Error {
    error(
        "COMMIT_NOT_FOUND",
        format!("{repository} has no code on this server, so it has no commit to name; nothing was recorded"),
    )
    .hint(atip::Hint::text(
        "record it in the repository that has the code; this one holds works",
    ))
}

pub(crate) fn denied(message: impl Into<String>) -> atip::Error {
    error("OWNER_DENIED", message).reason("NOT_ALLOWED")
}

pub(crate) fn invalid(name: &str, message: impl Into<String>) -> atip::Error {
    error("INPUT_INVALID", message)
        .reason("INVALID_VALUE")
        .field(format!("/{name}"))
}
