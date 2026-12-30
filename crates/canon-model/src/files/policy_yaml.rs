//! `.canon/policy.yaml`, what the gate grades the work against: [`PolicyYaml`] and the type of each section.
//!
//! The gate parses the file with [`PolicyYaml`]. It is lenient on purpose: an unknown top-level key is the gate's own
//! `policy-keys` violation, and a section that would discard its neighbours if it failed (`risk_tiers`,
//! `lint`) is kept as YAML and parsed by its own resolver into the section type below, so a typo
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
    "hotfix",
    "lint",
    "query",
    "risk_approvals",
    "risk_routing",
    "risk_tiers",
    "schema",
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
    /// Which risk keys route to the coverage check.
    #[serde(default)]
    pub risk_routing: BTreeMap<String, FlatOrCel<bool>>,
    /// Effect-aware approval tiers, by tier name. Kept as YAML here so one malformed tier never discards the other
    /// sections; the gate parses each tier into [`RiskTierSection`].
    #[serde(default)]
    #[schemars(with = "Option<BTreeMap<String, RiskTierSection>>")]
    pub risk_tiers: Option<serde_yaml::Value>,
    /// The approvals the owner delegates to a role (0.46), read by `canon briefs approve --delegated`.
    #[serde(default)]
    #[schemars(with = "Option<Vec<DelegationEntry>>")]
    pub delegation: Option<serde_yaml::Value>,
    /// Hotfix exception-status policy (`hotfix.max_pir_days`, hard cap 7 days). Kept as YAML, `null` included, so
    /// `hotfix: null` is a malformed section rather than silently absent.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<HotfixSection>")]
    pub hotfix: Option<serde_yaml::Value>,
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
    /// The level and the options of each lint rule (0.73); parsed into [`LintSection`]. Kept as YAML, `null` included, so
    /// `lint: null` is a malformed section and never reads as absent.
    #[serde(default, deserialize_with = "present_yaml")]
    #[schemars(with = "Option<LintSection>")]
    pub lint: Option<serde_yaml::Value>,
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

/// `hotfix:` policy section configuring hotfix PIR deadline caps.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct HotfixSection {
    /// Maximum allowed post-incident review deadline in days (`1..=7`).
    #[schemars(range(min = 1, max = 7))]
    pub max_pir_days: u32,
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
