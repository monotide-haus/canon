//! The repository's texts, read and saved whole: briefs, feature files, workflow definitions and settings files.

use schemars::JsonSchema;
use serde::Serialize;

use crate::change_read::PartState;
use crate::cli::text::{TextGetArgs, TextListArgs, TextUpdateArgs};
use crate::cli_error::CliErrorExt as _;
use crate::json_out::Report;

/// Which kind of text a path holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TextKind {
    Brief,
    Feature,
    Workflow,
    Settings,
}

/// One text in the list.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextEntry {
    pub id: String,
    pub path: String,
    pub kind: TextKind,
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// The `texts list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextListReport {
    pub texts: Vec<TextEntry>,
}

impl Report for TextListReport {}

/// The `texts get` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextReport {
    pub id: String,
    pub path: String,
    pub kind: TextKind,
    pub bytes: u64,
    pub sha256: String,
    pub body: String,
}

impl Report for TextReport {}

/// The `texts update` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextUpdateReport {
    pub id: String,
    pub path: String,
    pub kind: TextKind,
    pub bytes: u64,
    pub sha256: String,
    /// The sha256 of the text it replaced; absent for a new text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

impl Report for TextUpdateReport {}

pub(crate) fn run_get(args: &TextGetArgs) -> u8 {
    crate::change_read::not_built().emit("canon texts get", args.json)
}

pub(crate) fn run_list(args: &TextListArgs) -> u8 {
    crate::change_read::not_built().emit("canon texts list", args.json)
}

pub(crate) fn run_update(args: &TextUpdateArgs) -> u8 {
    crate::change_read::not_built().emit("canon texts update", args.json)
}
