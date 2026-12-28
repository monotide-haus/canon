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

pub use canon_model::files::policy_yaml::TestTargetsMode;

mod binding;
mod diagnostic;
mod reviews;
mod risk_tiers;
mod signers;
mod spec_coverage;
mod staleness;
mod value;

pub use binding::{BindingMode, BindingStrength, EvidenceBinding};
pub use diagnostic::PolicyDiagnostic;
pub use reviews::{advisory_in, Advisory, ReviewCap, ReviewsPolicy};
pub use risk_tiers::RiskTierRule;
pub use signers::{allowed_signers_path, AllowedSignersError};
pub(crate) use spec_coverage::{is_kebab_slug, subject_status_from_str, SUBJECT_STATUS_NAMES};
pub use spec_coverage::{
    subject_status_name, AuditRate, ProofMode, RequireAudit, RequireCiRun, RequireProof,
    RequireReview, SpecCoverage,
};
pub use staleness::{StalenessMode, StalenessPolicy};
pub use value::{FromPolicyValue, PolicyField, PolicyResolveError};

use std::collections::BTreeMap;
use std::path::Path;

// The raw (pre-compile) shapes `policy.yaml` is parsed with are canon-model's (0.57): the committed
// `policy-yaml.schema.json` is generated from them. The gate keeps its own words for them.
use canon_model::files::policy_yaml::{
    FlatOrCel as RawField, PolicyYaml as RawPolicy, TrustLevel, KNOWN_TOP_LEVEL_KEYS,
};
use canon_model::RecordKind;
use canon_policy::{bindings_for, compile, BindingSet, SchemaRegistry};
use chrono::{DateTime, Utc};

use crate::lint::options::Predicates;
use crate::lint::{LintPolicy, LintProblem};
use binding::{resolve_evidence_binding, resolve_test_targets};
use reviews::resolve_reviews;
use risk_tiers::resolve_risk_tiers;
use spec_coverage::resolve_spec_coverage;
use staleness::resolve_staleness_mode;

/// `policy.yaml`'s fixed on-disk location relative to a repo root
/// (infra layout doc: `<repo>/.canon/policy.yaml # required-cell
/// derivation (D7 pattern)`) — not per-repo-configurable.
pub const POLICY_YAML_RELATIVE_PATH: &str = canon_model::paths::POLICY_FILE;

// Every top-level `policy.yaml` key some canon reader consumes is
// [`KNOWN_TOP_LEVEL_KEYS`] (canon-model, beside the type the schema is generated from); anything else is a
// [`PolicyDiagnostic::UnknownKey`]. The readers: `RawPolicy` (`schema`, `trust_required`, `trust_sample`, `staleness`,
// `risk_routing`, `risk_tiers`, `spec_coverage`, `experimental`, `reviews`, `advisory`, `test_targets`, `lint`), [`allowed_signers_path`] (`approval`, plus its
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
    /// `test_targets.mode` (0.68): whether a test that evidence names by name only, and that is gone, fails the gate.
    pub test_targets: TestTargetsMode,
    /// `lint:` (0.72): the level and the options of every lint rule, now and as each approval left them. A policy without the
    /// section and with the keys it replaces is read as the section that asks the same.
    pub lint: LintPolicy,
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
        let (raw, document) = load_raw_policy(&policy_path, &mut diagnostics);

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

        let lint = LintPolicy::of(
            repo,
            &document,
            risk_routing.clone(),
            &Predicates::Given(bindings),
        );
        diagnostics.extend(
            lint.problems()
                .iter()
                .cloned()
                .map(
                    |LintProblem { entry, detail }| PolicyDiagnostic::InvalidLint { entry, detail },
                ),
        );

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
            lint,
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

/// The policy at `path` and the same as a plain document, which is `null` where there is none to read.
fn load_raw_policy(
    path: &Path,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> (RawPolicy, serde_yaml::Value) {
    let raw = match canon_store::eio::read_to_string(path) {
        Ok(content) => match serde_yaml::from_str(&content) {
            Ok(raw) => {
                let document = serde_yaml::from_str(&content).unwrap_or_default();
                diagnose_unknown_keys(&document, diagnostics);
                return (raw, document);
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
    };
    (raw, serde_yaml::Value::Null)
}

/// One [`PolicyDiagnostic::UnknownKey`] per top-level key outside
/// [`KNOWN_TOP_LEVEL_KEYS`], in file order. Only called once the file
/// already parsed as a `RawPolicy`, so a non-mapping document never
/// reaches here with keys to report.
fn diagnose_unknown_keys(document: &serde_yaml::Value, diagnostics: &mut Vec<PolicyDiagnostic>) {
    let serde_yaml::Value::Mapping(entries) = document else {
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
mod tests;
