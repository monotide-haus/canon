//! The record kinds (task 1.2), but for `WorkEvent`, which has a module of
//! its own: [`crate::work_event`].
//!
//! Every type here composes [`Envelope`] via `#[serde(flatten)]` and
//! implements [`CanonRecord`]; every join-spine-key-shaped field uses
//! the matching newtype from [`crate::ids`], never a bare `String`.
//!
//! Field scope note: S1 owns the closed *kind set* and the join-spine
//! keys (design D1/D3) — the exact business-field shape of e.g. a
//! `Divergence` beyond its join keys and fold-ordering fields is
//! intentionally minimal here. Faithfully replicating the donor parity
//! harness's full axis-2 port-conformance system (manifest/review/
//! remediation JSONL) is real migration-mapping work that belongs to
//! S11 ("the donor parity harness is the FIRST migration target"), not
//! S1; these types carry the join keys and
//! fold-ordering fields S11 will need, without claiming to already be
//! that migration.

use serde::Deserialize;

#[cfg(doc)]
use crate::envelope::{CanonRecord, Envelope};

mod change;
mod change_state;
mod ci_run;
mod divergence;
mod evidence;
mod finding;
mod finding_disposition;
mod finding_settlement;
mod preservation;
mod review;
mod run;
mod scenario;
mod scenario_state;
mod strategy;
mod subject;
mod task;
mod trajectory;
mod workflow_event;

pub use change::{Change, ChangeStatus};
pub use change_state::{ChangeDecision, ChangeState, EditsSinceReview, ReferenceWaiver};
pub use ci_run::{CiRunCase, CiRunRecord};
pub use divergence::{Divergence, DivergenceFields, DivergenceStatus};
pub use evidence::{
    AuditResult, BriefOverride, CiReport, CiRun, EvidenceApproval, EvidenceAttachment,
    EvidenceAudit, EvidenceCheck, EvidenceCheckKind, EvidenceRecord, EvidenceVerdict, ProofLevel,
    ReportFormat, ReportOutcome,
};
pub use finding::Finding;
pub use finding_disposition::{FindingDisposition, FindingSeverity};
pub use finding_settlement::{FindingSettlement, SettledReference, SettledTarget};
pub use preservation::{
    MigrationEventSummary, PreservationEvent, PreservationEventType, PreservationObject,
    PreservationOutcome,
};
pub use review::{
    ActDelegation, ApprovalRelay, CheckPin, Escalation, EvidencePin, FindingStage, FirstFixed,
    FixSeen, PinnedSpec, PlanReview, PlanVerdict, PlanVerdictError, ProvenanceRef, Review,
    ReviewArtifact, ReviewOutcome, ReviewOutcomeError, ReviewPins, SurfaceFidelity,
    SurfaceFidelityError, SurfaceReview, SurfaceVerdict, SurfaceVerdictError,
};
pub use run::{
    ContextSnapshot, PolicySnapshot, Run, RunLineage, RunStatus, SkillSnapshot, StrategyRef,
};
pub use scenario::{Scenario, ScenarioStep, StepOrigin};
pub use scenario_state::{ScenarioDecision, ScenarioState};
pub use strategy::{StrategyItem, StrategyPromotionApproval, StrategyRollbackApproval};
pub use subject::{
    HotfixInfo, Reopen, StatusOverride, StatusReason, StepState, Subject, SubjectStatus,
    SubjectStepStatus, WaivedViolation,
};
pub use task::{Task, TaskStatus};
pub use trajectory::Trajectory;
pub use workflow_event::{VerifyVerdict, WorkflowEvent, WorkflowEventKind};

/// Deserialize a PRESENT field's value into `Some(T)`, rejecting an
/// explicit JSON `null`. Serde invokes a `deserialize_with` ONLY for a
/// key that is actually present; a MISSING key is handled by the field's
/// `#[serde(default)]` (→ `None`). So pairing this with `default` gives
/// the three-way read (design D9 / R3, `gate-native-record-fields` spec):
/// absent key → `None` (safe default), present well-formed → `Some(T)`,
/// present `null` (or any malformed value) → this whole record's
/// `Deserialize` fails, so it lands as `malformed-evidence` rather than
/// silently collapsing to the absent default (which would let a
/// `"flagged": null` dodge the human-only flag ratchet).
fn present_value<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

fn deserialize_sha256_hex<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(serde::de::Error::custom(format!(
            "attachment sha256 {s:?} is not 64 lowercase hex characters"
        )));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use crate::envelope::{Actor, Envelope, RecordKind};
    use crate::ids::{ProjectId, RoleId};

    /// Every round-trip fixture below builds its envelope at the kind's
    /// OWN current generation ([`RecordKind::schema_version`]) — never a
    /// hardcoded `1`, which would silently assert a generation the
    /// writers no longer stamp once a kind is bumped
    /// (`s38-evidence-bearing-memory`).
    pub(crate) fn envelope(kind: RecordKind) -> Envelope {
        Envelope::current(
            kind,
            Utc::now(),
            Actor::new("codex-cli", RoleId::parse("implementer").unwrap()),
        )
    }

    pub(crate) fn project_id() -> ProjectId {
        ProjectId::parse("root").unwrap()
    }

    macro_rules! round_trip_test {
        ($fn_name:ident, $value:expr) => {
            #[test]
            fn $fn_name() {
                let original = $value;
                let json = serde_json::to_value(&original).unwrap();
                assert!(json.get("schema").is_some());
                assert!(json.get("kind").is_some());
                assert!(json.get("at").is_some());
                let actor = json
                    .get("actor")
                    .and_then(|a| a.as_object())
                    .expect("actor object");
                assert!(actor.get("agent_id").is_some());
                assert!(actor.get("role").is_some());
                let round_tripped = serde_json::from_value(json).unwrap();
                assert_eq!(original, round_tripped);
            }
        };
    }

    pub(crate) use round_trip_test;
}
