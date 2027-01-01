//! The reports of `canon works`. A member that would be empty is left out, since an agent reads these answers often. An id is
//! long in every one; the text beside it shows its short number.

use canon_model::WorkEvent;
use canon_model::work_event::{
    ChangeEntry, DemandOutcome, DiffHygiene, NonConvergence, NotCompared, ObservationSurface,
    RevalidationVerdict, SearchNote, UnmetEntry, WaitKind, WorkKind, WorkReceipt, WorkState,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::json_out::Report;
use crate::roadmap::membership::Membership;

/// Who holds a work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Holder {
    pub actor: String,
    pub session: String,
    pub number: u32,
    pub since: String,
    /// The last call of this session.
    pub seen: String,
    /// No call came from this session for longer than `works.silent_after_hours`: anybody may claim the work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub silent: bool,
}

/// The end of a hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Released {
    pub at: String,
    /// Why, as its holder said it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Who a work is meant for, and what came of its last hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Given {
    /// Who it was last given to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver: Option<String>,
    /// When nobody holds it: the end of its last hold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released: Option<Released>,
    /// How often another session took it; absent for a private work this caller may not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shifts: Option<u32>,
}

/// One work in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkLine {
    pub id: String,
    /// The repository it was opened in; absent for the one the command works on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub state: WorkState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<WorkKind>,
    /// Absent for a private work this caller may not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The repositories it is for, when that is not the one it was opened in; empty for a work of none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_repositories: Option<Vec<String>>,
    /// It came from another tool, and nothing says what it is about and delivers: `works describe` does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undescribed: bool,
    /// The items it is about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Holder>,
    /// Why it was withdrawn, or why it ended in the tool it came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The results, as `<row>: <place>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<String>,
    /// Named as the current result of its items.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
}

/// Of an open work that nobody holds: whether what it is about is done. Computed from the records each time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum AlreadyDone {
    /// Since the work was opened, other works delivered each row it owes for each item; for text, code and tests it is
    /// enough that the item was built since. canon closes nothing: withdraw the work, or claim it.
    Yes {
        /// The finished works, and the scenarios, that did it.
        by: Vec<String>,
    },
    /// Not known to be done, and canon cannot look at these items.
    Unknown { items: Vec<String> },
}

/// The `works search` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkSearchReport {
    pub words: Vec<WordAnswer>,
    /// The works that have a word or are about the item: the current results of the item first, then the most words, then the
    /// last opened.
    pub works: Vec<WorkLine>,
    /// How many more there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
    /// How many repositories the caller may not read. Nothing else is said of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_repositories: Option<usize>,
}

impl Report for WorkSearchReport {}

/// What each repository answers for one word.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WordAnswer {
    pub word: String,
    pub repositories: Vec<RepositoryAnswer>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryAnswer {
    pub repository: String,
    /// How many of its works have the word; absent when it was not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub works: Option<u32>,
    /// Why it was not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
}

/// Another work that has something in common with one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Overlapping {
    #[serde(flatten)]
    pub work: WorkLine,
    /// What the two share, one sentence each.
    pub shared: Vec<String>,
}

/// The `works open` and `works describe` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkOpenReport {
    pub id: String,
    pub title: String,
    pub kind: WorkKind,
    /// The number of the caller's hold; absent when he does not hold the work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<u32>,
    /// No server keeps the holds: this one is known in this folder alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub this_folder_alone: bool,
    /// The rows the work got of a list that another work had.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<RowsLeft>,
    /// The targets canon could not look at, since their repository is not on this server: compared by their id alone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_verified: Vec<String>,
    /// Directive references whose existence could not be confirmed because the configured verifier was unavailable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unverified_directives: Vec<String>,
    /// The works that have something in common with this one and ask for no answer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<Overlapping>,
    /// The works in other repositories that have the same words. They ask for no answer either.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub same_words: Option<SameWords>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<NotCompared>,
    /// How many of the repositories the caller may not read, their sources of items and their works were not compared.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_compared_there: Option<usize>,
    /// How many repositories the caller may not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_repositories: Option<usize>,
    /// One of those has a work that overlaps.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overlap_there: bool,
    /// The repositories the caller may read and not write in that have a private work which overlaps.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub private_overlap_in: Vec<String>,
    /// Immutable raw duration estimate in minutes recorded at work opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate_raw_min: Option<u32>,
}

impl Report for WorkOpenReport {}

/// The works in other repositories that have all the words of a search, or of a title when nothing was searched for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SameWords {
    pub words: Vec<String>,
    /// At most three, the last opened first.
    pub works: Vec<WorkLine>,
    /// How many more there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
}

/// What a work got of the list of earlier ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowsLeft {
    /// The earlier work: the one the reason names, or the last that has a row of the list.
    pub of: String,
    /// The other works that have a row of the list, the last closed first. Of a row in several, the last one counts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// The rows they left open, and those none of them has.
    pub open: usize,
    /// The rows they finished that have another version now.
    pub changed: usize,
    /// The rows they finished without a version on both sides: canon cannot tell whether they changed, and leaves them out.
    pub cannot_be_told: usize,
}

impl RowsLeft {
    /// The works, as a sentence names them.
    pub(crate) fn names(&self) -> String {
        std::iter::once(&self.of)
            .chain(&self.also)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The `works get` report.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkReport {
    #[serde(flatten)]
    pub work: WorkLine,
    #[serde(flatten)]
    pub given: Given,
    /// The ids it had in the tool it came from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    /// The deliverables that are needed, as `<row>=<actor>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliverables: Vec<String>,
    /// Of those, the ones opened without saying what there is already, and not said since. None of a brought-in work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search_not_given: Vec<String>,
    /// The search record: what was said at the opening and added later with `works searched`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search: Vec<SearchNote>,
    /// Of an open work that nobody holds: whether it is done already. Absent when nothing says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub already_done: Option<AlreadyDone>,
    /// Of an open work: the merges of pull requests of it that were heard after it was last saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reconcile_hint: Vec<ReconcileHint>,
    /// How the last hold ended, when nobody holds the work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_ended: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<Brief>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    /// The list, counted by state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<RowCount>,
    /// The rows of the list that are left, while the work is open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows_left: Vec<String>,
    /// The commit and the time the rows of a closed list were true for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of: Option<canon_model::work_event::AsOf>,
    /// The questions, waits and blocks: those that stand first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<Wait>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<Branch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    /// Directive references recorded as unverified at opening because the configured verifier was unavailable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unverified_directives: Vec<String>,
    /// What it said of other works when it was opened.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Answered>,
    /// The works on the same items that neither side answered: two clones opened them at once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unanswered: Vec<String>,
    /// What two clones both did, where the first counts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub said_twice: Vec<String>,
    /// The items it is about that mean something else now and that nobody has looked at for it: `items mark <item> looked
    /// --for <work>` says so. Those of the repository the command runs in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_looked_at_since: Vec<String>,
    #[serde(flatten)]
    pub membership: Membership,
    /// Why it was opened or described although no milestone applied, as `--off-roadmap` said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_roadmap: Option<String>,
    /// Immutable raw duration estimate in minutes recorded at work opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate_raw_min: Option<u32>,
    /// Stage plan, intake metadata, and sealed prior-art receipt when declared on the work (0.81).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_plan: Option<WorkStagePlan>,
    /// Post-close revalidation records appended by `canon works verify`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revalidations: Vec<RevalidationSummary>,
    /// How many events the work has.
    pub events: usize,
    /// Every event whole; with `--events`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<Vec<WorkEvent>>,
}

impl Report for WorkReport {
    /// 1.1: `notLookedAtSince`. 1.2: `milestones`, `milestonesUnknown`, `offRoadmap` and the `at` of a wait. 1.3:
    /// `searchNotGiven`. 1.4: `search` and `alreadyDone`. 1.5: `workflowPlan`. 1.6: `reconcileHint`.
    const SCHEMA_VERSION: &'static str = "1.6";
}

/// Stage plan and intake metadata exposed on `canon works get --json` (0.81).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkStagePlan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_stage: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<WorkStagePlanEntry>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub intake: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_art_receipt: Option<WorkReceipt>,
}

/// One stage entry inside `WorkStagePlan` (0.81, 0.82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkStagePlanEntry {
    pub stage: String,
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_actors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_receipt_schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<WorkReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rounds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_count: Option<u32>,
}

/// The `works check-dispatch` report (0.81, 0.82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkCheckDispatchReport {
    pub work_id: String,
    pub actor: String,
    pub allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_stages: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_workflow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_role: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_actors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_receipt_schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_sealed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rounds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directive_conflicts: Vec<super::directive_guard::DirectiveWorkRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advisory_directive_works: Vec<super::directive_guard::DirectiveWorkRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Report for WorkCheckDispatchReport {}

/// The `works check-directive` report (0.82): checks directive uniqueness and advisory open works
/// without requiring a work id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkCheckDirectiveReport {
    pub actor: String,
    pub allowed: bool,
    pub enforced: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directive_conflicts: Vec<super::directive_guard::DirectiveWorkRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advisory_directive_works: Vec<super::directive_guard::DirectiveWorkRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Report for WorkCheckDirectiveReport {}

/// The brief of the last hand-over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub from: String,
    /// Absent when it was for nobody in particular.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub at: String,
    pub text: String,
    /// The rows that were left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
}

/// The last draft that was saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub by: String,
    pub number: u32,
    pub at: String,
    pub text: String,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowCount {
    pub all: usize,
    pub done: usize,
    pub not_applicable: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub deferred: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dropped: usize,
    pub open: usize,
}

/// A question, a wait or a block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Wait {
    pub event: String,
    /// `ask`, `wait` or `block`.
    pub kind: String,
    /// Structured kind when `kind` is `wait` (`due`, `work`, `release`, `window`, `person`, `deploy_window`, `other`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_kind: Option<WaitKind>,
    /// The person, the thing, or the work.
    pub on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When a wait ends at the latest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// When it was asked or began. Absent for one of another tool that said no time: its file can say one of a question, and
    /// none of a wait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// What ended it; absent while it stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled: Option<Settled>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Settled {
    pub at: String,
    pub by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A branch of the work and the commit that merged it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    /// The commit of the merge, a result to take; absent when canon found none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_as: Option<String>,
}

/// A merged pull request that belongs to an open work and was heard after the work was last saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileHint {
    /// `<owner>/<name>#<number>`.
    pub pull_request: String,
    /// The commit of the merge.
    pub rev: String,
    /// When the server received the delivery of the merge.
    pub heard_at: String,
    /// Why it belongs to the work.
    pub via: Vec<Via>,
}

/// Why a merged pull request belongs to a work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Via {
    /// The work declared the merged branch.
    Branch,
    /// The work is about the pull request.
    Target,
    /// The pull request was linked on a change the work is about.
    Change,
    /// The draft or the brief that was saved last names it.
    Text,
}

/// What a work said of another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Answered {
    pub work: String,
    /// `join`, `use`, `rest`, `split`, `separately`, or the reason a finished result was opened again.
    pub answer: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Of a "separately": what another agent said of it; absent while nobody looked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looked: Option<String>,
}

/// One work of a list, with what whoever hands out work asks of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkListed {
    #[serde(flatten)]
    pub work: WorkLine,
    #[serde(flatten)]
    pub given: Given,
    /// The ids it had in the tool it came from.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub former_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<String>,
    /// When something was last said of it: the time of its last event. Of an imported work that nothing was said of since, when
    /// it ended there, else when its brief was written or it was opened. A saved draft is no event and does not move it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_at: Option<String>,
    /// Another one once `works get` shows this caller something else of the work: an event, a draft, a claim, a take-over or a
    /// release, or what another work or an item did to it. Compare it with the one you had; no order is in it. A later `seen` of
    /// the holder does not move it, `silent` does.
    pub version: String,
    /// When the last draft was saved, as `works get` shows it; absent when there is none. `movedAt` does not move with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    /// The waits that stand and whose time is over.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overdue: Vec<Wait>,
    /// The questions, waits and blocks that stand, as `works get` shows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<Wait>,
    /// The rows somebody delivers of which nothing says what there was already, as `<row>=<actor>`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_not_given: Vec<String>,
    /// Of an open work that nobody holds: whether it is done already. Absent when nothing says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_done: Option<AlreadyDone>,
    /// Of an open work: the merges of pull requests of it that were heard after it was last saved.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reconcile_hint: Vec<ReconcileHint>,
    #[serde(flatten)]
    pub membership: Membership,
    /// Immutable raw duration estimate in minutes recorded at work opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate_raw_min: Option<u32>,
    /// The surface declared when the work was opened, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// The current active stage of the work under `workflows.work_stages`, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_stage: Option<String>,
}

/// The `works list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkListReport {
    pub works: Vec<WorkListed>,
    /// With `--mine`, on a canon server: what this machine keeps because it was not sent yet or was refused, the oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<KeptCall>,
}

impl Report for WorkListReport {
    /// 1.1: `milestones`, `milestonesUnknown`, `movedAt` and `waits` of each work. 1.2: `searchNotGiven`. 1.3:
    /// `alreadyDone`. 1.4: `version` and `draftAt`. 1.5: `surface` and `activeStage`. 1.6: `reconcileHint`.
    const SCHEMA_VERSION: &'static str = "1.6";
}

/// An opening or a draft that this machine keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeptCall {
    /// What `works withdraw` takes to give it up: the id of the work of an opening.
    pub id: String,
    /// `works.open` or `works.save`.
    pub operation: String,
    /// The work that is opened, or whose draft it is.
    pub work: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Where it lies: the folder of an opening, the file of a draft.
    pub place: String,
    /// What canon said to it; absent while it was not sent, or nobody knows whether it arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<KeptRefusal>,
    /// The command line that says it again. An answer is added to it.
    pub again: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeptRefusal {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// The `works claim` and `works take-over` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkHoldReport {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The number of the hold.
    pub hold: u32,
    /// No server keeps the holds: this one is known in this folder alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub this_folder_alone: bool,
    /// Who held it until now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_from: Option<TakenFrom>,
    /// The end of the hold before this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released: Option<Released>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<Brief>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    /// The rows that are left.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
}

impl Report for WorkHoldReport {}

/// The holder a work was taken from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TakenFrom {
    pub actor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The number of the hold that ended.
    pub number: u32,
}

/// The `works save` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkSaveReport {
    pub id: String,
    pub hold: u32,
    pub at: String,
}

impl Report for WorkSaveReport {}

/// The `works release` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkReleaseReport {
    /// The works that were let go of.
    pub released: Vec<String>,
}

impl Report for WorkReleaseReport {}

/// The report of an event that says something about a work and gives back nothing more.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkEventReport {
    pub id: String,
    /// The event that was recorded.
    pub event: String,
    pub state: WorkState,
    /// Of a hand-over: the number the next hold has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<u32>,
}

impl Report for WorkEventReport {}

/// The `works withdraw` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkWithdrawReport {
    pub id: String,
    /// The event that was recorded; absent when only this machine kept what was given up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    pub state: WorkState,
}

impl Report for WorkWithdrawReport {}

/// The `works close` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkCloseReport {
    pub id: String,
    pub event: String,
    pub results: Vec<String>,
    /// The items the results are attached to.
    pub about: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<RowCount>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
    /// Dependent open works that became ready (0 standing blocks, waits, and asks) after this close settled its blocks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub newly_ready_works: Vec<String>,
    /// Set to `true` when a qualifying work opened before `workflows.works_since` closed without a started workflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_unstarted: Option<bool>,
}

impl Report for WorkCloseReport {}

/// One release wait settled by `canon works settle-released`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettledReleaseWait {
    pub work_id: String,
    pub event: String,
    pub wait_event: String,
    pub target: String,
}

/// One open work that had a release wait settled, with its current holder/receiver and remaining wait count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnblockedWork {
    pub work_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver: Option<String>,
    pub remaining_waits: usize,
}

/// The `works settle-released` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkSettleReleasedReport {
    pub repository: String,
    pub version: String,
    pub settled: Vec<SettledReleaseWait>,
    pub unblocked: Vec<UnblockedWork>,
}

impl Report for WorkSettleReleasedReport {}

/// The `works verify` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkVerifyReport {
    pub id: String,
    pub event: String,
    pub verdict: RevalidationVerdict,
    pub revalidated_at: String,
    /// True when the verifier session matched the closing author session.
    pub self_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis_rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<ObservationSurface>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callers_checked: bool,
}

impl Report for WorkVerifyReport {}

/// One revalidation summary entry rendered inside `canon works report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevalidationSummary {
    pub event: String,
    pub by: String,
    pub verdict: RevalidationVerdict,
    pub note: String,
    pub revalidated_at: String,
    pub marker: String,
    pub self_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis_rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<ObservationSurface>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callers_checked: bool,
}

/// One skipped workflow step surfaced with its actor and rationale (0.79).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSkipSummary {
    pub change: String,
    pub workflow: String,
    pub step: String,
    pub actor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    pub at: String,
}

/// Daily opened/closed work counts grouped by UTC date (`YYYY-MM-DD`, 0.79).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DailyWorkCount {
    pub date: String,
    pub opened: usize,
    pub closed: usize,
}

/// One closed work extracted by `canon works report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClosingReportItem {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub closed_at: String,
    pub closed_by: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    /// Attention flags detected for this work (`unverified`, `stale_basis`, `self_only`, `non_live_only`, `open_or_missing_demands`, `evicted_or_downgraded`, `outcome_fallback`, `receipt_tampered`, `non_convergence`, `hygiene_suppressions`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
    /// True when any closing summary was carried over from `--outcome` (`[from --outcome] `) rather than authored directly for `--what-changed`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_outcome: bool,
    /// True when any execution receipt SHA-256 failed verification (GAP-6).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub receipt_tampered: bool,
    /// Latest `[revalidated YYYY-MM-DD]` marker when a revalidation event exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revalidated_marker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closing_rev: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requested: Vec<DemandOutcome>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<ChangeEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmet: Vec<UnmetEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_change_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_hygiene: Option<DiffHygiene>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_convergence: Option<NonConvergence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revalidations: Vec<RevalidationSummary>,
}

/// Summary counts for `canon works report`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkClosingQuerySummary {
    pub total: usize,
    pub attention: usize,
    pub verified: usize,
    pub unverified: usize,
    pub stale_basis: usize,
    pub self_only: usize,
    pub non_live_only: usize,
    pub open_or_missing_demands: usize,
    pub evicted_or_downgraded: usize,
    pub outcome_fallback: usize,
    pub explicit_what_changed: usize,
    pub receipt_tampered: usize,
    pub non_convergence: usize,
    pub hygiene_suppressions: usize,
}

/// The `works report` report: flagged/unverified items hoisted first under `attention`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkClosingQueryReport {
    pub repository: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    pub summary: WorkClosingQuerySummary,
    /// Daily opened/closed work counts within the queried window (`YYYY-MM-DD` UTC).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub daily: Vec<DailyWorkCount>,
    /// Workflow skips recorded in this repository with actor and rationale.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflow_skips: Vec<WorkflowSkipSummary>,
    /// Works requiring attention, hoisted first.
    pub attention: Vec<ClosingReportItem>,
    /// Verified works with no attention flags.
    pub verified: Vec<ClosingReportItem>,
}

impl Report for WorkClosingQueryReport {}

/// The `works-index` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorksIndexReport {
    pub repository: String,
    /// The folders of works that were read again or are gone.
    pub folders: usize,
    /// Whether the items differed.
    pub items: bool,
    /// The merge the server told of, when it was noted now; absent for one that was noted before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<MergeNoted>,
}

impl Report for WorksIndexReport {
    /// 1.1: `merged`.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// Which open works a merge belongs to.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MergeNoted {
    /// How many, the private ones too.
    pub count: usize,
    /// `<owner>/<name>:<id>` of those that are not private.
    pub works: Vec<String>,
}

/// The `works-import` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorksImportReport {
    /// The lines of the file.
    pub works: usize,
    /// Those that are not over.
    pub open: usize,
    pub held: usize,
    pub drafts: usize,
    pub asks: usize,
    pub waits: usize,
    /// The works that were recorded, or would be with `--dry-run`.
    pub added: usize,
    /// The works that are there already and say the same.
    pub same: usize,
    /// The digest of the file.
    pub sha256: String,
    /// What keeps the file out, in the order of its lines. Nothing was recorded then.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<ImportProblem>,
}

impl Report for WorksImportReport {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportProblem {
    /// From 1.
    pub line: usize,
    /// The id of the work, when the line has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The field, as `holder.number` or `asks.0.whom`; absent when the line as a whole does not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub reason: String,
}

/// The `works-backup` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorksBackupReport {
    pub output: String,
    pub bytes: u64,
}

impl Report for WorksBackupReport {}

/// The rows a kind of work must name, in the order a refusal lists them.
pub fn rows_of(kind: WorkKind) -> &'static [canon_model::work_event::Deliverable] {
    use canon_model::work_event::Deliverable::{
        Code, Decision, Measurement, Release, Review, Rows, Table, Tests, Text,
    };
    match kind {
        WorkKind::Build => &[Text, Code, Tests, Measurement, Review, Release],
        WorkKind::Documentation => &[Text, Review],
        WorkKind::Research => &[Table, Decision],
        WorkKind::Experiment => &[Measurement, Decision],
        WorkKind::Proof => &[Code, Review],
        WorkKind::Survey => &[Rows, Table],
        WorkKind::Fix => &[Code],
    }
}
