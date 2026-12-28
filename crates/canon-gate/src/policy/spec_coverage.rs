//! The `spec_coverage` section and what it requires of a scenario.

use canon_model::files::policy_yaml::{
    RequireAuditSection as RawRequireAudit, RequireCiRunSection as RawRequireCiRun,
    RequireProofSection as RawRequireProof, RequireReviewSection as RawRequireReview,
    SpecCoverageSection as RawSpecCoverage,
};
use canon_model::SubjectStatus;

use super::diagnostic::PolicyDiagnostic;
#[cfg(doc)]
use super::PolicyResolution;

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
pub(crate) fn resolve_spec_coverage(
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

/// Validate a lane/case slug's shape before policy resolution accepts it.
pub(crate) fn is_kebab_slug(s: &str) -> bool {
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
pub(crate) const SUBJECT_STATUS_NAMES: [&str; 6] = [
    "proposed",
    "specced",
    "building",
    "verifying",
    "shipped",
    "retired",
];

pub(crate) fn subject_status_from_str(s: &str) -> Option<SubjectStatus> {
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
