//! What `evidence add`, `add-all` and `audit` answer.

use schemars::JsonSchema;
use serde::Serialize;

/// One record `canon evidence add` wrote, or found already written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceRecordEntry {
    #[serde(flatten)]
    pub landing: crate::retry::Landing,
    /// The task or scenario id the record is about.
    pub subject: String,
    /// `verdict <verdict>` or `audit <result>`.
    pub outcome: String,
    /// The step that follows (a single-subject add).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// `true` when an identical record already existed and nothing was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<bool>,
}

/// A case of `evidence add-all` that was not recorded: its scenario is not indexed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkippedCase {
    pub scenario_id: String,
    pub case: String,
    pub reason: &'static str,
}

/// A scenario of `evidence add-all` that was not recorded because a brief it answers to refuses it (0.48).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefSkipped {
    pub scenario_id: String,
    pub briefs: Vec<HeldBrief>,
}

/// A scenario of `evidence add-all` that was not recorded because its recorder looked at the fix of a blocker that waits for
/// this evidence (0.68).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LookSkipped {
    pub scenario_id: String,
    /// The blockers, as `<change>#<round>.<seq>`.
    pub blockers: Vec<String>,
}

/// A brief that stops a scenario: its change, its subject, and the code a single `evidence add` refuses with.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HeldBrief {
    pub change: String,
    pub subject: String,
    pub code: &'static str,
}

/// A review the new evidence makes stale, with the command that re-pins it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StaleReview {
    pub reviewer: String,
    pub scenario_id: String,
    pub repin: String,
}

/// `canon evidence add` and `canon evidence audit`: the records written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceAddReport {
    pub records: Vec<EvidenceRecordEntry>,
    /// `evidence add-all` only: cases skipped because their scenario is not indexed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<Vec<SkippedCase>>,
    /// `evidence add-all` only: the scenarios the batch skipped because a brief of theirs refuses them, empty when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief_skipped: Option<Vec<BriefSkipped>>,
    /// `evidence add-all` only: the scenarios the batch skipped because the recorder looked at a fix that waits for their evidence, empty when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look_skipped: Option<Vec<LookSkipped>>,
    /// `evidence add-all` only: cases that carry no scenario id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cases_without_scenario_id: Option<usize>,
    pub stale_reviews: Vec<StaleReview>,
    /// The refusals `--override-reason` waived for these records (D12); empty when nothing was waived.
    pub overrides: Vec<crate::reports::Override>,
    /// `evidence add-all` only: what each `--report` held, case by case (`passed`, `failed`, `skipped`), counting the cases no scenario owns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<canon_model::CiReport>>,
    /// `evidence add-all` only: the scenarios of the project with evidence that no case of a report named, furthest behind HEAD first; retired and superseded ones are left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unnamed: Option<Vec<UnnamedScenario>>,
}

/// A scenario with evidence that no case of the reports of `evidence add-all` named.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnnamedScenario {
    pub scenario_id: String,
    /// How many commits HEAD has that the commit of its latest evidence does not; absent when git cannot say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits_behind: Option<u32>,
}

impl crate::reports::Report for EvidenceAddReport {
    /// 1.1: `reports` (a batch says how many cases each `--report` held). 1.2: `briefSkipped` (a batch says which scenarios a brief stopped).
    /// 1.3: `unnamed`. 1.4: `lookSkipped`. `evidence audit` shares the type and never writes any of them.
    const SCHEMA_VERSION: &'static str = "1.4";
}
