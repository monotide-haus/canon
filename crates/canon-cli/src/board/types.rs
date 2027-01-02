//! Report types for `canon board`.

use canon_model::MilestoneHealth;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::directives::list::DirectiveLine;
use crate::reports::Report;
use crate::roadmap::calibration::WorkCalibrateReport;
use crate::roadmap::count::{Counted, MilestoneState, Unread};
use crate::roadmap::cpm::ComputedRisk;
use crate::works::items::design::DesignProgress;
use crate::works::report::{AlreadyDone, DailyWorkCount, Holder, Wait, WorkflowSkipSummary};

/// Verbatim passthrough JSON section from the repository's roadmap or status document
/// (`stages`, `layers`, `rows`, `questionsWaiting`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct BoardPassthrough(pub Value);

impl JsonSchema for BoardPassthrough {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BoardPassthrough".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": ["array", "object"],
            "description": "A verbatim passthrough section from roadmap or status JSON (`stages`, `layers`, `rows`, `questionsWaiting`), whose shape is defined by the repository's document"
        })
    }
}

/// Overall health of the product board snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardHealth {
    Ok,
    Degraded,
    Blocked,
}

impl BoardHealth {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            BoardHealth::Ok => "ok",
            BoardHealth::Degraded => "degraded",
            BoardHealth::Blocked => "blocked",
        }
    }
}

/// Counts of work integrity alert flags across the board.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardAlertSummary {
    pub total: usize,
    pub unverified_link: usize,
    pub unknown_activity: usize,
    pub empty_evidence_close: usize,
    pub directive_backref_missing: usize,
    /// Open works opened without a raw duration estimate; informational only and excluded from `total`.
    pub unestimated_open: usize,
}

/// Counts of standing `wait` stops on open works grouped by `WaitKind` (0.78).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardWaitKindSummary {
    pub due: usize,
    pub work: usize,
    pub release: usize,
    pub window: usize,
    pub person: usize,
    pub deploy_window: usize,
    pub other: usize,
}

/// Rollup counts across works, milestones, subjects, directives, blockers, and alerts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardSummary {
    pub works_total: usize,
    pub works_open: usize,
    pub works_blocked: usize,
    pub works_closed: usize,
    pub milestones_total: usize,
    pub milestones_done: usize,
    pub milestones_late: usize,
    pub milestones_unknown: usize,
    pub milestones_on_time: usize,
    pub milestones_on_time_judged: usize,
    pub milestones_missing_target: usize,
    pub milestones_retroactive_target: usize,
    pub subjects_total: usize,
    pub subjects_blocked: usize,
    pub directives_total: usize,
    pub directives_open: usize,
    pub blockers_total: usize,
    pub unlinked_works: usize,
    pub off_roadmap_works: usize,
    pub open_asks: usize,
    pub overdue_waits: usize,
    pub overdue_due: usize,
    pub waits_by_kind: BoardWaitKindSummary,
    pub alerts: BoardAlertSummary,
}

/// One unsettled question (`ask`) standing on an open work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardOpenAsk {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub question: String,
    pub blocking: bool,
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub where_ref: Option<String>,
}

/// One open question (`ask`) that has remained unanswered longer than `roadmap.stale_ask_hours`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardStaleAsk {
    pub work_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub question: String,
    pub asked_at: String,
    pub age_hours: u64,
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub where_ref: Option<String>,
}

/// Reference to a milestone a work belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestoneRef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub id: String,
}

/// One work row on the board, with waits, memberships, quiet bucket, and integrity alert flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardWork {
    pub id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Absent for a private work the caller may not read, or an undescribed import without a title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    /// Who the work was last given to (latest hand-over target or imported receiver).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver: Option<String>,
    #[serde(rename = "for", default, skip_serializing_if = "Vec::is_empty")]
    pub for_repos: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<String>,
    /// All recorded results of the work (imported results plus every closing's results).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<String>,
    /// Actor that recorded the closing event (omitted for open, withdrawn, or imported-closed works).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Holder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_asks: Vec<BoardOpenAsk>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<BoardMilestoneRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_roadmap: Option<String>,
    /// Quiet bucket computed from `movedAt` relative to `asOf`: `lt1h`, `lt1d`, `older`, or `unknown`.
    pub quiet: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<Wait>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overdue: Vec<Wait>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    pub unknown_milestone: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_done: Option<AlreadyDone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_meaning: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    pub unverified_link: bool,
    pub unknown_activity: bool,
    pub empty_evidence_close: bool,
    pub directive_backref_missing: bool,
}

/// One typed link listed on a milestone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestoneLink {
    pub kind: String,
    #[serde(rename = "ref")]
    pub link_ref: String,
    pub status: String,
    pub partial: bool,
}

/// One change adopted or linked by a milestone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestoneChange {
    pub slug: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub status: String,
    pub partial: bool,
    pub blocked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_ids: Vec<String>,
}

/// One milestone evaluated from the single board snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestone {
    pub id: String,
    pub title: String,
    pub order: u64,
    pub state: MilestoneState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lacks: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_at: Option<String>,
    pub late: bool,
    pub partial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_health: Option<MilestoneHealth>,
    pub reschedule_count: usize,
    pub retroactive_target: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_time: Option<bool>,
    pub on_critical_path: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_float_days: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_float_days: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computed_risk: Option<ComputedRisk>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub root_blockers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfinished_depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    pub remaining: usize,
    pub counted: Counted,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<BoardMilestoneLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<BoardMilestoneChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<Unread>,
}

/// One subject row summarized for the board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardSubject {
    pub id: String,
    pub title: String,
    pub status: String,
    pub scenarios: usize,
    pub excluded: usize,
    pub covered: usize,
    pub evidenced: usize,
    pub validated: usize,
    pub reviewed: usize,
    pub failing: usize,
    pub divergent: usize,
    pub open_blockers: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

/// Summary counts across evaluated directives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDirectiveSummary {
    pub total: usize,
    pub open: usize,
    pub in_work: usize,
    pub needs_verification: usize,
    pub standing: usize,
    pub merged: usize,
    pub released: usize,
    pub deployed: usize,
    pub settled: usize,
    pub done: usize,
    pub answered: usize,
    pub nothing: usize,
    pub unknown: usize,
}

/// Directive rollup and individual directive lines on the board.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDirectives {
    pub summary: BoardDirectiveSummary,
    pub items: Vec<DirectiveLine>,
}

/// One aggregated blocker across works, milestones, or subjects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardBlocker {
    pub source: String,
    pub id: String,
    pub kind: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// One recent activity event on the board timeline, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardTimelineEvent {
    pub at: String,
    pub kind: String,
    pub work_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    pub summary: String,
}

/// One milestone whose target date slipped inside a `--since` period window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardSlippedMilestone {
    pub id: String,
    pub from: String,
    pub to: String,
    pub reason: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
}

/// Period delta returned when `canon board --since <TIMESTAMP>` is supplied.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDelta {
    pub since: String,
    pub until: String,
    pub completed_works: Vec<String>,
    pub completed_milestones: Vec<String>,
    pub slipped_milestones: Vec<BoardSlippedMilestone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pulled_in_milestones: Vec<BoardSlippedMilestone>,
    pub newly_blocked: Vec<String>,
    pub newly_unblocked: Vec<String>,
    pub added_works: Vec<String>,
    pub dropped_works: Vec<String>,
    pub waiting_on_operator: Vec<String>,
}

/// Scope-separated burn-up counts for the `--since` window.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardBurnup {
    pub since: String,
    pub total_scope: usize,
    pub completed_before: usize,
    pub completed_in_window: usize,
    pub added_in_window: usize,
    pub dropped_in_window: usize,
    pub remaining: usize,
}

/// Three-line summary always emitted on `canon board`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardHotSheet {
    pub completed: String,
    pub at_risk_or_blocked: String,
    pub needs_decision: String,
}

/// How the design and what is built of it stand, over its sections that are to be built.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDesign {
    pub sections: usize,
    /// Those of `textChangedSince` and `codeChangedSince` among them.
    pub built: usize,
    pub partly_built: usize,
    pub in_work: usize,
    /// Written, not built yet.
    pub text_first: usize,
    /// No record says whether it is built.
    pub unchecked: usize,
    /// Built, and its text changed since.
    pub text_changed_since: usize,
    /// Built, and its code changed since while its text did not.
    pub code_changed_since: usize,
    /// Every section that does not go together with what is built, as `items list --out-of-step` shows them.
    pub out_of_step: Vec<BoardDesignSection>,
}

/// A section of the design that does not go together with what is built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDesignSection {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(flatten)]
    pub design: DesignProgress,
}

/// The `canon board` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardReport {
    pub as_of: String,
    pub repository: String,
    pub health: BoardHealth,
    pub summary: BoardSummary,
    pub works: Vec<BoardWork>,
    pub milestones: Vec<BoardMilestone>,
    /// Absent in a repository without a section of the design that is to be built.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub design: Option<BoardDesign>,
    pub subjects: Vec<BoardSubject>,
    pub directives: BoardDirectives,
    pub blockers: Vec<BoardBlocker>,
    pub unlinked_works: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_roadmap_works: Vec<String>,
    pub timeline: Vec<BoardTimelineEvent>,
    pub unread: Vec<Unread>,
    pub uncounted_private: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_asks: Vec<BoardStaleAsk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<BoardDelta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub burnup: Option<BoardBurnup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calibration: Option<WorkCalibrateReport>,
    pub hot_sheet: BoardHotSheet,
    /// Daily opened/closed work counts (`YYYY-MM-DD` UTC, 0.79).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub daily: Vec<DailyWorkCount>,
    /// Workflow skips recorded in this repository with actor and rationale (0.79).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflow_skips: Vec<WorkflowSkipSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stages: Option<BoardPassthrough>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layers: Option<BoardPassthrough>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<BoardPassthrough>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions_waiting: Option<BoardPassthrough>,
}

impl Report for BoardReport {}

/// Arbitrary JSON object embedded inside a portfolio board entry (`summary`, `delta`, `burnup`,
/// `hotSheet`, repo-tagged hot-sheet / waiting / workflow-skip items).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PortfolioObject(pub Value);

impl JsonSchema for PortfolioObject {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PortfolioObject".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "description": "A JSON object forwarded or repo-tagged inside a multi-repository portfolio board report"
        })
    }
}

/// Arbitrary JSON array forwarded inside a portfolio repository entry (`milestones`, `blockers`,
/// `daily`, `workflowSkips`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PortfolioArray(pub Value);

impl JsonSchema for PortfolioArray {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PortfolioArray".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "array",
            "description": "A JSON array forwarded from one repository's board report"
        })
    }
}

/// One repository entry inside [`PortfolioBoardReport::repos`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioRepo {
    pub repo: String,
    pub health: String,
    pub summary: PortfolioObject,
    pub milestones: PortfolioArray,
    pub blockers: PortfolioArray,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<PortfolioObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub burnup: Option<PortfolioObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calibration: Option<PortfolioObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hot_sheet: Option<PortfolioObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily: Option<PortfolioArray>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_skips: Option<PortfolioArray>,
}

/// One requested repository whose board read failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioError {
    pub repo: String,
    pub error: String,
}

/// Portfolio-wide rollup counts across aggregated repositories.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioSummary {
    pub repos_total: usize,
    pub repos_healthy: usize,
    pub works_open: usize,
    pub works_blocked: usize,
    pub milestones_total: usize,
    pub milestones_done: usize,
    pub milestones_unknown: usize,
    pub milestones_at_risk: usize,
    pub milestones_late: usize,
    pub milestones_on_time: usize,
    pub milestones_on_time_judged: usize,
    pub milestones_missing_target: usize,
    pub milestones_retroactive_target: usize,
    pub waiting_on_operator: usize,
}

/// Three-bucket executive hot sheet aggregated across repositories.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioHotSheet {
    pub completed: Vec<PortfolioObject>,
    pub at_risk_or_blocked: Vec<PortfolioObject>,
    pub needs_decision: Vec<PortfolioObject>,
}

/// The `canon board --repos` multi-repository portfolio report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioBoardReport {
    pub as_of: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    pub repos: Vec<PortfolioRepo>,
    pub errors: Vec<PortfolioError>,
    pub omitted_repos: usize,
    pub summary: PortfolioSummary,
    pub waiting_on_operator: Vec<PortfolioObject>,
    pub hot_sheet: PortfolioHotSheet,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub daily: Vec<DailyWorkCount>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflow_skips: Vec<PortfolioObject>,
}

impl Report for PortfolioBoardReport {}
