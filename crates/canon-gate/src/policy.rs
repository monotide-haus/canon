//! `PolicyResolution` (design decisions 3, 7, 10) — THE single
//! resolver S12's `canon context` and S5's own gate both call (S12
//! design D2: "`canon context` and `canon format`/`canon gate` both call
//! one `SchemaRegistry`/`PolicyResolution` API — no second,
//! independently-loaded copy of schema or policy data"). Generalizes
//! `tools/parity.py`'s `_load_policy`/`_required_platforms`/
//! `_allowed_lanes`/`_required_lanes`
//! (the donor parity-harness audit's policy-derivation notes): a
//! pure `(artifact, policy) -> derived-value` contract, policy loaded
//! once per gate run, fixture-rebindable.
//!
//! # `policy.yaml`'s on-disk shape
//! Fixed at `<repo>/.canon/policy.yaml`
//! ([`POLICY_YAML_RELATIVE_PATH`] —
//! `docs/superpowers/specs/2026-07-10-canon-design.md`'s infra layout
//! table). Every field — `trust_required`/`trust_sample`'s
//! per-key entries, `staleness.max_commits_behind`,
//! `staleness.surface_scoped`, and every `risk_routing` entry — is
//! independently EITHER a flat value OR a single-key `{cel: "<expression>"}`
//! mapping (design decision 10 / D7: "Whether a given ... field is a flat
//! value or a CEL predicate over scenario facts ... D7 discipline kept:
//! facts on artifacts, routing in policy"). The `{cel: ...}` wrapper — not
//! string-shape sniffing — disambiguates a CEL predicate from a flat value
//! that happens to also be a string (`trust_required`'s flat values,
//! `"human"`/`"agent"`, are themselves valid strings). The separate
//! `risk_tiers` section is declarative and never CEL-compiled.
//!
//! # CEL predicates evaluate against one `EvidenceRecord`
//! Every predicate's `record` variable is one
//! [`canon_model::EvidenceRecord`]'s own `serde_json::to_value(...)`
//! ([`POLICY_BINDING_KIND`]) — matching this change's Goals:
//! "a domain-agnostic static + dynamic gate over any
//! `EvidenceRecord`-shaped corpus". `resolve()` COMPILES (write-time
//! validates, `canon_policy::compile`) every predicate against
//! [`canon_policy::SchemaRegistry`]-derived bindings up front — an
//! unparseable/type-invalid predicate can never reach evaluation
//! (canon-policy's own S13 invariant); [`PolicyField::resolve`] is
//! where a compiled predicate is actually EVALUATED, later, against a
//! specific record (S5 wave-2's coverage/ledger checks call this per
//! artifact).
//!
//! # Fail-soft load, fail-loud diagnostics
//! `resolve()` is infallible (frozen signature, S12 design D2 — no
//! `Result`), mirroring `_load_policy`'s own tolerant behavior
//! (policy-derivation.md §"Entry points": "a missing or malformed
//! policy file degrades every downstream `.get(key, {})` call to empty
//! routing rather than crashing the gate"). Every load/compile problem
//! along the way is still recorded, loudly, in
//! [`PolicyResolution::diagnostics`] — never silently swallowed, just
//! never a panic or an `Err` that would block `canon context`/`canon
//! gate` from resolving SOME policy (possibly the all-defaults one).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_model::{RecordKind, SubjectStatus};
use canon_policy::{
    bindings_for, compile, evaluate, BindingSet, CompiledPolicy, EvalBudget, PolicyValue,
    SchemaRegistry,
};
use chrono::{DateTime, NaiveDate, Utc};

// The raw (pre-compile) shapes `policy.yaml` is parsed with are canon-model's (0.57): the committed
// `policy-yaml.schema.json` is generated from them. The gate keeps its own words for them.
use canon_model::files::policy_yaml::KNOWN_TOP_LEVEL_KEYS;
use canon_model::files::policy_yaml::{
    AdvisorySection as RawAdvisory, EvidenceBindingSection as RawEvidenceBinding,
    ExperimentalSection as RawExperimental, FlatOrCel as RawField, PolicyYaml as RawPolicy,
    RequireAuditSection as RawRequireAudit, RequireCiRunSection as RawRequireCiRun,
    RequireProofSection as RawRequireProof, RequireReviewSection as RawRequireReview,
    ReviewsSection as RawReviews, RiskTierSection as RawRiskTierRule,
    SpecCoverageSection as RawSpecCoverage, TestTargetsSection as RawTestTargets, TrustLevel,
};

pub use canon_model::files::policy_yaml::TestTargetsMode;

/// `policy.yaml`'s fixed on-disk location relative to a repo root
/// (infra layout doc: `<repo>/.canon/policy.yaml # required-cell
/// derivation (D7 pattern)`) — not per-repo-configurable.
pub const POLICY_YAML_RELATIVE_PATH: &str = canon_model::paths::POLICY_FILE;

// Every top-level `policy.yaml` key some canon reader consumes is
// [`KNOWN_TOP_LEVEL_KEYS`] (canon-model, beside the type the schema is generated from); anything else is a
// [`PolicyDiagnostic::UnknownKey`]. The readers: `RawPolicy` (`schema`, `trust_required`, `trust_sample`, `staleness`,
// `risk_routing`, `risk_tiers`, `spec_coverage`, `experimental`, `reviews`, `advisory`, `test_targets`), [`allowed_signers_path`] (`approval`, plus its
// compatibility aliases `risk_approvals` and `allowed_signers`), `canon-cli`'s retention (`query.allow_sensitive`),
// adapter authorization (`adapter_capabilities`), chore scopes (`code_scopes`) and approval delegation (`delegation`).
// A new reader adds its key to the canon-model type.

/// The [`RecordKind`] every `policy.yaml` CEL predicate binds against
/// (module doc) — the one `bindings_for` call [`PolicyResolution::resolve`]
/// makes.
pub const POLICY_BINDING_KIND: RecordKind = RecordKind::Evidence;

/// `staleness.max_commits_behind`'s default when `policy.yaml`
/// declares no value — parity.py's own audited default
/// (the donor parity-harness audit's staleness notes §3.1:
/// "`max_commits_behind` (default `50`, `policy.yaml:34`)").
pub const DEFAULT_MAX_COMMITS_BEHIND: u32 = 50;

/// `staleness.surface_scoped`'s default when `policy.yaml` declares no
/// value — parity.py's own audited default (staleness.md §6 citations:
/// `spec/policy.yaml:30-36 — surface_scoped: true`).
pub const DEFAULT_SURFACE_SCOPED: bool = true;

/// Converts a scalar [`PolicyValue`] (what evaluating a compiled CEL
/// predicate produces) into `Self`. A local trait, not
/// `TryFrom<PolicyValue>`, because Rust's orphan rule forbids `impl
/// TryFrom<PolicyValue> for bool` from this crate (both types
/// foreign); implemented here for every concrete type a
/// [`PolicyField`] in this crate uses.
pub trait FromPolicyValue: Sized {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError>;
}

impl FromPolicyValue for bool {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        value
            .as_bool()
            .ok_or_else(|| PolicyResolveError::TypeMismatch {
                expected: "bool",
                got: format!("{value:?}"),
            })
    }
}

impl FromPolicyValue for u32 {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        let out_of_range = |source| PolicyResolveError::OutOfRange {
            expected: "u32",
            got: format!("{value:?}"),
            source,
        };
        match value {
            PolicyValue::UInt(n) => u32::try_from(*n).map_err(out_of_range),
            PolicyValue::Int(n) if *n >= 0 => u32::try_from(*n).map_err(out_of_range),
            _ => Err(PolicyResolveError::TypeMismatch {
                expected: "u32",
                got: format!("{value:?}"),
            }),
        }
    }
}

impl FromPolicyValue for f64 {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        match value {
            PolicyValue::Double(d) => Ok(*d),
            PolicyValue::Int(n) => Ok(*n as f64),
            PolicyValue::UInt(n) => Ok(*n as f64),
            _ => Err(PolicyResolveError::TypeMismatch {
                expected: "f64",
                got: format!("{value:?}"),
            }),
        }
    }
}

impl FromPolicyValue for TrustLevel {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        let mismatch = || PolicyResolveError::TypeMismatch {
            expected: "\"agent\" | \"human\"",
            got: format!("{value:?}"),
        };
        match value {
            PolicyValue::String(s) => TrustLevel::from_str_exact(s).ok_or_else(mismatch),
            _ => Err(mismatch()),
        }
    }
}

/// One `policy.yaml` field's RESOLVED (write-time-validated) form: a
/// flat value, unconditionally, OR a compiled CEL predicate ready to
/// evaluate against a specific record (module doc). `Flat`'s value is
/// returned as-is by [`PolicyField::resolve`] regardless of `record`;
/// `Cel` evaluates.
#[derive(Debug, Clone)]
pub enum PolicyField<T> {
    Flat(T),
    Cel(CompiledPolicy),
}

impl<T: FromPolicyValue + Clone> PolicyField<T> {
    /// Resolve this field's value for `record` — an `EvidenceRecord`'s
    /// own JSON ([`POLICY_BINDING_KIND`]). `now` is the "current time"
    /// `age_days(...)` (if the predicate uses it) resolves against
    /// (`canon_policy::evaluate`'s own contract: never read from the
    /// wall clock internally).
    pub fn resolve(
        &self,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<T, PolicyResolveError> {
        match self {
            PolicyField::Flat(value) => Ok(value.clone()),
            PolicyField::Cel(compiled) => {
                let value = evaluate(compiled, record, now, EvalBudget::default())?;
                T::from_policy_value(&value)
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PolicyResolveError {
    #[error("policy CEL evaluation failed: {0}")]
    Eval(#[from] canon_policy::PolicyError),
    #[error("policy predicate resolved to a value not matching the field's expected type `{expected}` (got {got})")]
    TypeMismatch { expected: &'static str, got: String },
    /// A number of the right kind that does not fit `expected`; same message as
    /// [`PolicyResolveError::TypeMismatch`], with the conversion failure as its cause.
    #[error("policy predicate resolved to a value not matching the field's expected type `{expected}` (got {got})")]
    OutOfRange {
        expected: &'static str,
        got: String,
        #[source]
        source: std::num::TryFromIntError,
    },
}

/// What `canon gate check` does with the commit-based staleness check (`staleness.mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StalenessMode {
    /// The check does not run: no violation, no advisory, no git process.
    Off,
    /// The check runs; each cell it would degrade is an item of the `stale_evidence` advisory, never a violation. Only a
    /// server's cell that git gave no answer about is one ([`crate::staleness::is_unanswered`]).
    Warn,
    /// The check runs and a stale cell is a `stale-evidence` violation. The default when `mode` is absent.
    Require,
}

impl StalenessMode {
    /// The values `mode` takes, in the order of the documentation.
    pub const NAMES: &'static [&'static str] = &["off", "warn", "require"];

    /// The name `policy.yaml` and `canon context` spell the mode with.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Warn => "warn",
            Self::Require => "require",
        }
    }
}

/// `staleness.mode`, `staleness.max_commits_behind` and `staleness.surface_scoped`, the last two each
/// independently flat-or-CEL (module doc).
#[derive(Debug, Clone)]
pub struct StalenessPolicy {
    pub mode: StalenessMode,
    pub max_commits_behind: PolicyField<u32>,
    pub surface_scoped: PolicyField<bool>,
}

/// One problem `resolve()` encountered while loading/compiling
/// `policy.yaml` — recorded, never silently dropped, never a panic or
/// an `Err` (module doc's "fail-soft load, fail-loud diagnostics").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDiagnostic {
    /// `policy.yaml` does not exist at [`POLICY_YAML_RELATIVE_PATH`] —
    /// every field resolves to its documented default (parity.py's own
    /// `_load_policy` precedent, module doc).
    Missing { path: PathBuf },
    /// `policy.yaml` exists but failed to parse as YAML matching this
    /// crate's schema — every field resolves to its documented
    /// default, identical to `Missing`.
    Malformed { path: PathBuf, detail: String },
    /// One field's `{cel: ...}` predicate failed write-time
    /// compilation (`canon_policy::compile`) — that ONE field is
    /// dropped from the resolved policy (a map entry is omitted; a
    /// singular field like `staleness.max_commits_behind` falls back
    /// to its documented default), every OTHER field still resolves
    /// normally.
    InvalidPredicate {
        field: String,
        source: String,
        errors: Vec<String>,
    },
    /// `registry` (the [`SchemaRegistry`] `resolve()` was called with)
    /// has no schema for [`POLICY_BINDING_KIND`] — e.g. a fixture
    /// registry built with [`SchemaRegistry::single`] and keyed to a
    /// different [`RecordKind`] (`canon_policy::bindings_for`'s own
    /// documented panic condition, which this diagnostic exists to
    /// intercept BEFORE that call — `resolve()`'s frozen signature is
    /// infallible, module doc). No `{cel: ...}` predicate anywhere in
    /// `policy.yaml` can compile without bindings, so EVERY such
    /// predicate degrades to its documented default (each one also
    /// recorded individually as an [`Self::InvalidPredicate`]); every
    /// flat (non-CEL) value is unaffected — it never touches the
    /// registry.
    SchemaUnavailable { kind: RecordKind },
    /// One whole SECTION was present but unusable (s44
    /// `spec-derived-worklist`). Unlike [`Self::InvalidPredicate`],
    /// which drops one field and lets the rest resolve, a section this
    /// diagnostic names resolves to a POISONED value: `resolve()`'s
    /// signature is frozen infallible so it cannot refuse here, and
    /// degrading a present-but-broken section to "absent" would make a
    /// typo silently equivalent to not opting in. The owning check
    /// turns the poison into a violation at CHECK time instead.
    InvalidSection {
        section: &'static str,
        detail: String,
    },
    /// A top-level key no canon reader of `policy.yaml` consumes — most
    /// often a typo (`spec_coverag:`) that would otherwise be silently
    /// ignored, leaving the intended section absent. Every known key
    /// still resolves normally; [`crate::PolicyKeysCheck`] turns this
    /// into a gate violation.
    UnknownKey { key: String },
}

impl std::fmt::Display for PolicyDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PolicyDiagnostic::Missing { path } => {
                write!(f, "{}: not found (using defaults)", path.display())
            }
            PolicyDiagnostic::Malformed { path, detail } => {
                write!(f, "{}: {detail} (using defaults)", path.display())
            }
            PolicyDiagnostic::InvalidPredicate {
                field,
                source,
                errors,
            } => {
                write!(
                    f,
                    "{field}: CEL predicate `{source}` rejected at write-time validation: {}",
                    errors.join("; ")
                )
            }
            PolicyDiagnostic::SchemaUnavailable { kind } => {
                write!(f, "SchemaRegistry has no schema for {kind:?} — every {{cel: ...}} predicate falls back to its documented default")
            }
            PolicyDiagnostic::InvalidSection { section, detail } => {
                write!(f, "{section}: section is present but unusable ({detail}) — the owning check refuses rather than treating it as absent")
            }
            PolicyDiagnostic::UnknownKey { key } => {
                write!(f, "{key}: unknown top-level key (known keys: {}) — the gate refuses rather than ignoring it", KNOWN_TOP_LEVEL_KEYS.join(", "))
            }
        }
    }
}

/// One effect-aware approval tier in `policy.yaml`. The simple wildcard
/// matcher used by the gate treats `*` as spanning any characters,
/// including `/`; these are not CEL expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiskTierRule {
    pub rank: u32,
    pub paths: Vec<String>,
    pub effects: Vec<String>,
    pub min_human_approvals: u32,
}

/// Resolve the declarative `risk_tiers:` section. A malformed section or
/// entry is diagnosed and omitted from the usable map; the owning risk gate
/// consumes that diagnostic and fails closed rather than treating it as absent.
fn resolve_risk_tiers(
    raw: Option<serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> BTreeMap<String, RiskTierRule> {
    const SECTION: &str = "risk_tiers";
    let Some(raw) = raw else {
        return BTreeMap::new();
    };
    let serde_yaml::Value::Mapping(entries) = raw else {
        diagnostics.push(PolicyDiagnostic::InvalidSection {
            section: SECTION,
            detail:
                "expected a mapping of tier names to {rank, paths, effects, min_human_approvals}"
                    .to_string(),
        });
        return BTreeMap::new();
    };

    let mut resolved = BTreeMap::new();
    for (raw_name, raw_rule) in entries {
        let Some(name) = raw_name.as_str() else {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: format!("tier name {raw_name:?} is not a string"),
            });
            continue;
        };
        let parsed: RawRiskTierRule = match serde_yaml::from_value(raw_rule) {
            Ok(rule) => rule,
            Err(error) => {
                diagnostics.push(PolicyDiagnostic::InvalidSection {
                    section: SECTION,
                    detail: format!("tier `{name}` is invalid: {error}"),
                });
                continue;
            }
        };
        let detail = if parsed.rank == 0 {
            Some("rank must be greater than zero".to_string())
        } else if parsed.paths.is_empty() && parsed.effects.is_empty() {
            Some("paths or effects must contain at least one matcher".to_string())
        } else if parsed.paths.iter().any(std::string::String::is_empty) {
            Some("paths must not contain empty patterns".to_string())
        } else if parsed.effects.iter().any(|effect| !is_kebab_slug(effect)) {
            Some("effects must be non-empty kebab-case slugs".to_string())
        } else {
            None
        };
        if let Some(detail) = detail {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: format!("tier `{name}` is invalid: {detail}"),
            });
            continue;
        }
        resolved.insert(
            name.to_string(),
            RiskTierRule {
                rank: parsed.rank,
                paths: parsed.paths,
                effects: parsed.effects,
                min_human_approvals: parsed.min_human_approvals,
            },
        );
    }
    resolved
}

/// Why the policy-pinned allowed-signers file could not be resolved.
#[derive(Debug, thiserror::Error)]
pub enum AllowedSignersError {
    #[error("read policy {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("parse policy {}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },
    #[error("policy {} must be a mapping", .0.display())]
    NotMapping(PathBuf),
    #[error("approval.allowed_signers must be a path string")]
    NotPathString,
    #[error("approval.allowed_signers must not be empty")]
    Empty,
}

/// Resolve the policy-pinned SSH allowed-signers file. Supported spelling is
/// `approval: { allowed_signers: path }`; `risk_approvals` and a top-level
/// `allowed_signers` are accepted as compatibility aliases. A malformed
/// policy is an error, never an absent verifier.
pub fn allowed_signers_path(repo: &Path) -> Result<Option<PathBuf>, AllowedSignersError> {
    let path = repo.join(POLICY_YAML_RELATIVE_PATH);
    let content = match canon_store::eio::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(AllowedSignersError::Read { path, source }),
    };
    let value: serde_yaml::Value =
        serde_yaml::from_str(&content).map_err(|source| AllowedSignersError::Parse {
            path: path.clone(),
            source,
        })?;
    let mapping = value
        .as_mapping()
        .ok_or_else(|| AllowedSignersError::NotMapping(path.clone()))?;
    let key = |name: &str| serde_yaml::Value::String(name.to_string());
    let configured = mapping
        .get(key("approval"))
        .or_else(|| mapping.get(key("risk_approvals")))
        .and_then(serde_yaml::Value::as_mapping)
        .and_then(|map| map.get(key("allowed_signers")))
        .or_else(|| mapping.get(key("allowed_signers")));
    let Some(configured) = configured else {
        return Ok(None);
    };
    let configured = configured
        .as_str()
        .ok_or(AllowedSignersError::NotPathString)?;
    if configured.trim().is_empty() {
        return Err(AllowedSignersError::Empty);
    }
    let path = PathBuf::from(configured);
    Ok(Some(if path.is_absolute() {
        path
    } else {
        repo.join(path)
    }))
}

/// `policy.yaml`'s optional `spec_coverage:` section (s44
/// `spec-derived-worklist`), resolved. `None` on
/// [`PolicyResolution::spec_coverage`] means the section is ABSENT and
/// `crate::spec_coverage` derives zero violations — the same
/// opt-in-by-omission default an empty `risk_routing` already gives
/// `crate::coverage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecCoverage {
    /// A well-formed section. `require_evidence: false` is a real,
    /// distinct state from an absent section: the repo opted in and
    /// then turned the requirement off, which stays visible in
    /// `canon context` where an absent section does not.
    Active {
        require_evidence: bool,
        /// Restrict blocking to scenarios linked to a Subject in one of
        /// these statuses. EMPTY means every scenario is in scope.
        scope: Vec<SubjectStatus>,
        /// Scenario lanes excluded after the subject-status scope filter.
        exclude_lanes: Vec<String>,
        /// `@case:` values every feature surface (`<area>.<surface>`)
        /// must carry at least one in-scope scenario of. EMPTY means no
        /// case requirement — the pre-existing behavior.
        require_cases: Vec<String>,
        /// `require_review:` (issue #2). `None` = the sub-section is
        /// absent, and nothing about review is checked — the
        /// pre-existing behavior, byte for byte.
        require_review: Option<RequireReview>,
        /// `require_audit:` (0.15 D3). `None` = the sub-section is
        /// absent, and no scenario is sampled for audit.
        require_audit: Option<RequireAudit>,
        /// `require_ci_run:` (0.40). `None` = the sub-section is absent, and nothing is asked of
        /// where the latest evidence came from.
        require_ci_run: Option<RequireCiRun>,
        /// `require_proof:` (0.56). `None` = the sub-section is absent, and nothing is asked of
        /// where the code under test ran. Boxed so the enum stays small (`clippy::large_enum_variant`).
        require_proof: Option<Box<RequireProof>>,
        /// `disallow_unowned:` (0.60). `true` = fail closed on any non-excluded scenario with no owning `subject_id`.
        disallow_unowned: bool,
        /// `disallow_dangling_references:` (0.60). `true` = fail closed on any non-retired unresolved ledger reference.
        disallow_dangling_references: bool,
    },
    /// Present but unusable — see [`PolicyDiagnostic::InvalidSection`].
    /// `crate::spec_coverage` emits a violation carrying `detail`
    /// rather than silently behaving like the absent case.
    Invalid { detail: String },
}

/// `spec_coverage.require_review`, resolved (issue #2). Present means:
/// a scenario owned by a subject in one of `scope`'s statuses needs a
/// qualifying `Review` record, and (with `block_on_findings`) such a
/// subject's changes may carry no open `blocker` Finding. `scope` is its
/// own list, independent of `spec_coverage.scope`: evidence is wanted
/// while a subject is being built, review once it is claimed done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequireReview {
    /// Subject statuses whose scenarios need review. EMPTY means every
    /// scenario, mirroring `spec_coverage.scope`.
    pub scope: Vec<SubjectStatus>,
    /// A review counts only when neither its `reviewer` nor its actor is
    /// an actor on that scenario's evidence records.
    pub distinct_actor: bool,
    /// An open `blocker` Finding on an in-scope subject's change fails.
    pub block_on_findings: bool,
}

impl RequireReview {
    /// `scope`'s default when the key is omitted.
    pub const DEFAULT_SCOPE: [SubjectStatus; 2] =
        [SubjectStatus::Verifying, SubjectStatus::Shipped];

    /// Whether a subject at `status` is in this requirement's scope.
    pub fn covers(&self, status: SubjectStatus) -> bool {
        self.scope.is_empty() || self.scope.contains(&status)
    }
}

/// `spec_coverage.require_audit`, resolved (0.15 D3): a deterministic
/// sample of in-scope scenarios needs an external evaluator's audit
/// (`canon evidence audit`) whose latest result is not
/// `indeterminate`. Sampling is [`RequireAudit::samples`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequireAudit {
    pub rate: AuditRate,
    /// Mixed into the sampling hash so a repo can re-draw its sample on
    /// purpose. Empty when omitted.
    pub seed: String,
    /// Subject statuses whose scenarios are sampled. EMPTY means every
    /// scenario; omitted means [`RequireAudit::DEFAULT_SCOPE`].
    pub scope: Vec<SubjectStatus>,
}

/// A sampling rate in `[0, 1]`, finite by construction (so `Eq` holds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuditRate(f64);

impl Eq for AuditRate {}

impl AuditRate {
    /// `None` unless `rate` is finite and within `[0, 1]`.
    pub fn new(rate: f64) -> Option<Self> {
        (rate.is_finite() && (0.0..=1.0).contains(&rate)).then_some(Self(rate))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

impl RequireAudit {
    /// `scope`'s default when the key is omitted: an audit re-checks a
    /// success claim, and a subject claims success once it is verifying.
    pub const DEFAULT_SCOPE: [SubjectStatus; 2] =
        [SubjectStatus::Verifying, SubjectStatus::Shipped];

    /// Whether a subject at `status` is in this requirement's scope.
    pub fn covers(&self, status: SubjectStatus) -> bool {
        self.scope.is_empty() || self.scope.contains(&status)
    }

    /// Whether `(project_id, scenario_id)` is in the audit sample. The
    /// scenario is sampled iff the first 8 bytes of
    /// `sha256(seed || 0x00 || project_id || 0x00 || scenario_id)`,
    /// read as a big-endian u64, are less than `rate * 2^64` (computed
    /// exactly: `rate * 2^64` is exact in binary floating point, and an
    /// integer `v` is below it iff `v < ceil(rate * 2^64)`). `rate: 0`
    /// samples nothing; `rate: 1` samples everything.
    pub fn samples(&self, project_id: &str, scenario_id: &str) -> bool {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(self.seed.as_bytes());
        hasher.update([0u8]);
        hasher.update(project_id.as_bytes());
        hasher.update([0u8]);
        hasher.update(scenario_id.as_bytes());
        let digest = hasher.finalize();
        let mut head = [0u8; 8];
        head.copy_from_slice(&digest[..8]);
        let value = u128::from(u64::from_be_bytes(head));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rate is in (0, 1], so the scaled, ceiled value is in (0, 2^64] and fits u128"
        )]
        let threshold = (self.rate.get() * 18_446_744_073_709_551_616.0).ceil() as u128;
        value < threshold
    }
}

/// `spec_coverage.require_ci_run`, resolved (0.40): the latest declared evidence of a scenario in
/// `scope` must be a CI record ([`canon_model::CiRun`]) of the code as it stands now, from a run
/// that ran at least `min_cases` cases. A scenario's own gaps are named by [`crate::ci_run`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequireCiRun {
    /// Subject statuses whose scenarios need a CI record. EMPTY means every scenario; omitted
    /// means [`RequireCiRun::DEFAULT_SCOPE`].
    pub scope: Vec<SubjectStatus>,
    /// The fewest cases (`passed + failed` over the record's reports) a run may have run, when set.
    pub min_cases: Option<u64>,
}

impl RequireCiRun {
    /// `scope`'s default when the key is omitted: a shipped subject keeps asking for a CI record.
    pub const DEFAULT_SCOPE: [SubjectStatus; 1] = [SubjectStatus::Shipped];

    /// Whether a subject at `status` is in this requirement's scope.
    pub fn covers(&self, status: SubjectStatus) -> bool {
        self.scope.is_empty() || self.scope.contains(&status)
    }
}

/// How `spec_coverage.require_proof` treats a scenario whose newest evidence proves less than its
/// `@proof` tag asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofMode {
    /// The default: the scenario is an `uncovered-cell` violation.
    Require,
    /// The scenario is a `proof_missing` advisory of `canon gate check`, never a violation.
    Warn,
}

impl ProofMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ProofMode::Require => "require",
            ProofMode::Warn => "warn",
        }
    }
}

/// `spec_coverage.require_proof`, resolved (0.56): the newest declared evidence of a scenario in
/// `scope` must prove at least the level its `@proof` tag names (`package < stack < live`). A
/// scenario's own gaps are named by [`crate::proof`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequireProof {
    /// Subject statuses whose scenarios are judged. EMPTY means every scenario; omitted means
    /// [`RequireProof::DEFAULT_SCOPE`].
    pub scope: Vec<SubjectStatus>,
    pub mode: ProofMode,
}

impl RequireProof {
    /// `scope`'s default when the key is omitted.
    pub const DEFAULT_SCOPE: [SubjectStatus; 2] =
        [SubjectStatus::Verifying, SubjectStatus::Shipped];

    /// Whether a subject at `status` is in this requirement's scope.
    pub fn covers(&self, status: SubjectStatus) -> bool {
        self.scope.is_empty() || self.scope.contains(&status)
    }
}

/// Parse the `spec_coverage:` section, poisoning it (never dropping it)
/// when it is present and broken.
///
/// Absent → `None`, the opt-out default. Present and well-formed →
/// `Some(Active)`. Present and broken → a
/// [`PolicyDiagnostic::InvalidSection`] AND `Some(Invalid)`, because
/// `resolve()` is frozen infallible and cannot refuse here: returning
/// `None` would make a typo indistinguishable from never opting in,
/// which is the one outcome an evidence gate must not produce.
fn resolve_spec_coverage(
    raw: Option<serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> Option<SpecCoverage> {
    const SECTION: &str = "spec_coverage";
    let raw = raw?;

    let parsed: RawSpecCoverage = match serde_yaml::from_value(raw) {
        Ok(p) => p,
        Err(e) => {
            let detail = e.to_string();
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: detail.clone(),
            });
            return Some(SpecCoverage::Invalid { detail });
        }
    };

    let scope = match parse_statuses("scope", &parsed.scope) {
        Ok(scope) => scope,
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: detail.clone(),
            });
            return Some(SpecCoverage::Invalid { detail });
        }
    };

    for (field, values) in [
        ("exclude_lanes", &parsed.exclude_lanes),
        ("require_cases", &parsed.require_cases),
    ] {
        for value in values {
            if !is_kebab_slug(value) {
                let detail = format!(
                    "`{value}` is not a valid value for `{field}` (expected a kebab-case slug)"
                );
                diagnostics.push(PolicyDiagnostic::InvalidSection {
                    section: SECTION,
                    detail: detail.clone(),
                });
                return Some(SpecCoverage::Invalid { detail });
            }
        }
    }

    let require_review = match parsed
        .require_review
        .map(resolve_require_review)
        .transpose()
    {
        Ok(require_review) => require_review,
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: detail.clone(),
            });
            return Some(SpecCoverage::Invalid { detail });
        }
    };

    let require_audit = match parsed.require_audit.map(resolve_require_audit).transpose() {
        Ok(require_audit) => require_audit,
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: detail.clone(),
            });
            return Some(SpecCoverage::Invalid { detail });
        }
    };

    let require_ci_run = match parsed
        .require_ci_run
        .map(resolve_require_ci_run)
        .transpose()
    {
        Ok(require_ci_run) => require_ci_run,
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: detail.clone(),
            });
            return Some(SpecCoverage::Invalid { detail });
        }
    };

    let require_proof = match parsed
        .require_proof
        .map(|raw| resolve_require_proof(raw).map(Box::new))
        .transpose()
    {
        Ok(require_proof) => require_proof,
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: SECTION,
                detail: detail.clone(),
            });
            return Some(SpecCoverage::Invalid { detail });
        }
    };

    Some(SpecCoverage::Active {
        require_evidence: parsed.require_evidence,
        scope,
        exclude_lanes: parsed.exclude_lanes,
        require_cases: parsed.require_cases,
        require_review,
        require_audit,
        require_ci_run,
        require_proof,
        disallow_unowned: parsed.disallow_unowned,
        disallow_dangling_references: parsed.disallow_dangling_references,
    })
}

/// Every name in `names` as a [`SubjectStatus`], or the detail naming
/// the first one that is not, with the legal set.
fn parse_statuses(field: &str, names: &[String]) -> Result<Vec<SubjectStatus>, String> {
    names
        .iter()
        .map(|name| {
            subject_status_from_str(name).ok_or_else(|| {
                format!(
                    "`{name}` is not a valid value for `{field}` (expected one of: {})",
                    SUBJECT_STATUS_NAMES.join(", ")
                )
            })
        })
        .collect()
}

/// Parse `spec_coverage.require_review`. A present `null` or a non-mapping
/// is malformed, never "every default": the defaults are what an empty
/// mapping (`require_review: {}`) means.
fn resolve_require_review(raw: serde_yaml::Value) -> Result<RequireReview, String> {
    if !raw.is_mapping() {
        return Err(
            "`require_review` must be a mapping (use `require_review: {}` for every default)"
                .to_string(),
        );
    }
    let parsed: RawRequireReview =
        serde_yaml::from_value(raw).map_err(|e| format!("`require_review`: {e}"))?;
    let scope = match &parsed.scope {
        None => RequireReview::DEFAULT_SCOPE.to_vec(),
        Some(names) => parse_statuses("require_review.scope", names)?,
    };
    Ok(RequireReview {
        scope,
        distinct_actor: parsed.distinct_actor,
        block_on_findings: parsed.block_on_findings,
    })
}

/// Parse `spec_coverage.require_audit`. A present `null` or a
/// non-mapping is malformed; `rate` is required and must be a number in
/// `[0, 1]`.
fn resolve_require_audit(raw: serde_yaml::Value) -> Result<RequireAudit, String> {
    if !raw.is_mapping() {
        return Err("`require_audit` must be a mapping with at least `rate: <0..1>`".to_string());
    }
    let parsed: RawRequireAudit =
        serde_yaml::from_value(raw).map_err(|e| format!("`require_audit`: {e}"))?;
    let rate = AuditRate::new(parsed.rate).ok_or_else(|| {
        format!(
            "`require_audit.rate` must be a number from 0 to 1, got {}",
            parsed.rate
        )
    })?;
    let scope = match &parsed.scope {
        None => RequireAudit::DEFAULT_SCOPE.to_vec(),
        Some(names) => parse_statuses("require_audit.scope", names)?,
    };
    Ok(RequireAudit {
        rate,
        seed: parsed.seed,
        scope,
    })
}

/// Parse `spec_coverage.require_ci_run`. A present `null` or a non-mapping is malformed;
/// `require_ci_run: {}` is every default. `min_cases` is an integer of 1 or more.
fn resolve_require_ci_run(raw: serde_yaml::Value) -> Result<RequireCiRun, String> {
    if !raw.is_mapping() {
        return Err(
            "`require_ci_run` must be a mapping (use `require_ci_run: {}` for every default)"
                .to_string(),
        );
    }
    let parsed: RawRequireCiRun =
        serde_yaml::from_value(raw).map_err(|e| format!("`require_ci_run`: {e}"))?;
    let scope = match &parsed.scope {
        None => RequireCiRun::DEFAULT_SCOPE.to_vec(),
        Some(names) => parse_statuses("require_ci_run.scope", names)?,
    };
    let min_cases = match parsed.min_cases {
        None => None,
        Some(value) => match value.as_u64() {
            Some(count) if count >= 1 => Some(count),
            _ => {
                return Err(format!(
                    "`require_ci_run.min_cases` must be an integer of 1 or more, got {}",
                    serde_yaml::to_string(&value)
                        .map_or_else(|_| "?".to_string(), |text| text.trim().to_string())
                ))
            }
        },
    };
    Ok(RequireCiRun { scope, min_cases })
}

/// Parse `spec_coverage.require_proof`. A present `null` or a non-mapping is malformed;
/// `require_proof: {}` is every default (`scope: [verifying, shipped]`, `mode: require`). `mode`
/// is `require` or `warn`; `off` is not a value (omit the section to turn the check off).
fn resolve_require_proof(raw: serde_yaml::Value) -> Result<RequireProof, String> {
    if !raw.is_mapping() {
        return Err(
            "`require_proof` must be a mapping (use `require_proof: {}` for every default)"
                .to_string(),
        );
    }
    let parsed: RawRequireProof =
        serde_yaml::from_value(raw).map_err(|e| format!("`require_proof`: {e}"))?;
    let scope = match &parsed.scope {
        None => RequireProof::DEFAULT_SCOPE.to_vec(),
        Some(names) => parse_statuses("require_proof.scope", names)?,
    };
    let mode = match parsed.mode {
        None => ProofMode::Require,
        Some(value) => match value.as_str() {
            Some("require") => ProofMode::Require,
            Some("warn") => ProofMode::Warn,
            _ => {
                return Err(format!(
                    "`require_proof.mode` must be `require` or `warn`, got {}",
                    serde_yaml::to_string(&value)
                        .map_or_else(|_| "?".to_string(), |text| text.trim().to_string())
                ))
            }
        },
    };
    Ok(RequireProof { scope, mode })
}

/// The review round cap `reviews:` sets: at most `max_rounds` rounds in each stage of a change without an escalation, and,
/// with `since` (0.61.5), only rounds recorded at or after that time judged ([`crate::review_round_cap::Limit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewCap {
    pub max_rounds: u32,
    pub since: Option<DateTime<Utc>>,
}

/// `policy.yaml`'s optional `reviews:` section (0.61), resolved. `None` on [`PolicyResolution::reviews`] means the
/// section is absent: no round is capped, and neither the gate nor a write command reads any review state for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewsPolicy {
    /// A well-formed section.
    Active(ReviewCap),
    /// Present but unusable — see [`PolicyDiagnostic::InvalidSection`]. `crate::review_round_cap` reports it once,
    /// and the write commands that take a round refuse, rather than read it as "no cap".
    Invalid { detail: String },
}

/// Parse the `reviews:` section, poisoning it (never dropping it) when it is present and broken, as
/// [`resolve_spec_coverage`] does: `reviews: null`, `reviews: {}`, an unknown key, a `max_rounds` that is not a whole
/// number of at least 1, and a `since` that names no time or one later than now are each `Some(Invalid)` with an
/// [`PolicyDiagnostic::InvalidSection`]. A cap that starts later would cap nothing while the policy looks capped.
fn resolve_reviews(
    raw: Option<serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> Option<ReviewsPolicy> {
    let raw = raw?;
    let resolved = if raw.is_mapping() {
        serde_yaml::from_value::<RawReviews>(raw)
            .map_err(|e| format!("`reviews`: {e}"))
            .and_then(|parsed| {
                let written = |value: &serde_yaml::Value| {
                    serde_yaml::to_string(value)
                        .map_or_else(|_| "?".to_string(), |text| text.trim().to_string())
                };
                let max_rounds = parsed
                    .max_rounds
                    .as_u64()
                    .filter(|n| *n >= 1)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| {
                        format!(
                            "`reviews.max_rounds` must be a whole number of at least 1, got {}",
                            written(&parsed.max_rounds)
                        )
                    })?;
                let since = parsed
                    .since
                    .map(|value| {
                        let refused = |why: &str| {
                            format!("`reviews.since` {why}, got {}", written(&value))
                        };
                        let time = value
                            .as_str()
                            .ok_or_else(|| refused("must be a date `YYYY-MM-DD` or a date-time `YYYY-MM-DDTHH:MM:SSZ`"))
                            .and_then(|text| {
                                canon_model::timestamp::parse(text)
                                    .map_err(|e| refused(&format!("is no time of RFC 3339 ({e})")))
                            })?;
                        if time > Utc::now() {
                            return Err(refused("must not be later than now"));
                        }
                        Ok(time)
                    })
                    .transpose()?;
                Ok(ReviewCap { max_rounds, since })
            })
    } else {
        Err("`reviews` must be a mapping with `max_rounds` (for example `reviews: { max_rounds: 3 }`)".to_string())
    };
    Some(match resolved {
        Ok(cap) => ReviewsPolicy::Active(cap),
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: "reviews",
                detail: detail.clone(),
            });
            ReviewsPolicy::Invalid { detail }
        }
    })
}

/// `advisory:` (0.62), resolved: until when and why process checks only warn. Whether the mode is on also depends on the
/// policy's approval, which `canon-cli` reads (`canon_cli::advisory`): this is the section alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advisory {
    /// The last day of the mode, in UTC.
    pub until: NaiveDate,
    pub reason: String,
}

/// The `advisory:` section of the policy text `raw`: `None` when the key is absent or the text is no policy (another
/// diagnostic's concern), `Err` with what is wrong with a section that is present and malformed.
pub fn advisory_in(raw: &str) -> Option<Result<Advisory, String>> {
    let policy: RawPolicy = serde_yaml::from_str(raw).ok()?;
    let section = policy.advisory?;
    // The readers that hold an approval back read the file as a plain document, which refuses a key written twice where
    // this one takes the last: what they cannot read, nothing here switches on.
    Some(match serde_yaml::from_str::<serde_yaml::Value>(raw) {
        Ok(_) => resolve_advisory(section),
        Err(e) => Err(format!("the file is no plain YAML document: {e}")),
    })
}

fn resolve_advisory(raw: serde_yaml::Value) -> Result<Advisory, String> {
    if !raw.is_mapping() {
        return Err("it must be a mapping with `until` and `reason`".to_string());
    }
    let parsed: RawAdvisory = serde_yaml::from_value(raw).map_err(|e| e.to_string())?;
    let until = Some(parsed.until.as_str())
        .filter(|text| text.len() == "YYYY-MM-DD".len())
        .and_then(|text| canon_model::timestamp::parse(text).ok())
        .ok_or_else(|| {
            format!(
                "`until` must be a date `YYYY-MM-DD`, got `{}`",
                parsed.until
            )
        })?
        .date_naive();
    let reason = parsed.reason.trim();
    if reason.is_empty() || reason.contains(['\n', '\r']) {
        return Err("`reason` must be one non-blank line".to_string());
    }
    Ok(Advisory {
        until,
        reason: reason.to_string(),
    })
}

/// How `experimental.evidence_binding` treats a scenario whose latest
/// evidence is weaker than `strength` (experimental, OFF by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingMode {
    /// The default and the absent-section behavior: nothing is checked.
    Off,
    /// Reported by `canon gate check` as advisories; never a violation.
    Warn,
    /// A scenario in the filtered set below `strength` is an
    /// `uncovered-cell` violation.
    Require,
}

/// How strongly an `EvidenceRecord` is bound to something Canon can
/// check, weakest first. Canon never executes a test: it reads files the
/// team's own runner (or agent) already produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BindingStrength {
    /// No attachment — a claim naming a test (`--ref`) only.
    Attested,
    /// At least one file bound by sha256 (any format: a report, a trace,
    /// screenshots, an agent QA log).
    Artifact,
    /// A parsed test report whose matched case passed.
    Report,
}

impl BindingStrength {
    pub fn as_str(self) -> &'static str {
        match self {
            BindingStrength::Attested => "attested",
            BindingStrength::Artifact => "artifact",
            BindingStrength::Report => "report",
        }
    }
}

/// `experimental.evidence_binding`, resolved. `None` on
/// [`PolicyResolution::evidence_binding`] means the section is absent,
/// which behaves exactly like `mode: off`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceBinding {
    Active {
        mode: BindingMode,
        /// The minimum strength a scenario's latest evidence must reach.
        strength: BindingStrength,
        /// Only scenarios whose `@case:` is listed (empty = any case,
        /// including untagged).
        cases: Vec<String>,
        /// Only scenarios whose `@lane:` is listed (empty = any lane).
        lanes: Vec<String>,
        /// Only scenarios linked to a Subject in one of these statuses
        /// (empty = every scenario).
        scope: Vec<SubjectStatus>,
    },
    /// Present but unusable: the gate reports it instead of silently
    /// behaving like `off`.
    Invalid { detail: String },
}

/// Parse `experimental.evidence_binding`, poisoning (never dropping) a
/// present-but-broken section exactly like [`resolve_spec_coverage`].
fn resolve_evidence_binding(
    raw: Option<serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> Option<EvidenceBinding> {
    const SECTION: &str = "experimental.evidence_binding";
    let invalid = |detail: String, diagnostics: &mut Vec<PolicyDiagnostic>| {
        diagnostics.push(PolicyDiagnostic::InvalidSection {
            section: SECTION,
            detail: detail.clone(),
        });
        Some(EvidenceBinding::Invalid { detail })
    };
    let experimental: RawExperimental = match serde_yaml::from_value(raw?) {
        Ok(e) => e,
        Err(e) => return invalid(format!("`experimental`: {e}"), diagnostics),
    };
    let parsed: RawEvidenceBinding = match serde_yaml::from_value(experimental.evidence_binding?) {
        Ok(p) => p,
        Err(e) => return invalid(e.to_string(), diagnostics),
    };

    let mode = match parsed.mode.as_deref().unwrap_or("off") {
        "off" => BindingMode::Off,
        "warn" => BindingMode::Warn,
        "require" => BindingMode::Require,
        other => {
            return invalid(
                format!(
                "`{other}` is not a valid value for `mode` (expected one of: off, warn, require)"
            ),
                diagnostics,
            )
        }
    };
    let strength = match parsed.strength.as_deref().unwrap_or("artifact") {
        "artifact" => BindingStrength::Artifact,
        "report" => BindingStrength::Report,
        other => {
            return invalid(
                format!(
                "`{other}` is not a valid value for `strength` (expected one of: artifact, report)"
            ),
                diagnostics,
            )
        }
    };
    let mut scope = Vec::with_capacity(parsed.scope.len());
    for name in &parsed.scope {
        match subject_status_from_str(name) {
            Some(status) => scope.push(status),
            None => {
                return invalid(
                    format!(
                        "`{name}` is not a valid value for `scope` (expected one of: {})",
                        SUBJECT_STATUS_NAMES.join(", ")
                    ),
                    diagnostics,
                )
            }
        }
    }
    for (field, values) in [("case", &parsed.case), ("lane", &parsed.lane)] {
        if let Some(value) = values.iter().find(|v| !is_kebab_slug(v)) {
            return invalid(
                format!(
                    "`{value}` is not a valid value for `{field}` (expected a kebab-case slug)"
                ),
                diagnostics,
            );
        }
    }
    Some(EvidenceBinding::Active {
        mode,
        strength,
        cases: parsed.case,
        lanes: parsed.lane,
        scope,
    })
}

/// Parse `test_targets:`. A wrong section is recorded as a [`PolicyDiagnostic::InvalidSection`], which the
/// `test-targets` check turns into a violation; an absent one is `warn`.
fn resolve_test_targets(
    raw: Option<serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> TestTargetsMode {
    let Some(raw) = raw else {
        return TestTargetsMode::default();
    };
    let parsed: Result<RawTestTargets, String> = if raw.is_mapping() {
        serde_yaml::from_value(raw).map_err(|e| format!("`test_targets`: {e}"))
    } else {
        Err("`test_targets` must be a mapping (`test_targets: {mode: require}`)".to_string())
    };
    match parsed {
        Ok(section) => section.mode,
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: "test_targets",
                detail,
            });
            TestTargetsMode::default()
        }
    }
}

/// The keys `staleness:` takes, for the refusal of an unknown one.
const STALENESS_KEYS: &[&str] = &["max_commits_behind", "mode", "surface_scoped"];

/// Parse `staleness.mode`. An absent mode is `require` (the check has been on for every repo since it shipped); a
/// wrong value or an unknown key is recorded as a [`PolicyDiagnostic::InvalidSection`] and the check stays on, so a
/// typo fails closed ([`crate::staleness::StalenessCheck`] turns the diagnostic into a violation).
fn resolve_staleness_mode(
    mode: Option<serde_yaml::Value>,
    unknown: &BTreeMap<String, serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> StalenessMode {
    const SECTION: &str = "staleness";
    if !unknown.is_empty() {
        let keys = unknown
            .keys()
            .map(|key| format!("`{key}`"))
            .collect::<Vec<_>>()
            .join(", ");
        diagnostics.push(PolicyDiagnostic::InvalidSection {
            section: SECTION,
            detail: format!(
                "unknown key {keys} under `staleness` (expected keys: {})",
                STALENESS_KEYS.join(", ")
            ),
        });
    }
    let wrong = |shown: String, diagnostics: &mut Vec<PolicyDiagnostic>| {
        diagnostics.push(PolicyDiagnostic::InvalidSection {
            section: SECTION,
            detail: format!(
                "`{shown}` is not a valid value for `mode` (expected one of: {})",
                StalenessMode::NAMES.join(", ")
            ),
        });
        StalenessMode::Require
    };
    match mode {
        None => StalenessMode::Require,
        Some(serde_yaml::Value::String(name)) => match name.as_str() {
            "off" => StalenessMode::Off,
            "warn" => StalenessMode::Warn,
            "require" => StalenessMode::Require,
            _ => wrong(name, diagnostics),
        },
        Some(other) => {
            let shown = serde_yaml::to_string(&other)
                .map_or_else(|_| "?".to_string(), |text| text.trim().to_string());
            wrong(shown, diagnostics)
        }
    }
}

/// Validate a lane/case slug's shape before policy resolution accepts it.
fn is_kebab_slug(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The closed [`SubjectStatus`] wire vocabulary, in lifecycle order —
/// named here so a `scope` rejection can print the legal set in the
/// same "expected one of: …" grammar the typed-atom checker uses.
const SUBJECT_STATUS_NAMES: [&str; 6] = [
    "proposed",
    "specced",
    "building",
    "verifying",
    "shipped",
    "retired",
];

fn subject_status_from_str(s: &str) -> Option<SubjectStatus> {
    match s {
        "proposed" => Some(SubjectStatus::Proposed),
        "specced" => Some(SubjectStatus::Specced),
        "building" => Some(SubjectStatus::Building),
        "verifying" => Some(SubjectStatus::Verifying),
        "shipped" => Some(SubjectStatus::Shipped),
        "retired" => Some(SubjectStatus::Retired),
        _ => None,
    }
}

/// A [`SubjectStatus`]'s wire spelling, from the same table
/// [`subject_status_from_str`] parses.
pub fn subject_status_name(status: SubjectStatus) -> &'static str {
    SUBJECT_STATUS_NAMES
        .into_iter()
        .find(|name| subject_status_from_str(name) == Some(status))
        .expect("SUBJECT_STATUS_NAMES covers every SubjectStatus")
}

/// The resolved `policy.yaml`, S12 design D2's single shared object:
/// `canon context`, `canon format`, and `canon gate` all call
/// [`PolicyResolution::resolve`] and nothing else to obtain policy
/// data (design decision 3/7's D7 discipline: facts on artifacts,
/// routing in `policy.yaml`).
#[derive(Debug, Clone)]
pub struct PolicyResolution {
    /// Per-severity (or whatever key vocabulary a repo's `policy.yaml`
    /// declares — canon does not hardcode a severity enum) required
    /// [`TrustLevel`]. An absent key means "no declared requirement",
    /// not "no trust required" — S5 wave-2's release check (D7,
    /// `trust-below-required`) decides what absence means for its own
    /// gate.
    pub trust_required: BTreeMap<String, PolicyField<TrustLevel>>,
    /// Per-key spot-check sampling fraction (report-only, D21 pattern
    /// 3.4 — never a gate input; S9's dashboard consumes it).
    pub trust_sample: BTreeMap<String, PolicyField<f64>>,
    pub staleness: StalenessPolicy,
    /// Open, repo-declared routing keys (D7's "risk→platform fan-out"
    /// generalized past the donor consumer repo's specific platform vocabulary,
    /// static-gate.md recommendation 7's explicit SKIP on porting
    /// the donor's platform-specific routing semantics verbatim) — each key
    /// resolves to a boolean ("does this routing rule apply"),
    /// matching `canon_policy::PolicyValue`'s scalar-only evaluation
    /// contract.
    pub risk_routing: BTreeMap<String, PolicyField<bool>>,
    /// Declarative effect-aware approval tiers. An empty map is a strict
    /// no-op only when the section is absent and has no `risk_tiers`
    /// diagnostic; the owning gate fails closed for a present malformed
    /// section. These rules are intentionally separate from risk routing.
    pub risk_tiers: BTreeMap<String, RiskTierRule>,
    /// s44's opt-in spec-corpus coverage requirement. `None` = the
    /// section is absent and `crate::spec_coverage` is silent; see
    /// [`SpecCoverage`] for why a BROKEN section resolves to
    /// `Some(Invalid)` rather than `None`.
    pub spec_coverage: Option<SpecCoverage>,
    /// `experimental.evidence_binding` (OFF by default). `None` = absent.
    pub evidence_binding: Option<EvidenceBinding>,
    /// `reviews:` (0.61), the review round cap. `None` = absent: no round is capped.
    pub reviews: Option<ReviewsPolicy>,
    /// `test_targets.mode` (0.66): whether a test that evidence names by name only, and that is gone, fails the gate.
    pub test_targets: TestTargetsMode,
    /// Every load/compile problem `resolve()` encountered — see
    /// [`PolicyDiagnostic`].
    pub diagnostics: Vec<PolicyDiagnostic>,
}

impl PolicyResolution {
    /// THE single resolver S12's `canon context` and S5's own gate
    /// both call (module doc). Loads `<repo>/.canon/policy.yaml`,
    /// compiles every `{cel: ...}` field against `registry`-derived
    /// bindings (write-time validation, `canon_policy::compile`), and
    /// returns a resolution that is ALWAYS usable — a missing file, a
    /// YAML parse error, or one invalid predicate degrades gracefully
    /// to documented defaults / entry omission rather than failing the
    /// whole call (module doc's fail-soft-load discipline).
    pub fn resolve(repo: &Path, registry: &SchemaRegistry) -> Self {
        let mut diagnostics = Vec::new();
        let policy_path = repo.join(POLICY_YAML_RELATIVE_PATH);
        let raw = load_raw_policy(&policy_path, &mut diagnostics);

        // `canon_policy::bindings_for` PANICS when `registry` has no
        // schema for `POLICY_BINDING_KIND` (its own doc: "every
        // RecordKind::ALL member is exported by
        // canon_model::schema_export::record_schemas()" — an
        // assumption a fixture `SchemaRegistry::single(...)` keyed to
        // a different kind violates). `resolve()`'s signature is
        // FROZEN infallible (module doc, S12 design D2) — that panic
        // must never reach a caller, so the registry is checked FIRST
        // and `bindings_for` is only ever called once we know it
        // cannot panic.
        let bindings = if registry.get(POLICY_BINDING_KIND).is_some() {
            Some(bindings_for(POLICY_BINDING_KIND, registry))
        } else {
            diagnostics.push(PolicyDiagnostic::SchemaUnavailable {
                kind: POLICY_BINDING_KIND,
            });
            None
        };
        let bindings = bindings.as_ref();

        let trust_required = compile_map(
            raw.trust_required,
            "trust_required",
            bindings,
            &mut diagnostics,
        );
        let trust_sample =
            compile_map(raw.trust_sample, "trust_sample", bindings, &mut diagnostics);
        let staleness = StalenessPolicy {
            mode: resolve_staleness_mode(
                raw.staleness.mode,
                &raw.staleness.unknown,
                &mut diagnostics,
            ),
            max_commits_behind: compile_single(
                raw.staleness.max_commits_behind,
                "staleness.max_commits_behind",
                DEFAULT_MAX_COMMITS_BEHIND,
                bindings,
                &mut diagnostics,
            ),
            surface_scoped: compile_single(
                raw.staleness.surface_scoped,
                "staleness.surface_scoped",
                DEFAULT_SURFACE_SCOPED,
                bindings,
                &mut diagnostics,
            ),
        };
        let risk_routing =
            compile_map(raw.risk_routing, "risk_routing", bindings, &mut diagnostics);
        let risk_tiers = resolve_risk_tiers(raw.risk_tiers, &mut diagnostics);
        // Parsed, never CEL-compiled: `spec_coverage` carries no
        // per-record predicate, so it needs no bindings and is
        // unaffected by `SchemaUnavailable`.
        let spec_coverage = resolve_spec_coverage(raw.spec_coverage, &mut diagnostics);
        let evidence_binding = resolve_evidence_binding(raw.experimental, &mut diagnostics);
        let reviews = resolve_reviews(raw.reviews, &mut diagnostics);
        let test_targets = resolve_test_targets(raw.test_targets, &mut diagnostics);
        // Judged from the text, as the switch reads it ([`advisory_in`]), so that both call the same section malformed.
        let advisory = raw.advisory.is_some().then(|| {
            canon_store::eio::read_to_string(&policy_path)
                .ok()
                .and_then(|text| advisory_in(&text))
        });
        if let Some(Some(Err(detail))) = advisory {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: "advisory",
                detail,
            });
        }

        Self {
            trust_required,
            trust_sample,
            staleness,
            risk_routing,
            risk_tiers,
            spec_coverage,
            evidence_binding,
            reviews,
            test_targets,
            diagnostics,
        }
    }

    /// The required [`TrustLevel`] for `key` (whatever vocabulary this
    /// repo's `policy.yaml` declares — `"p1"`, `"p2"`, …), resolved
    /// against `record`. `None` when `key` has no `trust_required`
    /// entry at all.
    pub fn trust_required_for(
        &self,
        key: &str,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<Option<TrustLevel>, PolicyResolveError> {
        self.trust_required
            .get(key)
            .map(|field| field.resolve(record, now))
            .transpose()
    }

    /// The spot-check sampling fraction for `key`, resolved against
    /// `record`. `None` when `key` has no `trust_sample` entry.
    pub fn trust_sample_for(
        &self,
        key: &str,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<Option<f64>, PolicyResolveError> {
        self.trust_sample
            .get(key)
            .map(|field| field.resolve(record, now))
            .transpose()
    }

    pub fn max_commits_behind(
        &self,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<u32, PolicyResolveError> {
        self.staleness.max_commits_behind.resolve(record, now)
    }

    pub fn surface_scoped(
        &self,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<bool, PolicyResolveError> {
        self.staleness.surface_scoped.resolve(record, now)
    }

    /// Whether routing rule `key` applies to `record`. `None` when
    /// `key` has no `risk_routing` entry.
    pub fn risk_routing_for(
        &self,
        key: &str,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<Option<bool>, PolicyResolveError> {
        self.risk_routing
            .get(key)
            .map(|field| field.resolve(record, now))
            .transpose()
    }

    /// Whether `resolve()` encountered zero problems — a repo whose
    /// `policy.yaml` is missing/malformed/carries an invalid predicate
    /// still returns a USABLE `PolicyResolution` (module doc), but a
    /// caller that wants to surface load health (e.g. `canon context`)
    /// checks this.
    pub fn is_clean(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

fn load_raw_policy(path: &Path, diagnostics: &mut Vec<PolicyDiagnostic>) -> RawPolicy {
    match canon_store::eio::read_to_string(path) {
        Ok(content) => match serde_yaml::from_str(&content) {
            Ok(raw) => {
                diagnose_unknown_keys(&content, diagnostics);
                raw
            }
            Err(e) => {
                diagnostics.push(PolicyDiagnostic::Malformed {
                    path: path.to_path_buf(),
                    detail: e.to_string(),
                });
                RawPolicy::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            diagnostics.push(PolicyDiagnostic::Missing {
                path: path.to_path_buf(),
            });
            RawPolicy::default()
        }
        Err(e) => {
            diagnostics.push(PolicyDiagnostic::Malformed {
                path: path.to_path_buf(),
                detail: e.to_string(),
            });
            RawPolicy::default()
        }
    }
}

/// One [`PolicyDiagnostic::UnknownKey`] per top-level key outside
/// [`KNOWN_TOP_LEVEL_KEYS`], in file order. Only called once the file
/// already parsed as a `RawPolicy`, so a non-mapping document never
/// reaches here with keys to report.
fn diagnose_unknown_keys(content: &str, diagnostics: &mut Vec<PolicyDiagnostic>) {
    let Ok(serde_yaml::Value::Mapping(entries)) =
        serde_yaml::from_str::<serde_yaml::Value>(content)
    else {
        return;
    };
    for key in entries.keys() {
        let key = match key {
            serde_yaml::Value::String(key) => key.clone(),
            other => serde_yaml::to_string(other)
                .map_or_default(|rendered| rendered.trim_end().to_string()),
        };
        if !KNOWN_TOP_LEVEL_KEYS.contains(&key.as_str()) {
            diagnostics.push(PolicyDiagnostic::UnknownKey { key });
        }
    }
}

/// Compiles one raw field, dropping (with a diagnostic) a `{cel: ...}`
/// entry that fails write-time validation OR — [`resolve()`]'s own
/// infallibility guard — that has no `bindings` to compile against at
/// all (`bindings: None` means `registry` had no schema for
/// [`POLICY_BINDING_KIND`]; [`PolicyDiagnostic::SchemaUnavailable`] is
/// already recorded once by the caller, this pushes the PER-FIELD
/// [`PolicyDiagnostic::InvalidPredicate`] naming which predicate
/// degraded). A `Flat` value never touches `bindings` at all — it
/// resolves regardless. `None` return means "no resolved value for
/// this entry" — the caller decides the fallback (map entries are
/// simply omitted; [`compile_single`] substitutes a documented
/// default).
fn compile_field<T>(
    raw: RawField<T>,
    field: String,
    bindings: Option<&BindingSet>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> Option<PolicyField<T>> {
    match raw {
        RawField::Flat(value) => Some(PolicyField::Flat(value)),
        RawField::Cel(spec) => match bindings {
            None => {
                diagnostics.push(PolicyDiagnostic::InvalidPredicate {
                    field,
                    source: spec.cel,
                    errors: vec![format!("SchemaRegistry has no schema for {POLICY_BINDING_KIND:?} — CEL bindings unavailable, predicate not compiled")],
                });
                None
            }
            Some(bindings) => match compile(&spec.cel, bindings) {
                Ok(compiled) => Some(PolicyField::Cel(compiled)),
                Err(errors) => {
                    diagnostics.push(PolicyDiagnostic::InvalidPredicate {
                        field,
                        source: spec.cel,
                        errors: errors.iter().map(ToString::to_string).collect(),
                    });
                    None
                }
            },
        },
    }
}

fn compile_map<T>(
    raw: BTreeMap<String, RawField<T>>,
    field_prefix: &str,
    bindings: Option<&BindingSet>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> BTreeMap<String, PolicyField<T>> {
    raw.into_iter()
        .filter_map(|(key, raw_field)| {
            compile_field(
                raw_field,
                format!("{field_prefix}.{key}"),
                bindings,
                diagnostics,
            )
            .map(|field| (key, field))
        })
        .collect()
}

fn compile_single<T>(
    raw: Option<RawField<T>>,
    field: &str,
    default: T,
    bindings: Option<&BindingSet>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> PolicyField<T> {
    match raw {
        None => PolicyField::Flat(default),
        Some(raw_field) => compile_field(raw_field, field.to_string(), bindings, diagnostics)
            .unwrap_or(PolicyField::Flat(default)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn u32_out_of_range_is_refused_and_keeps_its_cause() {
        let too_big = PolicyValue::UInt(u64::from(u32::MAX) + 1);
        let err = u32::from_policy_value(&too_big).unwrap_err();
        assert!(std::error::Error::source(&err).is_some());
    }

    fn fixture_record(verdict: &str, at: DateTime<Utc>) -> serde_json::Value {
        json!({
            "schema": 1,
            "kind": "evidence",
            "at": at.to_rfc3339(),
            "actor": {"agent_id": "test-agent"},
            "verdict": verdict,
        })
    }

    fn write_policy(dir: &TempDir, contents: &str) -> PathBuf {
        let canon_dir = dir.path().join(".canon");
        std::fs::create_dir_all(&canon_dir).unwrap();
        let path = canon_dir.join("policy.yaml");
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn missing_policy_yaml_resolves_to_documented_defaults_with_a_diagnostic() {
        let dir = TempDir::new().unwrap();
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);

        assert!(!resolution.is_clean());
        assert!(matches!(
            resolution.diagnostics[0],
            PolicyDiagnostic::Missing { .. }
        ));
        assert!(resolution.trust_required.is_empty());

        let record = fixture_record("faithful", Utc::now());
        assert_eq!(
            resolution.max_commits_behind(&record, Utc::now()).unwrap(),
            DEFAULT_MAX_COMMITS_BEHIND
        );
        assert!(resolution.surface_scoped(&record, Utc::now()).unwrap());
    }

    #[test]
    fn malformed_policy_yaml_resolves_to_defaults_with_a_diagnostic() {
        let dir = TempDir::new().unwrap();
        write_policy(&dir, "trust_required: [this is not a mapping ::");
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);

        assert!(!resolution.is_clean());
        assert!(matches!(
            resolution.diagnostics[0],
            PolicyDiagnostic::Malformed { .. }
        ));
        assert!(resolution.trust_required.is_empty());
    }

    #[test]
    fn flat_trust_required_resolves_regardless_of_record() {
        let dir = TempDir::new().unwrap();
        write_policy(
            &dir,
            r"
trust_required:
  p1: human
  p2: agent
",
        );
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);
        assert!(
            resolution.is_clean(),
            "diagnostics: {:?}",
            resolution.diagnostics
        );

        let now = Utc::now();
        let record = fixture_record("divergent", now);
        assert_eq!(
            resolution.trust_required_for("p1", &record, now).unwrap(),
            Some(TrustLevel::Human)
        );
        assert_eq!(
            resolution.trust_required_for("p2", &record, now).unwrap(),
            Some(TrustLevel::Agent)
        );
        assert_eq!(
            resolution.trust_required_for("p3", &record, now).unwrap(),
            None
        );
    }

    /// The acceptance criterion: a flat-value `trust_required.p1` and
    /// an equivalent CEL-predicate `trust_required.p1` agree on the
    /// resolved trust level across a small fixture corpus of records
    /// (mirroring `canon-policy`'s own S13 equivalence fixture,
    /// `crates/canon-policy/tests/equivalence.rs`, applied here through
    /// `PolicyResolution::resolve` itself rather than calling
    /// `canon-policy` directly).
    #[test]
    fn flat_and_cel_trust_required_agree_on_the_resolved_required_cell_set() {
        let flat_dir = TempDir::new().unwrap();
        write_policy(
            &flat_dir,
            r"
trust_required:
  p1: human
",
        );
        let cel_dir = TempDir::new().unwrap();
        write_policy(
            &cel_dir,
            r#"
trust_required:
  p1:
    cel: "'human'"
"#,
        );

        let registry = SchemaRegistry::load();
        let flat_resolution = PolicyResolution::resolve(flat_dir.path(), &registry);
        let cel_resolution = PolicyResolution::resolve(cel_dir.path(), &registry);
        assert!(flat_resolution.is_clean());
        assert!(
            cel_resolution.is_clean(),
            "diagnostics: {:?}",
            cel_resolution.diagnostics
        );

        // The flat form is a policy CONSTANT (D7's floor case: no
        // per-artifact judgement at all) — an EQUIVALENT CEL
        // predicate must agree for every record in the corpus, not
        // just one verdict, since the flat policy makes no
        // distinction by verdict at all.
        let now = Utc::now();
        for verdict in ["faithful", "not_applicable", "divergent"] {
            let record = fixture_record(verdict, now);
            let from_flat = flat_resolution
                .trust_required_for("p1", &record, now)
                .unwrap();
            let from_cel = cel_resolution
                .trust_required_for("p1", &record, now)
                .unwrap();
            assert_eq!(
                from_flat,
                Some(TrustLevel::Human),
                "flat form, verdict={verdict}"
            );
            assert_eq!(
                from_cel,
                Some(TrustLevel::Human),
                "cel form, verdict={verdict}"
            );
            assert_eq!(
                from_flat, from_cel,
                "flat/cel disagreement at verdict={verdict}"
            );
        }
    }

    /// A second equivalence fixture where the CEL form is genuinely
    /// conditional (D7's actual "tightening coverage is a policy diff"
    /// example: p3 usually needs only agent trust, but a CEL predicate
    /// can route stale-looking evidence to human review without any
    /// change to the artifact corpus) — verified against a static Rust
    /// re-implementation of the identical rule, matching
    /// `canon-policy`'s own equivalence-test shape
    /// (`crates/canon-policy/tests/equivalence.rs`).
    #[test]
    fn conditional_cel_trust_required_agrees_with_an_equivalent_static_rule() {
        let dir = TempDir::new().unwrap();
        write_policy(
            &dir,
            r#"
trust_required:
  p3:
    cel: "record.verdict == 'divergent' ? 'human' : 'agent'"
"#,
        );
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);
        assert!(
            resolution.is_clean(),
            "diagnostics: {:?}",
            resolution.diagnostics
        );

        fn static_rule(verdict: &str) -> TrustLevel {
            if verdict == "divergent" {
                TrustLevel::Human
            } else {
                TrustLevel::Agent
            }
        }

        let now = Utc::now();
        for verdict in ["faithful", "not_applicable", "divergent"] {
            let record = fixture_record(verdict, now);
            let from_cel = resolution.trust_required_for("p3", &record, now).unwrap();
            assert_eq!(from_cel, Some(static_rule(verdict)), "verdict={verdict}");
        }
    }

    #[test]
    fn cel_staleness_fields_resolve_against_a_record() {
        let dir = TempDir::new().unwrap();
        write_policy(
            &dir,
            r#"
staleness:
  max_commits_behind: 10
  surface_scoped:
    cel: "record.verdict != 'divergent'"
"#,
        );
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);
        assert!(
            resolution.is_clean(),
            "diagnostics: {:?}",
            resolution.diagnostics
        );

        let now = Utc::now();
        assert_eq!(
            resolution
                .max_commits_behind(&fixture_record("faithful", now), now)
                .unwrap(),
            10
        );
        assert!(resolution
            .surface_scoped(&fixture_record("faithful", now), now)
            .unwrap());
        assert!(!resolution
            .surface_scoped(&fixture_record("divergent", now), now)
            .unwrap());
    }

    #[test]
    fn staleness_mode_defaults_to_require_and_a_wrong_mode_or_key_is_diagnosed_without_losing_the_rest(
    ) {
        let registry = SchemaRegistry::load();
        let resolve = |yaml: &str| {
            let dir = TempDir::new().unwrap();
            write_policy(&dir, yaml);
            PolicyResolution::resolve(dir.path(), &registry)
        };
        let absent = resolve("staleness:\n  max_commits_behind: 7\n");
        assert_eq!(absent.staleness.mode, StalenessMode::Require);
        assert!(absent.is_clean(), "{:?}", absent.diagnostics);
        for (name, mode) in [
            ("off", StalenessMode::Off),
            ("warn", StalenessMode::Warn),
            ("require", StalenessMode::Require),
        ] {
            let resolved = resolve(&format!(
                "staleness:\n  mode: {name}\n  max_commits_behind:\n    cel: \"true ? 3 : 4\"\n"
            ));
            assert_eq!(resolved.staleness.mode, mode);
            assert!(resolved.is_clean(), "{:?}", resolved.diagnostics);
        }

        let wrong = resolve("staleness:\n  mode: sometimes\n  max_commits_behind: 7\n");
        assert_eq!(
            wrong.staleness.mode,
            StalenessMode::Require,
            "a typo keeps the check on"
        );
        assert!(wrong.diagnostics.iter().any(|d| matches!(
            d,
            PolicyDiagnostic::InvalidSection { section: "staleness", detail }
                if detail.contains("`sometimes`") && detail.contains("off, warn, require")
        )));
        let now = Utc::now();
        assert_eq!(
            wrong
                .max_commits_behind(&fixture_record("faithful", now), now)
                .unwrap(),
            7,
            "the other keys still resolve"
        );

        let unknown = resolve("staleness:\n  enabled: false\n  mode: off\n");
        assert_eq!(unknown.staleness.mode, StalenessMode::Off);
        assert!(unknown.diagnostics.iter().any(|d| matches!(
            d,
            PolicyDiagnostic::InvalidSection { section: "staleness", detail }
                if detail.contains("`enabled`") && detail.contains("max_commits_behind, mode, surface_scoped")
        )));
    }

    #[test]
    fn an_invalid_predicate_is_dropped_with_a_diagnostic_others_still_resolve() {
        let dir = TempDir::new().unwrap();
        write_policy(
            &dir,
            r#"
trust_required:
  p1: human
  p2:
    cel: "record.nonexistent_field == 'x'"
"#,
        );
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);

        assert!(!resolution.is_clean());
        assert!(
            matches!(&resolution.diagnostics[0], PolicyDiagnostic::InvalidPredicate { field, .. } if field == "trust_required.p2")
        );

        let now = Utc::now();
        let record = fixture_record("faithful", now);
        assert_eq!(
            resolution.trust_required_for("p1", &record, now).unwrap(),
            Some(TrustLevel::Human)
        );
        assert_eq!(
            resolution.trust_required_for("p2", &record, now).unwrap(),
            None
        );
    }

    #[test]
    fn risk_routing_resolves_flat_and_cel() {
        let dir = TempDir::new().unwrap();
        write_policy(
            &dir,
            r#"
risk_routing:
  always_on: true
  divergent_only:
    cel: "record.verdict == 'divergent'"
"#,
        );
        let registry = SchemaRegistry::load();
        let resolution = PolicyResolution::resolve(dir.path(), &registry);
        assert!(
            resolution.is_clean(),
            "diagnostics: {:?}",
            resolution.diagnostics
        );

        let now = Utc::now();
        let faithful = fixture_record("faithful", now);
        let divergent = fixture_record("divergent", now);
        assert_eq!(
            resolution
                .risk_routing_for("always_on", &faithful, now)
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            resolution
                .risk_routing_for("divergent_only", &faithful, now)
                .unwrap(),
            Some(false)
        );
        assert_eq!(
            resolution
                .risk_routing_for("divergent_only", &divergent, now)
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            resolution
                .risk_routing_for("unknown_key", &faithful, now)
                .unwrap(),
            None
        );
    }
    #[test]
    fn risk_tiers_resolve_rank_paths_effects_and_minimum() {
        let (resolution, _dir) = resolve_with(
            "risk_tiers:\n  high:\n    rank: 3\n    paths: [\"src/auth/**\"]\n    effects: [secret-access]\n    min_human_approvals: 1\n",
        );
        assert!(
            resolution.is_clean(),
            "declarative risk tiers must not compile as CEL: {:?}",
            resolution.diagnostics
        );
        assert!(!resolution
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic, PolicyDiagnostic::InvalidPredicate { .. })));
        assert_eq!(
            resolution.risk_tiers.get("high"),
            Some(&RiskTierRule {
                rank: 3,
                paths: vec!["src/auth/**".to_string()],
                effects: vec!["secret-access".to_string()],
                min_human_approvals: 1,
            })
        );
    }

    #[test]
    fn malformed_risk_tier_is_diagnosed_and_not_enabled() {
        let (resolution, _dir) = resolve_with(
            "risk_tiers:\n  broken:\n    rank: 0\n    paths: []\n    effects: []\n    min_human_approvals: 1\n",
        );
        assert!(resolution.risk_tiers.is_empty());
        assert!(resolution.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic,
            PolicyDiagnostic::InvalidSection { section: "risk_tiers", detail } if detail.contains("broken")
        )));
    }

    /// The second Important review finding this fix closes:
    /// `canon_policy::bindings_for` PANICS when the registry has no
    /// schema for `POLICY_BINDING_KIND` (`EvidenceRecord`) — e.g. a
    /// fixture `SchemaRegistry::single(...)` keyed to a different
    /// kind. `resolve()`'s signature is FROZEN infallible (no
    /// `Result`); reaching every assertion below (rather than the
    /// test process aborting on an unwind-across-FFI-unsafe panic) is
    /// itself part of the proof this never panics.
    #[test]
    fn resolve_is_infallible_when_registry_lacks_evidence_record_schema() {
        let dir = TempDir::new().unwrap();
        write_policy(
            &dir,
            r#"
trust_required:
  p1: human
  p2:
    cel: "record.verdict == 'divergent' ? 'human' : 'agent'"
"#,
        );

        // A registry keyed to a DIFFERENT `RecordKind` than
        // `POLICY_BINDING_KIND` — exactly `bindings_for`'s documented
        // panic condition.
        let run_schema = canon_model::schema_export::record_schemas()
            .into_iter()
            .find(|(kind, _)| *kind == RecordKind::Run)
            .expect("canon-model exports a Run schema")
            .1;
        let registry = SchemaRegistry::single(RecordKind::Run, run_schema);

        let resolution = PolicyResolution::resolve(dir.path(), &registry);

        assert!(!resolution.is_clean());
        assert!(resolution.diagnostics.iter().any(|d| matches!(d, PolicyDiagnostic::SchemaUnavailable { kind } if *kind == RecordKind::Evidence)));
        // p2's `{cel: ...}` predicate can never compile without
        // bindings — dropped with its OWN diagnostic naming it, same
        // as any other invalid predicate.
        assert!(resolution.diagnostics.iter().any(|d| matches!(d, PolicyDiagnostic::InvalidPredicate { field, .. } if field == "trust_required.p2")));

        let now = Utc::now();
        let record = fixture_record("faithful", now);
        // p1 is a FLAT value — never touches the registry, resolves
        // regardless of the missing schema.
        assert_eq!(
            resolution.trust_required_for("p1", &record, now).unwrap(),
            Some(TrustLevel::Human)
        );
        // p2 never compiled — no entry (`None`), never a crash.
        assert_eq!(
            resolution.trust_required_for("p2", &record, now).unwrap(),
            None
        );
        // Every OTHER field still resolves to its documented default.
        assert_eq!(
            resolution.max_commits_behind(&record, now).unwrap(),
            DEFAULT_MAX_COMMITS_BEHIND
        );
        assert!(resolution.surface_scoped(&record, now).unwrap());
    }

    // ── s44: the `spec_coverage:` section ──

    fn resolve_with(contents: &str) -> (PolicyResolution, TempDir) {
        let dir = TempDir::new().unwrap();
        write_policy(&dir, contents);
        let resolution = PolicyResolution::resolve(dir.path(), &SchemaRegistry::load());
        (resolution, dir)
    }

    /// Opt-in by omission: this is the default every existing consumer
    /// upgrades into, and it must derive nothing.
    #[test]
    fn an_absent_spec_coverage_section_resolves_to_none() {
        let (resolution, _dir) = resolve_with("trust_required:\n  test-run: agent\n");
        assert_eq!(resolution.spec_coverage, None);
        assert!(
            !resolution
                .diagnostics
                .iter()
                .any(|d| matches!(d, PolicyDiagnostic::InvalidSection { .. })),
            "an absent section is not a problem: {:?}",
            resolution.diagnostics
        );
    }

    #[test]
    fn a_well_formed_section_resolves_its_scope_to_typed_statuses() {
        let (resolution, _dir) = resolve_with(
            "spec_coverage:\n  require_evidence: true\n  scope: [building, verifying]\n",
        );
        assert_eq!(
            resolution.spec_coverage,
            Some(SpecCoverage::Active {
                require_evidence: true,
                scope: vec![SubjectStatus::Building, SubjectStatus::Verifying],
                exclude_lanes: Vec::new(),
                require_cases: Vec::new(),
                require_review: None,
                require_audit: None,
                require_ci_run: None,
                require_proof: None,
                disallow_unowned: false,
                disallow_dangling_references: false,
            })
        );
    }

    /// An omitted `scope` means corpus-wide, not "nothing in scope" —
    /// the opposite reading would make the section silently inert.
    #[test]
    fn an_omitted_scope_means_every_scenario() {
        let (resolution, _dir) = resolve_with("spec_coverage:\n  require_evidence: true\n");
        assert_eq!(
            resolution.spec_coverage,
            Some(SpecCoverage::Active {
                require_evidence: true,
                scope: Vec::new(),
                exclude_lanes: Vec::new(),
                require_cases: Vec::new(),
                require_review: None,
                require_audit: None,
                require_ci_run: None,
                require_proof: None,
                disallow_unowned: false,
                disallow_dangling_references: false,
            })
        );
    }

    /// The frozen-infallible resolver cannot refuse, so a broken
    /// section must POISON rather than vanish. If it resolved to `None`
    /// a typo would be silently identical to never opting in.
    #[test]
    fn an_unknown_scope_status_poisons_the_section_and_names_the_legal_set() {
        let (resolution, _dir) =
            resolve_with("spec_coverage:\n  require_evidence: true\n  scope: [buidling]\n");
        let Some(SpecCoverage::Invalid { detail }) = &resolution.spec_coverage else {
            panic!(
                "expected a poisoned section, got {:?}",
                resolution.spec_coverage
            );
        };
        assert!(
            detail.contains("buidling"),
            "must name the offender: {detail}"
        );
        assert!(resolution.diagnostics.iter().any(|d| matches!(
            d,
            PolicyDiagnostic::InvalidSection {
                section: "spec_coverage",
                ..
            }
        )));
    }

    #[test]
    fn an_invalid_exclude_lane_poisons_the_section() {
        let (resolution, _dir) = resolve_with(
            "spec_coverage:\n  require_evidence: true\n  exclude_lanes: [Not-a-lane]\n",
        );
        let Some(SpecCoverage::Invalid { detail }) = &resolution.spec_coverage else {
            panic!(
                "expected a poisoned section, got {:?}",
                resolution.spec_coverage
            );
        };
        assert!(
            detail.contains("Not-a-lane"),
            "must name the offender: {detail}"
        );
        assert!(
            detail.contains("exclude_lanes"),
            "must name the field: {detail}"
        );
    }

    #[test]
    fn require_cases_resolves_and_a_malformed_case_poisons_the_section() {
        let (resolution, _dir) = resolve_with(
            "spec_coverage:\n  require_evidence: true\n  require_cases: [failure, edge]\n",
        );
        assert_eq!(
            resolution.spec_coverage,
            Some(SpecCoverage::Active {
                require_evidence: true,
                scope: Vec::new(),
                exclude_lanes: Vec::new(),
                require_cases: vec!["failure".to_string(), "edge".to_string()],
                require_review: None,
                require_audit: None,
                require_ci_run: None,
                require_proof: None,
                disallow_unowned: false,
                disallow_dangling_references: false,
            })
        );

        let (resolution, _dir) =
            resolve_with("spec_coverage:\n  require_evidence: true\n  require_cases: [Failure]\n");
        let Some(SpecCoverage::Invalid { detail }) = &resolution.spec_coverage else {
            panic!(
                "expected a poisoned section, got {:?}",
                resolution.spec_coverage
            );
        };
        assert!(
            detail.contains("Failure") && detail.contains("require_cases"),
            "must name the offender and field: {detail}"
        );
    }

    fn require_ci_run_of(contents: &str) -> Option<SpecCoverage> {
        resolve_with(&format!(
            "spec_coverage:\n  require_evidence: true\n{contents}"
        ))
        .0
        .spec_coverage
    }

    /// 0.40: an absent `require_ci_run` is `None`; `{}` is every default (`scope: [shipped]`, no minimum).
    #[test]
    fn require_ci_run_defaults_and_resolves() {
        let Some(SpecCoverage::Active { require_ci_run, .. }) = require_ci_run_of("") else {
            panic!("expected an active section")
        };
        assert_eq!(require_ci_run, None);
        let Some(SpecCoverage::Active { require_ci_run, .. }) =
            require_ci_run_of("  require_ci_run: {}\n")
        else {
            panic!("expected an active section")
        };
        assert_eq!(
            require_ci_run,
            Some(RequireCiRun {
                scope: vec![SubjectStatus::Shipped],
                min_cases: None
            })
        );
        let Some(SpecCoverage::Active { require_ci_run, .. }) =
            require_ci_run_of("  require_ci_run:\n    scope: []\n    min_cases: 120\n")
        else {
            panic!("expected an active section")
        };
        assert_eq!(
            require_ci_run,
            Some(RequireCiRun {
                scope: Vec::new(),
                min_cases: Some(120)
            })
        );
        let rule = RequireCiRun {
            scope: vec![SubjectStatus::Shipped],
            min_cases: None,
        };
        assert!(rule.covers(SubjectStatus::Shipped) && !rule.covers(SubjectStatus::Verifying));
        assert!(
            RequireCiRun {
                scope: Vec::new(),
                min_cases: None
            }
            .covers(SubjectStatus::Building),
            "an empty scope is every status"
        );
    }

    /// 0.40: a malformed `require_ci_run` poisons the whole section, naming the key; it never switches itself off.
    #[test]
    fn a_malformed_require_ci_run_poisons_spec_coverage() {
        for (yaml, detail) in [
            ("  require_ci_run:\n", "`require_ci_run` must be a mapping"),
            (
                "  require_ci_run: yes\n",
                "`require_ci_run` must be a mapping",
            ),
            (
                "  require_ci_run:\n    min_cases: 0\n",
                "`require_ci_run.min_cases` must be an integer of 1 or more, got 0",
            ),
            (
                "  require_ci_run:\n    min_cases: -1\n",
                "`require_ci_run.min_cases` must be an integer of 1 or more, got -1",
            ),
            (
                "  require_ci_run:\n    min_cases: 2.5\n",
                "`require_ci_run.min_cases` must be an integer of 1 or more, got 2.5",
            ),
            (
                "  require_ci_run:\n    min_cases: \"10\"\n",
                "`require_ci_run.min_cases` must be an integer of 1 or more",
            ),
            (
                "  require_ci_run:\n    min_cases:\n",
                "`require_ci_run.min_cases` must be an integer of 1 or more",
            ),
            (
                "  require_ci_run:\n    scope: [done]\n",
                "`done` is not a valid value for `require_ci_run.scope`",
            ),
            ("  require_ci_run:\n    other: 1\n", "unknown field `other`"),
        ] {
            let resolved = require_ci_run_of(yaml);
            let Some(SpecCoverage::Invalid { detail: got }) = &resolved else {
                panic!("{yaml}: expected a poisoned section, got {resolved:?}")
            };
            assert!(got.contains(detail), "{yaml}: {got}");
        }
    }

    fn require_review_of(contents: &str) -> Option<SpecCoverage> {
        resolve_with(&format!(
            "spec_coverage:\n  require_evidence: true\n{contents}"
        ))
        .0
        .spec_coverage
    }

    /// Issue #2, R1: an absent `require_review` resolves to `None`, so a
    /// repo that never wrote it gets exactly the pre-0.12 section.
    #[test]
    fn an_absent_require_review_resolves_to_none() {
        let Some(SpecCoverage::Active { require_review, .. }) = require_review_of("") else {
            panic!("expected an active section")
        };
        assert_eq!(require_review, None);
    }

    /// An empty mapping means every default: `[verifying, shipped]`,
    /// distinct actors, blocking on open blocker findings.
    #[test]
    fn an_empty_require_review_takes_every_default() {
        let Some(SpecCoverage::Active { require_review, .. }) =
            require_review_of("  require_review: {}\n")
        else {
            panic!("expected an active section")
        };
        assert_eq!(
            require_review,
            Some(RequireReview {
                scope: vec![SubjectStatus::Verifying, SubjectStatus::Shipped],
                distinct_actor: true,
                block_on_findings: true
            })
        );
    }

    #[test]
    fn each_require_review_field_resolves_independently() {
        let cases = [
            (
                "  require_review:\n    scope: [shipped]\n",
                RequireReview {
                    scope: vec![SubjectStatus::Shipped],
                    distinct_actor: true,
                    block_on_findings: true,
                },
            ),
            (
                "  require_review:\n    scope: []\n",
                RequireReview {
                    scope: Vec::new(),
                    distinct_actor: true,
                    block_on_findings: true,
                },
            ),
            (
                "  require_review:\n    distinct_actor: false\n",
                RequireReview {
                    scope: RequireReview::DEFAULT_SCOPE.to_vec(),
                    distinct_actor: false,
                    block_on_findings: true,
                },
            ),
            (
                "  require_review:\n    block_on_findings: false\n",
                RequireReview {
                    scope: RequireReview::DEFAULT_SCOPE.to_vec(),
                    distinct_actor: true,
                    block_on_findings: false,
                },
            ),
        ];
        for (yaml, expected) in cases {
            let Some(SpecCoverage::Active { require_review, .. }) = require_review_of(yaml) else {
                panic!("{yaml}: expected an active section")
            };
            assert_eq!(require_review, Some(expected), "{yaml}");
        }
    }

    /// A malformed `require_review` poisons the whole `spec_coverage`
    /// section, exactly as a malformed `require_cases` does: reported
    /// invalid, never silently read as "no review required".
    #[test]
    fn a_malformed_require_review_poisons_the_section() {
        for (yaml, needle) in [
            (
                "  require_review:\n    scope: [done]\n",
                "require_review.scope",
            ),
            (
                "  require_review:\n    distinct_actors: true\n",
                "distinct_actors",
            ),
            (
                "  require_review:\n    block_on_findings: maybe\n",
                "require_review",
            ),
            ("  require_review:\n", "must be a mapping"),
            ("  require_review: true\n", "must be a mapping"),
        ] {
            let (resolution, _dir) =
                resolve_with(&format!("spec_coverage:\n  require_evidence: true\n{yaml}"));
            let Some(SpecCoverage::Invalid { detail }) = &resolution.spec_coverage else {
                panic!(
                    "{yaml}: expected a poisoned section, got {:?}",
                    resolution.spec_coverage
                );
            };
            assert!(
                detail.contains(needle),
                "{yaml}: must name the problem ({needle}): {detail}"
            );
            assert!(resolution.diagnostics.iter().any(|d| matches!(
                d,
                PolicyDiagnostic::InvalidSection {
                    section: "spec_coverage",
                    ..
                }
            )));
        }
    }

    /// Absent and an empty `experimental:` both mean off; `mode` defaults
    /// to off and `strength` to artifact; a typo or bad value poisons the
    /// section rather than silently reading as off — and never touches
    /// any other section.
    #[test]
    fn evidence_binding_defaults_off_and_a_broken_section_is_invalid_not_off() {
        let (resolution, _dir) = resolve_with("spec_coverage:\n  require_evidence: true\n");
        assert_eq!(resolution.evidence_binding, None);
        let (resolution, _dir) = resolve_with("experimental: {}\n");
        assert_eq!(resolution.evidence_binding, None);

        let (resolution, _dir) = resolve_with("experimental:\n  evidence_binding: {}\n");
        assert_eq!(
            resolution.evidence_binding,
            Some(EvidenceBinding::Active {
                mode: BindingMode::Off,
                strength: BindingStrength::Artifact,
                cases: vec![],
                lanes: vec![],
                scope: vec![]
            })
        );

        let (resolution, _dir) =
            resolve_with("experimental:\n  evidence_binding:\n    mode: require\n    strength: report\n    case: [failure]\n    scope: [verifying]\n");
        assert_eq!(
            resolution.evidence_binding,
            Some(EvidenceBinding::Active {
                mode: BindingMode::Require,
                strength: BindingStrength::Report,
                cases: vec!["failure".into()],
                lanes: vec![],
                scope: vec![SubjectStatus::Verifying]
            })
        );

        for broken in [
            "experimental:\n  evidence_binding:\n    mode: enforce\n",
            "experimental:\n  evidence_binding:\n    strength: proven\n",
            "experimental:\n  evidence_binding:\n    mod: warn\n",
            "experimental:\n  evidence_bindings:\n    mode: warn\n",
        ] {
            let (resolution, _dir) = resolve_with(&format!(
                "spec_coverage:\n  require_evidence: true\n{broken}"
            ));
            assert!(
                matches!(
                    resolution.evidence_binding,
                    Some(EvidenceBinding::Invalid { .. })
                ),
                "{broken}: {:?}",
                resolution.evidence_binding
            );
            assert!(
                matches!(resolution.spec_coverage, Some(SpecCoverage::Active { .. })),
                "a broken experimental section must not discard spec_coverage"
            );
        }
    }

    #[test]
    fn a_misspelled_key_poisons_the_section_rather_than_being_ignored() {
        let (resolution, _dir) = resolve_with("spec_coverage:\n  require_evidenc: true\n");
        assert!(
            matches!(resolution.spec_coverage, Some(SpecCoverage::Invalid { .. })),
            "got {:?}",
            resolution.spec_coverage
        );
    }

    /// The reason `RawPolicy::spec_coverage` is an untyped
    /// `serde_yaml::Value`: a typed field would fail the whole-file
    /// deserialize, and `load_raw_policy` degrades that to
    /// `RawPolicy::default()` — silently discarding every OTHER section.
    #[test]
    fn a_broken_spec_coverage_section_does_not_discard_the_rest_of_the_file() {
        let (resolution, _dir) = resolve_with(
            "trust_required:\n  test-run: agent\nspec_coverage:\n  scope: [nonsense]\n",
        );
        assert!(matches!(
            resolution.spec_coverage,
            Some(SpecCoverage::Invalid { .. })
        ));
        assert!(
            resolution.trust_required.contains_key("test-run"),
            "the sibling section must survive: {:?}",
            resolution.trust_required.keys()
        );
    }

    fn unknown_keys(resolution: &PolicyResolution) -> Vec<&str> {
        resolution
            .diagnostics
            .iter()
            .filter_map(|d| match d {
                PolicyDiagnostic::UnknownKey { key } => Some(key.as_str()),
                _ => None,
            })
            .collect()
    }

    /// An unknown top-level key is a diagnostic naming the key and the
    /// known keys; every known key still resolves.
    #[test]
    fn an_unknown_top_level_key_is_diagnosed_and_known_keys_still_resolve() {
        let (resolution, _dir) = resolve_with(
            "trust_required:\n  test-run: agent\nspec_coverag:\n  require_evidence: true\n42: x\n",
        );
        assert_eq!(unknown_keys(&resolution), vec!["spec_coverag", "42"]);
        assert!(!resolution.is_clean());
        assert!(resolution.trust_required.contains_key("test-run"));
        assert_eq!(
            resolution.spec_coverage, None,
            "the misspelled section is not read as spec_coverage"
        );
        let rendered = resolution
            .diagnostics
            .iter()
            .find(|d| matches!(d, PolicyDiagnostic::UnknownKey { .. }))
            .unwrap()
            .to_string();
        assert_eq!(
            rendered,
            "spec_coverag: unknown top-level key (known keys: adapter_capabilities, advisory, allowed_signers, approval, briefs, code_scopes, delegation, experimental, query, reviews, risk_approvals, \
             risk_routing, risk_tiers, schema, spec_coverage, staleness, test_targets, trust_required, trust_sample) — the gate refuses rather than ignoring it"
        );
    }

    #[test]
    fn known_top_level_keys_are_sorted_and_none_is_diagnosed() {
        assert!(KNOWN_TOP_LEVEL_KEYS.windows(2).all(|w| w[0] < w[1]));
        let contents: String = KNOWN_TOP_LEVEL_KEYS
            .iter()
            .map(|key| format!("{key}: {}\n", if *key == "schema" { "1" } else { "{}" }))
            .collect();
        let (resolution, _dir) = resolve_with(&contents);
        assert_eq!(
            unknown_keys(&resolution),
            Vec::<&str>::new(),
            "{:?}",
            resolution.diagnostics
        );
    }

    /// gate.advisory.04: a section that is no advisory is diagnosed, whatever is wrong with it; a well-formed one is read.
    #[test]
    fn gate_advisory_04_a_malformed_section_is_diagnosed_and_never_read_as_absent() {
        for broken in [
            "advisory:\n",
            "advisory: {}\n",
            "advisory: [until]\n",
            "advisory: { until: 2027-01-15 }\n",
            "advisory: { reason: why }\n",
            "advisory: { until: 2027-01-15, reason: why, level: low }\n",
            "advisory: { until: 2027-01-15, reason: \"  \" }\n",
            "advisory: { until: 2027-01-15, reason: \"one\\ntwo\" }\n",
            "advisory: { until: soon, reason: why }\n",
            "advisory: { until: 2027-02-30, reason: why }\n",
            "advisory: { until: \"2027-01-15T10:00:00Z\", reason: why }\n",
            "advisory: { until: 20270115, reason: why }\n",
            "advisory: { until: 2027-01-15, reason: why }\nrisk_routing:\n  low: false\n  low: false\n",
        ] {
            assert!(matches!(advisory_in(broken), Some(Err(_))), "{broken}");
            let (resolution, _dir) = resolve_with(broken);
            assert!(
                resolution.diagnostics.iter().any(|d| matches!(
                    d,
                    PolicyDiagnostic::InvalidSection {
                        section: "advisory",
                        ..
                    }
                )),
                "{broken}: {:?}",
                resolution.diagnostics
            );
        }
        assert_eq!(advisory_in("spec_coverage: {}\n"), None);
        let read = advisory_in("advisory: { until: 2027-01-15, reason: \" record only \" }\n");
        assert_eq!(
            read,
            Some(Ok(Advisory {
                until: NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
                reason: "record only".to_string(),
            }))
        );
    }

    /// Canon's own policy and every conformance fixture policy use only
    /// known keys, so the strict check breaks none of them — except the
    /// case that pins the unknown-key refusal itself.
    #[test]
    fn canon_and_conformance_policies_carry_no_unknown_key() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut repos = vec![root.clone()];
        for case in std::fs::read_dir(root.join("conformance/cases")).unwrap() {
            let case = case.unwrap().path();
            let repo = case.join("repo");
            if case
                .file_name()
                .is_some_and(|name| name != "gate-check-unknown-policy-key")
                && repo.join(POLICY_YAML_RELATIVE_PATH).is_file()
            {
                repos.push(repo);
            }
        }
        assert!(
            repos.len() > 1,
            "conformance fixtures with a policy.yaml must be found"
        );
        for repo in repos {
            let resolution = PolicyResolution::resolve(&repo, &SchemaRegistry::load());
            assert_eq!(
                unknown_keys(&resolution),
                Vec::<&str>::new(),
                "{}",
                repo.display()
            );
        }
    }
}
