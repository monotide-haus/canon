//! Report types for `canon board`.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::directives::list::DirectiveLine;
use crate::reports::Report;
use crate::roadmap::count::{Counted, MilestoneState, Unread};
use crate::works::report::{AlreadyDone, Holder, Wait};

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
    pub subjects_total: usize,
    pub subjects_blocked: usize,
    pub directives_total: usize,
    pub directives_open: usize,
    pub blockers_total: usize,
    pub unlinked_works: usize,
    pub open_asks: usize,
    pub overdue_waits: usize,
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
    #[serde(rename = "for", default, skip_serializing_if = "Vec::is_empty")]
    pub for_repos: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<String>,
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

/// A verbatim section passed through from a repository's roadmap or status document
/// (`stages`, `layers`, `rows`, `questionsWaiting`), keeping that document's own schema.
#[derive(Debug, Clone, Serialize)]
#[serde(transparent)]
pub struct BoardPassthrough(pub Value);

impl JsonSchema for BoardPassthrough {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BoardPassthrough".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": ["array", "object"],
            "description": "A verbatim section passed through from a repository's roadmap or status document, keeping its own schema"
        })
    }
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
    pub subjects: Vec<BoardSubject>,
    pub directives: BoardDirectives,
    pub blockers: Vec<BoardBlocker>,
    pub unlinked_works: Vec<String>,
    pub timeline: Vec<BoardTimelineEvent>,
    pub unread: Vec<Unread>,
    pub uncounted_private: usize,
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
