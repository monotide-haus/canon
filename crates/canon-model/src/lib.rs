//! `canon-model`: canon's closed, versioned artifact-family types (S1).
//!
//! Every record kind carries the shared [`envelope::Envelope`]
//! (`{schema, kind, at, actor}`, never a bare `by` string); the nine
//! join-spine keys ([`ids`]) tie every kind together; [`evidence`]
//! implements "malformed evidence is no evidence" (skip + violation,
//! never panic); [`work_event`] holds the events of a work,
//! [`item_event`] the lines about an item, and [`directive_event`]
//! those about a directive.
//!
//! JSON-schema export ([`schema_export`]) and the generated join-spine
//! doc ([`join_spine_doc`]) are both driven by [`gen`], which the
//! `xtask` binary (`src/bin/xtask.rs`, `cargo xtask check-generated`)
//! and this crate's own tests both call — so drift between the
//! committed `JOIN_SPINE.md`/`schemas/*.schema.json` output and the
//! Rust source fails `cargo test --workspace`, not just a separate,
//! easy-to-forget CI step.

pub mod approval;
pub mod directive_event;
pub mod envelope;
pub mod envelope_check;
pub mod evidence;
pub mod evidence_file;
pub mod family;
pub mod files;
pub mod fold;
pub mod gen;
pub mod ids;
pub mod item_event;
pub mod jcs;
pub mod join_spine_doc;
pub mod kind_registry;
pub mod layout;
pub mod milestone_event;
pub mod path_glob;
pub mod paths;
pub mod project;
pub mod provenance;
pub mod records;
pub mod schema_export;
pub mod secret_scan;
pub mod server;
pub mod short;
pub mod timestamp;
pub mod trust;
pub mod work_event;
pub mod works_place;

pub use approval::{
    build_dsse_envelope, decode_ed25519_signature, decode_spki_base64, dsse_pae,
    ed25519_raw_public_key, ed25519_spki_der, ed25519_spki_fingerprint, sha256_digest, ApprovalKey,
    DsseEnvelope, DsseSignature, RetiredApproval, RiskApprovalStatement, SignatureDecodeError,
    StrategyPromotionStatement, StrategyRollbackStatement, ED25519_ALGORITHM, ED25519_SPKI_LEN,
    ED25519_SPKI_PREFIX, RISK_APPROVAL_PAYLOAD_TYPE, STRATEGY_PROMOTION_PAYLOAD_TYPE,
    STRATEGY_ROLLBACK_PAYLOAD_TYPE,
};
pub use directive_event::{DirectiveContent, DirectiveEvent};
pub use envelope::{
    Actor, AdvisoryMark, CanonRecord, Envelope, PassedRefusal, RecordActivity, RecordKind,
    SessionOrigin,
};
pub use evidence::{
    validate_evidence, validate_evidence_batch, EvidenceViolation, FailureClass, RawRecord,
};
pub use fold::{fold_to_current_state, BindingSnapshot, FoldedState};
pub use ids::{
    regime_key, ChangeId, DirectiveEventId, ItemEventId, JoinKeyError, MilestoneEventId, PrNumber,
    ProjectId, RegimeKey, ReviewId, RoleId, RunId, ScenarioId, SessionId, Sha, SpecDigest,
    SubjectId, TaskId, TotalOrder, WorkEventId, WorkId, WorkflowEventId,
};
pub use item_event::{ItemContent, ItemEvent};
pub use jcs::{canonicalize_value, is_valid_jcs_digest, record_jcs_digest};
pub use milestone_event::{MilestoneContent, MilestoneEvent, MilestoneHealth};
pub use provenance::{
    decision_authority, delegation_authority, is_ticket_reference, is_valid_authority,
    policy_authority, validate_quote_source, ApprovalMeaning, EvidenceJudgmentKind, QuotedFrom,
    RecordPointer, TextQuote, UNAPPROVED_POLICY_AUTHORITY, UNRECORDED_AUTHORITY,
};
pub use records::{
    ActDelegation, ApprovalRelay, AuditResult, BriefOverride, Change, ChangeDecision, ChangeState,
    ChangeStatus, CheckPin, CiReport, CiRun, CiRunCase, CiRunRecord, ContextSnapshot, Divergence,
    DivergenceFields, DivergenceStatus, EditsSinceReview, Escalation, EvidenceApproval,
    EvidenceAttachment, EvidenceAudit, EvidenceCheck, EvidenceCheckKind, EvidencePin,
    EvidenceRecord, EvidenceVerdict, Finding, FindingDisposition, FindingSettlement,
    FindingSeverity, FindingStage, FirstFixed, FixSeen, HotfixInfo, MigrationEventSummary,
    PinnedSpec, PlanReview, PlanVerdict, PlanVerdictError, PolicySnapshot, PreservationEvent,
    PreservationEventType, PreservationObject, PreservationOutcome, ProofLevel, ProvenanceRef,
    ReferenceWaiver, Reopen, ReportFormat, ReportOutcome, Review, ReviewArtifact, ReviewOutcome,
    ReviewPins, Run, RunLineage, RunStatus, Scenario, ScenarioDecision, ScenarioState,
    ScenarioStep, SettledReference, SettledTarget, SkillSnapshot, StatusOverride, StatusReason,
    StepOrigin, StepState, StrategyItem, StrategyPromotionApproval, StrategyRef,
    StrategyRollbackApproval, Subject, SubjectStatus, SubjectStepStatus, SurfaceFidelity,
    SurfaceFidelityError, SurfaceReview, SurfaceVerdict, SurfaceVerdictError, Task, TaskStatus,
    Trajectory, VerifyVerdict, WaivedViolation,
    WorkflowEvent, WorkflowEventKind,
};
pub use trust::{FlaggedOverlay, TrustLifecycle};
pub use work_event::{
    AttributionMethod, ChangeEntry, DemandOutcome, ObservationKind, ObservationSurface,
    RevalidationVerdict, UnmetEntry, VarianceReason, WaitKind, WaitSplitStatus, WorkContent,
    WorkEvent, WorkRevalidation,
};

#[cfg(test)]
mod fixtures;
