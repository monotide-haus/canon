//! The workflow event record: a change's progress through a workflow definition.

use super::{ActDelegation, ApprovalRelay};
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{ChangeId, WorkflowEventId};
use crate::provenance::QuotedFrom;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a [`WorkflowEvent`] records (0.58): a step done or skipped, a scale judgement, a verification, the retirement of
/// a workflow version (0.62), or the closure of a legacy workflow on an already shipped/adopted change (0.83).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowEventKind {
    Done,
    Skip,
    Judge,
    Verify,
    Retire,
    Close,
}

impl WorkflowEventKind {
    /// Every kind, in the order `canon workflows` lists its writers.
    pub const ALL: [WorkflowEventKind; 6] = [
        WorkflowEventKind::Done,
        WorkflowEventKind::Skip,
        WorkflowEventKind::Judge,
        WorkflowEventKind::Verify,
        WorkflowEventKind::Retire,
        WorkflowEventKind::Close,
    ];

    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowEventKind::Done => "done",
            WorkflowEventKind::Skip => "skip",
            WorkflowEventKind::Judge => "judge",
            WorkflowEventKind::Verify => "verify",
            WorkflowEventKind::Retire => "retire",
            WorkflowEventKind::Close => "close",
        }
    }
}

/// A verification's verdict (0.58): `pass` settles a step that needs verification, `fail` reopens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerifyVerdict {
    Pass,
    Fail,
}

impl VerifyVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            VerifyVerdict::Pass => "pass",
            VerifyVerdict::Fail => "fail",
        }
    }
}

/// One step of a change's progress through a workflow (0.58 `canon-0-58-workflow-step`): `canon workflows
/// done|skip|judge|verify` appends it. A change's progress is computed from its events; no other state is kept. `seq` is
/// assigned at write, one past the highest the writer saw, so the natural key is `{change_id}_{seq}` and two clones that
/// did not see each other may hold two events of one `seq`, under two file names; every clone reads them in one order
/// (0.63.1).
///
/// `workflow` (`<id>@<version>`) and `step` name a step of a locked definition; a `judge` event names neither and
/// carries `level`, `answers` and the `scale` version instead. A `retire` event (`canon workflows retire`, 0.62) names
/// the retired version in `workflow` and the newer one in `successor`, with the `rationale` and who decided. The
/// envelope's actor carries the actor and the session that wrote the event; `at` is when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: WorkflowEventId,
    pub change_id: ChangeId,
    /// The event's place in its change, from 1.
    pub seq: u32,
    pub event: WorkflowEventKind,
    /// `<id>@<version>`; absent on a `judge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// A step of `workflow`; absent on a `judge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// `done`: the evidence value, of the step's evidence kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// `skip`, `retire`: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// `judge`: the scale level judged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// `judge`: the version of the scale file judged against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<String>,
    /// `judge`: one answer per criterion id (`yes`, `no` or a number).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, String>,
    /// `verify`: `pass` or `fail`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<VerifyVerdict>,
    /// `verify`: the `done` its writer read (0.63.1). It counts for that `done` alone; a `verify` that names none, for the
    /// `done` current where it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifies: Option<WorkflowEventId>,
    /// `done`, `verify`: the workflow role the writer acted as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_role: Option<String>,
    /// `done` of a step that receives a handoff: the handing step's `done` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<WorkflowEventId>,
    /// `done`, `verify` with `evidence.kind: artifact`: `sha256:<64 lowercase hex>` digest of the artifact file at write time (0.59).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_digest: Option<String>,
    /// `skip` written by `canon workflows waive`: the `workflows.triggers[].id` waived for this change (0.59).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waived_trigger: Option<String>,
    /// `skip` written by `canon workflows waive --one-pr`: the trigger waived for the pull request that adds this event
    /// (0.63.1). A check of another pull request does not count it for the files that one changes. Such an event sets no
    /// `waived_trigger`, so an older canon counts no waiver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waived_once: Option<String>,
    /// `skip` written by `canon workflows waive --one-pr --pull-request <PR>`: the normalized pull request
    /// (`<owner>/<name>#<number>` or `<number>`) this one-PR waiver applies to (0.85.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waived_pr: Option<String>,
    /// `skip` written by `canon workflows waive` on a trigger that declares `waive_reasons`: the reason the waiver stands
    /// on (0.70).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waive_reason: Option<String>,
    /// `skip` written by `canon workflows unwaive`: the waiver events of the change it withdraws, which no check counts
    /// (0.70). Such an event names no step and no trigger, so an older canon reads it and goes on counting them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withdraws: Vec<WorkflowEventId>,
    /// `retire`: the newer version of `workflow` the change follows instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor: Option<String>,
    /// `retire`: the person who decided: `--approver`, or the `approver` of the delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    /// `retire`: set when an agent recorded the person's relayed answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// `retire`: where the relayed answer was given, and its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// `retire`: set when a role decided under a delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ActDelegation>,
    /// `done`: true when the step was recorded retroactively (`--retroactive` or automatically detected after a downstream step or change evidence) (0.85).
    #[serde(default, skip_serializing_if = "is_false")]
    pub retroactive: bool,
    /// `skip` written by `canon workflows waive`: external approval reference verified when the trigger sets `require_approval_ref: true` (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_ref: Option<String>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes the field by reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

impl WorkflowEvent {
    /// An event with only its identity set; the writer fills the fields of its kind.
    pub fn new(
        envelope: Envelope,
        event_id: WorkflowEventId,
        change_id: ChangeId,
        seq: u32,
        event: WorkflowEventKind,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::WorkflowEvent);
        Self {
            envelope,
            event_id,
            change_id,
            seq,
            event,
            workflow: None,
            step: None,
            evidence: None,
            rationale: None,
            level: None,
            scale: None,
            answers: BTreeMap::new(),
            verdict: None,
            workflow_role: None,
            verifies: None,
            from: None,
            evidence_digest: None,
            waived_trigger: None,
            waived_once: None,
            waived_pr: None,
            waive_reason: None,
            withdraws: Vec::new(),
            successor: None,
            approver: None,
            relay: None,
            quoted_from: None,
            delegation: None,
            retroactive: false,
            approval_ref: None,
        }
    }
}

impl CanonRecord for WorkflowEvent {
    const KIND: RecordKind = RecordKind::WorkflowEvent;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}
