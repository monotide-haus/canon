//! One subject's summary: its verdicts, coverage gaps, briefs and whether the gate holds it red.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::asked::{covers, is_excluded};
use canon_gate::lint::{At, Level, Options, RuleId};
use canon_gate::policy::subject_status_name;
use canon_gate::remedy::{brief_review_step, is_reverify, look_step};
use canon_gate::review_gate::{review_gap, wants_distinct_actor, ReviewGapKind};
use canon_gate::spec_coverage::{
    case_gaps, latest_scenarios, subject_change_ids, subject_scenarios,
};
use canon_gate::{CellKey, GateContext, LedgerEntry};
use canon_model::{ChangeId, EvidenceVerdict, Finding, Scenario, Subject, SubjectStatus};

use crate::brief::BriefStatus;
use crate::status::report::{
    FlowScenarioState, FlowStep, MissingCase, SetAsideChange, SetAsideScenario, SubjectSummary,
};
use crate::status::totals::{evidence_totals, latest_approval, JunitEvidence};
#[cfg(doc)]
use crate::status::{assemble::attach_replacements, totals::junit_index};

pub(crate) fn rank(order: &[SubjectStatus], status: SubjectStatus) -> usize {
    order
        .iter()
        .position(|s| *s == status)
        .unwrap_or(order.len())
}

/// The status after `status` on the forward chain.
pub(crate) fn next_status(status: SubjectStatus) -> Option<SubjectStatus> {
    match status {
        SubjectStatus::Proposed => Some(SubjectStatus::Specced),
        SubjectStatus::Specced => Some(SubjectStatus::Building),
        SubjectStatus::Building => Some(SubjectStatus::Verifying),
        SubjectStatus::Verifying => Some(SubjectStatus::Shipped),
        SubjectStatus::Shipped
        | SubjectStatus::Adopted
        | SubjectStatus::Hotfixed
        | SubjectStatus::Retired => None,
    }
}

/// The cases `case-missing` holds a subject back for; none below `error`.
fn required_cases(ctx: &GateContext) -> &[String] {
    let setting = ctx.policy.lint.now(RuleId::CASE_MISSING);
    match &setting.options {
        Options::CaseMissing { cases, .. } if setting.level.blocks() => cases,
        _ => &[],
    }
}

/// The gate's corpus-wide folds, computed once per report.
pub(crate) struct Joins<'a> {
    pub(crate) verdicts: &'a BTreeMap<CellKey, LedgerEntry>,
    pub(crate) blockers: Vec<&'a Finding>,
}

impl Joins<'_> {
    /// Whether `scenario` has a ledger verdict, and whether any role's
    /// latest one is divergent — the `verifying → shipped` gate's reading.
    pub(crate) fn verdict_state(&self, scenario: &Scenario) -> (bool, bool) {
        let id = scenario.scenario_id.as_str();
        let mut entries = canon_gate::verdicts_of(self.verdicts, id)
            .map(|(_, entry)| entry)
            .peekable();
        let evidenced = entries.peek().is_some();
        (
            evidenced,
            entries.any(|e| e.verdict == EvidenceVerdict::Divergent),
        )
    }

    /// Open blocker findings on `changes`, a subject's adopted changes
    /// ([`subject_change_ids`]).
    pub(crate) fn blockers_of(&self, changes: &[ChangeId]) -> Vec<&Finding> {
        self.blockers
            .iter()
            .copied()
            .filter(|f| changes.contains(&f.change_id))
            .collect()
    }
}

/// Whether the policy wants a reviewer apart from the author of the evidence.
pub(crate) fn distinct_reviewer(ctx: &GateContext) -> bool {
    let now = ctx.policy.lint.settings_at(At::Now);
    let rule = RuleId::REVIEW_MISSING;
    now.rule(rule).level != Level::Off && wants_distinct_actor(now, rule)
}

/// The status `review-missing` asks for the reviews of a subject at `status` in: the next one on the chain where its scope
/// holds that, else its own; `None` when neither is in the scope or the rule is below `warn`.
pub(crate) fn review_target(ctx: &GateContext, status: SubjectStatus) -> Option<SubjectStatus> {
    let now = ctx.policy.lint.settings_at(At::Now);
    let rule = RuleId::REVIEW_MISSING;
    (now.rule(rule).level >= Level::Warn)
        .then(|| {
            [next_status(status), Some(status)]
                .into_iter()
                .flatten()
                .find(|status| covers(now, rule, Some(*status)))
        })
        .flatten()
}

/// The owned scenarios the gate counts (after `lint.exclude_lanes`).
pub(crate) fn counted<'a>(ctx: &'a GateContext, subject: &Subject) -> (Vec<&'a Scenario>, usize) {
    let now = ctx.policy.lint.settings_at(At::Now);
    let owned = subject_scenarios(ctx, &subject.subject_id);
    let total = owned.len();
    let counted: Vec<&Scenario> = owned
        .into_iter()
        .filter(|scenario| !is_excluded(now, scenario))
        .collect();
    let excluded = total - counted.len();
    (counted, excluded)
}

/// Whole-corpus values derived at most once per `canon status` run, each
/// computed on first need so a run that never asks pays nothing.
pub(crate) struct Derived<'a> {
    pub(crate) code_tree: crate::reverify::CodeTreeMemo,
    pub(crate) flow_changes: &'a crate::brief_check::FlowChangesIndex,
    pub(crate) workflows: crate::workflow::record::Workflows<'a>,
    pub(crate) flow_scenarios: crate::brief_check::FlowScenarios<'a>,
    /// The JUnit reports the latest evidence of each scenario binds ([`junit_index`]).
    pub(crate) junit_evidence: BTreeMap<(String, String), JunitEvidence>,
    /// `(tests, failures)` per report digest, read once per run; `None` for a report that cannot be read.
    pub(crate) junit_totals: std::cell::RefCell<BTreeMap<String, Option<(u64, u64)>>>,
    /// The paths of reports bound to evidence that could not be read.
    pub(crate) unreadable: std::cell::RefCell<BTreeSet<String>>,
}

pub(crate) fn summarize(
    ctx: &GateContext,
    joins: &Joins,
    repo: &Path,
    derived: &Derived<'_>,
    subject: &Subject,
) -> SubjectSummary {
    let (counted, excluded) = counted(ctx, subject);
    let distinct_actor = distinct_reviewer(ctx);

    let mut evidenced = 0;
    let mut validated = 0;
    let mut divergent = 0;
    let mut accepted_divergences = Vec::new();
    for scenario in &counted {
        let (has, _) = joins.verdict_state(scenario);
        evidenced += usize::from(has);
        validated += usize::from(canon_gate::acceptance::is_validated(ctx, scenario));
        if canon_gate::acceptance::uncovered_divergence(ctx, scenario).is_some() {
            divergent += 1;
        } else if canon_gate::acceptance::is_accepted(ctx, scenario) {
            if let Some(canon_gate::acceptance::Held::Holds(acceptance)) =
                canon_gate::acceptance::held(ctx, scenario)
            {
                accepted_divergences.push(acceptance.line());
            }
        }
    }
    let gaps: Vec<ReviewGapKind> = counted
        .iter()
        .filter_map(|s| review_gap(ctx, s, distinct_actor))
        .map(|gap| gap.kind)
        .collect();
    let reviewed = counted.len() - gaps.len();
    let gap_count = |kind| gaps.iter().filter(|k| **k == kind).count();
    let changes = subject_change_ids(ctx, subject);
    let open_blockers = joins.blockers_of(&changes).len();
    let missing_cases: Vec<MissingCase> = case_gaps(counted.iter().copied(), required_cases(ctx))
        .into_iter()
        .map(|gap| MissingCase {
            project_id: gap.project_id.as_str().to_string(),
            surface: gap.surface,
            case: gap.case,
        })
        .collect();
    let review_due = review_target(ctx, subject.status).is_some();
    let stale_reviews = gap_count(ReviewGapKind::Stale);
    // A shipped subject is held to what the ship guard asks, at the level of each rule.
    let (red, mut told): (Vec<_>, Vec<_>) = gate_red(repo, ctx, derived, subject)
        .into_iter()
        .partition(canon_gate::Violation::blocks);
    told.retain(|violation| violation.level() == Some(Level::Warn));
    let (mut brief_waits, mut look_waits) = if matches!(
        subject.status,
        SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
    ) {
        (
            crate::reverify::brief_waits(ctx, subject),
            crate::reverify::look_waits(ctx, subject),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    // A shipped subject's gate reports what its policy scope covers and its waiver does not.
    if subject.status == SubjectStatus::Shipped {
        let reported = |finding: &str, step: fn(&canon_gate::Violation) -> Option<&str>| {
            red.iter()
                .any(|v| step(v).is_some() && v.subject == finding)
        };
        brief_waits.retain(|wait| reported(&wait.finding, brief_review_step));
        look_waits.retain(|wait| reported(&wait.finding, look_step));
    }
    // A review alone clears these two; anything else needs the subject open.
    let reopens = red
        .iter()
        .any(|v| brief_review_step(v).is_none() && (look_step(v).is_none() || is_reverify(v)));

    // The subject answers for its tagged, approved and chore changes (0.31);
    // a pending draft is shown, never judged.
    let governing = crate::brief::governing(repo, ctx, derived.flow_changes, subject, &changes);
    let one = |change: &ChangeId| {
        brief_with_findings(repo, ctx, derived, subject, std::slice::from_ref(change))
    };
    let mut briefs: Vec<BriefStatus> = governing
        .governed
        .iter()
        .filter_map(|(change, reason)| {
            let mut brief = one(change)?;
            brief.reason = Some(*reason);
            brief.tree_unchanged =
                crate::reverify::tree_unchanged(repo, ctx, &derived.code_tree, change);
            brief.workflow = crate::workflow::commands::summary(&derived.workflows, change);
            Some(brief)
        })
        .collect();
    if matches!(
        subject.status,
        SubjectStatus::Building | SubjectStatus::Verifying
    ) {
        for (change, scenarios, keys) in
            crate::reverify::chore_exemptions(repo, ctx, &derived.code_tree, subject)
        {
            if let Some(brief) = briefs
                .iter_mut()
                .find(|b| b.change.as_deref() == Some(change.as_str()))
            {
                brief.scope_exempt = Some(crate::brief::ScopeExempt { scenarios, keys });
            }
        }
    }
    // No governing change: the newest adopted change awaits its first approval.
    briefs.extend(if changes.is_empty() {
        crate::brief::brief_of(repo, &ctx.change_states, subject, &[])
    } else {
        governing.awaiting.as_ref().and_then(one)
    });
    let held = crate::brief::held_scenarios(repo, ctx, derived.flow_changes, subject, &briefs);
    for (brief, held) in briefs.iter_mut().zip(held) {
        brief.held_scenarios = (held > 0).then_some(held);
    }
    let draft_briefs: Vec<BriefStatus> = governing.drafts.iter().filter_map(one).collect();
    let flow = governing
        .governed
        .iter()
        .filter(|(_, reason)| *reason == crate::brief::Reason::Tagged)
        .flat_map(|(change, _)| flow_steps(ctx, joins, repo, derived, change, distinct_actor))
        .collect();
    let evidence = evidence_totals(repo, &counted, derived);
    let approval = latest_approval(ctx, &briefs);
    SubjectSummary {
        evidence,
        approval,
        stale_evidence: Vec::new(),
        id: subject.subject_id.as_str().to_string(),
        title: subject.title.clone(),
        status: subject_status_name(subject.status),
        scenarios: counted.len(),
        excluded,
        evidenced,
        validated,
        divergent,
        accepted_divergences,
        reviewed,
        stale_reviews,
        unsigned_reviews: gap_count(ReviewGapKind::Unsigned),
        review_due,
        open_blockers,
        missing_cases,
        briefs,
        draft_briefs,
        pending_drafts: governing
            .drafts
            .iter()
            .map(|c| c.as_str().to_string())
            .collect(),
        red: red_phrases(red),
        told,
        brief_holds: ctx.policy.lint.now(RuleId::BRIEF_UNAPPROVED).level.blocks(),
        reopens,
        brief_waits,
        look_waits,
        live_proof_waiting: canon_gate::proof::live_waiting(ctx, &subject.subject_id).len(),
        flow,
        reverify: if matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying
        ) {
            crate::reverify::gaps(repo, ctx, &derived.code_tree, subject, subject.status)
        } else {
            Vec::new()
        },
        chore_reviews: if matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying
        ) {
            crate::reverify::chore_review_gaps(repo, ctx, &derived.code_tree, subject)
        } else {
            Vec::new()
        },
        set_aside_changes: canon_gate::spec_coverage::adopted_change_ids(ctx, subject)
            .iter()
            .filter_map(|change| ctx.set_aside.closed.get(change))
            .map(|closed| SetAsideChange {
                change: closed.change_id.as_str().to_string(),
                state: closed.state.as_str().to_string(),
                reason: closed.reason.clone(),
                refs: closed.refs.clone(),
                approver: closed.approver.clone(),
                at: closed.at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            })
            .collect(),
        // Filled for the full report alone ([`attach_replacements`]).
        replaced_changes: Vec::new(),
        set_aside_scenarios: canon_gate::spec_coverage::all_scenarios(ctx)
            .into_iter()
            .filter(|s| s.subject_id.as_ref() == Some(&subject.subject_id))
            .filter_map(|s| {
                ctx.set_aside
                    .scenarios
                    .get(&(s.project_id.clone(), s.scenario_id.clone()))
                    .map(|by| (s, by))
            })
            .map(|(s, by)| SetAsideScenario {
                scenario: s.scenario_id.as_str().to_string(),
                project: s.project_id.as_str().to_string(),
                changes: by.iter().map(|c| c.as_str().to_string()).collect(),
            })
            .collect(),
    }
}

/// [`SubjectSummary::flow`]: each step of `change`'s brief, joined to its
/// scenarios through [`crate::brief_check::FlowScenarios`] (the one
/// `@flow:` lookup the brief rules also read) and to their evidence and
/// review state through the gate's own joins.
fn flow_steps(
    ctx: &GateContext,
    joins: &Joins,
    repo: &Path,
    derived: &Derived<'_>,
    change: &ChangeId,
    distinct_actor: bool,
) -> Vec<FlowStep> {
    let ids = crate::brief_check::flow_ids(repo, change);
    if ids.is_empty() {
        return Vec::new();
    }
    // With a spec root that cannot be read, no step has a scenario.
    let index = derived.flow_scenarios.of(change).ok();
    // The first record per id wins, as the linear search it replaces did.
    let mut known: BTreeMap<&str, &Scenario> = BTreeMap::new();
    for scenario in latest_scenarios(ctx) {
        known
            .entry(scenario.scenario_id.as_str())
            .or_insert(scenario);
    }
    ids.into_iter()
        .map(|id| {
            let scenarios: Vec<FlowScenarioState> = index
                .and_then(|index| index.get(&id))
                .into_iter()
                .flatten()
                .map(|found| {
                    let record = known.get(found.id.as_str()).copied();
                    let (evidenced, review) = match record {
                        None => (false, "not-indexed"),
                        Some(record) => (
                            joins.verdict_state(record).0,
                            match review_gap(ctx, record, distinct_actor).map(|gap| gap.kind) {
                                None => "reviewed",
                                Some(ReviewGapKind::Missing) => "missing",
                                Some(ReviewGapKind::Unsigned) => "unsigned",
                                Some(ReviewGapKind::Stale) => "stale",
                                Some(ReviewGapKind::NotDistinct) => "not-distinct",
                            },
                        ),
                    };
                    FlowScenarioState {
                        id: found.id.clone(),
                        title: found.title.clone(),
                        failure: found.failure,
                        evidenced,
                        review,
                    }
                })
                .collect();
            let mut gaps = Vec::new();
            if scenarios.is_empty() {
                gaps.push("no scenario");
            } else if !scenarios.iter().any(|s| s.failure) {
                gaps.push("no failure case");
            }
            FlowStep {
                id,
                change: change.as_str().to_string(),
                scenarios,
                gaps,
            }
        })
        .collect()
}

/// [`crate::brief::brief_of`] of the one change in `changes` plus what
/// `canon briefs check` found in the brief's text (0.19 D2): the counts
/// `canon status` shows. Omitted for a pre-0.19 brief and for a brief that
/// does not exist yet.
fn brief_with_findings(
    repo: &Path,
    ctx: &GateContext,
    derived: &Derived<'_>,
    subject: &Subject,
    changes: &[ChangeId],
) -> Option<BriefStatus> {
    let mut brief = crate::brief::brief_of(repo, &ctx.change_states, subject, changes)?;
    if let (true, Some(change)) = (brief.brief_exists, changes.last()) {
        let building = matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
        );
        if let Some((counts, rules)) =
            crate::brief_check::status_report(repo, ctx, &derived.flow_scenarios, change, building)
        {
            brief.findings = Some(counts);
            brief.advisory_rules = rules;
        }
    }
    Some(brief)
}

/// What makes a subject's gate red ([`SubjectSummary::red`]), with what its rules say below `error`: for a `shipped` subject the ship guard's own
/// gaps ([`crate::subject::shipped_gate_gaps`]), for any other subject the violations of `ci-run` and `proof-level`
/// when the scope of the rule covers its status ([`canon_gate::ci_run::subject_violations`], the rule
/// `gate check` applies).
fn gate_red(
    repo: &Path,
    ctx: &GateContext,
    derived: &Derived<'_>,
    subject: &Subject,
) -> Vec<canon_gate::Violation> {
    if subject.status == SubjectStatus::Shipped {
        crate::subject::shipped_gate_gaps(
            repo,
            ctx,
            &derived.code_tree,
            derived.flow_changes,
            &derived.workflows,
            subject,
        )
    } else {
        let mut violations = canon_gate::ci_run::subject_violations(
            ctx,
            &subject.subject_id,
            subject.status,
            || derived.code_tree.get(repo).map(str::to_string),
        );
        violations.extend(canon_gate::proof::subject_violations(
            ctx,
            &subject.subject_id,
            subject.status,
        ));
        violations
    }
}

/// [`gate_red`]'s violations grouped by failure class (and, for `ci-run`, its reason), one phrase each, in the order
/// the guard reports them.
fn red_phrases(violations: Vec<canon_gate::Violation>) -> Vec<String> {
    let mut classes: Vec<(&'static str, Option<String>, usize, String)> = Vec::new();
    for violation in violations {
        let class = violation.class.as_str();
        let reason = canon_gate::ci_run::reason_of(&violation.detail)
            .or(violation.reason.as_deref())
            .map(str::to_string);
        match classes
            .iter_mut()
            .find(|(c, r, _, _)| *c == class && *r == reason)
        {
            Some((_, _, count, _)) => *count += 1,
            None => classes.push((class, reason, 1, violation.subject)),
        }
    }
    classes
        .into_iter()
        .map(|(class, reason, count, first)| match reason {
            Some(reason) => format!("{count} {class}: {reason} (first: {first})"),
            None => format!("{count} {class} (first: {first})"),
        })
        .collect()
}
