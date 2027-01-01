//! Gathering the verdicts: every violation the gate finds in a repository, whatever its level and before advisory mode is asked.

use std::cell::OnceCell;
use std::path::Path;

use std::collections::BTreeMap;

use canon_gate::GateContext;
use canon_gate::lint::{At, Level, RuleId};
use canon_model::{ChangeId, Envelope, RecordKind};
use serde::Serialize;

use crate::pull_request::Scope;
use crate::record_scope::Elsewhere;

/// The references of records to a source nothing committed holds, by the name of the reference.
struct Dangling<'a> {
    ctx: &'a GateContext,
    sources: crate::references::Sources,
    /// How many, and the strictest level one of them is told at.
    found: BTreeMap<String, (usize, Level)>,
}

impl Dangling<'_> {
    /// Adds what `records` name, each judged by when it was written.
    fn add<'r, T: Serialize + 'r>(
        &mut self,
        kind: RecordKind,
        records: impl IntoIterator<Item = &'r T>,
        envelope: impl Fn(&T) -> &Envelope,
    ) {
        for record in records {
            let mut summary = crate::references::DanglingSummary::default();
            crate::references::summarize(&self.sources, kind, [record], &mut summary);
            for (key, count) in summary.by_reference {
                let at = envelope(record).at;
                let named = format!("{key} {at}");
                let level = self.ctx.lint(
                    RuleId::REFERENCE_DANGLING,
                    || At::Record(at),
                    &named,
                    |_| true,
                );
                if let Some(level) = level {
                    let (all, strictest) = self.found.entry(key).or_insert((0, level));
                    *all += count;
                    *strictest = level.max(*strictest);
                }
            }
        }
    }
}

/// `reference-dangling` (0.60 F3): any non-retired unresolved committed ledger reference, found by `crate::references`.
/// References that cannot be looked up are a violation at every level but `off`.
/// With a `scope`, only the references of the records that belong to it.
fn dangling_reference_violations(
    repo: &Path,
    ctx: &GateContext,
    scope: Option<&Scope>,
    elsewhere: Option<&Elsewhere>,
) -> Vec<canon_gate::Violation> {
    let rule = RuleId::REFERENCE_DANGLING;
    if ctx.policy.lint.now(rule).level == Level::Off {
        return Vec::new();
    }
    let told = elsewhere.map_or_default(|of| of.ids.clone());
    let sources = match crate::references::Sources::load_told(repo, told) {
        Ok(sources) => sources,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                "dangling_references",
                format!(
                    "cannot load committed reference sources, which `{rule}` looks references up in: {error}"
                ),
            )];
        }
    };
    let mut dangling = Dangling {
        ctx,
        sources,
        found: BTreeMap::new(),
    };
    dangling.add(
        RecordKind::Finding,
        ctx.findings
            .iter()
            .filter(|finding| scope.is_none_or(|scope| scope.holds_change(&finding.change_id))),
        |finding| &finding.envelope,
    );
    dangling.add(
        RecordKind::Evidence,
        ctx.evidence
            .iter()
            .chain(&ctx.audits)
            .filter(|record| scope.is_none_or(|scope| scope.holds_evidence(record))),
        |record| &record.envelope,
    );
    dangling.add(
        RecordKind::Subject,
        canon_gate::spec_coverage::latest_subjects(ctx)
            .into_iter()
            .filter(|subject| scope.is_none_or(|scope| scope.holds(subject.subject_id.as_str()))),
        |subject| &subject.envelope,
    );
    dangling.add(
        RecordKind::ScenarioState,
        canon_gate::scenario_lifecycle::latest_scenario_states(&ctx.scenario_states)
            .into_iter()
            .filter(|state| scope.is_none_or(|scope| scope.holds(state.scenario_id.as_str()))),
        |state| &state.envelope,
    );
    dangling
        .found
        .into_iter()
        .map(|(key, (count, level))| {
            let detail = format!(
                "{count} unresolved committed ledger reference(s) for `{key}`; `reference-dangling` forbids dangling references"
            );
            canon_gate::Violation::new(canon_gate::FailureClass::MalformedEvidence, key, detail)
                .lint(rule, level)
        })
        .collect()
}

/// What a caller asks [`collect_violations`] beyond the checks that always run.
#[derive(Debug, Default)]
pub(crate) struct Asked<'a> {
    pub release: bool,
    pub diff: Option<&'a crate::gate_diff::Diff>,
    /// The changes whose workflows are held to completion.
    pub changes: &'a [ChangeId],
    /// Keep only what belongs to a pull request.
    pub scope: Option<&'a Scope>,
    /// The pull request being checked (`--pull-request`), when scoped to one.
    pub pull_request: Option<&'a crate::links::PullRequestRef>,
    /// What the records the context does not hold say, when it holds those of some changes alone
    /// ([`crate::record_scope::Judged`]).
    pub elsewhere: Option<&'a Elsewhere>,
    /// Report the records that do not read, and read every archived record they are judged from.
    pub judge_records: bool,
}

/// Every violation the gate finds in the repository at `repo`, whatever its level and before advisory mode is asked: what
/// `canon gate check` fails on, or warns of, and what `canon status` counts in the last days of the mode. With it, the
/// waived requirements, the chore gaps behind the violations that ask for evidence, and who a trigger was asked of where
/// not every change was.
pub(crate) fn collect_violations(
    repo: &Path,
    gate_context: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    asked: &Asked<'_>,
) -> (
    Vec<canon_gate::Violation>,
    Vec<crate::workflow::commands::WaivedRequirement>,
    Vec<crate::reverify::Gap>,
    Vec<crate::gate::GateTriggerClaim>,
) {
    let &Asked {
        release,
        diff,
        changes,
        scope,
        pull_request,
        elsewhere,
        judge_records,
    } = asked;
    // A release check also judges the original text of the archived evidence: it is read, and so held, before a rule
    // makes its typed form of it, so no file is opened twice. What cannot be read is reported with the other damage.
    if release {
        let _ = gate_context.records().archive(RecordKind::Evidence);
    }
    let checks = canon_gate::check_set(release);
    // An index the `.feature` edits are not in grades specs that no longer
    // exist (0.16 M6): fail closed, one violation per unrefreshable root. A context of some changes alone is made only
    // when there is none, and its records, which leave scenarios out, cannot be asked.
    let roots = OnceCell::from(match elsewhere {
        Some(_) => Vec::new(),
        None => crate::inventory::unrefreshable_roots(repo, gate_context.records()),
    });
    let unrefreshable = roots.get().into_iter().flatten();
    let unrefreshable = unrefreshable.map(|root| root.violation(""));
    // A chore approved on a subject asks for the suite again (0.22 D2): a
    // subject past `building` with evidenced scenarios and none newer.
    let mut reverify = Vec::new();
    let mut chore_gaps = Vec::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_context)
        .into_iter()
        .filter(|s| {
            matches!(
                s.status,
                canon_model::SubjectStatus::Verifying | canon_model::SubjectStatus::Shipped
            )
        })
    {
        let ours = |chore: &Option<ChangeId>| {
            scope.is_none_or(|scope| chore.as_ref().is_none_or(|chore| scope.holds_change(chore)))
        };
        let (violations, gaps) = crate::reverify::violations_by_chore(
            repo,
            gate_context,
            code_tree,
            subject,
            subject.status,
        );
        reverify.extend(
            violations
                .into_iter()
                .filter(|(chore, _)| ours(chore))
                .map(|(_, violation)| violation),
        );
        // as the violations of these gaps are judged below
        if scope.is_none_or(|scope| scope.holds(subject.subject_id.as_str())) {
            chore_gaps.extend(gaps.into_iter().filter(|gap| ours(&gap.chore)));
        }
    }
    // `review-round-cap` judges open changes only (0.61): the ones that shipped are taken out here, because whether a
    // change shipped is read from history canon-gate does not read.
    let checked = crate::round_cap::without_shipped(
        repo,
        gate_context,
        checks
            .iter()
            .filter(|check| judge_records || check.name() != "ledger")
            .flat_map(|check| check.run(gate_context))
            .collect(),
    );
    let (workflows, waived, claims) = crate::workflow::commands::gate_violations_with_scope(
        repo,
        gate_context,
        elsewhere,
        diff,
        changes,
        pull_request,
    );
    // Exception-status checks: overdue hotfix PIRs (always scoped strictly to the overdue subject)
    // and meaning-based surface review staleness.
    let hotfix_pir = canon_gate::exception_status::hotfix_pir_violations(gate_context);
    let surface_reviews = canon_gate::exception_status::latest_surface_reviews(gate_context);
    let surface_stale =
        canon_gate::exception_status::surface_review_stale_violations(repo, gate_context)
            .into_iter()
            .filter(|v| {
                scope.is_none_or(|scope| {
                    surface_reviews
                        .get(&v.subject)
                        .and_then(|r| r.surface.as_ref())
                        .is_some_and(|sr| {
                            sr.subjects
                                .iter()
                                .any(|subject_id| scope.holds(subject_id.as_str()))
                        })
                })
            });
    // An approval that no longer holds fails closed (0.22 D3); a policy never approved is only an advisory below.
    let mut found: Vec<canon_gate::Violation> = checked
        .into_iter()
        .chain(unrefreshable)
        .chain(reverify)
        .chain(hotfix_pir)
        .chain(surface_stale)
        .chain(crate::policy_approval::violation(repo))
        .chain(workflows)
        // The roadmap is of the whole repository, and of no change.
        .chain(
            scope
                .is_none()
                .then(|| crate::roadmap::gate_violations(repo, gate_context))
                .into_iter()
                .flatten(),
        )
        .chain(dangling_reference_violations(
            repo,
            gate_context,
            scope,
            elsewhere,
        ))
        .collect();
    // A subject shipped under advisory mode is held to the ship guard as long as it stands shipped by that move.
    let held =
        crate::subject::shipped_under_advisory(repo, gate_context, code_tree, &roots, &found);
    found.extend(held);
    if let Some(scope) = scope {
        found.retain(|violation| scope.judges(violation));
    }
    crate::served::violations(&mut found);
    (found, waived, chore_gaps, claims)
}
