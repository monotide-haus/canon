//! `canon-gate`: the trust spine — two-layer covered-vs-green evidence
//! gating over any `EvidenceRecord`-shaped corpus (S5, generalizing
//! the donor parity harness; the audited parity-harness pattern is the
//! source cited throughout
//! this crate's modules).
//!
//! # Wave scope
//! FOUNDATION landed [`failure_class`]/[`trust_ladder`]/[`policy`]/
//! [`context`] — the [`FAILURE_CLASSES`]/[`GateCtx`]/[`GateContext`]/
//! [`GateCheck`] seam every check builds against. Wave 2 landed the
//! concrete checks: [`coverage`] (D3a), [`ledger`] (D3b), [`staleness`]
//! (D4/A3), [`trust`] (D21's `TrustLadderCheck`/`ReleaseTrustCheck` +
//! the flag-clear ratchet), [`promote`] (O13 staging→committed),
//! [`checkbox`]/[`markers`] (`gated-task-completion`'s evidence-gated
//! flip + fabrication scanning), and [`hooks`] (the D8 hook-seam merge
//! logic + the generic pre-commit script). Wave 2-part2 (this commit)
//! completes S5: [`dispatch`] (the [`GateCheck`] set `canon gate check`
//! and this crate's own selftest both assemble from) and [`selftest`]
//! (the fixture corpus + exact-set-match oracle proving every
//! [`FAILURE_CLASSES`] string actually fires). The additive [`risk`]
//! check reuses `uncovered-cell` for effect-aware approval deficits
//! without widening that closed vocabulary — see its module doc for the
//! separate `risk_tiers` policy semantics. This is the
//! `s5-trust-spine-gate` change's tasks. `canon-cli`'s `canon
//! gate check`/`task`/`promote`/`install-hooks`/`selftest` subcommands
//! (`crates/canon-cli/src/gate/mod.rs`) are the CLI wiring over this crate's
//! library surface — this crate ships the gate logic, never a CLI
//! parser of its own.
//!
//! # s15 P3b: the former INTERFACE REQUESTS to canon-model are closed
//! Two gaps this crate's module docs used to name as open S1 requests
//! — `lifecycle`/`flagged` fields (design decision 2) and a staleness
//! surface-ref field — are CLOSED as of s15 P1/P3b:
//! `canon_model::EvidenceRecord` carries all five natively
//! (`lifecycle`/`flagged`/`evidence_sha`/`surface_ref`/`run_seq`,
//! design D9), and [`trust`]/[`staleness`] read them directly off
//! `ctx.evidence` — no more raw-JSON companion re-scans for these five
//! (see [`trust`]'s and [`staleness`]'s own module docs for the
//! three-way absent/well-formed/malformed read). [`trust_ladder`] now
//! only re-exports the two DATA types from `canon_model` so
//! [`TrustLadderState`]/[`TrustRung`] keep compiling
//! unchanged. [`ReleaseTrustCheck`]'s `class` companion is NOT one of
//! the five migrated fields and stays a raw-JSON companion read
//! (`trust`'s own module doc).

pub mod acceptance;
pub mod alcoa;
pub mod approval;
pub mod artifact_store;
pub mod asked;
pub mod audit;
pub mod checkbox;
pub mod ci_run;
pub mod ci_run_staleness;
pub mod context;
pub mod coverage;
pub mod derived;
pub mod design_doc;
pub mod design_doc_number;
pub mod dispatch;
pub mod evidence_binding;
pub mod exception_status;
pub mod failure_class;
pub mod formal_check;
pub mod freshness;
pub mod history;
pub mod hooks;
pub mod ledger;
pub mod lint;
pub mod markers;
pub mod policy;
pub mod policy_keys;
pub mod promote;
pub mod proof;
pub mod remedy;
pub mod report;
pub mod review_gate;
pub mod review_round_cap;
pub mod risk;
pub mod scenario_lifecycle;
pub mod selftest;
pub mod set_aside;
pub mod spec_coverage;
pub mod staleness;
mod test_tree;
pub mod trust;
pub mod trust_ladder;

pub use approval::{
    AllowedSigner, ApprovalError, RiskApprovalBinding, find_authorized_signer,
    find_signer_by_principal, load_allowed_signers, verify_and_wrap_signature, verify_ed25519_pae,
    verify_risk_approval_envelope, verify_strategy_promotion_envelope,
    verify_strategy_rollback_envelope,
};
pub use artifact_store::{
    ArtifactStoreCheck, DEFAULT_MAX_ARTIFACT_MIB, MAX_ARTIFACT_FLAG, UnstoredAttachment,
    unstored_attachments,
};
pub use audit::AuditCheck;
pub use canon_model::{FlaggedOverlay, TrustLifecycle};
pub use checkbox::{TaskFlipDecision, gate_task};
pub use context::{GateCheck, GateContext, GateContextError, GateCtx};
pub use coverage::CoverageCheck;
pub use derived::Derived;
pub use dispatch::check_set;
pub use evidence_binding::{
    BindingGap, BindingSummary, EvidenceBindingCheck, binding_summary, strength_of,
};
pub use failure_class::{FAILURE_CLASSES, FailureClass, Violation};
pub use formal_check::{
    AddedAssumption, FormalChanges, MODEL_CHANGED, MODEL_MISSING, RemovedProperty,
    current_model_digest, formal_changes, formal_changes_scoped, is_safe_model_path,
    model_digest_violations, read_model_bytes,
};
pub use hooks::{HookEntry, InstallOutcome, PRE_COMMIT_SCRIPT, install_hooks};
pub use ledger::{CellKey, LedgerCheck, LedgerEntry, latest_verdicts, verdicts_of};
pub use lint::options::{AuditRate, BindingStrength};
pub use lint::{LintPolicy, RuleId};
pub use markers::{
    EvidenceNote, FABRICATION_BLOCKLIST, evidence_note_of, scan_fake_markers, scan_note_text,
};
pub use policy::{
    Advisory, AllowedSignersError, FromPolicyValue, PolicyDiagnostic, PolicyField,
    PolicyResolution, PolicyResolveError, RiskTierRule, advisory_in, allowed_signers_path,
};
pub use policy_keys::PolicyKeysCheck;
pub use promote::{
    PromoteReport, Promoted, Refused, RunSeqAssignment, STAGED_KINDS, StagedAssignment, StagedKind,
    promote, promote_only, promote_staged,
};
pub use report::{GateFailureClass, GateReport, GateViolation};
pub use review_gate::{
    FindingIdConflictCheck, ReviewAdvisory, duplicate_finding_ids, review_advisories,
};
pub use review_round_cap::{ReviewCap, ReviewRoundCapCheck};
pub use risk::{
    ArtifactPathsError, DsseEnvelopeCheck, GateAdvisory, RiskApprovalCheck, artifact_changed_paths,
    collect_advisories,
};
pub use selftest::{FixtureOutcome, SelftestReport};
pub use staleness::StalenessCheck;
pub use trust::{
    FlagClearRejected, HUMAN_ROLE, ReleaseTrustCheck, TrustLadderCheck, attempt_clear,
    is_human_actor,
};
pub use trust_ladder::{TrustLadderState, TrustRung};
