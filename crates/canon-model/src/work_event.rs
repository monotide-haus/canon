//! `WorkEvent`: one event of a work, the record kind `work_event` (`docs/design/020-plan-graph.md`, "The records").
//!
//! A work is somebody doing something about one or more items. It is the sum of its events and nothing else: every event is a
//! record of its own that no other event replaces, so two clones that both wrote merge without a conflict.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::envelope::{Actor, CanonRecord, Envelope, RecordKind};
use crate::ids::{WorkEventId, WorkId};

/// One event of a work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: WorkEventId,
    pub work_id: WorkId,
    /// The event's place in its work, from 1. Two clones may give one number twice: the time and then the event id decide.
    pub seq: u32,
    /// The number of the hold the event was written under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<u32>,
    #[serde(flatten)]
    pub content: WorkContent,
}

/// What happened, by the member `event`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum WorkContent {
    Open(Box<WorkOpening>),
    /// A work that was begun in another tool: everything that tool knew of it.
    Import(Box<WorkImport>),
    /// What a work that was brought in is about and delivers, which its import cannot say.
    Describe(Box<WorkOpening>),
    /// What was looked for, said after the opening (0.69): more notes of the search record.
    Search {
        search: Vec<SearchNote>,
    },
    /// Milestone or off-roadmap alignment recorded on an open work after opening (0.76.2).
    Align(WorkAlignment),
    Answer(WorkAnswer),
    Look(WorkLook),
    HandOver(WorkHandOver),
    /// A question to a person.
    Ask(WorkQuestion),
    /// The work waits for something.
    Wait(WorkStop),
    /// The work keeps another one from going on.
    Block(WorkStop),
    /// The end of a question, a wait or a block.
    Settle(WorkSettlement),
    Close(Box<WorkClosing>),
    /// Independent or self-recorded revalidation of a closed work (0.78).
    Revalidate(WorkRevalidation),
    Withdraw {
        reason: String,
    },
    /// An event of a work not everyone may read: what it left the work in, and nothing else.
    Private {
        state: WorkState,
    },
}

impl WorkContent {
    /// The value of the member `event`.
    pub const fn name(&self) -> &'static str {
        match self {
            WorkContent::Open(_) => "open",
            WorkContent::Import(_) => "import",
            WorkContent::Describe(_) => "describe",
            WorkContent::Search { .. } => "search",
            WorkContent::Align(_) => "align",
            WorkContent::Answer(_) => "answer",
            WorkContent::Look(_) => "look",
            WorkContent::HandOver(_) => "hand_over",
            WorkContent::Ask(_) => "ask",
            WorkContent::Wait(_) => "wait",
            WorkContent::Block(_) => "block",
            WorkContent::Settle(_) => "settle",
            WorkContent::Close(_) => "close",
            WorkContent::Revalidate(_) => "revalidate",
            WorkContent::Withdraw { .. } => "withdraw",
            WorkContent::Private { .. } => "private",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    Open,
    Closed,
    Withdrawn,
}

impl WorkState {
    pub const fn as_str(self) -> &'static str {
        match self {
            WorkState::Open => "open",
            WorkState::Closed => "closed",
            WorkState::Withdrawn => "withdrawn",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    Build,
    Documentation,
    Research,
    Experiment,
    Proof,
    Survey,
    Fix,
}

impl WorkKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            WorkKind::Build => "build",
            WorkKind::Documentation => "documentation",
            WorkKind::Research => "research",
            WorkKind::Experiment => "experiment",
            WorkKind::Proof => "proof",
            WorkKind::Survey => "survey",
            WorkKind::Fix => "fix",
        }
    }
}

/// What a work can deliver.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Deliverable {
    Text,
    Code,
    Tests,
    Measurement,
    Review,
    Release,
    Table,
    Decision,
    Rows,
}

impl Deliverable {
    pub const fn as_str(self) -> &'static str {
        match self {
            Deliverable::Text => "text",
            Deliverable::Code => "code",
            Deliverable::Tests => "tests",
            Deliverable::Measurement => "measurement",
            Deliverable::Review => "review",
            Deliverable::Release => "release",
            Deliverable::Table => "table",
            Deliverable::Decision => "decision",
            Deliverable::Rows => "rows",
        }
    }
}

/// `open` and `describe`: what the work is about, what it delivers, and what its author looked for first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkOpening {
    pub work_kind: WorkKind,
    pub title: String,
    /// The repositories the work is for, as `<owner>/<name>`, when it is not the one it is recorded in; empty for a work of none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_repositories: Option<Vec<String>>,
    /// Items, as `<source>#<item>` of this repository or `<repository>:<source>#<item>` of another. A work of no repository has
    /// `directive:<id>` or an address.
    pub targets: Vec<String>,
    /// The things a work about many things is about: a set, in the order it was given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<WorkRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliverables: Vec<Assignment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search: Vec<SearchNote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trial: Vec<Trial>,
    /// The numbers of the directives the work answers, never their text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    /// Directive numbers whose existence could not be confirmed because the configured verifier was unavailable (0.85.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unverified_directives: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopens: Option<Reopening>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<NotCompared>,
    /// Why it was opened although no milestone applied (0.68).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_roadmap: Option<String>,
    /// Direct milestone bindings (`<id>` or `<owner/name>:<id>`) declared when opening the work (0.76).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<String>,
    /// Immutable raw duration estimate in minutes recorded at work opening (0.76).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate_raw_min: Option<u32>,
    /// Declared work surface/profile (e.g. `none`, `screen`, or a configured `workflows.work_stages` key) (0.81).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// Ordered workflow stages and assigned owners validated at opening (0.81).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<WorkStageAssignment>,
    /// Validated intake key-value fields required by the matched `workflows.work_stages` profile (0.81).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub intake: std::collections::BTreeMap<String, String>,
    /// Sealed prior-art receipt verified at opening when required by the matched profile (0.81).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_art_receipt: Option<WorkReceipt>,
    /// Actor who commissioned this work (`--commissioned-by`), enforced when `require_work_order` applies (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commissioned_by: Option<String>,
    /// Work-order reference (`--order-ref`), enforced when `require_work_order.require_ref` applies (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_ref: Option<String>,
}

/// One stage-to-owner assignment recorded on `WorkOpening` (0.81).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkStageAssignment {
    /// Stage identifier (matches `workflows.work_stages.<profile>.stages[].id`).
    pub stage: String,
    /// Actor assigned to own this stage.
    pub owner: String,
    /// Optional workflow reference governing this stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// Optional workflow role required for this stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// A verified JSON receipt attached to a work at opening, stage hand-over, or close (0.81, 0.82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkReceipt {
    /// Path supplied by the caller.
    pub path: String,
    /// Content digest (`sha256:<hex>`).
    pub sha256: String,
    /// Repository-relative JSON Schema path verified against, when required by a stage or profile rule (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Content digest (`sha256:<hex>`) of the JSON Schema verified against (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_sha256: Option<String>,
}

/// `align`: direct milestone bindings, off-roadmap reason, or append-only directive detachments recorded on a work after opening (0.76.2, 0.85.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkAlignment {
    /// Direct milestone bindings (`<id>` or `<owner/name>:<id>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<String>,
    /// Why the work stands outside any roadmap milestone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_roadmap: Option<String>,
    /// Directives detached from this work by append-only correction (0.85.5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_directives: Vec<String>,
    /// Why the directives in `remove_directives` were detached (0.85.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove_directives_reason: Option<String>,
}

/// `import`: one work as another tool kept it. Who holds it, its draft and its brief are those of that tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkImport {
    pub title: String,
    /// The other ids the work is found by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_ids: Vec<String>,
    pub opened_at: DateTime<Utc>,
    /// The repositories the work is for, as `<owner>/<name>`; empty for a work of none.
    pub for_repositories: Vec<String>,
    /// Who the work is meant for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receiver: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<ImportedHold>,
    /// The highest number a hold had, when nobody holds the work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<ImportedRelease>,
    /// How often another session took the work.
    #[serde(default)]
    pub shifts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<ImportedDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<ImportedBrief>,
    /// The questions without an answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<ImportedAsk>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<ImportedWait>,
    /// The numbers of the directives the work answers, never their text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    /// As `<owner>/<name>:<branch>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ImportedEnd>,
}

impl WorkImport {
    /// The highest number a hold of the work had; 0 when nobody ever held it.
    pub fn highest_hold(&self) -> u32 {
        self.holder
            .as_ref()
            .map(|holder| holder.number)
            .or(self.last_number)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedHold {
    pub actor: String,
    pub session: String,
    pub number: u32,
    /// The last sign of life of the session.
    pub seen_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedRelease {
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedDraft {
    pub by: String,
    pub at: DateTime<Utc>,
    pub text: String,
}

/// The brief of the last hand-over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedBrief {
    pub from: String,
    /// Absent when it was for nobody in particular.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub at: DateTime<Utc>,
    pub text: String,
}

/// A question to a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedAsk {
    /// What a `settle` names; made by canon.
    pub id: WorkEventId,
    #[serde(flatten)]
    pub question: WorkQuestion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedWait {
    /// What a `settle` names; made by canon.
    pub id: WorkEventId,
    #[serde(flatten)]
    pub stop: WorkStop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportedEnd {
    pub at: DateTime<Utc>,
    pub how: ImportedHow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Each `<owner>/<name>#<number>`, a commit or an address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportedHow {
    Closed,
    Withdrawn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkRow {
    pub id: String,
    /// What changes when the thing does, for example its commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Assignment {
    pub row: Deliverable,
    /// Who delivers it; absent when the work does not need the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performer: Option<String>,
}

/// What a search for one deliverable found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SearchNote {
    pub row: Deliverable,
    #[serde(flatten)]
    pub found: SearchFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SearchFound {
    /// The closest thing there is, as a place that can be opened.
    Closest { closest: String },
    /// Nothing, in these places, by these words.
    Nothing {
        places: Vec<String>,
        words: Vec<String>,
    },
}

/// What something that may already do it gave on the same input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Trial {
    pub row: Deliverable,
    pub reference: String,
    pub input: String,
    pub outcome: String,
}

/// Why a finished result is opened again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reopening {
    /// The work whose result it is.
    pub result: WorkId,
    pub reason: ReopenReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReopenReason {
    /// Something happened after it.
    After,
    /// It left a part out.
    Omitted,
    Wrong,
    /// A decision it stands on changed.
    Changed,
    /// It conflicts with another result.
    Conflicts,
}

/// A repository, or in it one source of items or the records of one work, that could not be read when the work was compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NotCompared {
    pub repository: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The name of the folder of the work's records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<String>,
    pub reason: String,
}

/// `answer`: how this work stands to another one that is about the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkAnswer {
    pub other: WorkId,
    pub answer: AnswerKind,
    /// What can be opened to check the answer.
    pub reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnswerKind {
    Join,
    Use,
    Rest,
    Split,
    Separately,
}

/// `look`: what another agent than the author says of a "separately".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkLook {
    /// The `answer` event that was read.
    pub answer_event: WorkEventId,
    pub verdict: LookVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LookVerdict {
    /// The two works are rightly separate.
    Separate,
    /// They are the same work.
    Same,
}

/// `hand_over`: who holds the work from here on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkHandOver {
    pub to: String,
    /// Optional target stage id when handing off a staged work (0.81).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// Sealed JSON receipt verified against the target stage's `require_receipt_schema` (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<WorkReceipt>,
    /// Actor who commissioned this stage hand-over (`--commissioned-by`), enforced when the stage sets `require_work_order` (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commissioned_by: Option<String>,
    /// Work-order reference (`--order-ref`) for this stage hand-over (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_ref: Option<String>,
    #[serde(flatten)]
    pub how: HandOver,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HandOver {
    /// The holder gave it, with a brief and the rows that are left.
    Given {
        brief: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<String>,
    },
    /// Another agent took it from its holder.
    Taken { taken_from: Actor, reason: String },
}

/// `ask`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkQuestion {
    pub whom: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Structured kind of a `wait` stop (0.78).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitKind {
    /// A target date or deadline superseded when a newer due or standing prerequisite wait arrives.
    Due,
    /// Waiting on another work, pull request, issue, or ticket.
    Work,
    /// Waiting on a specific `<owner/repo>@<semver>` release.
    Release,
    /// Waiting on a bounded time window (requires `until` and `note`).
    Window,
    /// Waiting on a person's decision or handoff.
    Person,
    /// Waiting on a deployment window.
    DeployWindow,
    /// Any other wait (requires `note`).
    Other,
}

impl WaitKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            WaitKind::Due => "due",
            WaitKind::Work => "work",
            WaitKind::Release => "release",
            WaitKind::Window => "window",
            WaitKind::Person => "person",
            WaitKind::DeployWindow => "deploy_window",
            WaitKind::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "due" => Some(Self::Due),
            "work" => Some(Self::Work),
            "release" => Some(Self::Release),
            "window" => Some(Self::Window),
            "person" => Some(Self::Person),
            "deploy_window" | "deploy-window" => Some(Self::DeployWindow),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    /// Infers a wait kind from legacy `WorkStop.what` text when `kind` was omitted.
    pub fn infer_from_what(what: &str) -> Self {
        match what.trim().to_ascii_lowercase().as_str() {
            "due date" | "due" => Self::Due,
            "pr" | "issue" | "work" | "chain" => Self::Work,
            "release" => Self::Release,
            "window" => Self::Window,
            "person" => Self::Person,
            "deploy-window" | "deploy_window" => Self::DeployWindow,
            _ => Self::Other,
        }
    }
}

/// `wait` and `block`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkStop {
    /// What the work waits for, or the work it blocks.
    pub what: String,
    /// Structured kind of a `wait` stop; inferred from `what` when absent on legacy records.
    /// Named `wait_kind` (not `kind`) because `WorkEvent` flattens both `Envelope` (`kind: "work_event"`) and `WorkContent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_kind: Option<WaitKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When the wait ends at the latest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<DateTime<Utc>>,
}

impl WorkStop {
    /// Effective wait kind: the explicit `wait_kind` when recorded, otherwise inferred from `what`.
    pub fn effective_kind(&self) -> WaitKind {
        self.wait_kind
            .unwrap_or_else(|| WaitKind::infer_from_what(&self.what))
    }
}

/// `settle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkSettlement {
    /// The `ask`, `wait` or `block` it ends.
    pub of: WorkEventId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Whether wait duration on a closed work was split into machine wait and blocked wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitSplitStatus {
    Split,
    Unsplit,
}

impl WaitSplitStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            WaitSplitStatus::Split => "split",
            WaitSplitStatus::Unsplit => "unsplit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "split" => Some(Self::Split),
            "unsplit" => Some(Self::Unsplit),
            _ => None,
        }
    }
}

/// How token usage recorded on a closed work was attributed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AttributionMethod {
    Direct,
    SessionProrata,
}

impl AttributionMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            AttributionMethod::Direct => "direct",
            AttributionMethod::SessionProrata => "session_prorata",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "direct" => Some(Self::Direct),
            "session_prorata" => Some(Self::SessionProrata),
            _ => None,
        }
    }
}

/// Primary reason actual duration diverged from the raw estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VarianceReason {
    ScopeChange,
    UpstreamBlocked,
    ReviewRework,
    EnvFailure,
    UnderEstimated,
}

impl VarianceReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            VarianceReason::ScopeChange => "scope_change",
            VarianceReason::UpstreamBlocked => "upstream_blocked",
            VarianceReason::ReviewRework => "review_rework",
            VarianceReason::EnvFailure => "env_failure",
            VarianceReason::UnderEstimated => "under_estimated",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "scope_change" => Some(Self::ScopeChange),
            "upstream_blocked" => Some(Self::UpstreamBlocked),
            "review_rework" => Some(Self::ReviewRework),
            "env_failure" => Some(Self::EnvFailure),
            "under_estimated" => Some(Self::UnderEstimated),
            _ => None,
        }
    }
}

/// Observation boundary where a change or revalidation was verified (0.78).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObservationSurface {
    /// Verified on the real user-facing runtime or live service.
    UserLive,
    /// Verified on the built or deployed artifact, manifest, container, or package shape.
    DeployShape,
    /// Verified through repository tests or local checks.
    RepoTest,
    /// Verified through internal metrics, logs, or telemetry only.
    InternalMetric,
}

impl ObservationSurface {
    pub const fn as_str(self) -> &'static str {
        match self {
            ObservationSurface::UserLive => "user_live",
            ObservationSurface::DeployShape => "deploy_shape",
            ObservationSurface::RepoTest => "repo_test",
            ObservationSurface::InternalMetric => "internal_metric",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "user_live" | "user-live" => Some(Self::UserLive),
            "deploy_shape" | "deploy-shape" => Some(Self::DeployShape),
            "repo_test" | "repo-test" => Some(Self::RepoTest),
            "internal_metric" | "internal-metric" => Some(Self::InternalMetric),
            _ => None,
        }
    }
}

/// Structural distinction between an observed fact (`verified_at` passed existence check) and an inferred/unverified claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    Observed,
    Inferred,
}

impl ObservationKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ObservationKind::Observed => "observed",
            ObservationKind::Inferred => "inferred",
        }
    }
}

/// Outcome of an independent or self-recorded revalidation of a closed work (0.78).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RevalidationVerdict {
    Confirmed,
    Refined,
    Downgraded,
    Evicted,
}

impl RevalidationVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            RevalidationVerdict::Confirmed => "confirmed",
            RevalidationVerdict::Refined => "refined",
            RevalidationVerdict::Downgraded => "downgraded",
            RevalidationVerdict::Evicted => "evicted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "confirmed" => Some(Self::Confirmed),
            "refined" => Some(Self::Refined),
            "downgraded" => Some(Self::Downgraded),
            "evicted" => Some(Self::Evicted),
            _ => None,
        }
    }
}

/// Prefix emitted by callers (such as `forca`) when a closing summary was carried over from `--outcome`
/// rather than written directly for `--what-changed` (0.79).
pub const OUTCOME_FALLBACK_PREFIX: &str = "[from --outcome] ";

/// Computes the self-excluding SHA-256 seal (`sha256:<64-lower-hex>`) over an execution receipt bundle
/// (`{command, exit_code, output_excerpt, basis_rev, issuer_session}`) using RFC 8785 JCS (0.79, GAP-6).
pub fn compute_receipt_sha256(
    command: &str,
    exit_code: i32,
    output_excerpt: Option<&str>,
    basis_rev: Option<&str>,
    issuer_session: Option<&str>,
) -> String {
    let payload = serde_json::json!({
        "command": command,
        "exit_code": exit_code,
        "output_excerpt": output_excerpt,
        "basis_rev": basis_rev,
        "issuer_session": issuer_session,
    });
    let canonical =
        crate::jcs::canonicalize_value(&payload).unwrap_or_else(|_| payload.to_string());
    crate::sha256_digest(canonical.as_bytes())
}

/// One narrative change entry recorded on a closed work (0.78).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeEntry {
    /// Narrative description of what changed (never a bare PR/commit/file reference alone).
    pub summary: String,
    /// Where the change was verified (commit, file path, `evidence:<id>`, URL, or runtime location).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
    /// Observation boundary where verification occurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<ObservationSurface>,
    /// Commit SHA or bundle digest against which the verification was performed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis_rev: Option<String>,
    /// `observed` when `verified_at` passed existence check, `inferred` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation: Option<ObservationKind>,
    /// Optional command that produced the verification check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Optional exit code of the verification command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Optional short excerpt of the command output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_excerpt: Option<String>,
    /// Self-excluding SHA-256 seal (`sha256:<hex>`) over `{command, exit_code, output_excerpt, basis_rev, issuer_session}` (0.79, GAP-6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_sha256: Option<String>,
}

impl ChangeEntry {
    /// Returns `true` when this summary was carried over from `--outcome` rather than authored directly for `--what-changed`.
    pub fn is_outcome_fallback(&self) -> bool {
        self.summary.starts_with(OUTCOME_FALLBACK_PREFIX)
    }

    /// Recomputes and checks `receipt_sha256` when present; returns `Some(true)` if intact, `Some(false)` if tampered, or `None` if unsealed.
    pub fn verify_receipt_seal(&self, issuer_session: Option<&str>) -> Option<bool> {
        let seal = self.receipt_sha256.as_deref()?;
        let (Some(cmd), Some(code)) = (self.command.as_deref(), self.exit_code) else {
            return Some(false);
        };
        let expected = compute_receipt_sha256(
            cmd,
            code,
            self.output_excerpt.as_deref(),
            self.basis_rev.as_deref(),
            issuer_session,
        );
        Some(expected == seal)
    }
}

/// Code-diff hygiene measurements attached to a closing (0.79, GAP-7).
/// Strictly structural code-diff telemetry — never prose word matching.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiffHygiene {
    /// Added lines introducing lint/type suppressions (`@ts-ignore`, `@ts-expect-error`, `eslint-disable`, `#[allow(`, `// nolint`, `# noqa`).
    pub added_suppressions: u32,
    /// Changed files falling outside the linked change brief's declared `touches:` scope (0 when no scope is declared).
    pub outside_scope_files: u32,
    /// Remaining references in the working tree to files deleted by the closing diff.
    pub dangling_deleted_refs: u32,
    /// Sampled `file:line` or `file` entries for added suppression lines (bounded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppression_lines: Vec<String>,
}

/// Non-convergence escalation recorded when verification repeatedly fails instead of lowering the bar or faking `Done` (0.79, GAP-8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NonConvergence {
    /// Name or description of the verification gate that did not converge.
    pub unmet_gate: String,
    /// Number of attempts made before escalating (at least 1).
    pub attempts: u32,
    /// Target ticket, owner, or channel the non-convergence was escalated to.
    pub escalated_to: String,
}

/// Accounting for one requested demand on a closed work (0.78).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DemandOutcome {
    /// Demand identifier or short label (such as a directive part id or requirement name).
    pub demand: String,
    /// Final disposition (`done`, `open`, `not_applicable`, `deferred`, `dropped`).
    pub status: RowState,
    /// Narrative note on how the demand was handled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Target work, ticket, or milestone when `status` is `deferred`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Required reason when `status` is `deferred` or `dropped`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One unmet, deferred, or dropped item explicitly disclosed on close (0.78).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnmetEntry {
    pub what: String,
    /// Disposition (`open`, `deferred`, or `dropped`).
    pub status: RowState,
    /// Target work, ticket, or milestone when `status` is `deferred`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Required reason when `status` is `deferred` or `dropped`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `revalidate`: post-close verification record with code-enforced session separation (0.78).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkRevalidation {
    pub verdict: RevalidationVerdict,
    pub note: String,
    /// Commit SHA or bundle digest inspected during revalidation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis_rev: Option<String>,
    /// Where revalidation was performed (commit, file path, `evidence:<id>`, URL, or runtime location).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
    /// Observation boundary of the revalidation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<ObservationSurface>,
    /// Whether callers or calling sites of the changed interface were also inspected.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callers_checked: bool,
    /// Optional command run during revalidation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Optional exit code of the revalidation command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Optional short excerpt of the revalidation command output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_excerpt: Option<String>,
    /// Self-excluding SHA-256 seal (`sha256:<hex>`) over `{command, exit_code, output_excerpt, basis_rev, issuer_session}` (0.79, GAP-6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_sha256: Option<String>,
    /// UTC date of revalidation as `YYYY-MM-DD`, rendered as `[revalidated YYYY-MM-DD]`.
    pub revalidated_at: String,
    /// Automatically set to `true` when the verifier session matches the closing author session.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub self_only: bool,
}

impl WorkRevalidation {
    /// Recomputes and checks `receipt_sha256` when present; returns `Some(true)` if intact, `Some(false)` if tampered, or `None` if unsealed.
    pub fn verify_receipt_seal(&self, issuer_session: Option<&str>) -> Option<bool> {
        let seal = self.receipt_sha256.as_deref()?;
        let (Some(cmd), Some(code)) = (self.command.as_deref(), self.exit_code) else {
            return Some(false);
        };
        let expected = compute_receipt_sha256(
            cmd,
            code,
            self.output_excerpt.as_deref(),
            self.basis_rev.as_deref(),
            issuer_session,
        );
        Some(expected == seal)
    }
}

/// `close`: the result of each deliverable, and the state of each row of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkClosing {
    pub results: Vec<WorkResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<RowOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<AsOf>,
    /// Whether this is the one result of its items that is shown first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
    /// Structured accounting for each requested demand (0.78).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requested: Vec<DemandOutcome>,
    /// Narrative summary of what changed and where it was verified (0.78).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<ChangeEntry>,
    /// Unmet, deferred, or dropped items explicitly disclosed at close (0.78).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmet: Vec<UnmetEntry>,
    /// Explicit reason when the work intentionally made no changes (0.78).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_change_reason: Option<String>,
    /// Repository HEAD commit at the time of close, used for `basis_rev` freshness checks (0.78).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_rev: Option<String>,
    /// Structural code-diff hygiene measurements computed at close (0.79, GAP-7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_hygiene: Option<DiffHygiene>,
    /// Non-convergence escalation recorded instead of lowering the bar or faking `Done` (0.79, GAP-8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_convergence: Option<NonConvergence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_active_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_subagent_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_wait_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_wait_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_wait_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_split_status: Option<WaitSplitStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_in: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution_method: Option<AttributionMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variance_reason: Option<VarianceReason>,
    /// Set to `true` when a qualifying work opened before `workflows.works_since` closed without a started workflow (0.77.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_unstarted: Option<bool>,
    /// Sealed JSON receipt verified against the work profile's `require_close_receipt_schema` (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_receipt: Option<WorkReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkResult {
    pub row: Deliverable,
    #[serde(flatten)]
    pub is: ResultPlace,
}

/// Where a result is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResultPlace {
    Commit(String),
    Evidence(String),
    File(String),
    Decision(String),
    /// Something outside the repository, which has no code: a pull request, a commit or an address, as it was given.
    Reference(String),
    /// Another work delivers the row.
    PassedTo(WorkId),
}

impl ResultPlace {
    /// The member that holds the place, and its value.
    pub fn name_and_value(&self) -> (&'static str, &str) {
        match self {
            ResultPlace::Commit(value) => ("commit", value),
            ResultPlace::Evidence(value) => ("evidence", value),
            ResultPlace::File(value) => ("file", value),
            ResultPlace::Decision(value) => ("decision", value),
            ResultPlace::Reference(value) => ("reference", value),
            ResultPlace::PassedTo(work) => ("passed_to", work.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RowOutcome {
    pub id: String,
    pub state: RowState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
    /// Target work, ticket, or milestone when `state` is `deferred`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Required reason when `state` is `deferred` or `dropped`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    Done,
    Open,
    NotApplicable,
    Deferred,
    Dropped,
}

impl RowState {
    pub const fn as_str(self) -> &'static str {
        match self {
            RowState::Done => "done",
            RowState::Open => "open",
            RowState::NotApplicable => "not_applicable",
            RowState::Deferred => "deferred",
            RowState::Dropped => "dropped",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "done" => Some(Self::Done),
            "open" => Some(Self::Open),
            "not_applicable" | "not-applicable" => Some(Self::NotApplicable),
            "deferred" => Some(Self::Deferred),
            "dropped" => Some(Self::Dropped),
            _ => None,
        }
    }
}

/// The time and the commit a closed list was true for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AsOf {
    pub commit: String,
    pub at: DateTime<Utc>,
}

impl CanonRecord for WorkEvent {
    const KIND: RecordKind = RecordKind::WorkEvent;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn event(content: &Value) -> Value {
        let mut event = json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"},
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPK8", "work_id": "chain_885b", "seq": 2, "hold": 1
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        event
    }

    #[test]
    fn every_event_comes_back_as_it_was_written() {
        let id = "01M9ZZN98KG7C8RR2WP9J5VPK9";
        for content in [
            json!({"event": "answer", "other": "w1", "answer": "separately", "reference": "w1", "reason": "another list"}),
            json!({"event": "search", "search": [{"row": "code", "closest": "src/session.rs"}, {"row": "tests", "places": ["tests"], "words": ["lockout"]}]}),
            json!({"event": "look", "answer_event": id, "verdict": "same"}),
            json!({"event": "hand_over", "to": "bo", "brief": "go on", "rows": ["r1"]}),
            json!({"event": "hand_over", "to": "bo", "taken_from": {"agent_id": "ada", "session_id": "s1"}, "reason": "gone"}),
            json!({"event": "ask", "whom": "the owner", "note": "which one?"}),
            json!({"event": "wait", "what": "the release", "until": "2026-12-31T00:00:00Z"}),
            json!({"event": "wait", "what": "release", "wait_kind": "release", "reference": "acme/shop@1.2.0", "until": "2026-12-31T00:00:00Z"}),
            json!({"event": "import", "title": "t", "former_ids": ["old_1"], "opened_at": "2026-12-01T10:00:00.123Z", "for_repositories": ["acme/shop"],
                   "holder": {"actor": "bo", "session": "s-1", "number": 4, "seen_at": "2026-12-24T10:00:00Z"}, "shifts": 2,
                   "draft": {"by": "bo", "at": "2026-12-24T10:00:00Z", "text": "so far"},
                   "asks": [{"id": id, "whom": "the owner", "note": "which one?"}],
                   "waits": [{"id": id, "what": "the release", "until": "2026-12-31T00:00:00Z"}]}),
            json!({"event": "import", "title": "t", "opened_at": "2026-12-01T10:00:00Z", "for_repositories": [], "last_number": 3, "shifts": 0,
                   "released": {"at": "2026-12-02T10:00:00Z", "note": "over"},
                   "ended": {"at": "2026-12-02T10:00:00Z", "how": "withdrawn", "reason": "not needed", "results": ["acme/shop#7"]}}),
            json!({"event": "describe", "work_kind": "fix", "title": "t", "for_repositories": ["acme/shop"], "targets": ["acme/shop:design#login"]}),
            json!({"event": "open", "work_kind": "build", "title": "t", "targets": ["design#login"], "milestones": ["m1", "acme/shop:m2"], "estimate_raw_min": 45}),
            json!({"event": "block", "what": "w2", "reference": "issue:1"}),
            json!({"event": "settle", "of": id}),
            json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}, {"row": "review", "passed_to": "w2"}],
                   "rows": [{"id": "r1", "state": "done", "proof": "3f2a91bc"}, {"id": "r2", "state": "not_applicable"}],
                   "as_of": {"commit": "3f2a91bc", "at": "2026-12-25T10:00:00Z"}, "current": true}),
            json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}],
                   "requested": [{"demand": "100/1", "status": "done", "summary": "added retry backoff"}, {"demand": "100/2", "status": "deferred", "to": "w_next", "reason": "awaits upstream release"}],
                   "changed": [{"summary": "added exponential backoff to sync client", "verified_at": "3f2a91bc", "surface": "repo_test", "basis_rev": "3f2a91bc", "observation": "observed", "command": "cargo test", "exit_code": 0, "output_excerpt": "12 passed"}],
                   "unmet": [{"what": "live cluster smoke test", "status": "open"}],
                   "closing_rev": "3f2a91bc",
                   "actual_active_min": 30, "actual_subagent_min": 12, "actual_wait_min": 15,
                   "machine_wait_min": 5, "blocked_wait_min": 10, "wait_split_status": "split",
                   "tokens_in": 12000, "tokens_total": 18500, "attribution_method": "direct",
                   "variance_reason": "scope_change"}),
            json!({"event": "revalidate", "verdict": "confirmed", "note": "checked live endpoint and callers", "basis_rev": "3f2a91bc", "verified_at": "https://example.com/healthz", "surface": "user_live", "callers_checked": true, "command": "curl -sf https://example.com/healthz", "exit_code": 0, "output_excerpt": "ok", "revalidated_at": "2026-12-31"}),
            json!({"event": "revalidate", "verdict": "refined", "note": "self-check on local test", "revalidated_at": "2026-12-31", "self_only": true}),
            json!({"event": "withdraw", "reason": "not needed"}),
            json!({"event": "private", "state": "open"}),
        ] {
            let written = event(&content);
            let read: WorkEvent = serde_json::from_value(written.clone())
                .unwrap_or_else(|e| panic!("{written}: {e}"));
            assert_eq!(read.content.name(), content["event"].as_str().unwrap());
            assert_eq!(serde_json::to_value(&read).unwrap(), written);
        }
    }

    #[test]
    fn an_event_without_what_it_must_say_does_not_read() {
        for content in [
            json!({"event": "open", "work_kind": "fix", "targets": ["design#login"]}),
            json!({"event": "answer", "other": "w1", "answer": "maybe", "reference": "w1"}),
            json!({"event": "hand_over", "to": "bo"}),
            json!({"event": "hand_over", "to": "bo", "taken_from": {"agent_id": "ada"}}),
            json!({"event": "close", "results": [{"row": "code"}]}),
            json!({"event": "open", "work_kind": "fix", "title": "t", "targets": [], "search": [{"row": "code", "places": ["src"]}]}),
            json!({"event": "withdraw"}),
            json!({"event": "claim"}),
            json!({"event": "import", "title": "t", "opened_at": "2026-12-01T10:00:00Z"}),
        ] {
            assert!(
                serde_json::from_value::<WorkEvent>(event(&content)).is_err(),
                "{content}"
            );
        }
    }
}
