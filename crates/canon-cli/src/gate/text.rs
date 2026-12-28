//! The words `canon gate check` prints: each advisory and block of its human output.

use canon_gate::{policy::TestTargetsMode, FailureClass, GateContext, GateReport, FAILURE_CLASSES};

use crate::gate::{GateAdvisory, GateAdvisoryMode};

/// The advisories of the tests behind passing evidence (0.68): `missing_tests`, the named tests that are gone while
/// `test_targets.mode` is `warn` (under `require` they are violations), and `untold_tests`, the records canon cannot
/// look up a test of, which never fail and are never counted as found.
pub(crate) fn test_target_advisories(
    gate_context: &GateContext,
    json: bool,
    ours: &dyn Fn(&str) -> bool,
) -> Vec<GateAdvisory> {
    const LISTED: usize = 20;
    let targets = canon_gate::scenario_lifecycle::test_targets(gate_context);
    let mut advisories = Vec::new();
    let missing: Vec<String> = targets
        .missing
        .iter()
        .filter(|(subject, _)| {
            ours(subject) && gate_context.policy.test_targets == TestTargetsMode::Warn
        })
        .map(|(subject, tests)| {
            let tests: Vec<&str> = tests.iter().map(String::as_str).collect();
            format!("{subject} — {}", tests.join("; "))
        })
        .collect();
    if !missing.is_empty() {
        let message = format!(
            "{} scenario(s) or task(s) rest on a test that is nowhere in the tree (test_targets.mode: warn) — not failing the gate",
            missing.len()
        );
        let mut lines: String = missing
            .iter()
            .take(LISTED)
            .map(|item| format!("  {item}\n"))
            .collect();
        if missing.len() > LISTED {
            lines.push_str(&format!(
                "  … and {} more (`canon gate check --json` lists all)\n",
                missing.len() - LISTED
            ));
        }
        crate::say_raw!(json, "\nadvisory: {message}:\n{lines}");
        advisories.push(GateAdvisory {
            kind: "missing_tests".to_string(),
            message,
            items: missing,
        });
    }
    let untold: Vec<String> = targets
        .untold
        .iter()
        .filter(|subject| ours(subject))
        .cloned()
        .collect();
    if !untold.is_empty() {
        let message = format!(
            "canon could not look up a test of {} scenario(s) or task(s): a report that names no file and is not cargo's, or a test the text of the tree does not settle — not counted as found, not failing the gate",
            untold.len()
        );
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(GateAdvisory {
            kind: "untold_tests".to_string(),
            message,
            items: untold,
        });
    }
    advisories
}

/// The first lines of a check under advisory mode: until when, why and how many warnings; in the mode's last days what blocks
/// after it; then each warning.
pub(crate) fn format_advisory_mode(
    mode: &GateAdvisoryMode,
    warned: &[canon_gate::Violation],
) -> String {
    let mut out = format!(
        "canon gate check: advisory mode is on until {} (UTC) — {}: {} warning(s)\n",
        mode.until, mode.reason, mode.warned
    );
    if let Some(ending) = &mode.ending {
        out.push_str(&format!("{}\n", ending.line()));
    }
    for violation in warned {
        out.push_str(&format!("  warning: {}\n", violation.line()));
    }
    out
}

/// The one-line advisory (0.14 D3) printed when the spec corpus has
/// scenarios but `policy.yaml` has no `spec_coverage` section, so none
/// of them is checked for evidence. Stdout, after the gate result, like
/// every other gate advisory; it never changes the exit code.
pub(crate) fn format_coverage_off_advisory(count: usize) -> String {
    format!(
        "\nadvisory: spec_coverage is off — {count} scenario(s) are not checked for evidence; see {}\n",
        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
    )
}

/// Bound files with no stored blob that the gate verified against the
/// working tree instead (0.14 D4's back-compat path for 0.11–0.13
/// records). Advisories, never violations; prints nothing when every
/// bound file is stored.
pub(crate) fn format_unstored_attachments(unstored: &[canon_gate::UnstoredAttachment]) -> String {
    if unstored.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\nevidence artifacts: {} bound file(s) not in the artifact store — not failing the gate; run `canon artifacts store` to store them{}:\n",
        unstored.len(),
        crate::served::or(" before the working tree changes", "")
    );
    for attachment in unstored {
        out.push_str(&format!(
            "  unstored {}\n",
            crate::served::gate_said(attachment.line())
        ));
    }
    out
}

/// Evidence attested under `canon evidence add --override-reason` while
/// its subject's brief was not approved (0.16 M7). Advisories, never
/// violations; prints nothing when there are none.
pub(crate) fn format_brief_overrides(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = format!("\nbrief overrides: {} evidence record(s) attested before their brief was approved — not failing the gate:\n", lines.len());
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
    out
}
/// `spec_coverage.require_review`'s waived gaps (issue #2): a subject
/// moved under `canon subjects move --override-reason` keeps its gaps
/// visible here, named with the waiver, without failing the gate.
/// Prints nothing when there are none, so a repo without waivers sees
/// no new output.
pub(crate) fn format_review_advisories(advisories: &[canon_gate::ReviewAdvisory]) -> String {
    if advisories.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\nreview waivers: {} advisory(ies) — not failing the gate:\n",
        advisories.len()
    );
    for advisory in advisories {
        out.push_str(&format!(
            "  waived {}\n",
            crate::served::gate_said(advisory.line())
        ));
    }
    out
}

/// Divergent scenarios a reviewer accepted as tracked known gaps
/// (`canon divergences accept`, 0.22 D1): advisories, never violations,
/// listed so an accepted gap is never silent. Prints nothing when empty.
pub(crate) fn format_accepted_divergences(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\naccepted divergences: {} known gap(s) — not failing the gate:\n",
        lines.len()
    );
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
    out
}

/// The experimental evidence-binding block, printed only when the policy
/// turns it on. In `warn` mode the gaps are advisories (listed here and
/// nowhere else); in `require` mode they are already violations above,
/// so only the distribution is printed.
pub(crate) fn format_binding_summary(summary: &canon_gate::BindingSummary) -> String {
    use canon_gate::{BindingMode, BindingStrength};
    let mode = match summary.mode {
        BindingMode::Off => "off",
        BindingMode::Warn => "warn",
        BindingMode::Require => "require",
    };
    let count = |s| summary.counts.get(&s).copied().unwrap_or(0);
    let mut out = format!(
        "\nexperimental evidence binding ({mode}, requires {}): report {}, artifact {}, attested-only {}\n",
        summary.required.as_str(),
        count(BindingStrength::Report),
        count(BindingStrength::Artifact),
        count(BindingStrength::Attested)
    );
    if summary.mode == BindingMode::Warn && !summary.gaps.is_empty() {
        out.push_str(&format!(
            "  {} advisory(ies) — not failing the gate:\n",
            summary.gaps.len()
        ));
        for gap in &summary.gaps {
            out.push_str(&format!(
                "  warn {} — {}\n",
                gap.scenario_id.as_str(),
                gap.detail()
            ));
        }
    }
    out
}

pub(crate) fn format_gate_report(report: &GateReport) -> String {
    if report.is_clean() {
        return "canon gate check: clean (0 violations)\n".to_string();
    }
    let mut out = format!(
        "canon gate check: {} violation(s)\n",
        report.violations.len()
    );
    for class_str in FAILURE_CLASSES {
        let class = FailureClass::from_str_exact(class_str)
            .expect("FAILURE_CLASSES round-trips to FailureClass");
        let lines: Vec<String> = report
            .by_class(class)
            .map(canon_gate::Violation::line)
            .collect();
        if lines.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{class_str} ({}):\n", lines.len()));
        for line in lines {
            out.push_str("  ");
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}
