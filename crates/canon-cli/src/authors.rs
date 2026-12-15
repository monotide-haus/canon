//! `authors.jsonl` (0.56, `canon-0-56-self-approval`): who wrote a change's brief.
//!
//! `canon changes create` and `canon briefs attribute <id>` append one line `{actor, session, digest, at}` to
//! `.canon/changes/<slug>/authors.jsonl`, beside `brief.md`: the actor and session that wrote the brief, the brief's approval digest
//! ([`crate::brief_approve::approval_digest`], without its `Approved:` lines) and the time. The file is outside the brief's digest, so
//! recording an author never moves it; in remote mode it is a record file of the records commit like any file the leaf writes under
//! `.canon/`. Records only accumulate: a later author removes no earlier one, so every session that wrote any version of the brief
//! stays excluded from approving it under a delegation ([`crate::delegation::check`], `SELF_APPROVAL`). A brief whose current digest
//! no record carries is `UNATTRIBUTED`: it was edited without `canon briefs attribute`.
//!
//! `canon briefs attribute` appends only when the brief's digest differs from the last record's, so it can run again at no cost;
//! `canon briefs check` never writes it.

use std::path::{Path, PathBuf};

use canon_model::{paths, ChangeId};
use chrono::{SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cli_error::{CliError, CliErrorExt as _};

/// The file's name, in the directory of the brief.
pub const FILE: &str = "authors.jsonl";
/// The command that records an author.
pub const COMMAND: &str = "canon briefs attribute";

/// One author record: who wrote which text of the brief, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    pub actor: String,
    pub session: String,
    /// The brief's approval digest the author left (`sha256:<hex>`).
    pub digest: String,
    /// RFC 3339, to the second, UTC.
    pub at: String,
}

impl Author {
    /// The record as a human reads it in a refusal.
    pub fn describe(&self) -> String {
        format!(
            "actor `{}` in session `{}` wrote the brief at {} (digest {})",
            self.actor, self.session, self.at, self.digest
        )
    }
}

/// The file of `change` under `repo`.
pub fn path(repo: &Path, change: &ChangeId) -> PathBuf {
    repo.join(paths::CHANGES_DIR)
        .join(change.as_str())
        .join(FILE)
}

/// The records of `change`, oldest first; none when the file is absent. A line that is no record is not one.
pub fn read(repo: &Path, change: &ChangeId) -> Vec<Author> {
    canon_store::eio::read_to_string(path(repo, change)).map_or_default(|text| {
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    })
}

/// The first record whose actor is `actor` or whose session is `session`.
pub fn matching<'a>(records: &'a [Author], actor: &str, session: &str) -> Option<&'a Author> {
    records
        .iter()
        .find(|record| record.actor == actor || record.session == session)
}

/// Whether a record carries `digest`.
pub fn carries(records: &[Author], digest: &str) -> bool {
    records.iter().any(|record| record.digest == digest)
}

/// Appends `author` to the file of `change`; the file is replaced whole through a temporary name, so a failed write leaves the old one.
pub fn append(repo: &Path, change: &ChangeId, author: &Author) -> std::io::Result<()> {
    let target = path(repo, change);
    let mut text = canon_store::eio::read_to_string(&target).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&serde_json::to_string(author).map_err(std::io::Error::other)?);
    text.push('\n');
    let temp = target.with_file_name(format!("{FILE}.tmp"));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// A new record for the brief at `digest`, written now.
pub fn record(actor: &str, session: &str, digest: &str) -> Author {
    Author {
        actor: actor.to_string(),
        session: session.to_string(),
        digest: digest.to_string(),
        at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    }
}

/// The argument of `canon changes create` and `canon briefs attribute` that needs no state: the author's actor is one word, since the
/// author record is compared with the approving actor. `--actor` and `--session` are required by the catalog (each also from its
/// environment variable): a record without either could not exclude its author from approving.
pub(crate) fn check_arguments(actor: Option<&str>) -> Result<(), CliError> {
    let actor = actor.unwrap_or_default().trim();
    if !actor.is_empty() && !crate::relay::is_token(actor) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "--actor must be one word: the author record is compared with the approving actor",
        )
        .reason("VALIDATOR")
        .field("--actor")
        .hint(atip::Hint::text(
            "use your unit's actor id, without spaces, parentheses or quotes",
        )));
    }
    Ok(())
}

/// The environment variable that fills `--session`.
pub const SESSION_ENV: &str = "CANON_SESSION";

/// What `canon briefs attribute` reports.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttributeReport<'a> {
    /// The item's id: the change's slug.
    pub id: &'a str,
    pub change: &'a str,
    /// The brief, relative to the repo.
    pub brief: &'a str,
    /// The brief's approval digest the record carries.
    pub digest: &'a str,
    pub actor: &'a str,
    pub session: &'a str,
    /// Whether this call appended a record (`false`: the last record already carries the digest).
    pub recorded: bool,
    /// How many author records the change has now.
    pub authors: usize,
}

impl crate::reports::Report for AttributeReport<'_> {}

/// `canon briefs attribute [<change>]` as `actor` and `session` (already checked by [`check_arguments`]).
pub fn run_attribute(
    repo: &Path,
    requested: Option<&ChangeId>,
    actor: &str,
    session: &str,
    json: bool,
) -> u8 {
    let repo = crate::context::resolve_repo_root(repo);
    let command = "canon briefs attribute";
    let (change, brief) = match crate::brief_check::resolve_change(&repo, requested) {
        Ok(found) => found,
        Err(e) => return e.emit(command, json),
    };
    let text = match canon_store::eio::read_to_string(&brief) {
        Ok(text) => text,
        Err(e) => {
            return crate::read_cause::brief_read_error(
                &e,
                format!("cannot read `{}`: {e}", brief.display()),
            )
            .hint(atip::Hint::text(
                "check that brief.md is a readable UTF-8 file, then run the command again",
            ))
            .emit(command, json)
        }
    };
    let digest = crate::brief_approve::approval_digest(&text);
    let mut records = read(&repo, &change);
    let recorded = records.last().is_none_or(|last| last.digest != digest);
    if recorded {
        let author = record(actor, session, &digest);
        if let Err(e) = append(&repo, &change, &author) {
            return crate::cli_error::failed(
                "WRITE_FAILED",
                format!("failed to write `{}`: {e}", path(&repo, &change).display()),
            )
            .hint(atip::Hint::text(
                "check that the path is writable and the disk has room, then run the command again",
            ))
            .emit(command, json);
        }
        records.push(author);
    }
    let rel = brief
        .strip_prefix(&repo)
        .unwrap_or(&brief)
        .display()
        .to_string();
    if recorded {
        crate::say!(
            json,
            "{command}: recorded `{actor}` (session `{session}`) as an author of {rel}"
        );
    } else {
        crate::json_out::mark_unchanged();
        crate::say!(
            json,
            "{command}: {rel} is already attributed at {digest}; nothing written"
        );
    }
    crate::next::finish(
        &repo,
        "briefs attribute",
        &crate::next::Scope::Change(change.as_str().to_string()),
        false,
        json,
        &AttributeReport {
            id: change.as_str(),
            change: change.as_str(),
            brief: &rel,
            digest: &digest,
            actor,
            session,
            recorded,
            authors: records.len(),
        },
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn author(actor: &str, session: &str, digest: &str) -> Author {
        Author {
            actor: actor.into(),
            session: session.into(),
            digest: digest.into(),
            at: "2026-12-15T00:00:00Z".into(),
        }
    }

    #[test]
    fn the_actor_or_the_session_matches() {
        let records = [
            author("a1", "s1", "sha256:x"),
            author("p2", "s2", "sha256:y"),
        ];
        assert_eq!(
            matching(&records, "a1", "s9").map(|r| r.session.as_str()),
            Some("s1")
        );
        assert_eq!(
            matching(&records, "o2", "s2").map(|r| r.actor.as_str()),
            Some("p2")
        );
        assert!(matching(&records, "o2", "s3").is_none());
    }
}
