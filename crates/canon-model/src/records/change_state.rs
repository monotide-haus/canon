//! The change state record: the decision taken on a change and the waivers that go with it.

use super::ApprovalRelay;
#[cfg(doc)]
use super::Change;
use crate::envelope::{CanonRecord, Envelope, RecordActivity, RecordKind};
use crate::files::brief::{BriefRead, Touch};
use crate::ids::{ChangeId, ReviewId};
use crate::provenance::{ApprovalMeaning, QuotedFrom};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a human decided about a change (0.42 `change-drop`): the three states
/// a [`ChangeState`] record carries. `Deferred` and `Dropped` close the change
/// (readers treat it as absent from its subjects' change lists and set aside
/// the scenarios only it made); `Reopened` returns a deferred change to the
/// subject. A change's current state is its latest record's; a change with no
/// record was never closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeDecision {
    Deferred,
    Dropped,
    Reopened,
    Approved,
}

impl ChangeDecision {
    /// Every state, in the order `canon query --status` lists them.
    pub const ALL: [ChangeDecision; 4] = [
        ChangeDecision::Deferred,
        ChangeDecision::Dropped,
        ChangeDecision::Reopened,
        ChangeDecision::Approved,
    ];

    /// The wire spelling (`deferred`, `dropped`, `reopened`, `approved`).
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeDecision::Deferred => "deferred",
            ChangeDecision::Dropped => "dropped",
            ChangeDecision::Reopened => "reopened",
            ChangeDecision::Approved => "approved",
        }
    }

    /// The state spelled `s`, `None` for any other text.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }

    /// Whether the change is closed in this state: deferred and dropped are, reopened and approved are not.
    pub fn is_closed(self) -> bool {
        matches!(self, ChangeDecision::Deferred | ChangeDecision::Dropped)
    }
}

/// A `waive` entry that can clear a design reference finding, as it stood when an approval was recorded (0.62, with
/// `briefs.require_refs.design.pin` on).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReferenceWaiver {
    pub rule: String,
    pub reason: String,
    #[serde(rename = "match", default, skip_serializing_if = "Option::is_none")]
    pub match_text: Option<String>,
}

/// How the brief a delegated approval covers differs from the text its plan review read (0.68, `review_holds:
/// later-edits`). The digest approved is the record's `brief_digest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditsSinceReview {
    /// The digest of the text the plan review read (`sha256:<hex>`).
    pub reviewed: String,
    /// The brief went from feature to chore, or back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kind: bool,
    /// The sections edited, added or removed since, in a brief's order.
    pub sections: Vec<String>,
}

impl std::fmt::Display for EditsSinceReview {
    /// `the kind, Step detail, Acceptance`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut separator = "";
        for name in self
            .kind
            .then_some("the kind")
            .into_iter()
            .chain(self.sections.iter().map(String::as_str))
        {
            write!(f, "{separator}{name}")?;
            separator = ", ";
        }
        Ok(())
    }
}

/// One human decision about a change (0.42 `change-drop`): `canon changes
/// defer|drop|reopen` appends it. It is its own kind, not a field of
/// [`Change`]: a `Change` record is rewritten by every import of its brief
/// (its `at` is the brief file's modification time), so a decision kept there
/// would be overwritten. The natural key is the change id, so the latest
/// record is the current state and the versions it supersedes are the history
/// (the archive, `canon query --history`). The time of the decision is
/// [`Envelope::at`].
///
/// `reason` is the human's words as given; `refs` are what a reader can open
/// (a link, a commit, a file, the date of a conversation), at least one for a
/// deferral or a drop; `approver` is the human who decided. `relay` is
/// present only when an agent recorded the human's answer for them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeState {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub change_id: ChangeId,
    pub state: ChangeDecision,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub approver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Human principal on whose behalf an agent relayed this decision (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    /// Source and verbatim quote for a relayed decision (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// JCS digest of the immediately preceding `change_state` record for this change (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    /// Approved brief digest (`sha256:<64-lower-hex>`) when `state == Approved` (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_digest: Option<String>,
    /// Repository code-tree SHA recorded when approved (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    /// Approver's verbatim words when `state == Approved` (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Approval meaning (`approval` for brief approvals, 21 CFR 11.50(b), 0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meaning: Option<ApprovalMeaning>,
    /// Clean plan review ULID when approved via delegation (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<ReviewId>,
    /// Verbatim legacy `Approved:` line folded by `canon migrate` (0.58b F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_line: Option<String>,
    /// Legacy pre-0.58a format-1 `approval-relay.json` source reference without fabricated quote (0.58b F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_relay_ref: Option<String>,
    /// Operation ULID linking a policy-co-approving `briefs approve` to its preservation event (0.58b F6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// What an approval read of the brief (0.62), beside `brief_digest`. Absent on every other state and on a record
    /// of 0.61, so those reserialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_read: Option<BriefRead>,
    /// The design reference waivers in force at the approval of a brief a `pin` was on for (0.62).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_waivers: Vec<ReferenceWaiver>,
    /// The lines of the brief's `Decisions this replaces` that named no record or no answer then: whoever approved was shown
    /// them. They blocked nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced_unrecorded: Vec<String>,
    /// The risks the delegation of a delegated approval kept for a person when it was given (0.62.2): one marked in the
    /// brief later is asked about, whatever the policy says by then. Absent on any other approval and before 0.62.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untouched: Option<Vec<Touch>>,
    /// What changed in the brief between the plan review a delegated approval rests on and the approval (0.68): the
    /// approver was shown it. Absent when the review read the text approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits_since_review: Option<EditsSinceReview>,
}

impl ChangeState {
    pub fn new(
        mut envelope: Envelope,
        change_id: ChangeId,
        state: ChangeDecision,
        reason: impl Into<String>,
        refs: Vec<String>,
        approver: impl Into<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::ChangeState);
        if envelope.schema >= RecordKind::ChangeState.schema_version()
            && envelope.activity.is_none()
        {
            envelope.activity = Some(match state {
                ChangeDecision::Deferred => RecordActivity::Deferral,
                ChangeDecision::Dropped => RecordActivity::Drop,
                ChangeDecision::Reopened => RecordActivity::Reopening,
                ChangeDecision::Approved => RecordActivity::Approval,
            });
        }
        Self {
            envelope,
            change_id,
            state,
            reason: reason.into(),
            refs,
            approver: approver.into(),
            relay: None,
            on_behalf_of: None,
            quoted_from: None,
            supersedes: None,
            brief_digest: None,
            code_tree: None,
            words: None,
            meaning: None,
            review_id: None,
            legacy_line: None,
            legacy_relay_ref: None,
            operation_id: None,
            brief_read: None,
            reference_waivers: Vec::new(),
            replaced_unrecorded: Vec::new(),
            untouched: None,
            edits_since_review: None,
        }
    }
}

impl CanonRecord for ChangeState {
    const KIND: RecordKind = RecordKind::ChangeState;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}
