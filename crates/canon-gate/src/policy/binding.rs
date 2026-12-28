//! The sections that bind evidence to what it verifies: `experimental.evidence_binding` and `test_targets`.

use canon_model::files::policy_yaml::{
    EvidenceBindingSection as RawEvidenceBinding, ExperimentalSection as RawExperimental,
    TestTargetsSection as RawTestTargets,
};
use canon_model::SubjectStatus;

use super::diagnostic::PolicyDiagnostic;
#[cfg(doc)]
use super::spec_coverage::resolve_spec_coverage;
use super::spec_coverage::{is_kebab_slug, subject_status_from_str, SUBJECT_STATUS_NAMES};
#[cfg(doc)]
use super::PolicyResolution;
use super::TestTargetsMode;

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
pub(crate) fn resolve_evidence_binding(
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
pub(crate) fn resolve_test_targets(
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
