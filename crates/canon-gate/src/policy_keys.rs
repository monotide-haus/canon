//! `policy-keys`: an unknown top-level `policy.yaml` key fails the gate, and so do a malformed `advisory:` section (0.62) and each
//! wrong entry of `lint:` and the keys it replaced (0.73).
//!
//! `PolicyResolution::resolve` records each key outside
//! [`KNOWN_TOP_LEVEL_KEYS`] as a [`PolicyDiagnostic::UnknownKey`] and
//! keeps resolving every known key. This check is that diagnostic's
//! owning check, the same pattern
//! `risk_tiers` uses for a present-but-invalid section: an
//! `uncovered-cell` violation naming the key, so a typo like
//! `risk_tier:` never reads as "not opted in".

use crate::context::{GateCheck, GateContext};
use crate::failure_class::{FailureClass, Violation};
use canon_model::files::policy_yaml::KNOWN_TOP_LEVEL_KEYS;

use crate::policy::PolicyDiagnostic;

/// One `uncovered-cell` violation per unknown top-level key, in file order.
#[derive(Debug)]
pub struct PolicyKeysCheck;

impl GateCheck for PolicyKeysCheck {
    fn name(&self) -> &'static str {
        "policy-keys"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        ctx.policy
            .diagnostics
            .iter()
            .filter_map(|diagnostic| match diagnostic {
                PolicyDiagnostic::UnknownKey { key } => Some(Violation::new(
                    FailureClass::UncoveredCell,
                    key.clone(),
                    format!(
                        "`{key}` is not a known top-level policy.yaml key (known keys: {}); fix it or remove it — an unknown key is never silently ignored",
                        KNOWN_TOP_LEVEL_KEYS.join(", ")
                    ),
                )),
                // A malformed switch is never softened by the mode it would switch on.
                PolicyDiagnostic::InvalidSection {
                    section: "advisory",
                    detail,
                } => Some(Violation::new(
                    FailureClass::UncoveredCell,
                    "advisory",
                    format!("`advisory` is present but invalid ({detail}); fix it or remove it — a broken section never switches advisory mode on"),
                )),
                PolicyDiagnostic::InvalidSection {
                    section: "hotfix",
                    detail,
                } => Some(Violation::new(
                    FailureClass::UncoveredCell,
                    "hotfix",
                    format!("`hotfix` is present but invalid ({detail}); set `hotfix.max_pir_days` to an integer between 1 and 7 or remove the section"),
                )),
                // Neither is a wrong level softened by a level.
                PolicyDiagnostic::InvalidLint(problem) => Some(Violation::new(
                    FailureClass::UncoveredCell,
                    problem.entry.clone(),
                    if problem.is_old_key() {
                        problem.detail.clone()
                    } else {
                        format!("{}; fix it or remove it — with a wrong entry nobody can tell what the policy asks", problem.detail)
                    },
                )),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use canon_policy::SchemaRegistry;
    use tempfile::TempDir;

    use super::*;
    use crate::context::GateCtx;

    fn run_with(policy: &str) -> Vec<Violation> {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        std::fs::write(dir.path().join(".canon/policy.yaml"), policy).unwrap();
        let now = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let ctx = GateContext::load(
            GateCtx::from_fixture(dir.path()),
            &SchemaRegistry::load(),
            now,
        )
        .unwrap();
        PolicyKeysCheck.run(&ctx)
    }

    #[test]
    fn an_unknown_top_level_key_is_an_uncovered_cell_naming_it_and_the_known_keys() {
        let violations = run_with("trust_required:\n  test-run: agent\nrisk_tier:\n  high: {}\n");
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(violations[0].class, FailureClass::UncoveredCell);
        assert_eq!(violations[0].subject, "risk_tier");
        assert!(
            violations[0]
                .detail
                .contains(&KNOWN_TOP_LEVEL_KEYS.join(", ")),
            "{}",
            violations[0].detail
        );
    }

    #[test]
    fn every_known_key_passes() {
        let policy: String = KNOWN_TOP_LEVEL_KEYS
            .iter()
            .map(|key| format!("{key}: {{}}\n"))
            .collect();
        // `schema` is a number, not a mapping, and an empty `advisory` is malformed.
        let policy = policy
            .replace("schema: {}", "schema: 1")
            .replace(
                "advisory: {}",
                "advisory: { until: 2026-01-15, reason: why }",
            )
            .replace("hotfix: {}", "hotfix: { max_pir_days: 7 }");
        assert_eq!(run_with(&policy), Vec::new());
    }

    #[test]
    fn a_wrong_lint_entry_is_one_violation_that_no_level_reaches() {
        let violations = run_with(
            "lint: { rules: { ci-run: loud, audit-missing: error, task-evidence: warn } }\n",
        );
        let subjects: Vec<&str> = violations.iter().map(|v| v.subject.as_str()).collect();
        assert_eq!(
            subjects,
            ["lint.rules.audit-missing.options.rate", "lint.rules.ci-run"]
        );
        assert!(violations.iter().all(|v| !v.is_lint()));
    }

    /// migrate.lint.02: an old key is one violation that names it and the way out, whatever stands in it or beside it.
    #[test]
    fn migrate_lint_02_old_keys_are_one_violation_and_nothing_of_them_is_read() {
        let section = "lint: { rules: { ci-run: loud, evidence-missing: { level: error, options: { scope: all } } } }\n";
        for (policy, subject) in [
            ("reviews: { max_rounds: 0 }\n", "reviews"),
            ("staleness: { mode: loud }\n", "staleness"),
            ("test_targets: null\n", "test_targets"),
            (
                "spec_coverage: { require_evidenc: true }\n",
                "spec_coverage",
            ),
            ("experimental: {}\n", "experimental"),
            (
                &format!("{section}reviews: {{ max_rounds: 3 }}\n"),
                "reviews",
            ),
            ("staleness: {}\nreviews: {}\n", "reviews, staleness"),
        ] {
            let violations = run_with(policy);
            assert_eq!(violations.len(), 1, "{policy}: {violations:?}");
            assert_eq!(violations[0].subject, subject);
            assert!(violations[0].detail.contains("`canon migrate`"));
            assert!(!violations[0].is_lint());
        }
    }

    #[test]
    fn gate_advisory_04_a_malformed_advisory_section_fails_the_gate_and_is_not_process() {
        let violations = run_with("advisory: { until: 2026-01-15 }\n");
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(violations[0].subject, "advisory");
        assert!(!violations[0].is_lint());
    }
}
