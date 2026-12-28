//! The authoring surface as a value: the types `canon context` answers with.

use std::collections::{BTreeMap, BTreeSet};

use canon_vocab::CapabilitySnapshot;
use schemars::JsonSchema;
use serde::Serialize;

#[cfg(doc)]
use crate::context::resolve_surface;
use crate::json_out::Report;
#[cfg(doc)]
use canon_gate::PolicyResolution;

/// The name layout one record kind's files follow in every store —
/// design D3's `partition: LayoutDescriptor`, built from
/// [`RecordKind::partition_template`] (canon-model's component table — never
/// a second, hand-written layout table).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PartitionLayout {
    /// The path template, e.g. `kind=change/{change_id}_{digest8}.json`.
    pub template: String,
}

/// One record kind's authoring shape: the fields an agent must supply, the
/// partition it lands in, and its current schema version.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KindSurface {
    /// This kind's CURRENT format generation, read straight from
    /// [`canon_model::RecordKind::schema_version`] — never a
    /// hand-maintained copy, so `canon context` can never advertise a
    /// generation no writer stamps (`s38-evidence-bearing-memory`).
    pub schema_version: u32,
    /// Every top-level field name this kind's record carries (envelope
    /// fields `schema`/`kind`/`at`/`actor` flattened alongside the kind's
    /// own business fields — `#[serde(flatten)]` puts them all in the same
    /// JSON object, so "envelope fields" for authoring purposes means the
    /// whole top-level shape) mapped to whether it is required.
    pub envelope_fields: BTreeMap<String, bool>,
    pub partition: PartitionLayout,
    /// The kind's JSON Schema, relative to the repository root of canon itself.
    pub schema: String,
    /// PREMIS 3.0 event-type vocabulary mapping for `preservation_event` (0.58b F6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub premis: Option<canon_model::kind_registry::PremisEventMapping>,
}

/// One artifact family (the files under `spec/`: ledger, divergences,
/// inventory, feature provenance, policy) and the record kinds that share its
/// name.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FamilySurface {
    /// `FamilyKind::as_str()`.
    pub family: String,
    /// The family's JSON Schema, next to the record kinds' schemas.
    pub schema: String,
    /// The record kinds (as `--kind` names them) whose wire name is this family's.
    pub record_kinds: Vec<String>,
}

/// One command a caller may run: a leaf of the generated spec, compact.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandSurface {
    /// The canonical space-separated path, e.g. `evidence add`.
    pub command: String,
    /// `read`, `write` or `destructive`.
    pub effect: &'static str,
    /// The roles whose steps use the command; empty means humans only.
    pub roles: Vec<crate::role::Role>,
    pub about: Option<String>,
    /// One runnable invocation.
    pub example: Option<&'static str>,
}

/// One `policy.yaml` field's authoring-time shape: either a fixed value or
/// a CEL predicate's source (never its evaluated result — [`resolve_surface`]
/// has no specific artifact to evaluate against, only the repo's resolved
/// policy shape, matching invariant 1's "describes what CAN be authored").
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolicyFieldSurface {
    Flat {
        /// The fixed value (the value itself is a [`serde_json::Value`] in memory; its schema is [`PolicyFlatValue`]).
        #[schemars(with = "PolicyFlatValue")]
        value: serde_json::Value,
    },
    Cel {
        expression: String,
    },
}

/// What a fixed `policy.yaml` field can be: a flag, a count, a ratio or a name (a trust level).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum PolicyFlatValue {
    Flag(bool),
    Count(u64),
    Ratio(f64),
    Name(String),
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct StalenessSurface {
    /// `off`, `warn` or `require` (`staleness.mode`; `require` when absent).
    pub mode: String,
    pub max_commits_behind: PolicyFieldSurface,
    pub surface_scoped: PolicyFieldSurface,
}
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RiskTierSurface {
    pub rank: u32,
    pub paths: Vec<String>,
    pub effects: Vec<String>,
    pub min_human_approvals: u32,
}

/// `spec_coverage.require_review` in the `policy` section, keyed like
/// `policy.yaml`. `scope` is the resolved status list (the default
/// `[verifying, shipped]` when the key is omitted); empty means every
/// scenario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RequireReviewSurface {
    pub scope: Vec<String>,
    pub distinct_actor: bool,
    pub block_on_findings: bool,
}

/// `spec_coverage.require_audit` in the `policy` section, keyed like
/// `policy.yaml` (0.15 D3). `scope` is the resolved status list (the
/// default `[verifying, shipped]` when the key is omitted); empty means
/// every scenario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RequireAuditSurface {
    pub rate: serde_json::Number,
    pub seed: String,
    pub scope: Vec<String>,
}

/// `spec_coverage.require_ci_run` in the `policy` section, keyed like
/// `policy.yaml` (0.40). `scope` is the resolved status list (the default
/// `[shipped]` when the key is omitted); empty means every scenario.
/// `min_cases` is omitted when the policy sets none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RequireCiRunSurface {
    pub scope: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_cases: Option<u64>,
}

/// `spec_coverage.require_proof` in the `policy` section, keyed like `policy.yaml` (0.56). `scope` is
/// the resolved status list (the default `[verifying, shipped]` when the key is omitted); empty means
/// every scenario. `mode` is `require` or `warn`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RequireProofSurface {
    pub scope: Vec<String>,
    pub mode: &'static str,
}

/// The same requirement in the camelCase `review` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRequirementSurface {
    pub scope: Vec<String>,
    pub distinct_actor: bool,
    pub block_on_findings: bool,
}

/// `spec_coverage`, keyed like `policy.yaml`. Serialized untagged: an
/// active section is its fields; a present-but-unusable one is
/// `{"invalid": "<detail>"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum SpecCoverageSurface {
    Active {
        require_evidence: bool,
        /// Empty means every scenario.
        scope: Vec<String>,
        exclude_lanes: Vec<String>,
        require_cases: Vec<String>,
        /// `null` when the sub-section is absent.
        require_review: Option<RequireReviewSurface>,
        /// Omitted when the sub-section is absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        require_audit: Option<RequireAuditSurface>,
        /// Omitted when the sub-section is absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        require_ci_run: Option<RequireCiRunSurface>,
        /// Omitted when the sub-section is absent.
        #[serde(skip_serializing_if = "Option::is_none")]
        require_proof: Option<Box<RequireProofSurface>>,
    },
    Invalid {
        invalid: String,
    },
}

/// `experimental.evidence_binding`, keyed like `policy.yaml` (`case`,
/// `lane`, `scope`; each empty means unfiltered). Untagged like
/// [`SpecCoverageSurface`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum EvidenceBindingSurface {
    Active {
        mode: &'static str,
        strength: &'static str,
        case: Vec<String>,
        lane: Vec<String>,
        scope: Vec<String>,
    },
    Invalid {
        invalid: String,
    },
}

/// `reviews:` (0.61), keyed like `policy.yaml` (`max_rounds`, `since`). Untagged like [`SpecCoverageSurface`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ReviewsSurface {
    Active {
        max_rounds: u32,
        /// The cap's start time (0.61.5), in UTC. Skipped when the policy sets none.
        #[serde(skip_serializing_if = "Option::is_none")]
        since: Option<String>,
    },
    Invalid {
        invalid: String,
    },
}

/// `lint:` (0.72): the lanes left out, and every rule with its level, its options and since when it is so, those the policy
/// does not set included.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LintSurface {
    pub exclude_lanes: Vec<String>,
    pub rules: Vec<crate::lint_view::RuleLine>,
    /// The rules the policy sets: the outline names only these.
    #[serde(skip)]
    pub(crate) set: BTreeSet<&'static str>,
}

/// `canon_gate::PolicyResolution`'s own fields, summarized field-by-field
/// via [`PolicyFieldSurface`] — one Rust field per `PolicyResolution` field,
/// so the mapping between "what the gate resolved" and "what context shows"
/// stays traceable by name, never a re-derived shape.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PolicySurface {
    pub trust_required: BTreeMap<String, PolicyFieldSurface>,
    pub trust_sample: BTreeMap<String, PolicyFieldSurface>,
    pub staleness: StalenessSurface,
    pub risk_routing: BTreeMap<String, PolicyFieldSurface>,
    pub risk_tiers: BTreeMap<String, RiskTierSurface>,
    /// s44's opt-in spec-corpus requirement. `None` (JSON `null`) = the
    /// section is absent, which is a DIFFERENT fact from
    /// `require_evidence: false` and stays distinguishable here: an
    /// author needs to see whether the repo opted in at all.
    pub spec_coverage: Option<SpecCoverageSurface>,
    /// `experimental.evidence_binding`. Skipped when absent (off by
    /// default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_binding: Option<EvidenceBindingSurface>,
    /// `reviews:` (0.61), the review round cap. Skipped when absent (no round is capped).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviews: Option<ReviewsSurface>,
    /// The lint rules (0.72), as `canon policy get` shows them.
    pub lint: LintSurface,
    /// `PolicyResolution::is_clean()` — whether `policy.yaml` loaded with
    /// zero problems for this repo.
    pub clean: bool,
    /// `PolicyDiagnostic::to_string()` per problem `resolve()` recorded,
    /// in the order `resolve()` encountered them (deterministic per repo
    /// state, matching invariant 3 — this is never sorted, since it is
    /// already reproducible byte-for-byte on an unchanged repo).
    pub diagnostics: Vec<String>,
}

/// canon-vocab's own resolved capability snapshot (design.md D3, S10 part2
/// task 6.1): folded in verbatim from the SAME `canon_vocab::resolve_snapshot`
/// call the checker itself resolves against — no second, independently
/// re-derived projection of the typed authoring vocabulary (invariant 2).
/// `profile` is always `None` (the project's own `defaultProfile`, or
/// `"default"` with no `canon.project.yaml` at all) — `canon context` has
/// no `--profile` flag of its own yet; a future one would thread straight
/// through `resolve_surface`'s existing `(repo, opts)` shape without
/// touching this struct.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VocabularySurface {
    /// The resolved directive/enum/evidence-kind index a typed task-atom
    /// file is checked against right now — the exact
    /// value `crate::gate`'s typed evidence path (task 4.4) re-resolves
    /// fresh at gate time for the identical reason (Risks section: policy
    /// is the live source of truth, never an authoring-time snapshot).
    pub snapshot: CapabilitySnapshot,
    /// `canon_vocab::checker::Diagnostic` (plugin load/activation
    /// problems the resolution itself hit — a malformed
    /// `canon.project.yaml`, an unresolvable `depends` range),
    /// stringified one-per-entry in resolution order — mirrors
    /// `PolicySurface::diagnostics`'s own "already reproducible
    /// byte-for-byte on an unchanged repo" reasoning, never sorted.
    pub diagnostics: Vec<String>,
}

/// One record kind's CEL binding surface (S13 5.1/5.2/5.3, design D6):
/// every field a `policy.yaml` CEL expression bound to this kind may
/// reference off the `record` variable, plus the fixed pure-function
/// allowlist — folded in verbatim from the SAME `canon_policy::bindings_for`
/// call `canon-policy`'s own write-time validator uses (`canon-policy`
/// lib.rs's own forward reference: "S12's `resolve_surface`/
/// `ContextReport` gain a `policy` section populated by
/// `bindings::bindings_for`"), so this can never disagree with what a
/// `policy.yaml` CEL expression is actually checked against — invariant 2,
/// extended to the CEL surface.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct CelSurface {
    /// `record.<field>` → that field's statically-resolved `CelType`,
    /// rendered via `CelType`'s own `Display` (`BindingSet::field_names()`
    /// over `BindingSet::record_fields`, never a hand-typed field list).
    pub fields: BTreeMap<String, String>,
    /// The allowlisted, non-macro callable functions
    /// (`BindingSet::callable_function_names()`), each rendered via
    /// `Display for FunctionSig` (`name(args) -> returns`) — excludes
    /// CEL-native macros like `has` (`callable_function_names()`'s own
    /// doc: the parser rewrites a well-formed `has(...)` call away before
    /// it ever reaches the validator as a `Call`).
    pub functions: Vec<String>,
}

/// The review vocabulary (issue #2): what `canon findings` and `canon
/// review` accept, and whether this repo requires review before a
/// subject is claimed done. Static vocabulary plus the resolved policy;
/// never a corpus read (invariant 1).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSurface {
    /// `canon findings create --severity` values, in blocking order.
    pub finding_severities: Vec<String>,
    /// `canon findings create/close --disposition` values.
    pub finding_dispositions: Vec<String>,
    /// The `review` kind's fields → required, the SAME map
    /// `kinds.review.envelopeFields` carries.
    pub review_fields: BTreeMap<String, bool>,
    /// What the rule `review-missing` asks for. `None` = not required here (its level is not `error`).
    pub require_review: Option<ReviewRequirementSurface>,
}

/// The full authoring surface (design D3): everything an agent needs to
/// know BEFORE writing a canon artifact against this repo. Every map is a
/// `BTreeMap`; every array is sorted or built from an already-sorted
/// source (invariant 3).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContextReport {
    pub capability_version: u32,
    /// By the one name every surface uses ([`RecordKind::as_str`]): every
    /// `RecordKind::ALL` member.
    pub kinds: BTreeMap<String, KindSurface>,
    /// Every artifact family, in `FamilyKind::ALL` order.
    pub families: Vec<FamilySurface>,
    /// Every leaf of the command spec (filtered to the `--as` role's leaves
    /// when one is given), sorted by command.
    pub commands: Vec<CommandSurface>,
    /// By enum type name (the schema registry's own `$defs` — never a
    /// hand-maintained second list); each value is that enum's sorted
    /// member set.
    pub enums: BTreeMap<String, Vec<String>>,
    /// By join-spine key name (S1's `join_spine_doc::rows()`) → that key's
    /// grammar string.
    pub join_keys: BTreeMap<String, String>,
    pub policy: PolicySurface,
    /// S10 part2's typed authoring vocabulary (design.md D3, task 6.1) —
    /// canon-vocab's own resolved directive/enum/evidence-kind index,
    /// never a second hand-projected view of it (invariant 2).
    pub vocab: VocabularySurface,
    /// Issue #2's review vocabulary and requirement ([`ReviewSurface`]).
    pub review: ReviewSurface,
    /// S13 5.1/5.2/5.3 (design D6): by the same kind names, the SAME
    /// key set `kinds` uses — the CEL binding surface (`record.<field>`
    /// types + allowlisted functions) `policy.yaml`'s own write-time
    /// validator checks a CEL expression against, never a second
    /// independently-derived projection (invariant 2).
    pub cel: BTreeMap<String, CelSurface>,
    /// The outline header's policy warning ([`crate::status::policy_warning`]),
    /// resolved from the same [`PolicyResolution`] as `policy`. Outline
    /// only: the JSON surface is unchanged, and `policy.spec_coverage` /
    /// `policy.diagnostics` already carry the same fact there.
    #[serde(skip)]
    pub policy_warning: Option<String>,
}

impl Report for ContextReport {}
