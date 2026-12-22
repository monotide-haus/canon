//! `canon-ingest`: the plan-dialect adapters behind `canon ingest-plans`,
//! the artifact adapters behind `canon ingest-records`, and the brief
//! and markdown readers the workflow shares.
//!
//! [`artifact_adapter::ArtifactAdapter`] is a DISTINCT, verdict-deriving
//! adapter family (S4): reads a review/CI/handoff/task-state artifact
//! -> normalized [`artifact_adapter::ArtifactEvent`]s keyed by the S1
//! join spine, which [`verdict::derive_verdict`] folds into an optional
//! `{role, polarity, becomes}` verdict. [`artifact_registry`] is its
//! adapter registry — S4's FOUNDATION wave freezes
//! this trait + the verdict-mapping table + `canon_model::ids::regime_key`;
//! wave-2 appended the concrete adapters (ledger, divergence,
//! handoff) without touching any of it.
//!
//! `artifact_adapters` holds the concrete implementations themselves,
//! registered in [`artifact_registry`].
//!
//! [`plan_adapter::PlanAdapter`] is the third connector family (s17
//! P1, design D1): reads a foreign PLAN dialect (a `superpowers` plan
//! doc) and normalizes it into `Change`/
//! `Task` record CANDIDATES — plan STATE, not verdict events.
//! `plan_registry` is its static registry; `plan_adapters` holds the
//! concrete dialect adapters (mirrors `artifact_adapters`'s per-adapter
//! layout) and `plan_adapters::change_dir`, the change-directory engine
//! canon's own `.canon/changes` runs on.
//! [`task_rows`] is canon's own dialect-neutral checkbox-row grammar
//! (s35 `gate-plan-dialect-seam`, design D2) — the SINGLE reader +
//! writer `plan_adapters::{change_dir, superpowers}` and
//! `plan_writeback` share, formerly split
//! between `canon-gate::checkbox` and this crate's own read-only mirror.
//! [`plan_writeback::PlanWriteBack`] is s35's per-dialect write-back
//! capability (locate/flip/typed-atoms-path); canon-gate keeps only the
//! dialect-free evidence decision.
//!
//! This crate has no storage dependency (pure scan/parse domain logic).

pub mod artifact_adapter;
pub mod artifact_adapters;
pub mod artifact_registry;
pub mod brief;
pub mod contract;
pub mod digest;
pub mod markdown;
pub mod plan_adapter;
pub mod plan_adapters;
pub mod plan_registry;
pub mod plan_selftest;
pub mod plan_writeback;
pub mod scanner;
pub mod task_rows;
pub mod verdict;

pub use artifact_adapter::{
    ArtifactAdapter, ArtifactEvent, ArtifactEventKind, ArtifactJoinKey, ArtifactParseOutcome,
    ArtifactSourceHandle,
};
pub use artifact_registry::{registry as artifact_adapter_registry, ArtifactAdapterEntry};
pub use plan_adapter::{PlanAdapter, PlanParseOutcome, PlanSourceConfig, PlanSourceHandle};
pub use plan_registry::{
    find as find_plan_adapter, native as native_plan_adapter, registry as plan_adapter_registry,
    PlanAdapterEntry, NATIVE_DIALECT,
};
pub use plan_writeback::{
    reject_multi_line_note, FlipDocOutcome, PlanTaskLocation, PlanWriteBack, WriteBackError,
};
pub use verdict::{attach_regime_key, derive_verdict, Becomes, Polarity, Verdict, VerdictRow};
