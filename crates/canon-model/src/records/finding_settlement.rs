//! The finding settlement record: what a finding was settled against.

#[cfg(doc)]
use super::Finding;
use super::{ActDelegation, ApprovalRelay};
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::ChangeId;
use crate::provenance::QuotedFrom;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The kind of source a settled reference of a finding names (0.62).
// The wire values are `change` and `review`; plain comments on the variants keep schemars' flat `enum`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SettledTarget {
    Change,
    Review,
}

/// One reference of a finding that nothing committed held when it was settled.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct SettledReference {
    pub target: SettledTarget,
    /// The change id or the review id the finding names.
    pub id: String,
}

/// `canon findings settle` (0.62): a person, or a role the owner delegated to, settled references of one finding whose
/// source is gone. The finding stays as recorded; a settlement covers only the references it names, and has no effect
/// while one of them resolves again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FindingSettlement {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub change_id: ChangeId,
    pub round: u32,
    pub seq: u32,
    /// [`Finding::identity_digest`] of the finding: two reviewers' findings under one key are settled apart, and a close
    /// of the finding keeps it.
    pub finding_identity: String,
    pub missing: Vec<SettledReference>,
    /// Why, one line.
    pub reason: String,
    /// The person who decided, or the owner who delegated.
    pub approver: String,
    /// Set when an agent recorded the person's relayed answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Where the relayed answer was given, and its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// Set when a role decided under a delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ActDelegation>,
}

impl CanonRecord for FindingSettlement {
    const KIND: RecordKind = RecordKind::FindingSettlement;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}
