//! The one read of a change (`changes get`, `changes list`) and the list of briefs (`briefs list`).
//!
//! Every part says [`PartState::Present`], [`PartState::Missing`] (looked, none there) or [`PartState::Unreadable`] (there,
//! and cannot be read); an unreadable part makes `complete` false, so a caller asks again and does not judge.

use std::path::Path;

use canon_model::ChangeId;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::cli::brief::BriefListArgs;
use crate::cli::change::{ChangeGetArgs, ChangeListArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::dashboard_briefs::BriefFinding;
use crate::files::FileEntry;
use crate::json_out::Report;
use crate::links::Link;

/// Whether a part of a change could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PartState {
    Present,
    Missing,
    Unreadable,
}

/// A part that is a list.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Part<T> {
    pub state: PartState,
    pub items: Vec<T>,
}

/// The brief of a change.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefPart {
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The sha256 of the file's bytes: what `texts update --expected` takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// What an approval binds (`sha256:<hex>`): what `briefs approve --digest` takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The findings that stop an approval.
    pub blockers: Vec<BriefFinding>,
    /// The body's sections, in brief order, as `briefs check` reads them.
    pub sections: Vec<crate::brief_check::BriefSection>,
}

/// Where the approval of a change's brief stands.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalPart {
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Who recorded a human's answer for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<canon_model::ApprovalRelay>,
    /// Whether the approval is of the brief as it is now.
    pub current: bool,
}

/// Whether evidence or a review still holds for the commit asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Freshness {
    Current,
    Stale,
    Unknown,
}

/// One ledger record of a change: a review, a finding or evidence.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordItem {
    /// The record's full id: its file name without `.json`.
    pub id: String,
    pub bytes: u64,
    pub sha256: String,
    /// The commit the record was made on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freshness: Option<Freshness>,
    /// The record as the ledger holds it.
    pub record: Value,
}

/// A whole change.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeView {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// False when any part is unreadable.
    pub complete: bool,
    pub links: Part<Link>,
    pub brief: BriefPart,
    pub approval: ApprovalPart,
    pub reviews: Part<RecordItem>,
    pub findings: Part<RecordItem>,
    pub evidence: Part<RecordItem>,
    pub files: Part<FileEntry>,
    /// The settings, texts and links written since the brief's approval.
    pub moved_since_approval: Vec<crate::write_log::Write>,
}

impl Report for ChangeView {}

/// The `changes list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeListReport {
    /// False when any change is incomplete.
    pub complete: bool,
    pub changes: Vec<ChangeView>,
}

impl Report for ChangeListReport {}

/// Where a brief stands, as the list shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BriefStatus {
    /// Waits for the human's approval.
    Waiting,
    Approved,
    /// Edited since its approval.
    Edited,
    Deferred,
    Dropped,
    Unreadable,
}

/// One row of `briefs list`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefRow {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub status: BriefStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_digest: Option<String>,
    pub open_findings: u64,
}

/// The `briefs list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefListReport {
    /// False when a record or a brief is there and cannot be read.
    pub complete: bool,
    pub briefs: Vec<BriefRow>,
}

impl Report for BriefListReport {}

/// The answer of the parts not written yet.
pub(crate) fn not_built() -> CliError {
    crate::cli_error::failed("INTERNAL", "this operation is not built yet")
}

/// One line per part of the change that is there and cannot be read, the change itself when it is not found; empty when all
/// of it reads.
pub fn unreadable(_repo: &Path, _change: &ChangeId) -> Vec<String> {
    Vec::from(["the change cannot be read yet".to_string()])
}

pub(crate) fn run_get(args: &ChangeGetArgs) -> u8 {
    not_built().emit("canon changes get", args.json)
}

pub(crate) fn run_list(args: &ChangeListArgs) -> u8 {
    not_built().emit("canon changes list", args.json)
}

pub(crate) fn run_briefs(args: &BriefListArgs) -> u8 {
    not_built().emit("canon briefs list", args.json)
}
