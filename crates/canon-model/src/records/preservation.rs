//! The preservation event record: what a migration or preservation run kept.

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::provenance::QuotedFrom;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Closed set of PREMIS 3.0 event-type labels (`id.loc.gov/vocabulary/preservation/eventType`, 0.58b F6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum PreservationEventType {
    #[serde(rename = "policy assignment")]
    PolicyAssignment,
    #[serde(rename = "digital signature validation")]
    DigitalSignatureValidation,
    #[serde(rename = "migration")]
    Migration,
    #[serde(rename = "fixity check")]
    FixityCheck,
}

impl PreservationEventType {
    pub const ALL: [PreservationEventType; 4] = [
        PreservationEventType::PolicyAssignment,
        PreservationEventType::DigitalSignatureValidation,
        PreservationEventType::Migration,
        PreservationEventType::FixityCheck,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            PreservationEventType::PolicyAssignment => "policy assignment",
            PreservationEventType::DigitalSignatureValidation => "digital signature validation",
            PreservationEventType::Migration => "migration",
            PreservationEventType::FixityCheck => "fixity check",
        }
    }

    pub const fn loc_code(self) -> &'static str {
        match self {
            PreservationEventType::PolicyAssignment => "poa",
            PreservationEventType::DigitalSignatureValidation => "dig",
            PreservationEventType::Migration => "mig",
            PreservationEventType::FixityCheck => "fix",
        }
    }
}

/// Outcome of a [`PreservationEvent`] (0.58b F6: `success`; `failure` reserved for future writers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreservationOutcome {
    Success,
    Failure,
}

/// One object touched or verified by a [`PreservationEvent`] (`{ ref, digest }`, 0.58b F6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PreservationObject {
    #[serde(rename = "ref")]
    pub r#ref: String,
    pub digest: String,
}

/// Structured migration provenance attached to a `migration` [`PreservationEvent`] (0.58b F2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MigrationEventSummary {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_sha256s: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_digests: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_copies: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable_retirement_digests: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmatched_relay_entries: Vec<String>,
    /// Count of gitignored/local-only SSH retirements (redacted: private paths & raw hashes never emitted).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub local_only_retired_count: usize,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Fifteenth closed record kind (`preservation_event`, generation 1, 0.58b F6):
/// records PREMIS 3.0 preservation actions (`policy assignment`,
/// `digital signature validation`, `migration`, `fixity check`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PreservationEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_type: PreservationEventType,
    pub outcome: PreservationOutcome,
    pub detail: String,
    pub objects: Vec<PreservationObject>,
    pub operation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_summary: Option<MigrationEventSummary>,
}

impl PreservationEvent {
    pub fn new(
        envelope: Envelope,
        event_type: PreservationEventType,
        outcome: PreservationOutcome,
        detail: impl Into<String>,
        objects: Vec<PreservationObject>,
        operation_id: impl Into<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::PreservationEvent);
        Self {
            envelope,
            event_type,
            outcome,
            detail: detail.into(),
            objects,
            operation_id: operation_id.into(),
            idempotency_key: None,
            on_behalf_of: None,
            quoted_from: None,
            migration_summary: None,
        }
    }
}

impl CanonRecord for PreservationEvent {
    const KIND: RecordKind = RecordKind::PreservationEvent;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}
