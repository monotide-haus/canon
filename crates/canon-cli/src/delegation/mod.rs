//! Approval delegation (0.46, `canon-0-46-approval-delegation`): the owner delegates the approval of a brief to an agent role in
//! `.canon/policy.yaml`, and the agent approves it with `canon briefs approve --delegated` once an independent plan review of the
//! brief is clean.
//!
//! ```yaml
//! delegation:
//!   - approver: Journey Hwang      # who delegates: the `<who>` of the delegated `Approved:` line
//!     to: orchestrator             # one canon role
//!     acts: [brief-approve]        # the one act of this release
//!     requires: clean-plan-review  # or `approver-reading` (0.61.3): the approver's own reading, with no plan review
//!     untouched: [deletion, contact, hands, money]  # optional (0.53): the brief's `touches` holds none of these
//!     kinds: [feature, chore]      # optional (0.53): the brief's kind
//!     when: {cel: '"payments" in record.subject_ids'}  # optional (0.53): over the brief's `Change` record
//!     review_holds: later-edits    # optional (0.68): a plan review counts for later edits too; `this-text` without it
//! ```
//!
//! An entry has authority only while the policy is approved ([`crate::policy_approval`]): a policy edited after its approval, or
//! never approved, gives none, as the `code_scopes` do ([`crate::code_scopes`]). An invalid entry gives none either
//! (`DELEGATION_INVALID`, the field the entry's position, from 0). `canon briefs approve` never approves a `delegation:` the human has
//! not read: it holds the policy approval back for it ([`held_keys`]).
//!
//! # The other acts (0.62)
//! An entry holds one act. `finding-settle` (`canon findings settle --delegated`) and `workflow-retire` (`canon workflows retire
//! --delegated`) take `requires: approver-reading` alone, since no plan review reads what they record; `finding-settle` takes no
//! scope key either, since a lost change has no brief. An entry that asks for more gives no authority, and `canon policy approve`
//! refuses the policy ([`refused_in`]). Each command reads its own conditions after [`act_grant`] and [`approved_digest`].
//!
//! # The condition
//! [`check`] is the one function that reads whether a brief may be approved under an entry: `canon briefs approve --delegated`, `canon
//! briefs get` and `canon status` all call it, so they cannot answer differently. It reads, in this order, and refuses with the first
//! condition that is not met: the declared role holds an entry (`NO_GRANT`), no person's own approval of the brief stands
//! (`PERSON_APPROVED`, 0.68, #416: a delegated one would take its place), the brief is inside the entry's scope (`SCOPE_KINDS`,
//! `SCOPE_UNDECLARED`, `SCOPE_UNTOUCHED`, `SCOPE_WHEN`), the policy is approved (`POLICY_UNAPPROVED`), an author record of the change
//! stands for the brief's contract and every line of `authors.jsonl` parses (0.56, `UNATTRIBUTED`: [`crate::authors`]), neither the
//! approving actor nor its session wrote the brief (`SELF_APPROVAL`: any author record of the change; it needs no review), a plan review
//! counts for the brief ([`counted`]: its contract is the one the review read, 0.62, [`crate::brief_bind`], or the entry has
//! `review_holds: later-edits`; `NO_REVIEW`), the latest one is an
//! `approve` (`REVIEW_REVISE`), its reviewer is not the approving
//! actor (`SAME_ACTOR`), its session is another than the approving one (`SAME_SESSION`, 0.63.1, also for a review that names none),
//! neither its reviewer's actor nor session wrote the brief (`SELF_REVIEW`: any author record), no plan review of the change, of
//! this text of the brief or an older one, holds an open `blocker` finding, a staged one included (`OPEN_BLOCKER`, #370; also for
//! one closed as fixed after the review where the brief changed since it), no edit since the review added a
//! risk (`EDITS_NEED_REVIEW`, below), and every asked line has an
//! answer that review read (`UNANSWERED_WORDS`, below). `SAME_ACTOR`, `SELF_APPROVAL` and a session that matches need the caller,
//! so a reader that does not know who will approve (`briefs get`, `status`) does not tell them; `SELF_REVIEW` and a review with no
//! session do not, and are shown. Recorded approvals are not judged by it.
//!
//! Before the condition an approval passes what every approval does, in this order: the brief has no blocker of `canon briefs
//! check`, the approval file of the policy reads (`POLICY_APPROVAL_*`), the policy's word list reads (`POLICY_*`), and every review,
//! finding, approval and evidence record the decision could stand on reads ([`crate::round_cap::whole_history`], `RECORD_CORRUPT`): what
//! cannot be read may be the very record that forbids it, so it is asked before any condition is judged. Of all this a person's
//! own approval meets the first alone, and of an approval file of the policy that does not read; the rest is said as a warning
//! or not at all.
//!
//! Under an entry whose `untouched` holds `deletion` or `contact`, every line of the brief that holds a word of that kind
//! ([`crate::brief_words`]) needs a `waive` entry that the review read, and an entry with `untouched` asks the same of a
//! `touches` that names paths and no kind (0.63.1, `UNANSWERED_WORDS`). The review is the latest one, an approve by
//! another: an entry that requires only `approver-reading` needs one too where a line is asked about, and `SAME_SESSION` holds
//! for it then.
//!
//! Under `requires: approver-reading` (0.61.3) the plan review is not asked for: after `SELF_APPROVAL` the condition is met, and what the
//! plan reviews of the change still hold against it (a `revise` of the brief, an open `blocker`) comes back as [`Met::concerns`], which the
//! approval says as warnings. The approver gives its own words (`--note`), since no review says what was read.
//!
//! # Later edits (0.68, #431)
//! Under `review_holds: later-edits` a plan review that approved counts until the change ends, as an approval does. The review
//! counted is still the newest that read the text as it is; with none, the one of the change recorded last, whatever its round, so
//! a later `revise` is not passed over. What changed since it read the brief comes back as [`Met::edits`]: [`evaluate`] refuses
//! with `EDITS_UNSHOWN` until the call names the digest of the text read (`--digest`), and the approval records the edits. An edit that adds a risk needs a new review
//! ([`new_risk`]): a value in `touches` the review did not read, a `touches` that is or was missing, or a passage about deleting or
//! contacting that its section did not have as it stands ([`brief_words::risk_lines`]). Spending and a person's hands have no word
//! list, so `touches` alone says them.
//! What the review read of `touches` is held as before ([`held_touches`]). A review of canon before 0.62 stored no contract and
//! counts for its own text alone.
//!
//! # The scope
//! An entry may add `kinds` (the brief's kind), `untouched` (what the brief's frontmatter `touches` must not hold; a brief with no
//! `touches` is outside) and `when` (`{cel: ...}`, canon-policy's closed dialect over the brief's latest `Change` record, of which
//! only `record.change_id` and `record.subject_ids` are read: the rest is the text of the day the change was imported). The keys are
//! AND. The brief's kind is read from its text at the call, never from the ledger. Its `touches` are what it lists then and what was
//! read of it ([`held_touches`], 0.62): a value the newest approval, or before any the newest approving plan review that stands, read
//! keeps counting after the brief drops it, and an empty declaration added since does not count, until a new one accepts the list.
//! The scope is part of `delegation:`, so editing it changes the policy's digest and needs `canon policy approve` again.
//!
//! # The line
//! `Approved: <approver> <when> — "<words>" (delegated to <role> <actor> under policy <digest> after review <id>) (code tree <id>) (brief
//! sha256:<digest>)`, with `after own reading` for `after review <id>` when the approver read the brief itself. The marker sits where the
//! relay's does ([`crate::relay`]), before the code tree and the digest and outside it, so the digest of a brief is the same whoever
//! approved it. The two markers never share a line.

#[cfg(doc)]
use crate::brief_words;
#[cfg(doc)]
use reviews::{counted, new_risk};
use schemars::JsonSchema;
use serde::Serialize;

mod check;
mod evaluate;
mod marker;
mod policy;
mod reviews;
mod scope;
mod standing;
mod steps;
mod touches;
mod unmet;

pub use check::{check, Who};
pub(crate) use evaluate::edits_note;
pub use evaluate::{entries, evaluate, Entry, Granted};
pub use marker::{describe, marker, parse_marker, ApprovalDelegation};
pub use policy::{declared_in, refused_in, Declared, Grant, Problem, Scope};
pub use reviews::next_round;
pub(crate) use reviews::{plan_reviews, review_standing, reviewed, round_call, settling_review};
pub(crate) use scope::out_of_scope;
pub use standing::{
    act_grant, act_refusal, approved_digest, held_keys, load_context, read, Standing,
};
pub(crate) use standing::{check_arguments, load_context_over, reviews_may_hold};
pub use steps::{steps, warnings};
pub(crate) use touches::{
    approved_workflow, held_touches, kept_for_a_person, outside, ApprovedWorkflow, Held,
};
pub use touches::{facts_of, BriefFacts};
pub use unmet::{CorruptAuthors, Met, PlanReview, Unmet};

/// The policy's top-level key.
pub const KEY: &str = "delegation";
/// The option that acts under a delegation.
pub const FLAG: &str = "--delegated";

/// What an entry can delegate. An entry holds one act, so a role may hold one entry per act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Approve a brief (`canon briefs approve --delegated`).
    BriefApprove,
    /// Settle findings whose source is gone (`canon findings settle --delegated`, 0.62).
    FindingSettle,
    /// Retire a workflow version a change moved off (`canon workflows retire --delegated`, 0.62).
    WorkflowRetire,
}

impl Act {
    pub const ALL: [Self; 3] = [
        Self::BriefApprove,
        Self::FindingSettle,
        Self::WorkflowRetire,
    ];

    /// The value as `acts` spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BriefApprove => "brief-approve",
            Self::FindingSettle => "finding-settle",
            Self::WorkflowRetire => "workflow-retire",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|act| act.as_str() == value)
    }
}

/// What an entry requires of a brief before its role may approve it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Requires {
    /// The latest plan review of the brief is an approve by another actor, with no open blocker.
    CleanPlanReview,
    /// The approver read the brief itself and says so in its own words; no plan review is needed (0.61.3).
    ApproverReading,
}

impl Requires {
    pub const ALL: [Self; 2] = [Self::CleanPlanReview, Self::ApproverReading];

    /// The value as the policy spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CleanPlanReview => "clean-plan-review",
            Self::ApproverReading => "approver-reading",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == value)
    }
}

/// The reasons of `DELEGATION_REQUIRED`, in the order [`check`] and then [`evaluate`] read them.
pub const REASONS: [&str; 18] = [
    "NO_GRANT",
    "PERSON_APPROVED",
    "SCOPE_KINDS",
    "SCOPE_UNDECLARED",
    "SCOPE_UNTOUCHED",
    "SCOPE_WHEN",
    "POLICY_UNAPPROVED",
    "UNATTRIBUTED",
    "SELF_APPROVAL",
    "NO_REVIEW",
    "REVIEW_REVISE",
    "SAME_ACTOR",
    "SAME_SESSION",
    "SELF_REVIEW",
    "OPEN_BLOCKER",
    "EDITS_NEED_REVIEW",
    "UNANSWERED_WORDS",
    "EDITS_UNSHOWN",
];

/// How many unanswered lines a refusal quotes; the rest are counted.
const QUOTED_LINES: usize = 20;
