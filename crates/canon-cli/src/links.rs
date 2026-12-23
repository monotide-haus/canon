//! The links of a change: the pull requests, branches and commits it is worked on in, kept in `links.json` beside its brief.
//! A link is keyed by the change and the URL.

use std::path::Path;

use canon_model::ChangeId;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cli::change::ChangeLinkArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::json_out::Report;

/// What a link's URL names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    PullRequest,
    Branch,
    Commit,
}

/// One link of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub url: String,
    pub kind: LinkKind,
    /// Who put it there last, and when.
    pub actor: String,
    pub at: DateTime<Utc>,
}

/// The `changes link` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LinkReport {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    pub link: Link,
}

impl Report for LinkReport {}

/// The `changes unlink` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkReport {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    pub url: String,
}

impl Report for UnlinkReport {}

/// The changes linked to the pull request `pull_request` now, sorted. An `Err` when a links file is there and cannot be read.
pub fn for_pull_request(_repo: &Path, _pull_request: u64) -> Result<Vec<ChangeId>, CliError> {
    Err(crate::change_read::not_built())
}

/// The changes that were linked to the pull request and are not any more, sorted.
pub fn unlinked_from(_repo: &Path, _pull_request: u64) -> Result<Vec<ChangeId>, CliError> {
    Err(crate::change_read::not_built())
}

pub(crate) fn run_link(args: &ChangeLinkArgs) -> u8 {
    crate::change_read::not_built().emit("canon changes link", args.json)
}

pub(crate) fn run_unlink(args: &ChangeLinkArgs) -> u8 {
    crate::change_read::not_built().emit("canon changes unlink", args.json)
}
