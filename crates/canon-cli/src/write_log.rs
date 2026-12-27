//! Who changed a setting, a text or a link, and when: `.canon/writes.jsonl`, one line per write. A server has no pull request
//! review for these files, so `changes get` and the gate name what moved since a change's approval.

use std::path::Path;

use canon_model::ChangeId;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::change_read::{read_failed, write_failed};
use crate::cli_error::CliError;

const FILE: &str = ".canon/writes.jsonl";
/// What a server sets for the caller it runs canon for: the configured name of its token, never the token.
const TOKEN_NAME_ENV: &str = "CANON_TOKEN_NAME";

/// What a write changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Settings,
    Text,
    Link,
    Unlink,
}

/// One write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Write {
    pub kind: Kind,
    /// The path of the file, the URL of the link, or `replacedBy:<change>` for a change recorded as the replacing one.
    pub target: String,
    /// The change of a brief or a link; absent for a text that belongs to the whole repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// The actor that wrote.
    pub actor: String,
    /// The name of the token the caller of a server signed in with; absent in local mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub at: DateTime<Utc>,
}

/// The name of the caller's token, when a server says it.
pub(crate) fn token_name() -> Option<String> {
    std::env::var(TOKEN_NAME_ENV)
        .ok()
        .filter(|name| !name.is_empty())
}

/// Every write on record, oldest first. A line that does not read is `RECORD_CORRUPT`: the record is never read in part.
pub(crate) fn read(repo: &Path) -> Result<Vec<Write>, CliError> {
    let text = match canon_store::eio::read_to_string(repo.join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read_failed(FILE, &e)),
    };
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(number, line)| {
            serde_json::from_str(line).map_err(|e| {
                crate::cli_error::refused(
                    "RECORD_CORRUPT",
                    format!("line {} of `{FILE}` does not read: {e}", number + 1),
                )
                .hint(atip::Hint::text(
                    "inspect the file named in the error and restore a well-formed record",
                ))
            })
        })
        .collect()
}

/// Appends one write, made now by `actor`.
pub(crate) fn record(
    repo: &Path,
    kind: Kind,
    target: &str,
    change: Option<&ChangeId>,
    actor: &str,
) -> Result<(), CliError> {
    let write = Write {
        kind,
        target: target.to_string(),
        change: change.map(|change| change.as_str().to_string()),
        actor: actor.to_string(),
        token: token_name(),
        at: Utc::now(),
    };
    let path = repo.join(FILE);
    let mut text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(read_failed(FILE, &e)),
    };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    let line =
        serde_json::to_string(&write).map_err(|e| write_failed(FILE, &std::io::Error::other(e)))?;
    text.push_str(&line);
    text.push('\n');
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| write_failed(FILE, &e))?;
    }
    canon_store::atomic::write_atomic(&path, text.as_bytes()).map_err(|e| write_failed(FILE, &e))
}

/// The last write on record of `target`.
pub(crate) fn last_of(repo: &Path, target: &str) -> Option<Write> {
    read(repo)
        .ok()?
        .into_iter()
        .rfind(|write| write.target == target)
}

/// The writes of settings, texts and links made since the approval of `change`'s brief: those of the whole repository and
/// those of the change. None for a brief never approved.
pub fn since_approval(
    repo: &Path,
    change: &ChangeId,
    states: &[canon_model::ChangeState],
) -> Result<Vec<Write>, CliError> {
    let Some(approved) = crate::change_state::approved_head(states, change) else {
        return Ok(Vec::new());
    };
    let mut writes = read(repo)?;
    writes.retain(|write| {
        write.at > approved.envelope.at
            && write
                .change
                .as_deref()
                .is_none_or(|of| of == change.as_str())
    });
    Ok(writes)
}
