//! `.canon/policy.yaml`, what the gate grades the work against: [`PolicyYaml`] and the type of each section.
//!
//! The gate parses the file with [`PolicyYaml`]. It is lenient on purpose: an unknown top-level key is the gate's own
//! `policy-keys` violation, and a section that would discard its neighbours if it failed (`spec_coverage`,
//! `risk_tiers`, `experimental`, `reviews`, `lint`) is kept as YAML and parsed by its own resolver into the section type below, so a typo
//! in one section never empties another. The generated `schemas/policy-yaml.schema.json` closes every object and
//! describes those sections with their types (`#[schemars(with = …)]`). The sections other readers parse by hand
//! (`delegation`, `code_scopes`, `approval`, `query`) have a type that describes their shape.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::files::lint::LintSection;
use crate::files::present_yaml;

/// The top-level keys of `policy.yaml`: [`PolicyYaml`]'s fields, which the schema's properties are. A key outside them
/// is refused by the gate (`policy-keys`), never ignored.
pub const KNOWN_TOP_LEVEL_KEYS: &[&str] = &[
    "adapter_capabilities",
    "advisory",
    "allowed_signers",
    "approval",
    "briefs",
    "code_scopes",
    "delegation",
    "experimental",
    "lint",
    "query",
    "reviews",
    "risk_approvals",
    "risk_routing",
    "risk_tiers",
    "schema",
    "spec_coverage",
    "staleness",
    "test_targets",
    "trust_required",
    "trust_sample",
];

/// `.canon/policy.yaml`. Every section is optional: an absent one resolves to no entries or its documented default.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields, title = "canon policy (.canon/policy.yaml)")]
pub struct PolicyYaml {
    /// Declared, not enforced yet.
    #[serde(default)]
    pub schema: Option<u32>,
    /// How briefs are judged (0.63.1); parsed into [`BriefsSection`].
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<BriefsSection>")]
    pub briefs: Option<serde_yaml::Value>,
    /// Advisory mode (0.62): process checks warn until a date, while this policy is the approved one; parsed into
    /// [`AdvisorySection`]. Kept as YAML, `null` included, so `advisory: null` is a malformed section and never reads as
    /// absent.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<AdvisorySection>")]
    pub advisory: Option<serde_yaml::Value>,
    /// The trust level an evidence kind needs (`test-run: agent`).
    #[serde(default)]
    pub trust_required: BTreeMap<String, FlatOrCel<TrustLevel>>,
    /// The share of an evidence kind sampled for a trust check, 0 to 1.
    #[serde(default)]
    pub trust_sample: BTreeMap<String, FlatOrCel<f64>>,
    /// When evidence goes stale.
    #[serde(default)]
    pub staleness: StalenessSection,
    /// Which risk keys route to the coverage check.
    #[serde(default)]
    pub risk_routing: BTreeMap<String, FlatOrCel<bool>>,
    /// Effect-aware approval tiers, by tier name. Kept as YAML here so one malformed tier never discards the other
    /// sections; the gate parses each tier into [`RiskTierSection`].
    #[serde(default)]
    #[schemars(with = "Option<BTreeMap<String, RiskTierSection>>")]
    pub risk_tiers: Option<serde_yaml::Value>,
    /// Spec coverage, review, audit, CI-run and proof requirements; parsed into [`SpecCoverageSection`].
    #[serde(default)]
    #[schemars(with = "Option<SpecCoverageSection>")]
    pub spec_coverage: Option<serde_yaml::Value>,
    /// Experimental, opt-in features; parsed into [`ExperimentalSection`].
    #[serde(default)]
    #[schemars(with = "Option<ExperimentalSection>")]
    pub experimental: Option<serde_yaml::Value>,
    /// The approvals the owner delegates to a role (0.46), read by `canon briefs approve --delegated`.
    #[serde(default)]
    #[schemars(with = "Option<Vec<DelegationEntry>>")]
    pub delegation: Option<serde_yaml::Value>,
    /// The paths each scenario area or surface covers (0.38), by key.
    #[serde(default)]
    #[schemars(with = "Option<BTreeMap<String, Vec<String>>>")]
    pub code_scopes: Option<serde_yaml::Value>,
    /// The SSH allowed-signers file risk approvals are verified against.
    #[serde(default)]
    #[schemars(with = "Option<ApprovalSignersSection>")]
    pub approval: Option<serde_yaml::Value>,
    /// The earlier spelling of `approval`.
    #[serde(default)]
    #[schemars(with = "Option<ApprovalSignersSection>")]
    pub risk_approvals: Option<serde_yaml::Value>,
    /// The earlier top-level spelling of `approval.allowed_signers`.
    #[serde(default)]
    #[schemars(with = "Option<String>", length(min = 1))]
    pub allowed_signers: Option<serde_yaml::Value>,
    /// What `canon query` and `canon export` may show.
    #[serde(default)]
    #[schemars(with = "Option<QuerySection>")]
    pub query: Option<serde_yaml::Value>,
    /// The capability budget an adapter response is authorized against.
    #[serde(default)]
    #[schemars(with = "Option<CapabilityPolicy>")]
    pub adapter_capabilities: Option<serde_yaml::Value>,
    /// The review round cap (0.61); parsed into [`ReviewsSection`]. Kept as YAML, `null` included, so `reviews: null`
    /// is a malformed section and never reads as absent.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<ReviewsSection>")]
    pub reviews: Option<serde_yaml::Value>,
    /// What a test that evidence names by name only, and that is gone, does (0.68); parsed into
    /// [`TestTargetsSection`]. Kept as YAML, `null` included, so `test_targets: null` is a malformed section.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<TestTargetsSection>")]
    pub test_targets: Option<serde_yaml::Value>,
    /// The level and the options of each lint rule (0.72); parsed into [`LintSection`]. Kept as YAML, `null` included, so
    /// `lint: null` is a malformed section and never reads as absent.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<LintSection>")]
    pub lint: Option<serde_yaml::Value>,
}

/// `test_targets:` (0.68).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestTargetsSection {
    #[serde(default)]
    pub mode: TestTargetsMode,
}

/// `test_targets.mode`: under `warn` a test that is gone is the `missing_tests` advisory of `canon gate check`; under
/// `require` it is `stale-evidence`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TestTargetsMode {
    #[default]
    Warn,
    Require,
}

/// A trust level an evidence kind requires: `agent` < `human`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum TrustLevel {
    Agent,
    Human,
}

impl TrustLevel {
    pub const ALL: [TrustLevel; 2] = [TrustLevel::Agent, TrustLevel::Human];

    pub fn as_str(self) -> &'static str {
        match self {
            TrustLevel::Agent => "agent",
            TrustLevel::Human => "human",
        }
    }

    pub fn from_str_exact(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

/// A predicate written as raw CEL: the single-key `{cel: "<expression>"}` mapping, the one on-disk shape that means
/// "this is a predicate, not a flat value".
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct CelSpec {
    pub cel: String,
}

/// A field that is a flat value or a CEL predicate.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FlatOrCel<T> {
    Flat(T),
    Cel(CelSpec),
}

/// `staleness:`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct StalenessSection {
    /// Evidence further behind `HEAD` than this many commits is stale (default 50).
    #[serde(default)]
    pub max_commits_behind: Option<FlatOrCel<u32>>,
    /// Whether only a change to the files a scenario covers makes its evidence stale.
    #[serde(default)]
    pub surface_scoped: Option<FlatOrCel<bool>>,
    /// `off`, `warn` or `require` (the default). Untyped so a wrong value is diagnosed by the gate and never
    /// discards the rest of the file.
    #[serde(default)]
    #[schemars(with = "Option<String>")]
    pub mode: Option<serde_yaml::Value>,
    /// Every other key: refused by the gate, never ignored.
    #[serde(flatten)]
    #[schemars(skip)]
    pub unknown: BTreeMap<String, serde_yaml::Value>,
}

/// One `risk_tiers` entry. The gate's wildcard matcher treats `*` as spanning any characters, `/` included.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RiskTierSection {
    #[schemars(range(min = 1))]
    pub rank: u32,
    pub paths: Vec<String>,
    /// Kebab-case effect names.
    pub effects: Vec<String>,
    pub min_human_approvals: u32,
}

/// `spec_coverage:`. Strict: a misspelled key in an opt-in, security-adjacent section is loud, never ignored.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct SpecCoverageSection {
    #[serde(default)]
    pub require_evidence: bool,
    /// Subject statuses whose scenarios are in scope; empty is every scenario.
    #[serde(default)]
    pub scope: Vec<String>,
    /// Scenario lanes excluded, as kebab slugs.
    #[serde(default)]
    pub exclude_lanes: Vec<String>,
    /// `@case:` values every feature surface must carry, as kebab slugs.
    #[serde(default)]
    pub require_cases: Vec<String>,
    /// Kept as YAML until resolved, so `require_review: {}` (every default) and an explicit `null` can be told apart
    /// from a malformed body.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<RequireReviewSection>")]
    pub require_review: Option<serde_yaml::Value>,
    /// As `require_review`.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<RequireAuditSection>")]
    pub require_audit: Option<serde_yaml::Value>,
    /// As `require_review`.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<RequireCiRunSection>")]
    pub require_ci_run: Option<serde_yaml::Value>,
    /// As `require_review`.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<RequireProofSection>")]
    pub require_proof: Option<serde_yaml::Value>,
    /// `true`: fail closed on any non-excluded scenario with no owning `subject_id` (0.60).
    #[serde(default)]
    pub disallow_unowned: bool,
    /// `true`: fail closed on any non-retired unresolved committed ledger reference (0.60).
    #[serde(default)]
    pub disallow_dangling_references: bool,
}

/// `spec_coverage.require_review`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RequireReviewSection {
    #[serde(default)]
    pub scope: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub distinct_actor: bool,
    #[serde(default = "default_true")]
    pub block_on_findings: bool,
}

fn default_true() -> bool {
    true
}

/// `spec_coverage.require_audit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RequireAuditSection {
    /// The share of in-scope scenarios sampled, 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub rate: f64,
    #[serde(default)]
    pub seed: String,
    #[serde(default)]
    pub scope: Option<Vec<String>>,
}

/// `spec_coverage.require_ci_run`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RequireCiRunSection {
    #[serde(default)]
    pub scope: Option<Vec<String>>,
    /// The fewest cases a run may have run, 1 or more. Untyped so a `null`, a `0`, a negative number and a
    /// non-integer are each refused by name.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<u64>", range(min = 1))]
    pub min_cases: Option<serde_yaml::Value>,
}

/// `spec_coverage.require_proof`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RequireProofSection {
    #[serde(default)]
    pub scope: Option<Vec<String>>,
    /// `require` (the default) or `warn`. Untyped so a `null`, a number and an unknown word are each refused by name.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<String>")]
    pub mode: Option<serde_yaml::Value>,
}

/// `advisory:` (0.62). Strict: a missing or unknown key, an `until` that is no date and a blank `reason` are each a
/// malformed section, which the gate reports and no approval takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct AdvisorySection {
    /// The last day of the mode in UTC, a date `YYYY-MM-DD` at most 30 days after the day the policy is approved.
    #[schemars(length(min = 1))]
    pub until: String,
    /// Why the process checks only warn, one line.
    #[schemars(length(min = 1))]
    pub reason: String,
}

/// `reviews:` (0.61). Strict: an unknown key, a missing `max_rounds` or one that is not a whole number of at least 1, and
/// a `since` that names no time or a time later than now are each a malformed section, which the gate reports and the two round-taking write commands refuse.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct ReviewsSection {
    /// The highest review round a change may record in one stage (plan, code) without an escalation, 1 or more.
    /// Untyped so a `0`, a negative number, a fraction and a string are each refused by name.
    #[schemars(with = "u32", range(min = 1))]
    pub max_rounds: serde_yaml::Value,
    /// The cap's start time (0.61.5): a date `YYYY-MM-DD` (00:00 UTC of that day) or an RFC 3339 date-time with `Z` or an
    /// offset, not later than now. Only a round recorded at or after it can break the cap, and a stage's limit is the
    /// larger of `max_rounds` and one past the highest round recorded before it. Untyped so a number, a `null` and an
    /// unknown word are each refused by name.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<String>")]
    pub since: Option<serde_yaml::Value>,
}

/// `briefs:` (0.63.1).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct BriefsSection {
    /// The words of a brief line that a delegated approval wants answered, by kind.
    #[serde(default)]
    pub risk_words: Option<RiskWordsSection>,
}

/// `briefs.risk_words` (0.63.1). A list that is there replaces canon's own of its kind; an empty one turns the kind off.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RiskWordsSection {
    #[serde(default)]
    pub deletion: Option<Vec<String>>,
    #[serde(default)]
    pub contact: Option<Vec<String>>,
}

/// `experimental:`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct ExperimentalSection {
    #[serde(default)]
    #[schemars(with = "Option<EvidenceBindingSection>")]
    pub evidence_binding: Option<serde_yaml::Value>,
}

/// `experimental.evidence_binding`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct EvidenceBindingSection {
    /// `off` (the default), `warn` or `require`.
    #[serde(default)]
    pub mode: Option<String>,
    /// `artifact` (the default) or `report`.
    #[serde(default)]
    pub strength: Option<String>,
    #[serde(default)]
    pub case: Vec<String>,
    #[serde(default)]
    pub lane: Vec<String>,
    #[serde(default)]
    pub scope: Vec<String>,
}

/// One `delegation` entry (0.46, 0.53). Parsed by hand (`canon-cli`'s `delegation`); this is its shape.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DelegationEntry {
    /// The human who delegates.
    #[schemars(length(min = 1))]
    pub approver: String,
    /// The canon role the approval is delegated to.
    pub to: String,
    /// The acts delegated: `[brief-approve]`.
    #[schemars(length(min = 1))]
    pub acts: Vec<String>,
    /// The condition: `clean-plan-review`, or `approver-reading` for the approver's own reading with no plan review (0.61.3).
    pub requires: String,
    /// The kinds of brief the entry takes.
    pub kinds: Option<Vec<crate::files::brief::Kind>>,
    /// What a brief must not declare in `touches`.
    pub untouched: Option<Vec<crate::files::brief::Touch>>,
    /// A CEL expression over the brief's `Change` record.
    pub when: Option<CelSpec>,
    /// What an approving plan review counts for (0.68), under `requires: clean-plan-review` alone; `this-text` without it.
    #[schemars(transform = not_null)]
    pub review_holds: Option<ReviewHolds>,
}

/// A key that may be left out and, when it is there, has a value: a `null` is no choice.
fn not_null(schema: &mut schemars::Schema) {
    let Some(serde_json::Value::Array(any)) = schema.remove("anyOf") else {
        return;
    };
    if let Some(serde_json::Value::Object(value)) =
        any.into_iter().find(|one| one.get("$ref").is_some())
    {
        for (key, value) in value {
            schema.insert(key, value);
        }
    }
}

/// `delegation[].review_holds` (0.68): under `this-text` a plan review counts for the text it read, under `later-edits`
/// for every later edit of the brief too, until its change ends, as an approval does. An edit that adds a risk still
/// needs a new review.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewHolds {
    #[default]
    ThisText,
    LaterEdits,
}

impl ReviewHolds {
    pub const ALL: [Self; 2] = [Self::ThisText, Self::LaterEdits];

    /// The value as the policy spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ThisText => "this-text",
            Self::LaterEdits => "later-edits",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == value)
    }
}

/// `approval:` (and its earlier spelling `risk_approvals:`).
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ApprovalSignersSection {
    /// The SSH allowed-signers file, relative to the repository.
    #[schemars(length(min = 1))]
    pub allowed_signers: Option<String>,
}

/// `query:`.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct QuerySection {
    /// Whether `--include-sensitive` may show sensitive fields.
    pub allow_sensitive: Option<bool>,
}

/// `adapter_capabilities:`: the budget a provider adapter's declared capabilities are authorized against.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityPolicy {
    #[serde(default)]
    pub runtime_enforced: bool,
    #[serde(default = "default_none")]
    #[schemars(with = "FilesystemCapability")]
    pub filesystem: String,
    #[serde(default = "default_none")]
    #[schemars(with = "NetworkCapability")]
    pub network: String,
    #[serde(default = "default_none")]
    #[schemars(with = "SecretsCapability")]
    pub secrets: String,
}

fn default_none() -> String {
    "none".into()
}

/// How far an adapter may touch the filesystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FilesystemCapability {
    ReadOnly,
    WorkspaceWrite,
    None,
}

/// How far an adapter may reach the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NetworkCapability {
    None,
    Allowlisted,
    Full,
}

/// How an adapter may hold secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SecretsCapability {
    None,
    Brokered,
    Direct,
}
