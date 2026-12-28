//! `canon context [--repo <dir>] [--json]` (S12 `context-authoring-surface`):
//! the authoring surface an agent needs BEFORE writing any canon artifact —
//! record kinds + envelope fields, enum domains, join-key grammars,
//! partition layout, policy-derived requirements, and a capability version.
//!
//! # Ported from the donor authoring-surface implementation (operator-attributed port)
//! Generalizes the donor authoring-surface tool's two-phase "resolve
//! once, render twice" flow and its compact-outline shape from the
//! donor's single DSL document to canon's whole artifact family
//! (design D1/D3/D5):
//! - `resolve_surface` mirrors `run_context`'s own structure — ported
//!   from the donor's `run_context`:
//!   resolve once (there, `build_input`/`fold_env`; here,
//!   `SchemaRegistry::load`/`PolicyResolution::resolve`), then hand the ONE
//!   resolved value to either renderer — never a second resolution path per
//!   output mode.
//! - The `ContextReport` BTreeMap-everywhere/sorted-array determinism
//!   contract (design D3) is `authoring_surface`'s own doc comment, ported
//!   verbatim in spirit — ported from the donor's `authoring_surface`.
//! - `render_outline` mirrors `context_outline`'s compact, per-section
//!   "name list, then one indented line per entry" shape — ported from
//!   the donor's `context_outline`.
//!
//! # The three S12 invariants (design, proposal.md)
//! 1. **Capability query, not validation** — [`resolve_surface`] never runs
//!    `canon format`'s corpus walk or `canon gate`'s evidence-corpus read
//!    (`canon_gate::GateContext::load` is never called here); a repo whose
//!    corpus fails `canon format` still gets a full, unchanged surface.
//! 2. **Same registry as the validator** — [`resolve_surface`] calls exactly
//!    `canon_policy::SchemaRegistry::load()` and
//!    `canon_gate::PolicyResolution::resolve(repo, &registry)`, the SAME two
//!    calls `canon format`/`canon gate` make (`canon_gate::context::GateContext::load`
//!    calls the identical `PolicyResolution::resolve(&ctx.repo, registry)`) —
//!    no second, independently-loaded copy of schema or policy data. S10
//!    part2 extends this invariant to the typed authoring vocabulary
//!    (design.md D3): [`resolve_surface`] also calls exactly
//!    `canon_vocab::resolve_snapshot(repo, None)` — the SAME function
//!    `canon-vocab`'s own checker calls to validate a typed task-atom
//!    file (`crate::gate`'s typed evidence path, task 4.4,
//!    calls it again fresh at gate time for the identical reason) — so
//!    [`ContextReport::vocab`] can never diverge from what a typed
//!    atom is actually checked against.
//! 3. **Deterministic output** — every map below is a `BTreeMap` (key-sorted
//!    by construction) and every array is sorted or built from an already-
//!    sorted source; `render_json`/`render_outline` both read the one
//!    resolved [`ContextReport`] value, never re-resolving anything.
//!    [`canon_vocab::CapabilitySnapshot`] holds the same discipline
//!    end-to-end (every map a `BTreeMap`), so embedding it verbatim in
//!    [`ContextReport`] introduces no new non-determinism.

mod config;
mod outline;
mod resolve;
mod surface;

pub(crate) use config::validate_places;
pub use config::{
    canon_yaml_problems, discover_repo_root, needs_config, require_config, resolve_canon_yaml,
    resolve_repo_root, validate_config, CONFIG_EXEMPT,
};
pub use outline::{render_json, render_outline, selftest};
pub use resolve::{
    require_audit_line, require_ci_run_line, require_proof_line, resolve_surface,
    spec_coverage_surface,
};
pub use surface::{
    CelSurface, CommandSurface, ContextReport, EvidenceBindingSurface, FamilySurface, KindSurface,
    LintSurface, PartitionLayout, PolicyFieldSurface, PolicyFlatValue, PolicySurface,
    RequireAuditSurface, RequireCiRunSurface, RequireProofSurface, RequireReviewSurface,
    ReviewRequirementSurface, ReviewSurface, ReviewsSurface, RiskTierSurface, SpecCoverageSurface,
    StalenessSurface, VocabularySurface,
};

/// The authoring-surface CAPABILITY version — `canon context`'s own
/// outline/JSON contract version, deliberately NOT any record kind's
/// `Envelope.schema`. Those became genuinely per-kind in
/// `s38-evidence-bearing-memory` (`Task` is generation `2`, every other
/// kind `1`), which is exactly the day this doc anticipated: each
/// [`KindSurface::schema_version`] is now the lookup
/// [`canon_model::RecordKind::schema_version`] answers, so the surface
/// can never advertise a generation nothing writes, while this constant
/// keeps describing the CLI surface itself (design D1's "resolve, then
/// render" split — the registry call site stays singular either way).
/// Bumped to `3` for the effect-aware `risk_tiers` policy projection,
/// to `4` for the `review` section (issue #2), and to `5` when
/// `policy.spec_coverage`, `policy.evidence_binding`, and
/// `review.requireReview` became typed JSON objects instead of one-line
/// summaries.
///
/// Bumped to `6` (0.28): `commands` (the command index, from the generated
/// spec) and `families` joined the surface, the evidence kind is named
/// `evidence` (what `--kind` takes), and each kind carries its schema link.
const CURRENT_CAPABILITY_VERSION: u32 = 6;

/// Resolution-time options beyond the repo root itself. Empty today —
/// `canon context` takes only `--repo`/`--json`, and `--json` selects a
/// RENDERER, never a resolution input (design D5). `role` is `--as`: it
/// narrows `commands` to that role's leaves and nothing else — `CANON_ROLE`
/// never reaches the context.
#[derive(Debug, Clone, Copy, Default)]
pub struct ContextOptions {
    pub role: Option<crate::role::Role>,
}
