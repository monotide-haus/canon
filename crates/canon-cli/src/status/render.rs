//! The human form of the status report.

use std::fmt::Write as _;

use canon_gate::policy::subject_status_name;
use canon_model::SubjectStatus;

use crate::context::SpecCoverageSurface;
use crate::status::report::{StatusReport, StepActor, SubjectSummary};
use crate::status::steps::{awaits_brief, reopen_command};
use crate::status::{DISPLAY_ORDER, NEXT_LIMIT};

/// The human form (module doc).
pub fn render(report: &StatusReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "canon {}", report.canon_version);
    match (&report.policy.present, &report.policy.spec_coverage) {
        (false, _) => {
            let _ = writeln!(out, "policy: absent");
        }
        (true, None) => match &report.policy.lint {
            Some(rules) => {
                let _ = writeln!(out, "policy: .canon/policy.yaml");
                for rule in rules {
                    let _ = writeln!(out, "  {rule}");
                }
            }
            None => {
                let _ = writeln!(out, "policy: .canon/policy.yaml (no spec_coverage section)");
            }
        },
        (true, Some(SpecCoverageSurface::Invalid { invalid })) => {
            let _ = writeln!(
                out,
                "policy: .canon/policy.yaml (spec_coverage INVALID — {invalid})"
            );
        }
        (
            true,
            Some(SpecCoverageSurface::Active {
                require_evidence,
                scope,
                exclude_lanes,
                require_cases,
                require_review,
                require_audit,
                require_ci_run,
                require_proof,
            }),
        ) => {
            let _ = writeln!(out, "policy: .canon/policy.yaml");
            let mut coverage = format!(
                "require_evidence={require_evidence} scope={}",
                list_or(scope, "<every scenario>")
            );
            if !exclude_lanes.is_empty() {
                let _ = write!(coverage, " exclude_lanes={}", exclude_lanes.join(", "));
            }
            let _ = writeln!(out, "  spec_coverage: {coverage}");
            let _ = writeln!(out, "  require_cases: {}", list_or(require_cases, "<none>"));
            let _ = match require_review {
                Some(rr) => writeln!(
                    out,
                    "  require_review: scope={} distinct_actor={} block_on_findings={}",
                    list_or(&rr.scope, "<every scenario>"),
                    rr.distinct_actor,
                    rr.block_on_findings
                ),
                None => writeln!(out, "  require_review: <absent>"),
            };
            if let Some(ra) = require_audit {
                let _ = writeln!(
                    out,
                    "  require_audit: {}",
                    crate::context::require_audit_line(ra)
                );
            }
            if let Some(rc) = require_ci_run {
                let _ = writeln!(
                    out,
                    "  require_ci_run: {}",
                    crate::context::require_ci_run_line(rc)
                );
            }
            if let Some(rp) = require_proof {
                let _ = writeln!(
                    out,
                    "  require_proof: {}",
                    crate::context::require_proof_line(rp)
                );
            }
        }
    }
    if let Some(level) = report.policy.level {
        match crate::policy_level::raise_hint(level) {
            Some(hint) => {
                let how = crate::served::within(canon_model::paths::POLICY_FILE);
                let _ = writeln!(out, "  level: {level} — {hint}{how}");
            }
            None => {
                let _ = writeln!(out, "  level: {level}");
            }
        }
    }
    if let Some(mode) = &report.advisory_mode {
        let _ = writeln!(out, "{}", mode.line());
        if let Some(ending) = &mode.ending {
            let _ = writeln!(out, "  {}", ending.line());
            for item in &ending.items {
                let _ = writeln!(out, "    {item}");
            }
        }
    }
    for warning in &report.warnings {
        let _ = writeln!(out, "warning: {warning}");
    }

    let _ = writeln!(out);
    if let Some(kinds) = report
        .dangling_references
        .as_ref()
        .and_then(crate::references::DanglingSummary::describe)
    {
        let count = report
            .dangling_references
            .as_ref()
            .map_or(0, |summary| summary.count);
        let _ = writeln!(
            out,
            "dangling references: {count} point at a source nothing committed holds ({kinds})"
        );
    }
    if let Some(settled) = report
        .dangling_references
        .as_ref()
        .and_then(|summary| summary.settled.as_ref())
    {
        let _ = writeln!(
            out,
            "settled references: {} to a lost source, settled with a reason ({})",
            settled.count,
            settled.describe()
        );
    }
    if let Some(retired) = report
        .dangling_references
        .as_ref()
        .and_then(|summary| summary.retired.as_ref())
        .and_then(|r| r.describe().map(|desc| (r.count, desc)))
    {
        let _ = writeln!(
            out,
            "retired scenario references: {} ({})",
            retired.0, retired.1
        );
    }
    let _ = writeln!(out, "subjects ({}):", report.subjects.len());
    for status in DISPLAY_ORDER {
        let name = subject_status_name(status);
        let group: Vec<&SubjectSummary> = report
            .subjects
            .iter()
            .filter(|s| s.status == name)
            .collect();
        if group.is_empty() {
            continue;
        }
        let _ = writeln!(out, "  {name} ({}):", group.len());
        for s in group {
            let mut line = format!("{} scenarios", s.scenarios);
            if s.excluded > 0 {
                let _ = write!(line, " (+{} excluded by lane)", s.excluded);
            }
            let _ = write!(line, ", {} evidenced", s.evidenced);
            if s.validated > 0 {
                let _ = write!(line, ", {} validated", s.validated);
            }
            if s.divergent > 0 {
                let _ = write!(line, ", {} divergent", s.divergent);
            }
            let _ = write!(line, ", {} reviewed", s.reviewed);
            if s.review_due && s.reviewed < s.scenarios {
                let _ = write!(line, " ({} due)", s.scenarios - s.reviewed);
            }
            if s.stale_reviews > 0 {
                let _ = write!(line, ", {} stale review(s)", s.stale_reviews);
            }
            if s.unsigned_reviews > 0 {
                let _ = write!(line, ", {} unsigned review(s)", s.unsigned_reviews);
            }
            let _ = write!(line, ", {} open blockers", s.open_blockers);
            if s.live_proof_waiting > 0 {
                let _ = write!(
                    line,
                    ", {} @proof:live waiting for live evidence",
                    s.live_proof_waiting
                );
            }
            let _ = writeln!(out, "    {}: {line}", s.id);
            for gap in &s.missing_cases {
                let _ = writeln!(out, "      missing @case:{} on {}", gap.case, gap.surface);
            }
            for line in &s.accepted_divergences {
                let _ = writeln!(out, "      advisory: {line}");
            }
            let many = s.briefs.len() > 1;
            for brief in &s.briefs {
                let of = match (many, brief.change.as_deref()) {
                    (true, Some(change)) => format!(
                        " [{change}{}]",
                        brief
                            .reason
                            .map_or(String::new(), |reason| format!(", {}", reason_word(reason)))
                    ),
                    _ => String::new(),
                };
                let _ = match (&brief.approval, &brief.brief, &brief.change) {
                    (Some(_), Some(_), _) if brief.changed => writeln!(out, "      brief{of}: not approved ({}); {}", brief.unanswered(), brief.record()),
                    (Some(approval), Some(path), _) if brief.legacy_approval => writeln!(
                        out,
                        "      brief{of}: approved in {path} — {approval}\n      advisory: that approval has no digest, so it does not follow the brief's text; to bind it, {}",
                        brief.record_digest_hint()
                    ),
                    (Some(approval), Some(path), _) if brief.carried => writeln!(out, "      brief{of}: approved in {path} — {approval}\n      advisory: {}", brief.holds()),
                    (Some(approval), Some(path), _) => writeln!(out, "      brief{of}: approved in {path} — {approval}"),
                    (None, Some(_), _) => writeln!(out, "      brief{of}: not approved ({})", brief.unanswered()),
                    (_, None, Some(change)) => writeln!(out, "      brief{of}: not approved (change `{change}` has no brief; advisory, nothing to approve yet)"),
                    _ => writeln!(out, "      brief{of}: not approved (no adopted change; advisory, nothing to approve yet)"),
                };
                if let (Some(held), Some(change)) = (brief.held_scenarios, brief.change.as_deref())
                {
                    let _ = writeln!(out, "      brief{of}: {held} scenario(s) held; `canon evidence add-all` skips them until `canon briefs approve {change}`{} answers it", crate::served::or(" (or `canon migrate` for a 0.30 brief)", ""));
                }
                for line in brief
                    .workflow
                    .iter()
                    .flat_map(crate::workflow::commands::WorkflowSummary::lines)
                {
                    let _ = writeln!(out, "      workflow{of}: {line}");
                }
                if brief.tree_unchanged {
                    // The review is named only when the gate asks for it: no current review of this code is on record.
                    let asked = s
                        .chore_reviews
                        .iter()
                        .any(|(change, _)| Some(change.as_str()) == brief.change.as_deref());
                    let _ = writeln!(out, "      chore{of}: the code tree is the one it was approved on, so it asks for no evidence{}", if asked { "; its change-level review is still asked" } else { "" });
                }
                if let Some(exempt) = &brief.scope_exempt {
                    let keys = exempt
                        .keys
                        .iter()
                        .map(|k| format!("`{k}`"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let _ = writeln!(out, "      chore{of}: {} scenario(s) need no new evidence by code scope ({keys}): no path in their scope changed since their evidence", exempt.scenarios);
                }
            }
            if !s.pending_drafts.is_empty() {
                let names = s
                    .pending_drafts
                    .iter()
                    .map(|d| format!("`{d}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let verb = if s.pending_drafts.len() == 1 {
                    "is a pending draft"
                } else {
                    "are pending drafts"
                };
                let _ = writeln!(out, "      {names} {verb}: not yet part of the subject's scope (never approved, not a chore, no scenario tagged `@flow:<change>.*`); reopen, evidence and ship do not read {}", if s.pending_drafts.len() == 1 { "it" } else { "them" });
            }
            for closed in &s.set_aside_changes {
                let refs = if closed.refs.is_empty() {
                    String::new()
                } else {
                    format!(" (refs: {})", closed.refs.join(", "))
                };
                let _ = writeln!(
                    out,
                    "      `{}` is {} by {} at {}: {}{refs}; no check asks for it",
                    closed.change, closed.state, closed.approver, closed.at, closed.reason
                );
                if closed.state == "deferred" {
                    let _ = writeln!(out, "      bring it back with `canon changes reopen {} --reason \"<why>\" --approver <name>` (a human decides; the brief then needs a new approval)", closed.change);
                }
            }
            for replaced in &s.replaced_changes {
                let change = &replaced.change;
                for one in &replaced.replaced_by {
                    let _ = writeln!(
                        out,
                        "      `{change}` is replaced by `{}`, recorded by {}: {}",
                        one.change, one.actor, one.reason
                    );
                }
                for one in &replaced.replaces {
                    let _ = writeln!(
                        out,
                        "      `{change}` replaces `{}`, recorded by {}: {}",
                        one.change, one.actor, one.reason
                    );
                }
                if let Some(command) = &replaced.drop_command {
                    let _ = writeln!(out, "      no verdict moved; giving `{change}` up is a person's decision: `{command}`");
                }
            }
            if !s.set_aside_scenarios.is_empty() {
                let names = s
                    .set_aside_scenarios
                    .iter()
                    .map(|x| format!("`{}`", x.scenario))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "      {} scenario(s) set aside, made only by closed changes: {names}",
                    s.set_aside_scenarios.len()
                );
            }
            for brief in &s.briefs {
                if let Some(counts) = brief.findings {
                    let of = match (many, brief.change.as_deref()) {
                        (true, Some(change)) => format!(" [{change}]"),
                        _ => String::new(),
                    };
                    let _ = writeln!(out, "      brief check{of}: {} blocker(s), {} advisory(ies); `canon briefs get` names the next step", counts.blockers, counts.advisories);
                }
            }
            for step in &s.flow {
                let _ = writeln!(
                    out,
                    "      flow {}{}",
                    step.id,
                    if step.gaps.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", step.gaps.join(", "))
                    }
                );
                for scenario in &step.scenarios {
                    let _ = writeln!(
                        out,
                        "        {} \"{}\"{} — evidence: {}, review: {}",
                        scenario.id,
                        scenario.title,
                        if scenario.failure { " [failure]" } else { "" },
                        if scenario.evidenced { "yes" } else { "none" },
                        scenario.review
                    );
                }
            }
            if !s.red.is_empty() {
                if status != SubjectStatus::Shipped {
                    let _ = writeln!(out, "      gate: red — {}; record the whole suite from CI (`canon evidence add-all --from-ci`, see the canon-gate skill)", s.red.join(", "));
                } else if awaits_brief(s) {
                    let _ = writeln!(out, "      gate: red — {}; reopening is refused until the brief above is approved (answer it, or remove its `@flow:` tags{}, after which `canon subjects unadopt` can take the change back)", s.red.join(", "), crate::served::within(".canon/specs"));
                } else if !s.reopens {
                    let _ = writeln!(
                        out,
                        "      gate: red — {}; a brief review clears it (see `next:`)",
                        s.red.join(", ")
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "      gate: red — {}; reopen with `{}`",
                        s.red.join(", "),
                        reopen_command(&s.id)
                    );
                }
            }
            out.push_str(&crate::stale_list::text(&s.stale_evidence, "      "));
        }
    }

    let _ = writeln!(out);
    if report.unowned.is_empty() {
        let _ = writeln!(out, "unowned: none");
    } else {
        let shown = report
            .unowned
            .iter()
            .take(NEXT_LIMIT)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = report.unowned.len().saturating_sub(NEXT_LIMIT);
        let _ = writeln!(
            out,
            "unowned ({}, no @subject): {shown}{}",
            report.unowned.len(),
            if more > 0 {
                format!(", … {more} more")
            } else {
                String::new()
            }
        );
    }

    if let Some(audits) = &report.audits {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "audits: {} sampled, {} confirmed, {} owed, {} refuted",
            audits.sampled,
            audits.confirmed,
            audits.owed.len() + audits.warned,
            audits.refuted.len()
        );
        for entry in audits.owed.iter().chain(&audits.refuted) {
            let evaluator = entry
                .evaluator
                .as_ref()
                .map_or_default(|e| format!(" by {e}"));
            let label = if entry.state == "refuted" {
                "false-success"
            } else {
                "owes an audit"
            };
            let _ = writeln!(
                out,
                "  {label}: {} ({}{evaluator})",
                entry.scenario, entry.state
            );
        }
    }
    if let Some(lint) = &report.lint {
        let _ = writeln!(out);
        if !lint.violations.is_empty() {
            let _ = writeln!(
                out,
                "lint: `canon gate check` fails on {} violation(s)",
                lint.violations.len()
            );
            for line in &lint.violations {
                let _ = writeln!(out, "  {}: {} — {}", line.rule, line.subject, line.message);
            }
        }
        if !lint.warned.is_empty() {
            let counts: Vec<String> = lint
                .warned
                .iter()
                .map(|(rule, count)| format!("{rule} {count}"))
                .collect();
            let _ = writeln!(out, "lint warnings: {}", counts.join(", "));
        }
    }
    let _ = writeln!(out);
    if report.next.is_empty() {
        if report
            .waiting_on
            .as_ref()
            .is_some_and(|waiting| !waiting.is_empty())
        {
            let _ = writeln!(out, "next: nothing for your role right now");
        } else {
            let _ = writeln!(out, "next: nothing — every subject is shipped or retired and every scenario has a subject");
        }
    } else {
        let _ = writeln!(out, "next:");
        for step in &report.next {
            let _ = writeln!(out, "  # {}", step.why);
            let _ = match step.actor {
                StepActor::Agent => writeln!(out, "  {}", step.command),
                StepActor::Human => writeln!(out, "  human: {}", step.command),
            };
        }
        if report.next_omitted > 0 {
            let _ = writeln!(out, "  … {} more once these are done", report.next_omitted);
        }
    }
    for (role, count) in report.waiting_on.iter().flatten() {
        let _ = writeln!(out, "waiting on {role}: {count}");
    }
    out
}

/// How a [`crate::brief::Reason`] reads in the human form.
fn reason_word(reason: crate::brief::Reason) -> &'static str {
    match reason {
        crate::brief::Reason::Tagged => "tagged",
        crate::brief::Reason::Approved => "approved",
        crate::brief::Reason::Chore => "chore",
    }
}

fn list_or(values: &[String], empty: &str) -> String {
    if values.is_empty() {
        empty.to_string()
    } else {
        values.join(", ")
    }
}

/// The review next step's breakdown of stale and unsigned gaps, empty
/// when there are none.
pub(crate) fn review_breakdown(summary: &SubjectSummary) -> String {
    let mut parts = Vec::new();
    if summary.stale_reviews > 0 {
        parts.push(format!(
            "{} with a stale review (spec or evidence changed since it was reviewed)",
            summary.stale_reviews
        ));
    }
    if summary.unsigned_reviews > 0 {
        parts.push(format!(
            "{} with only indeterminate or unavailable reviews",
            summary.unsigned_reviews
        ));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join("; "))
    }
}
