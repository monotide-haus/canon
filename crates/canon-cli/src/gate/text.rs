//! The words `canon gate check` prints: each advisory and block of its human output.

use std::collections::BTreeMap;

use canon_gate::lint::{Level, LintPolicy, RuleId};
use canon_gate::{FAILURE_CLASSES, FailureClass, GateContext, GateReport, Violation};

use crate::gate::report::{GateLowered, GatePassedOver};
use crate::gate::{GateAdvisory, GateAdvisoryMode};

/// The lint rules an advisory of its own tells of at `warn`, each finding by its line.
const TOLD_APART: [RuleId; 4] = [
    RuleId::EVIDENCE_STALE,
    RuleId::TEST_MISSING,
    RuleId::PROOF_LEVEL,
    RuleId::EVIDENCE_BINDING,
];

/// What the rules below `error` say in the text of a check: each warning no advisory tells by its line, and how many each
/// rule at `info` has. One at `hint` is in `--json` alone. A check of a pull request (`is_scoped`) has no block about bindings.
pub(crate) fn format_lint_told(told: &[Violation], is_scoped: bool) -> String {
    let mut out = String::new();
    let is_told_apart = |rule: RuleId| {
        TOLD_APART.contains(&rule) && !(is_scoped && rule == RuleId::EVIDENCE_BINDING)
    };
    let warned: Vec<&Violation> = told
        .iter()
        .filter(|violation| violation.level() == Some(Level::Warn))
        .filter(|violation| !violation.rule().is_some_and(is_told_apart))
        .collect();
    if !warned.is_empty() {
        out.push_str(&format!(
            "\nlint: {} warning(s) — not failing the gate:\n",
            warned.len()
        ));
        for violation in warned {
            let rule = violation.rule().map_or_default(|rule| format!(" [{rule}]"));
            out.push_str(&format!("  warning{rule}: {}\n", violation.line()));
        }
    }
    let mut informed: BTreeMap<RuleId, usize> = BTreeMap::new();
    for (rule, level) in told.iter().filter_map(|v| v.rule().zip(v.level())) {
        if level == Level::Info {
            *informed.entry(rule).or_insert(0) += 1;
        }
    }
    if !informed.is_empty() {
        let counts: Vec<String> = informed
            .iter()
            .map(|(rule, count)| format!("{rule} {count}"))
            .collect();
        out.push_str(&format!("\nlint info: {}\n", counts.join(", ")));
    }
    out
}

/// The line of the earlier records the rules judged by what was approved when they were written.
pub(crate) fn format_passed_over(passed_over: &[GatePassedOver]) -> String {
    if passed_over.is_empty() {
        return String::new();
    }
    let counts: Vec<String> = passed_over
        .iter()
        .map(|passed| format!("{} {}", passed.rule, passed.count))
        .collect();
    format!(
        "\nearlier records judged by the policy of their time: {}\n",
        counts.join(", ")
    )
}

pub(crate) fn lowered(lint: &LintPolicy) -> Vec<GateLowered> {
    lint.lowered()
        .into_iter()
        .map(|(rule, level)| GateLowered {
            rule: rule.as_str(),
            level,
        })
        .collect()
}

/// `lowered: evidence-missing off, prose.sentence-length info`.
pub(crate) fn format_lowered(lowered: &[GateLowered]) -> String {
    if lowered.is_empty() {
        return String::new();
    }
    let rules: Vec<String> = lowered
        .iter()
        .map(|rule| format!("{} {}", rule.rule, rule.level))
        .collect();
    format!("\nlowered: {}\n", rules.join(", "))
}

/// The advisories of the tests behind passing evidence (0.68): `missing_tests`, the named tests that are gone while
/// `test-missing` is at `warn` (at `error` they are violations), and `untold_tests`, the records canon cannot
/// look up a test of, which never fail and are never counted as found.
pub(crate) fn test_target_advisories(
    gate_context: &GateContext,
    json: bool,
    ours: &dyn Fn(&str) -> bool,
) -> Vec<GateAdvisory> {
    const LISTED: usize = 20;
    let lint = &gate_context.policy.lint;
    let mut advisories = Vec::new();
    let mut warned: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (subject, test, level) in canon_gate::scenario_lifecycle::missing_tests(gate_context) {
        if level == Level::Warn && ours(subject) {
            warned.entry(subject).or_default().push(test);
        }
    }
    let missing: Vec<String> = warned
        .iter()
        .map(|(subject, tests)| format!("{subject} — {}", tests.join("; ")))
        .collect();
    if !missing.is_empty() {
        let message = format!(
            "{} scenario(s) or task(s) rest on a test that is nowhere in the tree ({}) — not failing the gate",
            missing.len(),
            format_args!("{}: warn", RuleId::TEST_MISSING)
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
    if lint.now(RuleId::TEST_MISSING).level == Level::Off {
        return advisories;
    }
    let untold: Vec<String> = canon_gate::scenario_lifecycle::test_targets(gate_context)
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
/// scenarios but `policy.yaml` writes no rule about their evidence, so
/// none of them is checked for it. Stdout, after the gate result, like
/// every other gate advisory; it never changes the exit code.
pub(crate) fn format_coverage_off_advisory(count: usize) -> String {
    format!(
        "\nadvisory: no lint rule asks for evidence — {count} scenario(s) are not checked for it; see {}\n",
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
    let mut out = format!(
        "\nbrief overrides: {} evidence record(s) attested before their brief was approved — not failing the gate:\n",
        lines.len()
    );
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
    out
}
/// The waived gaps of the review rules (issue #2): a subject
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

/// The gaps of `evidence-binding` it warns of.
pub(crate) fn warned_gaps(summary: &canon_gate::BindingSummary) -> Vec<&canon_gate::BindingGap> {
    summary
        .gaps
        .iter()
        .filter(|gap| gap.level == Level::Warn)
        .collect()
}

/// The evidence-binding block, printed only when the policy
/// turns it on. The gaps at `warn` are listed here; those at `error` are
/// already violations above, and those below `warn` are counted elsewhere,
/// so only the distribution is printed.
pub(crate) fn format_binding_summary(summary: &canon_gate::BindingSummary) -> String {
    use canon_gate::BindingStrength;
    let mode = match summary.level {
        Level::Error => "require",
        level => level.as_str(),
    };
    let count = |s| summary.counts.get(&s).copied().unwrap_or(0);
    let mut out = format!(
        "\nexperimental evidence binding ({mode}, requires {}): report {}, artifact {}, attested-only {}\n",
        summary.required.as_str(),
        count(BindingStrength::Report),
        count(BindingStrength::Artifact),
        count(BindingStrength::Attested)
    );
    let warned = warned_gaps(summary);
    if !warned.is_empty() {
        out.push_str(&format!(
            "  {} advisory(ies) — not failing the gate:\n",
            warned.len()
        ));
        for gap in warned {
            out.push_str(&format!(
                "  warn {} — {}\n",
                gap.scenario_id.as_str(),
                gap.detail()
            ));
        }
    }
    out
}

/// Top-of-report summary of unreviewed formal property removals and added assumptions.
/// Prints nothing when both lists are empty.
pub(crate) fn format_formal_changes(changes: &canon_gate::FormalChanges) -> String {
    if changes.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    if !changes.removed_properties.is_empty() {
        out.push_str(&format!(
            "removed_properties ({}):\n",
            changes.removed_properties.len()
        ));
        for item in &changes.removed_properties {
            let role = item.role.as_deref().map_or_default(|r| format!(" ({r})"));
            out.push_str(&format!(
                "  {}{role}: {}#{}\n",
                item.subject, item.model_path, item.property
            ));
        }
    }
    if !changes.added_assumptions.is_empty() {
        out.push_str(&format!(
            "added_assumptions ({}):\n",
            changes.added_assumptions.len()
        ));
        for item in &changes.added_assumptions {
            let role = item.role.as_deref().map_or_default(|r| format!(" ({r})"));
            out.push_str(&format!(
                "  {}{role}: {}#{} +{}\n",
                item.subject, item.model_path, item.property, item.assumption
            ));
        }
    }
    out.push('\n');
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
