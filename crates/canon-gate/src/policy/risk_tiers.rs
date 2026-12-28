//! The `risk_tiers` section.

use std::collections::BTreeMap;

use canon_model::files::policy_yaml::RiskTierSection as RawRiskTierRule;

use super::diagnostic::PolicyDiagnostic;
use super::spec_coverage::is_kebab_slug;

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
pub(crate) fn resolve_risk_tiers(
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
