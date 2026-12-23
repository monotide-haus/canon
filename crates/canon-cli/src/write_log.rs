//! Who changed a setting, a text or a link, and when: `.canon/writes.jsonl`, one line per write. A server has no pull request
//! review for these files, so `changes get` and the gate name what moved since a change's approval.

use std::path::Path;

use canon_model::ChangeId;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cli_error::CliError;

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
    /// The path of the file, or the URL of the link.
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

/// The writes of settings, texts and links made since the approval of `change`'s brief; none for a brief never approved.
pub fn since_approval(_repo: &Path, _change: &ChangeId) -> Result<Vec<Write>, CliError> {
    Err(crate::change_read::not_built())
}
