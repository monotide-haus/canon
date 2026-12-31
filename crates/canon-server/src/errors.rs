//! The codes the server answers itself, before or instead of a run of the binary. canon's own codes come from its
//! operation list; a code of both has canon's meaning.

use atip::{CodeInfo, Condition, ReasonInfo};

const AUTHENTICATION_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "EXPIRED",
        meaning: "the identity token is past its `exp`",
        fix: "Sign on again, or ask for a new identity token.",
    },
    ReasonInfo {
        reason: "INVALID",
        meaning: "the token is not one of this server's, or its signature, issuer or audience does not verify",
        fix: "Send a token this server takes.",
    },
    ReasonInfo {
        reason: "MISSING",
        meaning: "the request has no credential",
        fix: "Send the token as `Authorization: Bearer`.",
    },
];

const OWNER_REASONS: &[ReasonInfo] = &[ReasonInfo {
    reason: "NOT_ALLOWED",
    meaning: "the caller is not allowed that repository or that operation",
    fix: "Ask the server's operator for a token that is.",
}];

const UPSTREAM_REASONS: &[ReasonInfo] = &[
    ReasonInfo {
        reason: "MOVING_IN",
        meaning: "the repository is closed while its records are brought in: nothing is read or written",
        fix: "Wait until the operator opens it, then try again.",
    },
    ReasonInfo {
        reason: "RECORDS_FETCHING",
        meaning: "the server is fetching the records of the repository from the git host: nothing is read or written until all of them are there",
        fix: "Wait, then try again.",
    },
    ReasonInfo {
        reason: "RECORDS_FETCH_FAILED",
        meaning: "the server could not fetch the records of the repository from the git host and tries again by itself: nothing is read or written",
        fix: "Try again later; the server's log has the cause.",
    },
];

/// Every code the server answers itself, sorted by code.
pub const CODES: &[CodeInfo] = &[
    CodeInfo::of(
        "ACTOR_DENIED",
        Condition::Denied,
        "the call would record a person's own answer, which an agent only relays or gives under delegation; nothing was written",
        "Ask the person, and only on their explicit answer repeat the call with `--relayed-via <the question tool>`, `--relay-ref <where they answered>` and their name as `--approver`; a brief they can also approve on the server's web page. A signed approval is not taken here.",
        &[],
    ),
    CodeInfo::core(
        "AUTHENTICATION_REQUIRED",
        "the request's credential is missing or does not verify (HTTP 401); nothing was made",
        "Send a valid credential as the reason says.",
        AUTHENTICATION_REASONS,
    ),
    CodeInfo::of(
        "CANON_TIMEOUT",
        Condition::Timeout,
        "canon did not answer in the time the server gives one call and was stopped; nothing it began to write was kept",
        "Repeat the request; report it to the server's operator if it times out again.",
        &[],
    ),
    CodeInfo::of(
        "COMMIT_NOT_FOUND",
        Condition::NotFound,
        "the code host has no commit of that id; nothing was recorded",
        "Push the commit, then name its full id.",
        &[],
    ),
    CodeInfo::of(
        "COMMIT_REQUIRED",
        Condition::Required,
        "the record names the commit it was made on, and the request names none; nothing was recorded",
        "Pass `--rev` with the full id of the commit (`--resolution-rev` when a finding is closed as fixed).",
        &[],
    ),
    CodeInfo::core(
        "IDEMPOTENCY_KEY_CONFLICT",
        "the idempotency key was used before for another request; nothing was written",
        "Use a new key for a new request.",
        &[],
    ),
    CodeInfo::core(
        "INPUT_INVALID",
        "the request's input breaks the operation's arguments",
        "Correct the input the error's `field` names.",
        &[],
    ),
    CodeInfo::core(
        "INPUT_TOO_LARGE",
        "the request body is larger than the operation takes",
        "Send a smaller body.",
        &[],
    ),
    CodeInfo::core(
        "INTERNAL",
        "the server failed in a way it did not expect",
        "Report the error to the server's operator.",
        &[],
    ),
    CodeInfo::core(
        "OPERATION_NOT_FOUND",
        "the path names no operation of this server",
        "Use a route of the server's OpenAPI document.",
        &[],
    ),
    CodeInfo::core(
        "OPERATION_REQUIRED",
        "the path names no operation",
        "Name an operation of the server's OpenAPI document.",
        &[],
    ),
    CodeInfo::of(
        "OWNER_DENIED",
        Condition::Denied,
        "the credential verified but is not allowed that repository or operation (HTTP 403); nothing was made",
        "Follow the reason's fix.",
        OWNER_REASONS,
    ),
    CodeInfo::of(
        "REPOSITORY_NOT_FOUND",
        Condition::NotFound,
        "the server holds no repository of that name; nothing was made",
        "Name the right repository, or ask the operator to import it, or to restore one that a lost volume took (`canon-server restore`).",
        &[],
    ),
    CodeInfo::of(
        "ROLE_INVALID",
        Condition::Invalid,
        "the call names a role the server does not know, or writes without one; canon takes a write without a role for a person's own, so nothing was run",
        "Set `CANON_ROLE` to planner, implementer, reviewer or orchestrator.",
        &[],
    ),
    CodeInfo::of(
        "UPLOAD_NOT_FOUND",
        Condition::NotFound,
        "a file the request names was not uploaded, or its upload expired; nothing was run",
        "Upload the file again, then repeat the request.",
        &[],
    ),
    CodeInfo::of(
        "UPSTREAM_UNAVAILABLE",
        Condition::Unavailable,
        "the server could not reach its code host, its records, its store of old evidence or the identity issuer; nothing was made",
        "Wait for the service to come back, then try again.",
        UPSTREAM_REASONS,
    ),
    CodeInfo::of(
        "WRITE_CONFIRMATION_TIMEOUT",
        Condition::Timeout,
        "the git host that keeps the records did not say whether it took the write",
        "Run the same command again: a record that did arrive is not written twice.",
        &[],
    ),
    CodeInfo::of(
        "WRITE_UNAVAILABLE",
        Condition::Unavailable,
        "the write stopped part-way and nothing of it was kept",
        "Repeat the request.",
        &[],
    ),
];

/// The row of `code`.
///
/// # Panics
/// When `code` is not in [`CODES`]: a bug of the server.
pub fn row(code: &str) -> &'static CodeInfo {
    CODES
        .iter()
        .find(|row| row.code == code)
        .unwrap_or_else(|| panic!("{code} is not in the server's registry"))
}

/// An error of `code` with `message`.
pub fn error(code: &str, message: impl Into<String>) -> atip::Error {
    let row = row(code);
    let refusal = atip::Error::new(row, message);
    // the person has another way to answer: the refusal says which
    if code == "ACTOR_DENIED" {
        refusal.hint(atip::Hint::text(row.fix))
    } else {
        refusal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_is_sorted() {
        let names: Vec<&str> = CODES.iter().map(|row| row.code).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }
}
