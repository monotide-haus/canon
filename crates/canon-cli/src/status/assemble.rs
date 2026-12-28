//! Closing the report: its warnings, replaced changes, dangling references and audits.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::spec_coverage::latest_subjects;
use canon_gate::staleness::StaleCell;
use canon_gate::{audit, GateContext, PolicyDiagnostic, PolicyResolution};
use canon_model::{AuditResult, ChangeId, RecordKind, Subject};

use crate::context::spec_coverage_surface;
use crate::json_out::Warning;
use crate::status::report::{
    AuditEntry, AuditSummary, NextStep, PolicyStatus, ReplacedChange, StatusReport, SubjectSummary,
};
use crate::status::{policy_diagnosis, NEXT_LIMIT, STATUS_VERSION};

/// What a report says of the records it read; `whole` as in [`unread_records`].
pub(crate) fn record_warnings(
    repo: &Path,
    ctx: &GateContext,
    whole: bool,
    warnings: &mut Vec<Warning>,
) {
    warnings.extend(policy_diagnosis(&ctx.policy));
    warnings.extend(crate::policy_approval::advisory(repo));
    warnings.extend(unread_records(ctx, whole));
    let corpus: Vec<_> = ctx
        .corpus_violations
        .iter()
        .filter(|(_, v)| v.class != canon_model::FailureClass::OldLayout)
        .collect();
    if !corpus.is_empty() {
        let mut kinds: Vec<&str> = corpus.iter().map(|(kind, _)| kind.as_str()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let queries = kinds
            .iter()
            .map(|k| format!("`canon query --kind {k}`"))
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(Warning::new(
            "LEDGER_RECORDS_UNREADABLE",
            format!(
                "{} ledger record(s) of kind {} could not be read and are not counted; {queries} reports each",
                corpus.len(),
                kinds.join(", ")
            ),
        ));
    }
    if let Some(note) = canon_gate::review_gate::unmigrated_review_note(ctx) {
        warnings.push(Warning::new(
            "REVIEW_RECORDS_UNMIGRATED",
            crate::served::gate_said(note),
        ));
    }
    warnings.extend(
        crate::brief::override_lines(ctx)
            .into_iter()
            .map(|line| Warning::new("BRIEF_OVERRIDE_ON_RECORD", line)),
    );
    warnings.extend(
        crate::subject::override_lines(ctx)
            .into_iter()
            .map(|line| Warning::new("SUBJECT_OVERRIDE_ON_RECORD", line)),
    );
}

/// What a report says of the code and the configuration the records are held against. With `listed`, also the cells
/// the commits moved under.
pub(crate) fn code_warnings(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    listed: bool,
    warnings: &mut Vec<Warning>,
) -> Vec<StaleCell> {
    warnings.extend(
        crate::reverify::scope_warnings(repo, ctx, code_tree)
            .into_iter()
            .map(|line| Warning::new("CODE_SCOPES_UNMATCHED", line)),
    );
    warnings.extend(crate::delegation::warnings(repo));
    // The cells of passing evidence whose base commit git could not read (0.39): the sentence `canon gate check` says as an advisory.
    let (unresolvable, stale) =
        canon_gate::staleness::looked(ctx, || code_tree.get(repo).map(str::to_string), listed);
    let unresolvable = unresolvable.named(ctx);
    if !unresolvable.is_empty() {
        warnings.push(Warning::new(
            "STALENESS_UNRESOLVABLE",
            crate::served::unresolvable(&unresolvable),
        ));
    }
    stale
}

/// Advisory mode as `canon status` reports it; `None` for a policy without the key. In the last days of the mode it counts
/// what blocks after it, the process problems `canon gate check` warns of now: only then are the gate's checks run here.
pub(crate) fn advisory_state(
    repo: &Path,
    ctx: &mut GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
) -> Option<crate::advisory::AdvisoryState> {
    let mode = crate::advisory::mode(repo, ctx.now);
    let mut state = crate::advisory::AdvisoryState::of(&mode)?;
    if let crate::advisory::Mode::On(on) = &mode {
        if on.is_ending(ctx.now) {
            ctx.code_tree = code_tree.get(repo).map(str::to_string);
            // No record that does not read is a process problem, so the records are not judged: the archive stays closed.
            let found = crate::gate::collect_violations(
                repo,
                ctx,
                code_tree,
                &crate::gate::Asked::default(),
            )
            .0;
            state.ending = on.ending(
                ctx.now,
                found
                    .iter()
                    .filter(|violation| violation.is_process())
                    .map(canon_gate::Violation::line),
            );
        }
    }
    Some(state)
}

/// The warnings about record files that are not counted: named by the 0.29 rule, or not readable. `whole` adds the plugin
/// overlays. Only the records status reads are counted: no archived or migration record and no event of a work is opened for
/// this, and damage in one is `canon gate check`'s to report (#374).
fn unread_records(ctx: &GateContext, whole: bool) -> impl Iterator<Item = Warning> {
    let overlays = if whole {
        ctx.overlay_violations()
    } else {
        Vec::new()
    };
    let old_layout = ctx
        .violations
        .iter()
        .chain(&overlays)
        .chain(ctx.corpus_violations.iter().map(|(_, v)| v))
        .filter(|v| v.class == canon_model::FailureClass::OldLayout)
        .count();
    // The always-on ledger check names what is in `violations`; a corpus-kind file is named by the gate only
    // as a layout violation under a `spec_coverage` section that judges the corpus. `canon query` reports all.
    let named = ctx
        .violations
        .iter()
        .chain(&overlays)
        .filter(|v| v.class != canon_model::FailureClass::OldLayout)
        .count();
    let old_layout = (old_layout > 0).then(|| {
        Warning::new("OLD_LAYOUT_FOUND", format!("{old_layout} ledger record file(s) are named by the 0.29 rule and are not counted; {}", crate::served::or("run `canon migrate --json` to preview the rename, then `canon migrate --commit --plan-digest <digest>`", "whoever runs the server renames them")))
    });
    let named = (named > 0).then(|| {
        Warning::new("LEDGER_RECORDS_UNREADABLE", format!("{named} ledger record(s) could not be read and are not counted; `canon gate check` names them"))
    });
    old_layout.into_iter().chain(named)
}

/// Fills [`SubjectSummary::replaced_changes`]. Every links file is read once; no next step and no verdict turns on it.
pub(crate) fn attach_replacements(
    repo: &Path,
    ctx: &GateContext,
    summaries: &mut [(&Subject, SubjectSummary)],
    warnings: &mut Vec<Warning>,
) {
    let all = match crate::links::replacements(repo) {
        Ok(all) => all,
        Err(e) => {
            warnings.push(Warning::new(
                "LEDGER_RECORDS_UNREADABLE",
                e.message().to_string(),
            ));
            return;
        }
    };
    if all.is_empty() {
        return;
    }
    let open: BTreeSet<ChangeId> = all
        .keys()
        .filter(|change| !ctx.set_aside.closed.contains_key(*change))
        .cloned()
        .collect();
    let shipped = crate::change_state::shipped_among(repo, ctx, &open);
    for (subject, summary) in summaries {
        summary.replaced_changes = canon_gate::spec_coverage::adopted_change_ids(ctx, subject)
            .iter()
            .filter_map(|change| {
                let replaced_by = all.get(change).cloned().unwrap_or_default();
                let replaces = crate::links::replaced_of(&all, change);
                if replaced_by.is_empty() && replaces.is_empty() {
                    return None;
                }
                let drop_command = (!replaced_by.is_empty()
                    && open.contains(change)
                    && !shipped.contains(change))
                .then(|| {
                    format!("canon changes drop {change} --reason \"<why>\" --ref \"<ref>\" --approver <name>")
                });
                Some(ReplacedChange {
                    change: change.as_str().to_string(),
                    replaced_by,
                    replaces,
                    drop_command,
                })
            })
            .collect();
    }
}

pub(crate) fn finish(
    repo: &Path,
    policy: &PolicyResolution,
    warnings: Vec<Warning>,
    subjects: Vec<SubjectSummary>,
    unowned: Vec<String>,
    audits: Option<AuditSummary>,
    mut next: Vec<NextStep>,
) -> StatusReport {
    next.retain(|step| crate::served::runs(&step.command));
    let all_next = next.clone();
    let next_omitted = next.len().saturating_sub(NEXT_LIMIT);
    next.truncate(NEXT_LIMIT);
    StatusReport {
        status_version: STATUS_VERSION,
        canon_version: env!("CARGO_PKG_VERSION"),
        policy: PolicyStatus {
            present: !policy
                .diagnostics
                .iter()
                .any(|d| matches!(d, PolicyDiagnostic::Missing { .. })),
            spec_coverage: spec_coverage_surface(policy),
            level: crate::policy_level::detect(repo, policy),
        },
        advisory_mode: None,
        warnings: warnings
            .iter()
            .map(|warning| warning.message.clone())
            .collect(),
        coded_warnings: warnings,
        subjects,
        unowned,
        audits,
        dangling_references: None,
        inputs: None,
        storage: None,
        roadmap: None,
        records_missing: None,
        next,
        next_omitted,
        waiting_on: None,
        step_subjects: vec![None; all_next.len()],
        all_next,
        scenario_owner: BTreeMap::new(),
        change_subjects: BTreeMap::new(),
        examined: true,
    }
}

/// The references of the ledger's findings, evidence and subjects that no committed source holds
/// ([`crate::references`]). `None`, with a warning, when the sources cannot be read.
pub(crate) fn dangling_references(
    repo: &Path,
    ctx: &GateContext,
    warnings: &mut Vec<Warning>,
) -> Option<crate::references::DanglingSummary> {
    let sources = match crate::references::Sources::load(repo) {
        Ok(sources) => sources,
        Err(error) => {
            warnings.push(Warning::new(
                "REFERENCES_UNCHECKED",
                format!("references to missing sources were not checked: {error}"),
            ));
            return None;
        }
    };
    let mut summary = crate::references::DanglingSummary::default();
    crate::references::summarize(&sources, RecordKind::Finding, &ctx.findings, &mut summary);
    crate::references::summarize(
        &sources,
        RecordKind::Evidence,
        ctx.evidence.iter().chain(&ctx.audits),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        RecordKind::Subject,
        latest_subjects(ctx),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        RecordKind::ScenarioState,
        &ctx.scenario_states,
        &mut summary,
    );
    Some(summary)
}

/// The `require_audit` sample's state and every refuted latest audit,
/// through the gate's own folds ([`canon_gate::audit`]). `None` when the
/// rule is off and nothing is refuted.
pub(crate) fn audit_summary(ctx: &GateContext) -> Option<AuditSummary> {
    let evaluator = |record: &canon_model::EvidenceRecord| {
        record
            .audit
            .as_ref()
            .map(|a| format!("{} {}", a.evaluator_id, a.evaluator_version))
    };
    let refuted: Vec<AuditEntry> = audit::latest_audits(ctx)
        .into_iter()
        .filter(|(_, record)| {
            record
                .audit
                .as_ref()
                .is_some_and(|a| a.result == AuditResult::Refuted)
        })
        .map(|((project, scenario), record)| AuditEntry {
            scenario: scenario.as_str().to_string(),
            project_id: project.as_str().to_string(),
            state: "refuted",
            evaluator: evaluator(record),
        })
        .collect();
    let active = audit::active_require_audit(ctx);
    if active.is_none() && refuted.is_empty() {
        return None;
    }
    let sampled = active.map_or_default(|(ra, lanes)| audit::sampled(ctx, ra, lanes));
    let owed = sampled
        .iter()
        .filter(|o| o.state.is_owed())
        .map(|o| AuditEntry {
            scenario: o.scenario.scenario_id.as_str().to_string(),
            project_id: o.scenario.project_id.as_str().to_string(),
            state: o.state.as_str(),
            evaluator: match o.state {
                audit::AuditState::Indeterminate(record) => evaluator(record),
                _ => None,
            },
        })
        .collect();
    Some(AuditSummary {
        sampled: sampled.len(),
        confirmed: sampled
            .iter()
            .filter(|o| matches!(o.state, audit::AuditState::Confirmed(_)))
            .count(),
        owed,
        refuted,
    })
}
