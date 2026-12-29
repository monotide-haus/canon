//! The `staleness` section: its mode and its fields.

use std::collections::BTreeMap;

use super::diagnostic::PolicyDiagnostic;
use super::value::PolicyField;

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

impl StalenessPolicy {
    /// Whether the same evidence can be stale later with no record and no commit in between.
    pub fn reads_the_time(&self) -> bool {
        self.max_commits_behind.reads_the_time() || self.surface_scoped.reads_the_time()
    }
}

/// The keys `staleness:` takes, for the refusal of an unknown one.
const STALENESS_KEYS: &[&str] = &["max_commits_behind", "mode", "surface_scoped"];

/// Parse `staleness.mode`. An absent mode is `require` (the check has been on for every repo since it shipped); a
/// wrong value or an unknown key is recorded as a [`PolicyDiagnostic::InvalidSection`] and the check stays on, so a
/// typo fails closed ([`crate::staleness::StalenessCheck`] turns the diagnostic into a violation).
pub(crate) fn resolve_staleness_mode(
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
