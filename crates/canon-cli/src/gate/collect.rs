//! Gathering the verdicts: every violation the gate finds in a repository, before advisory mode is asked.

use std::cell::OnceCell;
use std::path::Path;

use canon_gate::GateContext;
use canon_model::{ChangeId, RecordKind};

use crate::pull_request::Scope;
use crate::record_scope::Elsewhere;

/// Opt-in policy gate (`spec_coverage.disallow_dangling_references: true`, 0.60 F3):
/// fails closed on any non-retired unresolved committed ledger reference using `crate::references`.
/// With a `scope`, only the references of the records that belong to it.
fn dangling_reference_violations(
    repo: &Path,
    ctx: &GateContext,
    scope: Option<&Scope>,
    elsewhere: Option<&Elsewhere>,
) -> Vec<canon_gate::Violation> {
    let enabled = matches!(
        &ctx.policy.spec_coverage,
        Some(canon_gate::SpecCoverage::Active {
            disallow_dangling_references: true,
            ..
        })
    );
    if !enabled {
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
                    "cannot load committed reference sources while `spec_coverage.disallow_dangling_references` is enabled: {error}"
                ),
            )];
        }
    };
    let mut summary = crate::references::DanglingSummary::default();
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::Finding,
        ctx.findings
            .iter()
            .filter(|finding| scope.is_none_or(|scope| scope.holds_change(&finding.change_id))),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::Evidence,
        ctx.evidence
            .iter()
            .chain(&ctx.audits)
            .filter(|record| scope.is_none_or(|scope| scope.holds_evidence(record))),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::Subject,
        canon_gate::spec_coverage::latest_subjects(ctx)
            .into_iter()
            .filter(|subject| scope.is_none_or(|scope| scope.holds(subject.subject_id.as_str()))),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::ScenarioState,
        ctx.scenario_states
            .iter()
            .filter(|state| scope.is_none_or(|scope| scope.holds(state.scenario_id.as_str()))),
        &mut summary,
    );
    if summary.count == 0 {
        return Vec::new();
    }
    summary
        .by_reference
        .into_iter()
        .map(|(key, count)| {
            canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                key.clone(),
                format!(
                    "{count} unresolved committed ledger reference(s) for `{key}`; `spec_coverage.disallow_dangling_references` forbids dangling references"
                ),
            )
            .process()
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
    /// What the records the context does not hold say, when it holds those of some changes alone
    /// ([`crate::record_scope::Judged`]).
    pub elsewhere: Option<&'a Elsewhere>,
    /// Report the records that do not read, and read every archived record they are judged from.
    pub judge_records: bool,
}

/// Every violation the gate finds in the repository at `repo`, before advisory mode is asked: what `canon gate check` fails
/// on, or warns of, and what `canon status` counts in the last days of the mode. With it, the waived requirements, the
/// chore gaps behind the violations that ask for evidence, and who a trigger was asked of where not every change was.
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
        let (violations, gaps) =
            crate::reverify::violations_by_chore(repo, gate_context, code_tree, subject);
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
        scope.is_some(),
    );
    // An approval that no longer holds fails closed (0.22 D3); a policy never approved is only an advisory below.
    let mut found: Vec<canon_gate::Violation> = checked
        .into_iter()
        .chain(unrefreshable)
        .chain(reverify)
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
