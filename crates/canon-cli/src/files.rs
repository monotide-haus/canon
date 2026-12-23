//! The files a change holds beside its brief: receipts, images and whatever a workflow step names.

use schemars::JsonSchema;
use serde::Serialize;

use crate::change_read::PartState;
use crate::cli::text::{FileGetArgs, FileListArgs, FilePutArgs};
use crate::cli_error::CliErrorExt as _;
use crate::json_out::Report;

/// One file of a change.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// The id `files get` and `files put` take: the name with `/` written `~`.
    pub id: String,
    /// The path beside the brief.
    pub name: String,
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// The `files list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileListReport {
    pub change: String,
    pub files: Vec<FileEntry>,
}

impl Report for FileListReport {}

/// The `files get` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    pub id: String,
    pub change: String,
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    /// The file's bytes in base64.
    pub content: String,
}

impl Report for FileReport {}

/// The `files put` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FilePutReport {
    pub id: String,
    pub change: String,
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    /// The sha256 of the file it replaced; absent for a new file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

impl Report for FilePutReport {}

pub(crate) fn run_get(args: &FileGetArgs) -> u8 {
    crate::change_read::not_built().emit("canon files get", args.json)
}

pub(crate) fn run_list(args: &FileListArgs) -> u8 {
    crate::change_read::not_built().emit("canon files list", args.json)
}

pub(crate) fn run_put(args: &FilePutArgs) -> u8 {
    crate::change_read::not_built().emit("canon files put", args.json)
}
