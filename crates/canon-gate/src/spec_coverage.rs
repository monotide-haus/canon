//! The spec-corpus coverage check (s44 `spec-derived-worklist`): the
//! one gate pass that starts from what a repo SPECIFIED rather than
//! from what it already attested to.
//!
//! # Why this is a separate check, not an extension of `crate::coverage`
//! Three reasons, in the order that decides it:
//!
//! 1. **Direction.** [`crate::coverage::CellSubject::of`] maps a
//!    RECORD to a subject. A left join needs the inverse — CORPUS to
//!    subject — and no amount of extending a record-keyed enum
//!    produces a subject for an artifact that has no record. The
//!    enumeration has to come from a different collection, and once it
//!    does, the two passes share no loop.
//! 2. **Contract.** `crate::coverage` is unconditional: it runs for
//!    every repo, always, and a `risk_routing` diff alone tightens it.
//!    This check is opt-in and silent by default. Folding an
//!    opt-in-silent behavior into an always-on check makes that check's
//!    contract conditional on a policy section it never had to consult,
//!    which is a worse trade than one more entry in
//!    [`crate::dispatch::check_set`].
//! 3. **Requiredness is unanswerable here.** `risk_routing` is a CEL
//!    predicate bound to `RecordKind::Evidence`
//!    (`crate::coverage`'s own note on `PolicyResolution`'s binding
//!    contract) and, by that module's stated rule, is "evaluate[d] ...
//!    against the artifact's OWN already-submitted evidence (never a
//!    synthetic/absent record — a rule can only be proven to apply
//!    using a record that actually exists)". A zero-evidence scenario
//!    offers nothing to evaluate against, so `risk_routing` cannot say
//!    whether a cell is required for it. This check therefore asks a
//!    PRESENCE question, which needs no predicate at all.
//!
//! # What it answers
//! Three facts about every `Scenario` in the corpus, each of which a
//! spec-driven repo would call "work that is not done":
//!
//! - **Unimplemented** — no `EvidenceRecord` attests to it at all.
//! - **Mismatched** — its folded divergence state is `Open`,
//!   `StillDivergent`, or `ResolvedInvalid`, or its latest ledger
//!   verdict is `Divergent`.
//! - **Golden-path only** — with `require_cases`, a feature surface
//!   (`<area>.<surface>`) none of whose in-scope scenarios carries a
//!   required `@case:` (typically `failure`). Evidence presence cannot
//!   see this gap: three attested happy-path scenarios read as fully
//!   covered while nothing specifies what happens when the input is
//!   wrong, missing, or refused.
//!
//! All three surface as [`FailureClass::UncoveredCell`] with a
//! distinguishing detail. The closed class set is NOT extended for
//! them: `canon-cli`'s `verifying → shipped` subject gate already
//! set that precedent for exactly this situation, reporting both "no
//! verdict" and "divergent verdict" under one class with different
//! details, because the class vocabulary describes gate OUTCOMES, not
//! causes.
//!
//! With `require_review` (issue #2), this check also runs
//! [`crate::review_gate`]'s rule: an in-scope scenario without a
//! qualifying review is `unreviewed-promotion`, and an open blocker
//! finding on an in-scope subject's change is `open-blocker`. See that
//! module for the rule and for how a recorded waiver turns a gap into an
//! advisory.
//!
//! # Joins on the composite key, never the bare scenario id
//! `Scenario`'s identity is `(project_id, scenario_id)` — `project_id`
//! is a required field, and a repo may configure several
//! `specs.roots[]`, so two roots can carry the same scenario id. An
//! `EvidenceRecord` whose `project_id` is absent therefore cannot
//! satisfy this join; `canon evidence add` requires `--project`
//! alongside `--scenario` for that reason.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::fold::{fold_to_current_state, FoldedState};
use canon_model::{
    Change, ChangeId, EvidenceRecord, EvidenceVerdict, ProjectId, Scenario, ScenarioId, Subject,
    SubjectId,
};
use chrono::{DateTime, Utc};

use crate::asked::{
    asks, is_excluded, missing_since, missing_subject, scenario_at, status_of, statuses,
};
use crate::context::{GateCheck, GateContext};
use crate::derived::{latest_of, stamps_of};
use crate::failure_class::{FailureClass, Violation};
use crate::lint::{At, Options, RuleId, Settings};
use crate::policy::SpecCoverage;
use crate::review_gate;

/// Whether `canon gate check` judges the spec corpus under this context's policy: it writes a lint rule about the corpus,
/// at `off` included. When it does not, the gate names no corpus-kind layout violation.
pub fn judges_corpus(ctx: &GateContext) -> bool {
    ctx.policy.lint.judges_corpus()
}

/// Whether the gate names every finding that does not read ([`review_gate::malformed_findings`]): the policy writes a rule
/// about blockers, at `off` included.
pub(crate) fn names_unread_findings(ctx: &GateContext) -> bool {
    [RuleId::OPEN_BLOCKER, RuleId::BLOCKER_UNVERIFIED]
        .into_iter()
        .any(|rule| ctx.policy.lint.is_written(rule))
}

/// Whether `canon gate check` already names the ledger read problem `violation` of a record of `kind`: this check names a
/// layout problem while the policy judges the corpus, and the review check names every unreadable finding
/// ([`names_unread_findings`]). The `review-round-cap` check names only the review and finding read problems nothing else
/// names, so each bad record is named once.
pub fn names_read_problem(
    ctx: &GateContext,
    kind: canon_model::RecordKind,
    violation: &canon_model::EvidenceViolation,
) -> bool {
    judges_corpus(ctx)
        && ((kind == canon_model::RecordKind::Finding && names_unread_findings(ctx))
            || canon_store::partition::is_layout_violation(violation))
}

/// The spec-corpus coverage check. Silent unless the policy writes a lint rule about the corpus (module doc).
#[derive(Debug)]
pub struct SpecCoverageCheck;

impl GateCheck for SpecCoverageCheck {
    fn name(&self) -> &'static str {
        "spec-coverage"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        // Present but broken. `PolicyResolution::resolve` is frozen infallible so it could not refuse at load; refusing
        // HERE is what stops a typo from being silently identical to never opting in.
        if let Some(SpecCoverage::Invalid { detail }) = &ctx.policy.spec_coverage {
            return vec![Violation::new(
                FailureClass::UncoveredCell,
                "spec_coverage",
                format!("policy.yaml's `spec_coverage` section is unusable ({detail}); refusing rather than treating it as absent"),
            )];
        }
        // No rule about the corpus is written, and the defaults ask nothing here.
        if !judges_corpus(ctx) {
            return Vec::new();
        }

        // A corpus file whose name is not the one its body computes is skipped by every read, so the corpus being
        // judged here is missing it: name it (R9/F1). Without such a rule the gate stays as it was (`canon query`
        // and `canon status` report it). A finding is left to `review_gate::malformed_findings` where that names
        // every unreadable finding already.
        let findings_named_elsewhere = names_unread_findings(ctx);
        let mut violations: Vec<Violation> = ctx
            .corpus_violations
            .iter()
            .filter(|(kind, violation)| {
                canon_store::partition::is_layout_violation(violation)
                    && !(findings_named_elsewhere && *kind == canon_model::RecordKind::Finding)
            })
            .map(|(_, violation)| {
                Violation::new(
                    FailureClass::MalformedEvidence,
                    violation.subject.clone(),
                    format!("{} ({})", violation.detail, violation.class.as_str()),
                )
            })
            .collect();
        violations.extend(scenario_violations(ctx));
        violations.extend(case_violations(ctx));
        violations.extend(review_gate::evaluate(ctx).violations);
        violations.extend(crate::audit::evaluate(ctx));
        violations.extend(crate::ci_run::evaluate(ctx));
        violations.extend(crate::proof::evaluate(ctx));
        violations
    }
}

/// What each scenario lacks by itself: an owner, a subject on record, evidence, and evidence that agrees with the spec.
fn scenario_violations(ctx: &GateContext) -> Vec<Violation> {
    let evidence = Evidenced::of(ctx);
    let statuses = statuses(ctx);
    let mut violations = Vec::new();
    for scenario in latest_scenarios(ctx) {
        let id = scenario.scenario_id.as_str();
        let status = status_of(&statuses, scenario);
        if scenario.subject_id.is_none() {
            let level = ctx.lint(
                RuleId::SCENARIO_UNOWNED,
                || At::Record(scenario_at(ctx, scenario)),
                id,
                |settings| !is_excluded(settings, scenario),
            );
            violations.extend(level.map(|level| {
                Violation::new(
                    FailureClass::UncoveredCell,
                    id,
                    "spec scenario has no owning subject (`subject_id` is absent); `scenario-unowned` requires every scenario to belong to a subject",
                )
                .lint(RuleId::SCENARIO_UNOWNED, level)
            }));
        }
        if let Some(subject) = scenario.subject_id.as_ref().filter(|_| status.is_none()) {
            violations.extend(missing_subject(ctx, scenario).map(|(rule, level)| {
                Violation::new(
                    FailureClass::UncoveredCell,
                    id,
                    format!("scenario names subject `{}`, but no Subject record carries that id — the scope filter cannot place it", subject.as_str()),
                )
                .lint(rule, level)
            }));
        }
        violations.extend(evidence.missing(
            ctx,
            scenario,
            || At::Record(missing_since(ctx, scenario)),
            |settings| asks(settings, RuleId::EVIDENCE_MISSING, scenario, status),
        ));
        violations.extend(evidence.divergent(ctx, scenario, |settings| {
            asks(settings, RuleId::EVIDENCE_DIVERGENT, scenario, status)
        }));
    }
    violations
}

/// What evidence the scenarios of a context have: read once, asked by the gate and by a ship.
#[derive(Debug)]
pub struct Evidenced {
    scenarios: BTreeSet<(ProjectId, ScenarioId)>,
    divergences: BTreeMap<(ProjectId, ScenarioId), FoldedState>,
}

impl Evidenced {
    pub fn of(ctx: &GateContext) -> Self {
        Self {
            scenarios: evidenced_scenarios(ctx),
            divergences: fold_to_current_state(&ctx.divergences, &live_bindings(ctx), ctx.now),
        }
    }

    fn has(&self, key: &(ProjectId, ScenarioId)) -> bool {
        self.scenarios.contains(key)
    }

    /// `evidence-missing`: `scenario` has no evidence at all. `asked` is whether given settings ask about it.
    fn missing(
        &self,
        ctx: &GateContext,
        scenario: &Scenario,
        at: impl FnOnce() -> At,
        asked: impl Fn(&Settings) -> bool,
    ) -> Option<Violation> {
        if self.has(&(scenario.project_id.clone(), scenario.scenario_id.clone())) {
            return None;
        }
        let id = scenario.scenario_id.as_str();
        let level = ctx.lint(RuleId::EVIDENCE_MISSING, at, id, asked)?;
        Some(
            Violation::new(
                FailureClass::UncoveredCell,
                id,
                "spec scenario has no evidence record — specified, never attested to",
            )
            .lint(RuleId::EVIDENCE_MISSING, level),
        )
    }

    /// `evidence-divergent`: the evidence of `scenario`, which it has, or a divergence on record says that the
    /// implementation does not match the spec.
    fn divergent(
        &self,
        ctx: &GateContext,
        scenario: &Scenario,
        asked: impl Fn(&Settings) -> bool,
    ) -> Option<Violation> {
        let key = (scenario.project_id.clone(), scenario.scenario_id.clone());
        // One without evidence is reported as that already: both would count one scenario twice.
        if !self.has(&key) {
            return None;
        }
        let id = scenario.scenario_id.as_str();
        let (at, detail) =
            if let Some(detail) = self.divergences.get(&key).and_then(mismatch_detail) {
                let at = ctx
                    .divergences
                    .iter()
                    .filter(|event| (&event.project_id, &event.scenario_id) == (&key.0, &key.1))
                    .map(|event| event.envelope.at)
                    .max()?;
                (at, detail)
            } else {
                let (_, _, agent_id) = crate::acceptance::uncovered_divergence(ctx, scenario)?;
                let cell = [(key.0.as_str().to_string(), id.to_string())];
                let detail = format!(
                    "{}; {}",
                    crate::acceptance::divergent_detail(ctx, scenario, &agent_id),
                    crate::acceptance::hint(&cell)
                );
                (divergent_at(ctx, scenario), detail)
            };
        let level = ctx.lint(RuleId::EVIDENCE_DIVERGENT, || At::Record(at), id, asked)?;
        Some(
            Violation::new(FailureClass::UncoveredCell, id, detail)
                .lint(RuleId::EVIDENCE_DIVERGENT, level),
        )
    }
}

/// When the newest divergent judgement of `scenario` was recorded.
pub fn divergent_at(ctx: &GateContext, scenario: &Scenario) -> DateTime<Utc> {
    crate::freshness::scenario_evidence(ctx, scenario)
        .into_iter()
        .filter(|record| {
            record
                .judgment()
                .is_some_and(|(_, verdict)| verdict == EvidenceVerdict::Divergent)
        })
        .map(|record| record.envelope.at)
        .max()
        .unwrap_or(scenario.envelope.at)
}

/// `case-missing` over the scenarios the rule's scope holds.
fn case_violations(ctx: &GateContext) -> Vec<Violation> {
    let statuses = statuses(ctx);
    let scenarios = latest_scenarios(ctx);
    missing_cases(
        ctx,
        &scenarios,
        |settings, scenario| {
            asks(
                settings,
                RuleId::CASE_MISSING,
                scenario,
                status_of(&statuses, scenario),
            )
        },
        At::Record,
    )
}

/// One violation of `case-missing` for each case a surface of `scenarios` lacks among those `asked` keeps under given
/// settings. `at` makes the time asked about of the time of the newest scenario of the surface.
pub fn missing_cases(
    ctx: &GateContext,
    scenarios: &[&Scenario],
    asked: impl Fn(&Settings, &Scenario) -> bool,
    at: impl Fn(DateTime<Utc>) -> At,
) -> Vec<Violation> {
    let gaps_under = |settings: &Settings| -> Vec<CaseGap> {
        match &settings.rule(RuleId::CASE_MISSING).options {
            Options::CaseMissing { cases, .. } if !cases.is_empty() => case_gaps(
                scenarios
                    .iter()
                    .copied()
                    .filter(|scenario| asked(settings, scenario)),
                cases,
            ),
            _ => Vec::new(),
        }
    };
    let now = ctx.policy.lint.settings_at(At::Now);
    // Found once for each settings that is asked about.
    let mut known: Vec<(*const Settings, Vec<CaseGap>)> =
        vec![(std::ptr::from_ref(now), gaps_under(now))];
    let mut violations = Vec::new();
    for gap in known[0].1.clone() {
        let newest = scenarios
            .iter()
            .filter(|scenario| {
                scenario.project_id == gap.project_id
                    && surface_of(scenario.scenario_id.as_str()) == gap.surface
            })
            .map(|scenario| scenario_at(ctx, scenario))
            .max();
        let at = newest.map_or(At::Now, &at);
        let then = ctx.policy.lint.settings_at(at);
        if known
            .iter()
            .all(|(settings, _)| !std::ptr::eq(*settings, then))
        {
            known.push((std::ptr::from_ref(then), gaps_under(then)));
        }
        let subject = format!("{}:{}", gap.surface, gap.case);
        let level = ctx.lint(
            RuleId::CASE_MISSING,
            || at,
            &subject,
            |settings| {
                known.iter().any(|(held, gaps)| {
                    std::ptr::eq(*held, settings)
                        && gaps.iter().any(|other| {
                            (&other.project_id, &other.surface, &other.case)
                                == (&gap.project_id, &gap.surface, &gap.case)
                        })
                })
            },
        );
        violations.extend(level.map(|level| gap.violation().lint(RuleId::CASE_MISSING, level)));
    }
    violations
}

/// `<area>.<surface>` of a scenario id.
fn surface_of(id: &str) -> &str {
    id.rsplit_once('.').map_or(id, |(surface, _)| surface)
}

/// One feature surface missing a required `@case:` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseGap {
    pub project_id: ProjectId,
    /// `<area>.<surface>` — the scenario id without its number, i.e. one
    /// `.feature` file's behavior surface.
    pub surface: String,
    pub case: String,
    /// How many scenarios the surface does carry, none of them `case`.
    pub scenarios: usize,
}

impl CaseGap {
    pub fn violation(&self) -> Violation {
        Violation::new(
            FailureClass::UncoveredCell,
            self.surface.clone(),
            format!(
                "feature surface `{}` (root `{}`) has no `@case:{}` scenario among its {} in-scope scenario(s) — its spec covers only other paths; specify what happens on that path",
                self.surface,
                self.project_id.as_str(),
                self.case,
                self.scenarios
            ),
        )
    }
}

/// The feature surfaces among `scenarios` that carry no scenario of a
/// `required` case, grouped by `(project_id, <area>.<surface>)`.
///
/// The ONE case-coverage rule: `canon gate check` applies it to the
/// scenarios `spec_coverage` puts in scope, and the `verifying →
/// shipped` subject gate applies it to the scenarios a subject owns. An
/// untagged scenario counts toward a surface but satisfies no case — an
/// unclassified corpus therefore reports every surface, rather than
/// passing because it saw no tags. Empty `required` yields nothing.
pub fn case_gaps<'a>(
    scenarios: impl IntoIterator<Item = &'a Scenario>,
    required: &[String],
) -> Vec<CaseGap> {
    if required.is_empty() {
        return Vec::new();
    }
    let mut surfaces: BTreeMap<(ProjectId, String), (usize, BTreeSet<&str>)> = BTreeMap::new();
    for scenario in scenarios {
        let id = scenario.scenario_id.as_str();
        let surface = surface_of(id).to_string();
        let entry = surfaces
            .entry((scenario.project_id.clone(), surface))
            .or_default();
        entry.0 += 1;
        if let Some(case) = scenario.case.as_deref() {
            entry.1.insert(case);
        }
    }
    let mut gaps = Vec::new();
    for ((project_id, surface), (count, cases)) in surfaces {
        for case in required {
            if !cases.contains(case.as_str()) {
                gaps.push(CaseGap {
                    project_id: project_id.clone(),
                    surface: surface.clone(),
                    case: case.clone(),
                    scenarios: count,
                });
            }
        }
    }
    gaps
}

/// Collapse an append-only tier read to the LATEST record per natural
/// key, through the one shared supersession rule
/// ([`canon_store::fold::fold_latest_by_key`]).
///
/// `GateContext`'s corpus vectors are raw tier reads: canon's ledger is
/// append-only, so re-running `canon inventory sync` after a `.feature`
/// edit leaves BOTH generations of a `Scenario` on disk. Iterating them
/// unfolded would judge one scenario twice — and worse, judge the STALE
/// generation, so a scenario that just gained an `@subject:` tag would
/// still be measured against its untagged row and fall out of `scope`.
///
/// `Divergence` is deliberately NOT folded this way: its supersession is
/// `(run_seq, round)`, not `(at, schema, digest)`, and
/// [`fold_to_current_state`] owns that rule and needs every row.
pub fn latest_by_key<T: serde::Serialize, K: Ord>(records: &[T], key: impl Fn(&T) -> K) -> Vec<&T> {
    latest_of(&stamps_of(records), 0..records.len(), |i| key(&records[i]))
        .into_iter()
        .map(|i| &records[i])
        .collect()
}

/// The latest evidence record per `(project_id, scenario_id)` among
/// `records`, through the same fold as [`latest_by_key`]. A record
/// missing either key joins no scenario and is skipped. Callers pass ONE
/// fold's records — declared (`GateContext::evidence`) or audited
/// (`GateContext::audits`) — never both.
pub fn latest_by_scenario(
    records: &[EvidenceRecord],
) -> BTreeMap<(ProjectId, ScenarioId), &EvidenceRecord> {
    let keyed: Vec<&EvidenceRecord> = records
        .iter()
        .filter(|r| r.project_id.is_some() && r.scenario_id.is_some())
        .collect();
    latest_by_key(&keyed, |r| (r.project_id.clone(), r.scenario_id.clone()))
        .into_iter()
        .filter_map(|r| Some(((r.project_id.clone()?, r.scenario_id.clone()?), *r)))
        .collect()
}

/// Whether the policy says which scenarios need evidence, in either direction: it writes a rule about the corpus or the scope
/// of `evidence-steps`, or holds a broken `spec_coverage`.
pub(crate) fn asks_for_evidence(ctx: &GateContext) -> bool {
    judges_corpus(ctx)
        || ctx.policy.lint.is_written(RuleId::EVIDENCE_STEPS)
        || ctx.policy.spec_coverage.is_some()
}

/// The scenario count behind `canon gate check`'s "spec_coverage is off"
/// advisory (0.14 D3): `Some(n)` when `policy.yaml` has NO
/// rule about the corpus (0.72: nor `evidence-steps`) and the corpus holds `n > 0` scenarios
/// (latest generation per `(project_id, scenario_id)`), else `None`. A
/// present section, including an invalid one (already a violation), is
/// never "off". Advisory only: it never adds a violation, so the exit
/// code is unchanged.
pub fn coverage_off_scenarios(ctx: &GateContext, judged: impl Fn(&str) -> bool) -> Option<usize> {
    if asks_for_evidence(ctx) {
        return None;
    }
    let latest = ctx.scenario_fold().latest.iter();
    let count = latest
        .filter(|&&i| judged(ctx.scenarios[i].scenario_id.as_str()))
        .count();
    (count > 0).then_some(count)
}

/// The scenarios a Subject owns: the LATEST `Scenario` generation of
/// every `(project_id, scenario_id)` whose latest generation carries
/// `subject_id == subject`, ordered by that key.
///
/// This is the ONE subject ↔ scenario join. It is written by `canon
/// inventory sync` from each scenario's `@subject:<id>` Gherkin tag and
/// read by this check's `scope`, the `verifying → shipped` subject gate,
/// and `canon report`'s Subjects panel (`mart_subjects` applies the same
/// latest-generation fold in SQL). Folding first matters: a scenario
/// whose tag was removed or moved to another subject still has its old
/// tagged generation on disk, and reading that row would keep it linked.
pub fn subject_scenarios<'a>(ctx: &'a GateContext, subject: &SubjectId) -> Vec<&'a Scenario> {
    ctx.scenario_fold()
        .by_subject
        .get(subject)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.scenarios[i])
        .collect()
}

/// The LATEST generation of every `(project_id, scenario_id)` in the
/// corpus, ordered by that key (the fold's own key order) — the fold
/// [`subject_scenarios`] filters, exposed so a reader that needs the whole
/// corpus (`canon status`'s unowned list) folds it the same way.
pub fn latest_scenarios(ctx: &GateContext) -> Vec<&Scenario> {
    ctx.scenario_fold()
        .latest
        .iter()
        .map(|&i| &ctx.scenarios[i])
        .collect()
}

/// [`latest_scenarios`] with the scenarios a closed change set aside (0.42) kept: for a reader that asks whether a
/// scenario exists (an evidence, review or divergence record may still name it), never what is required.
pub fn all_scenarios(ctx: &GateContext) -> Vec<&Scenario> {
    ctx.scenario_fold()
        .all
        .iter()
        .map(|&i| &ctx.scenarios[i])
        .collect()
}

/// The LATEST generation of one `(project_id, scenario_id)`: the row
/// [`latest_scenarios`] holds for that key, by lookup.
pub fn latest_scenario<'a>(
    ctx: &'a GateContext,
    project: &ProjectId,
    scenario: &ScenarioId,
) -> Option<&'a Scenario> {
    ctx.scenario_fold()
        .by_key
        .get(&(project.clone(), scenario.clone()))
        .map(|&i| &ctx.scenarios[i])
}

/// The LATEST record of every Subject, ordered by `subject_id` — the
/// fold this check's `scope` filter and [`crate::review_gate`] read
/// subject status from.
pub fn latest_subjects(ctx: &GateContext) -> Vec<&Subject> {
    ctx.subject_fold()
        .iter()
        .map(|&i| &ctx.subjects[i])
        .collect()
}

/// The LATEST record of every Change, ordered by `change_id`.
pub fn latest_changes(ctx: &GateContext) -> Vec<&Change> {
    ctx.change_fold()
        .latest
        .iter()
        .map(|&i| &ctx.changes[i])
        .collect()
}

/// The changes `subject` adopted, joined from both sides (0.18 D4): its
/// own `change_ids` in adoption order, then every latest change whose
/// `subject_ids` names it and which the subject does not list, ordered
/// by when that change was written. This is the ONE subject → change
/// join: the open-blocker rule, the subject status guard, `canon
/// status` and the brief read it, so a change shared by two subjects
/// gates both whichever record carries the link.
pub fn subject_change_ids(ctx: &GateContext, subject: &Subject) -> Vec<ChangeId> {
    let mut ids = adopted_change_ids(ctx, subject);
    // A closed change reads as absent from the list (0.42).
    ids.retain(|change| !ctx.set_aside.is_closed(change));
    ids
}

/// [`subject_change_ids`] with the closed changes kept: every change the subject adopted, for a reader that
/// reports what was set aside.
pub fn adopted_change_ids(ctx: &GateContext, subject: &Subject) -> Vec<ChangeId> {
    let mut ids = subject.change_ids.clone();
    let mut named: Vec<&Change> = ctx
        .change_fold()
        .naming
        .get(&subject.subject_id)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.changes[i])
        .filter(|c| !ids.contains(&c.change_id))
        .collect();
    named.sort_by(|a, b| {
        (a.envelope.at, a.change_id.as_str()).cmp(&(b.envelope.at, b.change_id.as_str()))
    });
    ids.extend(named.into_iter().map(|c| c.change_id.clone()));
    ids
}

/// The latest subjects `change` belongs to, ordered by `subject_id`:
/// each one whose [`subject_change_ids`] holds it. The change → subject
/// side of the same join.
pub fn change_subjects<'a>(ctx: &'a GateContext, change: &ChangeId) -> Vec<&'a Subject> {
    ctx.change_subject_fold()
        .get(change)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.subjects[i])
        .collect()
}

/// Every `(project_id, scenario_id)` an `EvidenceRecord` attests to.
///
/// A record carrying a `scenario_id` but no `project_id` is EXCLUDED,
/// not matched loosely: the composite key is the scenario's identity
/// (module doc), and treating a half-key as a match would let evidence
/// authored against one spec root silently cover a same-named scenario
/// in another.
pub fn evidenced_scenarios(ctx: &GateContext) -> BTreeSet<(ProjectId, ScenarioId)> {
    ctx.evidence
        .iter()
        .filter(|record| record.verification_verdict().is_some())
        .filter_map(|record| Some((record.project_id.clone()?, record.scenario_id.clone()?)))
        .collect()
}

/// The divergence fold's live-binding input, derived through the ONE
/// shared derivation `canon divergences list` uses
/// ([`canon_store::fold::live_bindings_of`]) so the two surfaces cannot
/// disagree about which scenarios are open.
fn live_bindings(
    ctx: &GateContext,
) -> BTreeMap<(ProjectId, ScenarioId), canon_model::fold::BindingSnapshot> {
    canon_store::fold::live_bindings_of(&ctx.evidence)
}

/// Whether a folded divergence state counts as mismatched work, and how
/// to say so. `Resolved` and un-expired `Deferred` are the only states
/// that do not — an expired `Deferred` already folds to
/// `StillDivergent` upstream, so it needs no arm here.
fn mismatch_detail(state: &FoldedState) -> Option<String> {
    match state {
        FoldedState::Open => Some("spec has an open divergence — implementation does not match the spec".to_string()),
        FoldedState::StillDivergent => Some("spec divergence was re-checked and is still divergent".to_string()),
        // The staleest resolution state: the record claims Resolved, but
        // the app sha it resolved against has moved. Included
        // deliberately — a resolution that no longer binds is a mismatch
        // nobody has looked at since.
        FoldedState::ResolvedInvalid => {
            Some("spec divergence is marked resolved against an app sha that has since moved — the resolution no longer binds".to_string())
        }
        FoldedState::Resolved | FoldedState::Deferred { .. } | FoldedState::Accepted { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::LintPolicy;
    use crate::policy::{PolicyField, StalenessPolicy};
    use canon_model::DivergenceFields;
    use canon_model::{
        Actor, Divergence, DivergenceStatus, Envelope, RecordKind, RoleId, SpecDigest,
        SubjectStatus, TotalOrder,
    };

    const PROJECT: &str = "platformer";

    fn project() -> ProjectId {
        ProjectId::parse(PROJECT).unwrap()
    }

    fn scenario(id: &str, subject: Option<&str>) -> Scenario {
        let envelope = Envelope::new(
            1,
            RecordKind::Scenario,
            Utc::now(),
            Actor::new("canon", RoleId::parse("implementer").unwrap()),
        );
        let mut s = Scenario::new(
            envelope,
            project(),
            ScenarioId::parse(id).unwrap(),
            "t",
            "d",
            SpecDigest::of(b"bytes"),
        );
        s.subject_id = subject.map(|x| SubjectId::parse(x).unwrap());
        s
    }

    /// A SCENARIO-keyed record carrying the composite key — the shape
    /// `canon evidence add --scenario --project` now produces.
    fn evidence(scenario_id: &str, verdict: EvidenceVerdict) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent-a", RoleId::parse("implementer").unwrap()),
        );
        EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse(scenario_id).unwrap()),
            None,
            verdict,
        )
        .with_project_id(project())
    }

    fn divergence(scenario_id: &str, status: DivergenceStatus) -> Divergence {
        let envelope = Envelope::new(
            1,
            RecordKind::Divergence,
            Utc::now(),
            Actor::new("reviewer-1", RoleId::parse("reviewer").unwrap()),
        );
        Divergence::new(DivergenceFields {
            envelope,
            project_id: project(),
            scenario_id: ScenarioId::parse(scenario_id).unwrap(),
            sha: canon_model::Sha::parse("a".repeat(40)).unwrap(),
            status,
            run_seq: TotalOrder::from(1u64),
            round: 1,
            reviewer: "reviewer-1".into(),
            detail: "d".into(),
        })
    }

    fn subject(id: &str, status: SubjectStatus) -> Subject {
        let envelope = Envelope::new(
            1,
            RecordKind::Subject,
            Utc::now(),
            Actor::new("canon", RoleId::parse("implementer").unwrap()),
        );
        Subject::new(
            envelope,
            SubjectId::parse(id).unwrap(),
            "t",
            "s",
            "dev",
            status,
            RoleId::parse("implementer").unwrap(),
        )
    }

    /// The `lint` section that asks what `section` asks.
    fn lint_of(section: &SpecCoverage) -> LintPolicy {
        let SpecCoverage::Active {
            require_evidence,
            scope,
            exclude_lanes,
            require_cases,
            require_review,
            disallow_unowned,
            ..
        } = section
        else {
            return LintPolicy::default();
        };
        let statuses = |scope: &[SubjectStatus]| {
            if scope.is_empty() {
                return "all".to_string();
            }
            let names: Vec<&str> = scope
                .iter()
                .map(|status| crate::policy::subject_status_name(*status))
                .collect();
            format!("[{}]", names.join(", "))
        };
        let scoped = statuses(scope);
        let mut rules = vec![format!(
            "evidence-steps: {{ level: error, options: {{ scope: {scoped} }} }}"
        )];
        if *require_evidence {
            rules.extend(
                ["evidence-missing", "evidence-divergent"].map(|rule| {
                    format!("{rule}: {{ level: error, options: {{ scope: {scoped} }} }}")
                }),
            );
        }
        if !require_cases.is_empty() {
            rules.push(format!(
                "case-missing: {{ level: error, options: {{ scope: {scoped}, cases: [{}] }} }}",
                require_cases.join(", ")
            ));
        }
        if let Some(review) = require_review {
            let scope = statuses(&review.scope);
            let distinct = review.distinct_actor;
            rules.push(format!(
                "review-missing: {{ level: error, options: {{ scope: {scope}, distinct_actor: {distinct} }} }}"
            ));
            if review.block_on_findings {
                rules.push(format!(
                    "open-blocker: {{ level: error, options: {{ scope: {scope} }} }}"
                ));
                rules.push(format!(
                    "blocker-unverified: {{ level: error, options: {{ scope: {scope}, distinct_actor: {distinct} }} }}"
                ));
            }
        }
        if *disallow_unowned {
            rules.push("scenario-unowned: error".to_string());
        }
        LintPolicy::always(&format!(
            "{{ exclude_lanes: [{}], rules: {{ {} }} }}",
            exclude_lanes.join(", "),
            rules.join(", ")
        ))
    }

    fn policy(spec_coverage: Option<SpecCoverage>) -> crate::policy::PolicyResolution {
        crate::policy::PolicyResolution {
            trust_required: BTreeMap::new(),
            trust_sample: BTreeMap::new(),
            staleness: StalenessPolicy {
                mode: crate::policy::StalenessMode::Require,
                max_commits_behind: PolicyField::Flat(50),
                surface_scoped: PolicyField::Flat(true),
            },
            risk_routing: BTreeMap::new(),
            risk_tiers: BTreeMap::new(),
            lint: spec_coverage
                .as_ref()
                .map_or_else(LintPolicy::default, lint_of),
            spec_coverage,
            evidence_binding: None,
            reviews: None,
            test_targets: crate::policy::TestTargetsMode::default(),
            diagnostics: Vec::new(),
        }
    }

    struct Corpus {
        scenarios: Vec<Scenario>,
        evidence: Vec<EvidenceRecord>,
        audits: Vec<EvidenceRecord>,
        divergences: Vec<Divergence>,
        subjects: Vec<Subject>,
        changes: Vec<canon_model::Change>,
        reviews: Vec<canon_model::Review>,
        findings: Vec<canon_model::Finding>,
    }

    impl Corpus {
        fn new() -> Self {
            Self {
                scenarios: Vec::new(),
                evidence: Vec::new(),
                audits: Vec::new(),
                divergences: Vec::new(),
                subjects: Vec::new(),
                changes: Vec::new(),
                reviews: Vec::new(),
                findings: Vec::new(),
            }
        }
    }

    fn context(corpus: Corpus, spec_coverage: Option<SpecCoverage>) -> GateContext {
        GateContext {
            ctx: crate::context::GateCtx {
                repo: "/tmp/repo".into(),
                ledger_root: "/tmp/repo/.canon/ledger".into(),
            },
            policy: policy(spec_coverage),
            evidence: corpus.evidence,
            audits: corpus.audits,
            scenarios: corpus.scenarios,
            divergences: corpus.divergences,
            subjects: corpus.subjects,
            changes: corpus.changes,
            reviews: corpus.reviews,
            findings: corpus.findings,
            violations: Vec::new(),
            corpus_violations: Vec::new(),
            review_record_violations: Vec::new(),
            tombstoned_scenarios: BTreeSet::default(),
            change_states: Vec::new(),
            scenario_states: Vec::new(),
            set_aside: crate::set_aside::SetAside::default(),
            judge_brief_review: None,
            scenario_written: None,
            softened: std::sync::Mutex::default(),
            strategy_items: Vec::new(),
            promoted_operations: std::collections::BTreeSet::new(),
            code_tree: None,
            derived: crate::derived::Derived::default(),
            now: Utc::now(),
        }
    }

    fn run(corpus: Corpus, spec_coverage: Option<SpecCoverage>) -> Vec<Violation> {
        SpecCoverageCheck.run(&context(corpus, spec_coverage))
    }

    fn active(scope: Vec<SubjectStatus>) -> Option<SpecCoverage> {
        Some(SpecCoverage::Active {
            require_evidence: true,
            scope,
            exclude_lanes: Vec::new(),
            require_cases: Vec::new(),
            require_review: None,
            require_audit: None,
            require_ci_run: None,
            require_proof: None,
            disallow_unowned: false,
            disallow_dangling_references: false,
        })
    }

    fn requiring(cases: &[&str], exclude_lanes: &[&str]) -> Option<SpecCoverage> {
        Some(SpecCoverage::Active {
            require_evidence: false,
            scope: Vec::new(),
            exclude_lanes: exclude_lanes
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
            require_cases: cases.iter().map(std::string::ToString::to_string).collect(),
            require_review: None,
            require_audit: None,
            require_ci_run: None,
            require_proof: None,
            disallow_unowned: false,
            disallow_dangling_references: false,
        })
    }

    fn with_case(mut s: Scenario, case: &str) -> Scenario {
        s.case = Some(case.to_string());
        s
    }

    /// The gap this axis exists for: a surface whose every scenario is
    /// attested still names no failure path, and evidence presence alone
    /// reads it as fully covered. Only the golden-path surface is
    /// reported; a surface with a failure case passes.
    #[test]
    fn a_surface_with_only_happy_scenarios_is_reported_for_the_missing_case() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![
            with_case(scenario("cart.add.01", None), "happy"),
            with_case(scenario("cart.add.02", None), "happy"),
            with_case(scenario("cart.pay.01", None), "happy"),
            with_case(scenario("cart.pay.02", None), "failure"),
        ];
        let violations = run(corpus, requiring(&["failure"], &[]));
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(violations[0].subject, "cart.add");
        assert!(
            violations[0].detail.contains("@case:failure")
                && violations[0].detail.contains("2 in-scope"),
            "{}",
            violations[0].detail
        );
    }

    /// Untagged scenarios satisfy no case: an unclassified corpus must
    /// report every surface, never pass because it saw no tags.
    #[test]
    fn untagged_scenarios_satisfy_no_required_case() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("cart.add.01", None)];
        assert_eq!(run(corpus, requiring(&["failure"], &[])).len(), 1);
    }

    /// A failure scenario that is out of scope (an excluded lane) does
    /// not count for its surface; the requirement reads the same
    /// in-scope set the evidence check does.
    #[test]
    fn an_excluded_failure_scenario_does_not_satisfy_its_surface() {
        let mut corpus = Corpus::new();
        let mut process = with_case(scenario("cart.add.02", None), "failure");
        process.lane = Some("process".to_string());
        corpus.scenarios = vec![with_case(scenario("cart.add.01", None), "happy"), process];
        let violations = run(corpus, requiring(&["failure"], &["process"]));
        assert_eq!(violations.len(), 1);
        assert!(
            violations[0].detail.contains("1 in-scope"),
            "{}",
            violations[0].detail
        );
    }

    /// Re-tagging a scenario supersedes its old generation: the case
    /// read is the LATEST one, so adding `@case:failure` and re-syncing
    /// clears the gap.
    #[test]
    fn the_latest_scenario_generation_decides_its_case() {
        let mut corpus = Corpus::new();
        let stale = with_case(scenario("cart.add.01", None), "happy");
        let mut fresh = with_case(scenario("cart.add.01", None), "failure");
        fresh.envelope.at = stale.envelope.at + chrono::Duration::seconds(1);
        corpus.scenarios = vec![stale, fresh];
        assert!(run(corpus, requiring(&["failure"], &[])).is_empty());
    }

    /// The upgrade path every existing consumer takes: a corpus full of
    /// unevidenced scenarios, no policy section, zero violations.
    #[test]
    fn an_absent_policy_section_derives_nothing_even_with_an_unevidenced_corpus() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None), scenario("p.b.01", None)];
        assert!(run(corpus, None).is_empty());
    }

    #[test]
    fn require_evidence_false_is_also_silent() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        assert!(run(
            corpus,
            Some(SpecCoverage::Active {
                require_evidence: false,
                scope: Vec::new(),
                exclude_lanes: Vec::new(),
                require_cases: Vec::new(),
                require_review: None,
                require_audit: None,
                require_ci_run: None,
                require_proof: None,
                disallow_unowned: false,
                disallow_dangling_references: false,
            })
        )
        .is_empty());
    }

    /// The defect the whole change exists for: a spec nobody attested
    /// to used to be invisible to every check.
    #[test]
    fn a_scenario_with_no_evidence_is_reported() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];

        let out = run(corpus, active(Vec::new()));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].class, FailureClass::UncoveredCell);
        assert_eq!(out[0].subject, "p.a.01");
    }

    #[test]
    fn an_excluded_lane_is_out_of_scope_after_subject_scope() {
        let mut corpus = Corpus::new();
        let mut excluded = scenario("p.a.01", None);
        excluded.lane = Some("process".to_string());
        corpus.scenarios = vec![excluded];
        let policy = Some(SpecCoverage::Active {
            require_evidence: true,
            scope: Vec::new(),
            exclude_lanes: vec!["process".to_string()],
            require_cases: Vec::new(),
            require_review: None,
            require_audit: None,
            require_ci_run: None,
            require_proof: None,
            disallow_unowned: false,
            disallow_dangling_references: false,
        });
        assert!(run(corpus, policy).is_empty());
    }

    #[test]
    fn an_unlisted_lane_remains_in_scope() {
        let mut corpus = Corpus::new();
        let mut scenario = scenario("p.a.01", None);
        scenario.lane = Some("behavior".to_string());
        corpus.scenarios = vec![scenario];
        let policy = Some(SpecCoverage::Active {
            require_evidence: true,
            scope: Vec::new(),
            exclude_lanes: vec!["process".to_string()],
            require_cases: Vec::new(),
            require_review: None,
            require_audit: None,
            require_ci_run: None,
            require_proof: None,
            disallow_unowned: false,
            disallow_dangling_references: false,
        });
        assert_eq!(run(corpus, policy).len(), 1);
    }

    #[test]
    fn absent_exclude_lanes_preserves_existing_coverage_behavior() {
        let mut corpus = Corpus::new();
        let mut scenario = scenario("p.a.01", None);
        scenario.lane = Some("process".to_string());
        corpus.scenarios = vec![scenario];
        assert_eq!(run(corpus, active(Vec::new())).len(), 1);
    }

    #[test]
    fn an_evidenced_scenario_is_clean() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        corpus.evidence = vec![evidence("p.a.01", EvidenceVerdict::Faithful)];
        assert!(run(corpus, active(Vec::new())).is_empty());
    }

    /// The composite key is the scenario's identity: evidence missing a
    /// `project_id` must NOT satisfy the join, or evidence authored
    /// against one spec root would silently cover a same-named scenario
    /// in another.
    #[test]
    fn evidence_without_a_project_id_does_not_cover_a_scenario() {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("a", RoleId::parse("implementer").unwrap()),
        );
        let half_keyed = EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse("p.a.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );

        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        corpus.evidence = vec![half_keyed];

        let out = run(corpus, active(Vec::new()));
        assert_eq!(out.len(), 1, "a half key is not a match");
    }

    #[test]
    fn an_open_divergence_on_an_evidenced_scenario_is_mismatched_work() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        corpus.evidence = vec![evidence("p.a.01", EvidenceVerdict::Faithful)];
        corpus.divergences = vec![divergence("p.a.01", DivergenceStatus::Open)];

        let out = run(corpus, active(Vec::new()));
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn a_resolved_divergence_is_not_mismatched_work() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        corpus.evidence = vec![evidence("p.a.01", EvidenceVerdict::Faithful)];
        corpus.divergences = vec![divergence("p.a.01", DivergenceStatus::Resolved)];
        assert!(run(corpus, active(Vec::new())).is_empty());
    }

    #[test]
    fn a_divergent_latest_verdict_is_mismatched_work() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        corpus.evidence = vec![evidence("p.a.01", EvidenceVerdict::Divergent)];

        let out = run(corpus, active(Vec::new()));
        assert_eq!(out.len(), 1);
        assert!(out[0].detail.contains("divergent"), "{}", out[0].detail);
    }

    /// One scenario yields at most one violation — an unevidenced
    /// scenario must not also be reported for whatever divergence rows
    /// happen to name it.
    #[test]
    fn one_scenario_is_never_double_counted() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        corpus.divergences = vec![divergence("p.a.01", DivergenceStatus::Open)];

        let out = run(corpus, active(Vec::new()));
        assert_eq!(
            out.len(),
            1,
            "unimplemented wins; the divergence arm must not fire too: {out:?}"
        );
    }

    /// canon's ledger is append-only, so re-running `canon inventory
    /// sync` after a `.feature` edit leaves BOTH generations of a
    /// `Scenario` on disk. Measured on canon's own corpus at authoring
    /// time: 22 rows for 16 distinct keys. Unfolded, one scenario would
    /// be judged twice — and the STALE generation would decide `scope`,
    /// so a scenario that just gained an `@subject:` tag would still be
    /// measured against its untagged row.
    #[test]
    fn a_resynced_scenario_is_judged_once_on_its_latest_generation() {
        let stale = scenario("p.a.01", None);
        let mut fresh = scenario("p.a.01", Some("live"));
        fresh.envelope.at = stale.envelope.at + chrono::Duration::seconds(1);

        let mut corpus = Corpus::new();
        corpus.scenarios = vec![stale, fresh];
        corpus.subjects = vec![subject("live", SubjectStatus::Building)];

        let out = run(corpus, active(vec![SubjectStatus::Building]));
        assert_eq!(
            out.len(),
            1,
            "one scenario, one violation — the stale row must not be judged too: {out:?}"
        );
    }

    /// A scenario re-tagged from one subject to another belongs only to
    /// the new one: its stale generation still names the old subject on
    /// disk, and reading that row would keep shipping `old` gated on
    /// work it no longer owns.
    #[test]
    fn subject_scenarios_follow_the_latest_tag_generation() {
        let stale = scenario("p.a.01", Some("old"));
        let mut fresh = scenario("p.a.01", Some("new"));
        fresh.envelope.at = stale.envelope.at + chrono::Duration::seconds(1);
        let other = scenario("p.a.02", Some("old"));

        let mut corpus = Corpus::new();
        corpus.scenarios = vec![stale, fresh, other];
        let ctx = context(corpus, None);
        let ids = |s: &str| {
            subject_scenarios(&ctx, &SubjectId::parse(s).unwrap())
                .into_iter()
                .map(|sc| sc.scenario_id.as_str().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("old"), vec!["p.a.02".to_string()]);
        assert_eq!(ids("new"), vec!["p.a.01".to_string()]);
    }

    // ── scope ──

    #[test]
    fn scope_narrows_to_subjects_in_the_named_statuses() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![
            scenario("p.a.01", Some("live")),
            scenario("p.b.01", Some("done")),
        ];
        corpus.subjects = vec![
            subject("live", SubjectStatus::Building),
            subject("done", SubjectStatus::Shipped),
        ];

        let out = run(corpus, active(vec![SubjectStatus::Building]));
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].subject, "p.a.01",
            "only the building subject's scenario blocks"
        );
    }

    /// A configured scope excludes unlinked scenarios; an EMPTY scope
    /// means corpus-wide. Reading an omitted scope the other way would
    /// silently disable the check.
    #[test]
    fn an_unlinked_scenario_is_out_of_scope_only_when_a_scope_is_configured() {
        let mut with_scope = Corpus::new();
        with_scope.scenarios = vec![scenario("p.a.01", None)];
        assert!(run(with_scope, active(vec![SubjectStatus::Building])).is_empty());

        let mut no_scope = Corpus::new();
        no_scope.scenarios = vec![scenario("p.a.01", None)];
        assert_eq!(run(no_scope, active(Vec::new())).len(), 1);
    }

    #[test]
    fn a_dangling_subject_link_is_reported_rather_than_skipped() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", Some("ghost"))];

        let out = run(corpus, active(vec![SubjectStatus::Building]));
        assert_eq!(out.len(), 1);
    }

    // ── refusals ──

    /// A poisoned section must not behave like an absent one, or a typo
    /// silently equals never opting in.
    #[test]
    fn a_poisoned_policy_section_refuses_instead_of_passing() {
        let out = run(
            Corpus::new(),
            Some(SpecCoverage::Invalid {
                detail: "bad scope".to_string(),
            }),
        );
        assert_eq!(out.len(), 1);
        assert!(out[0].detail.contains("unusable"), "{}", out[0].detail);
    }

    // ── require_review (issue #2) ──

    use crate::policy::RequireReview;
    use canon_model::{
        Finding, FindingDisposition, FindingSeverity, ProvenanceRef, Review, StatusOverride,
        WaivedViolation,
    };

    fn reviewing(scope: Vec<SubjectStatus>, distinct_actor: bool) -> Option<SpecCoverage> {
        reviewing_with(RequireReview {
            scope,
            distinct_actor,
            block_on_findings: true,
        })
    }

    fn reviewing_with(review: RequireReview) -> Option<SpecCoverage> {
        Some(SpecCoverage::Active {
            require_evidence: false,
            scope: Vec::new(),
            exclude_lanes: vec!["process".to_string()],
            require_cases: Vec::new(),
            require_review: Some(review),
            require_audit: None,
            require_ci_run: None,
            require_proof: None,
            disallow_unowned: false,
            disallow_dangling_references: false,
        })
    }

    /// A review of `scenario_id` pinned the way `pinned_corpus` reads: the
    /// fixture scenario's file digest and the implementer's faithful
    /// evidence, which bound nothing.
    fn review(scenario_id: &str, reviewer: &str, actor: &str) -> Review {
        let envelope = Envelope::new(
            1,
            RecordKind::Review,
            Utc::now(),
            Actor::new(actor, RoleId::parse("reviewer").unwrap()),
        );
        let mut review = Review::new(
            envelope,
            project(),
            ScenarioId::parse(scenario_id).unwrap(),
            reviewer,
            "pin-1",
            ProvenanceRef::OriginalSpecRef("spec".into()),
        );
        review.pins = Some(canon_model::ReviewPins {
            scenario_digest: SpecDigest::of(b"bytes"),
            scenario_digest_scope: canon_model::PinnedSpec::File,
            checks: Some(vec![canon_model::CheckPin::for_verification(
                Some("implementer".into()),
                EvidenceVerdict::Faithful,
                Vec::new(),
            )]),
            evidence: Vec::new(),
        });
        review
    }

    fn finding(
        change: &str,
        seq: u32,
        severity: FindingSeverity,
        disposition: FindingDisposition,
        at_offset: i64,
    ) -> Finding {
        let mut envelope = Envelope::new(
            1,
            RecordKind::Finding,
            Utc::now(),
            Actor::new("reviewer-1", RoleId::parse("reviewer").unwrap()),
        );
        envelope.at += chrono::Duration::seconds(at_offset);
        let f = Finding::new(
            envelope,
            ChangeId::parse(change).unwrap(),
            1,
            seq,
            severity,
            "reviewer-1",
            "unbounded wait",
        );
        match disposition {
            FindingDisposition::Open => f,
            FindingDisposition::Fixed => {
                f.fixed_by(canon_model::Sha::parse("b".repeat(40)).unwrap())
            }
            FindingDisposition::Rejected => f.rejected(),
            FindingDisposition::Deferred => f.deferred(),
        }
    }

    fn verifying_subject(id: &str, changes: &[&str]) -> Subject {
        subject(id, SubjectStatus::Verifying).with_change_ids(
            changes
                .iter()
                .map(|c| ChangeId::parse(*c).unwrap())
                .collect(),
        )
    }

    /// The issue's own scenario: implementer evidence, no review, subject
    /// at `verifying`. Clean before 0.12; `unreviewed-promotion` now.
    #[test]
    fn an_in_scope_scenario_without_a_review_is_unreviewed_promotion() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![
            scenario("p.a.01", Some("live")),
            scenario("p.b.01", Some("wip")),
        ];
        corpus.subjects = vec![
            subject("live", SubjectStatus::Verifying),
            subject("wip", SubjectStatus::Building),
        ];
        corpus.evidence = vec![evidence("p.a.01", EvidenceVerdict::Faithful)];

        let out = run(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].class, FailureClass::UnreviewedPromotion);
        assert_eq!(
            out[0].subject, "p.a.01",
            "the building subject is out of review scope"
        );
    }

    #[test]
    fn a_review_by_the_evidence_actor_counts_only_without_distinct_actor() {
        let corpus = || {
            let mut c = Corpus::new();
            c.scenarios = vec![scenario("p.a.01", Some("live"))];
            c.subjects = vec![subject("live", SubjectStatus::Verifying)];
            c.evidence = vec![evidence("p.a.01", EvidenceVerdict::Faithful)];
            // `agent-a` attested the evidence; a review naming another
            // reviewer but authored BY agent-a is still self-review.
            c.reviews = vec![
                review("p.a.01", "agent-a", "agent-a"),
                review("p.a.01", "someone-else", "agent-a"),
            ];
            c
        };
        let out = run(
            corpus(),
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(
            out[0].detail.contains("`agent-a`") && out[0].detail.contains("distinct_actor"),
            "{}",
            out[0].detail
        );

        assert!(run(
            corpus(),
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), false)
        )
        .is_empty());
    }

    #[test]
    fn a_review_from_an_evidence_session_does_not_count_and_a_missing_session_never_matches() {
        let session = |s: &str| canon_model::SessionId::parse(s).unwrap();
        let corpus = |evidence_session: Option<&str>, review_session: Option<&str>| {
            let mut c = Corpus::new();
            c.scenarios = vec![scenario("p.a.01", Some("live"))];
            c.subjects = vec![subject("live", SubjectStatus::Verifying)];
            let mut e = evidence("p.a.01", EvidenceVerdict::Faithful);
            e.envelope.actor.session_id = evidence_session.map(session);
            c.evidence = vec![e];
            let mut r = review("p.a.01", "reviewer-2", "reviewer-2");
            r.envelope.actor.session_id = review_session.map(session);
            c.reviews = vec![r];
            c
        };
        let distinct = || reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true);

        // Another actor id, but the same session: the implementer
        // re-labelled itself. The detail names the session rule.
        let out = run(corpus(Some("s-impl"), Some("s-impl")), distinct());
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].class, FailureClass::UnreviewedPromotion);

        // A different session, or a session missing on either side,
        // leaves the actor rule alone in charge.
        assert!(run(corpus(Some("s-impl"), Some("s-review")), distinct()).is_empty());
        assert!(run(corpus(None, Some("s-impl")), distinct()).is_empty());
        assert!(run(corpus(Some("s-impl"), None), distinct()).is_empty());
        // Without distinct_actor no identity rule applies.
        assert!(run(
            corpus(Some("s-impl"), Some("s-impl")),
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), false)
        )
        .is_empty());
    }

    #[test]
    fn a_distinct_review_passes_and_an_excluded_lane_needs_none() {
        let mut corpus = Corpus::new();
        let mut process = scenario("p.b.01", Some("live"));
        process.lane = Some("process".to_string());
        corpus.scenarios = vec![scenario("p.a.01", Some("live")), process];
        corpus.subjects = vec![subject("live", SubjectStatus::Shipped)];
        corpus.evidence = vec![evidence("p.a.01", EvidenceVerdict::Faithful)];
        corpus.reviews = vec![review("p.a.01", "reviewer-2", "reviewer-2")];
        assert!(run(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true)
        )
        .is_empty());
    }

    /// One verifying subject owning `p.a.01`, with implementer evidence,
    /// under `require_review` with `distinct_actor`. Its records carry a
    /// fixed `at`, so every call builds byte-identical records (and the
    /// same pins).
    fn pinned_corpus() -> GateContext {
        let fixed: chrono::DateTime<Utc> = "2026-10-01T00:00:00Z".parse().unwrap();
        let mut corpus = Corpus::new();
        let mut s = scenario("p.a.01", Some("live"));
        s.envelope.at = fixed;
        let mut e = evidence("p.a.01", EvidenceVerdict::Faithful);
        e.envelope.at = fixed;
        corpus.scenarios = vec![s];
        corpus.subjects = vec![subject("live", SubjectStatus::Verifying)];
        corpus.evidence = vec![e];
        context(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        )
    }

    /// A review by `reviewer`, `offset` seconds after now, pinned to what
    /// `ctx` holds at that moment.
    fn pinned_review(
        ctx: &GateContext,
        reviewer: &str,
        outcome: canon_model::ReviewOutcome,
        offset: i64,
    ) -> Review {
        let mut r = review("p.a.01", reviewer, reviewer);
        r.envelope.at += chrono::Duration::seconds(offset);
        r.pins = Some(crate::freshness::current_pins(
            ctx,
            latest_scenarios(ctx)[0],
        ));
        r.outcome = outcome;
        r
    }

    /// review.add.22/23 (0.15 D1): a pinned review counts while its pins match, and turns
    /// stale, naming what changed, when the scenario's source digest or
    /// its latest evidence moves on.
    #[test]
    fn a_pinned_review_counts_only_while_its_spec_and_evidence_are_current() {
        use canon_model::ReviewOutcome::Signed;
        let mut ctx = pinned_corpus();
        let review = pinned_review(&ctx, "reviewer-2", Signed, 1);
        assert_eq!(
            review.pins.as_ref().unwrap().checks.as_ref().unwrap().len(),
            1,
            "the latest implementer record's verdict and checks are pinned"
        );
        ctx.reviews.push(review);
        assert!(
            SpecCoverageCheck.run(&ctx).is_empty(),
            "a current pinned review qualifies"
        );

        // The .feature file changed and was re-synced.
        let mut spec_changed = pinned_corpus();
        spec_changed.reviews = ctx.reviews.clone();
        let mut edited = scenario("p.a.01", Some("live"));
        edited.envelope.at += chrono::Duration::seconds(5);
        edited.source_digest = SpecDigest::of(b"edited bytes");
        spec_changed.scenarios.push(edited);
        let out = SpecCoverageCheck.run(&spec_changed);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].class, FailureClass::UnreviewedPromotion);
        let gap =
            crate::review_gate::review_gap(&spec_changed, latest_scenarios(&spec_changed)[0], true)
                .unwrap();
        assert_eq!(gap.kind, crate::review_gate::ReviewGapKind::Stale);

        // The suite was recorded again with the same verdict from the same
        // checks (0.23 D5): the review stays current.
        let mut reattested = pinned_corpus();
        reattested.reviews = ctx.reviews.clone();
        let mut again = evidence("p.a.01", EvidenceVerdict::Faithful);
        again.envelope.at += chrono::Duration::seconds(5);
        reattested.evidence.push(again);
        assert!(
            SpecCoverageCheck.run(&reattested).is_empty(),
            "the same verdict from the same checks keeps the review"
        );

        // A different verdict stales it.
        let mut flipped = pinned_corpus();
        flipped.reviews = ctx.reviews.clone();
        let mut flip = evidence("p.a.01", EvidenceVerdict::Divergent);
        flip.envelope.at += chrono::Duration::seconds(5);
        flipped.evidence.push(flip);
        let out = SpecCoverageCheck.run(&flipped);
        assert_eq!(out.len(), 1, "{out:?}");

        // So do different checks: a new case bound to the scenario.
        let mut rechecked = pinned_corpus();
        rechecked.reviews = ctx.reviews.clone();
        let mut more = evidence("p.a.01", EvidenceVerdict::Faithful);
        more.envelope.at += chrono::Duration::seconds(5);
        more.attachments = vec![canon_model::EvidenceAttachment {
            path: "reports/junit.xml".into(),
            sha256: "a".repeat(64),
            format: Some(canon_model::ReportFormat::Junit),
            case: Some("p.a.01 holds".into()),
            outcome: Some(canon_model::ReportOutcome::Passed),
            test_file: None,
            test_symbol: None,
        }];
        rechecked.evidence.push(more);
        assert!(!SpecCoverageCheck.run(&rechecked).is_empty());

        // Both.
        let mut both = flipped;
        both.scenarios = spec_changed.scenarios.clone();
        both.invalidate_derived();
        assert!(!SpecCoverageCheck.run(&both).is_empty());

        // Reviewing again pins the new state and clears it.
        let fresh = pinned_review(&both, "reviewer-2", Signed, 10);
        both.reviews.push(fresh);
        both.invalidate_derived();
        assert!(SpecCoverageCheck.run(&both).is_empty());
    }

    /// review.add.20 (0.15 D1): the pin of a scenario whose record has no digest of its own is its file's source digest.
    #[test]
    fn review_add_20_a_record_without_its_own_digest_is_pinned_by_its_files_source_digest() {
        let ctx = pinned_corpus();
        let record = latest_scenarios(&ctx)[0];
        assert_eq!(record.scenario_digest, None);
        let pins = crate::freshness::current_pins(&ctx, record);
        assert_eq!(
            (pins.scenario_digest_scope, &pins.scenario_digest),
            (canon_model::PinnedSpec::File, &record.source_digest)
        );
    }

    /// review.add.28 (0.15 D1): a review pins the scenario's own digest when
    /// its record has one, so a re-sync that moves only the file digest (a
    /// sibling changed) leaves it current, while a moved scenario digest
    /// stales it with wording that names the scenario. A review pinned to
    /// the file digest keeps being compared with the file digest, even
    /// once the record gains a scenario digest.
    #[test]
    fn a_spec_pin_is_compared_like_for_like() {
        use canon_model::PinnedSpec;
        use canon_model::ReviewOutcome::Signed;
        let resynced = |ctx: &mut GateContext, offset: i64, file: &[u8], own: Option<&[u8]>| {
            let mut s = scenario("p.a.01", Some("live"));
            s.envelope.at += chrono::Duration::seconds(offset);
            s.source_digest = SpecDigest::of(file);
            s.scenario_digest = own.map(SpecDigest::of);
            ctx.scenarios.push(s);
            ctx.invalidate_derived();
        };

        let mut ctx = pinned_corpus();
        resynced(&mut ctx, 1, b"file v1", Some(b"own v1"));
        let review = pinned_review(&ctx, "reviewer-2", Signed, 2);
        let pins = review.pins.clone().unwrap();
        assert_eq!(
            (pins.scenario_digest_scope, pins.scenario_digest),
            (PinnedSpec::Scenario, SpecDigest::of(b"own v1"))
        );
        ctx.reviews.push(review);
        resynced(
            &mut ctx,
            3,
            b"file v2: a sibling was appended",
            Some(b"own v1"),
        );
        assert!(
            SpecCoverageCheck.run(&ctx).is_empty(),
            "a sibling's change leaves a scenario pin current"
        );
        resynced(&mut ctx, 4, b"file v3", Some(b"own v2"));
        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(out.len(), 1, "{out:?}");

        // A review pinned before the record had a scenario digest is a file
        // pin: the field appearing does not stale it, a file change does.
        let mut ctx = pinned_corpus();
        resynced(&mut ctx, 1, b"file v1", None);
        let review = pinned_review(&ctx, "reviewer-2", Signed, 2);
        assert_eq!(
            review.pins.as_ref().unwrap().scenario_digest_scope,
            PinnedSpec::File
        );
        ctx.reviews.push(review);
        resynced(&mut ctx, 3, b"file v1", Some(b"own v1"));
        assert!(
            SpecCoverageCheck.run(&ctx).is_empty(),
            "gaining a scenario digest does not stale a file pin"
        );
        resynced(&mut ctx, 4, b"file v2", Some(b"own v1"));
        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(out.len(), 1, "{out:?}");
    }

    /// A pinned review of a scenario with no evidence pins an empty list,
    /// and the first evidence record makes it stale.
    #[test]
    fn a_review_pinned_before_any_evidence_turns_stale_when_evidence_arrives() {
        let mut ctx = pinned_corpus();
        ctx.evidence.clear();
        let review = pinned_review(&ctx, "reviewer-2", canon_model::ReviewOutcome::Signed, 1);
        assert_eq!(review.pins.as_ref().unwrap().checks, Some(Vec::new()));
        ctx.reviews.push(review);
        assert!(SpecCoverageCheck.run(&ctx).is_empty());
        ctx.evidence
            .push(evidence("p.a.01", EvidenceVerdict::Faithful));
        ctx.invalidate_derived();
        assert_eq!(SpecCoverageCheck.run(&ctx).len(), 1);
    }

    /// review.add.24/25 (0.15 D4): only `signed` qualifies. The latest review per reviewer
    /// wins, so a reviewer who signed and then recorded `indeterminate`
    /// is a gap; another reviewer's current signed review still counts.
    #[test]
    fn only_a_signed_latest_review_per_reviewer_qualifies() {
        use canon_model::ReviewOutcome::{Indeterminate, Signed, Unavailable};
        let base = pinned_corpus();
        let with = |reviews: Vec<Review>| {
            let mut ctx = pinned_corpus();
            ctx.reviews = reviews;
            ctx
        };

        let ctx = with(vec![
            pinned_review(&base, "reviewer-2", Indeterminate, 1),
            pinned_review(&base, "reviewer-3", Unavailable, 1),
        ]);
        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].class, FailureClass::UnreviewedPromotion);
        assert_eq!(
            crate::review_gate::review_gap(&ctx, latest_scenarios(&ctx)[0], true)
                .unwrap()
                .kind,
            crate::review_gate::ReviewGapKind::Unsigned
        );
        // Not even without distinct_actor: an unsigned review is never an approval.
        let mut lax = with(vec![pinned_review(&base, "reviewer-2", Indeterminate, 1)]);
        lax.policy = policy(reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), false));
        assert_eq!(SpecCoverageCheck.run(&lax).len(), 1);

        // Signed, then indeterminate, by the same reviewer: the later one wins.
        let ctx = with(vec![
            pinned_review(&base, "reviewer-2", Signed, 1),
            pinned_review(&base, "reviewer-2", Indeterminate, 2),
        ]);
        assert!(SpecCoverageCheck.run(&ctx)[0]
            .detail
            .contains("`reviewer-2` indeterminate"));
        // ...and the other way round, the later signature counts.
        let ctx = with(vec![
            pinned_review(&base, "reviewer-2", Indeterminate, 1),
            pinned_review(&base, "reviewer-2", Signed, 2),
        ]);
        assert!(SpecCoverageCheck.run(&ctx).is_empty());
        // Another reviewer's signature is untouched by one reviewer's indeterminate run.
        let ctx = with(vec![
            pinned_review(&base, "reviewer-3", Signed, 1),
            pinned_review(&base, "reviewer-2", Indeterminate, 2),
        ]);
        assert!(SpecCoverageCheck.run(&ctx).is_empty());
    }

    /// gate.check.40 (0.23 D6): a review pinned before 0.23 (to evidence
    /// record ids, or to nothing at all) is not comparable: it does not
    /// count, and its gap names `canon migrate`.
    #[test]
    fn a_review_pinned_before_0_23_does_not_count_until_migrated() {
        for pins in [
            None,
            Some(canon_model::ReviewPins {
                scenario_digest: SpecDigest::of(b"bytes"),
                scenario_digest_scope: canon_model::PinnedSpec::File,
                checks: None,
                evidence: Vec::new(),
            }),
        ] {
            let mut ctx = pinned_corpus();
            let mut old = review("p.a.01", "reviewer-2", "reviewer-2");
            old.pins = pins;
            ctx.reviews = vec![old];
            let out = SpecCoverageCheck.run(&ctx);
            assert_eq!(out.len(), 1, "{out:?}");
            assert!(
                out[0].detail.contains("`canon migrate`"),
                "{}",
                out[0].detail
            );
            assert_eq!(
                crate::review_gate::review_gap(&ctx, latest_scenarios(&ctx)[0], true)
                    .unwrap()
                    .kind,
                crate::review_gate::ReviewGapKind::Stale
            );
        }
    }

    /// Findings fold latest-by-natural-key first: a blocker later closed
    /// as fixed no longer counts; a still-open one does; a should-fix or
    /// a finding on an unlisted change never does.
    #[test]
    fn only_a_latest_open_blocker_on_an_in_scope_subjects_change_is_open_blocker() {
        let mut corpus = Corpus::new();
        corpus.subjects = vec![
            verifying_subject("live", &["c-live"]),
            subject("wip", SubjectStatus::Building)
                .with_change_ids(vec![ChangeId::parse("c-wip").unwrap()]),
        ];
        corpus.findings = vec![
            finding(
                "c-live",
                1,
                FindingSeverity::Blocker,
                FindingDisposition::Open,
                0,
            ),
            finding(
                "c-live",
                2,
                FindingSeverity::Blocker,
                FindingDisposition::Open,
                0,
            ),
            finding(
                "c-live",
                2,
                FindingSeverity::Blocker,
                FindingDisposition::Fixed,
                5,
            ),
            finding(
                "c-live",
                3,
                FindingSeverity::ShouldFix,
                FindingDisposition::Open,
                0,
            ),
            finding(
                "c-wip",
                1,
                FindingSeverity::Blocker,
                FindingDisposition::Open,
                0,
            ),
            finding(
                "c-other",
                1,
                FindingSeverity::Blocker,
                FindingDisposition::Open,
                0,
            ),
        ];
        let out = run(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );
        assert_eq!(
            out.iter()
                .map(|v| (v.class, v.subject.as_str()))
                .collect::<Vec<_>>(),
            vec![(FailureClass::OpenBlocker, "c-live#1.1")]
        );
        assert!(out[0].detail.contains("`live`"), "{}", out[0].detail);
    }

    /// 0.18 D4: one change adopted by two subjects. An open blocker on it
    /// gates both, whether the link is on the subject (`change_ids`) or
    /// only on the change (`subject_ids`), and the guard each subject's
    /// status transition runs agrees with the corpus-wide rule.
    #[test]
    fn a_blocker_on_a_shared_change_gates_every_subject_it_belongs_to() {
        let change_envelope = Envelope::new(
            2,
            RecordKind::Change,
            Utc::now(),
            Actor::new("canon", RoleId::parse("implementer").unwrap()),
        );
        let mut shared = canon_model::Change::new(
            change_envelope,
            ChangeId::parse("refactor-core").unwrap(),
            "t",
            "s",
            canon_model::ChangeStatus::InProgress,
        );
        shared.subject_ids = vec![
            SubjectId::parse("perception").unwrap(),
            SubjectId::parse("editing").unwrap(),
        ];
        let mut corpus = Corpus::new();
        // `editing` lists the change itself; `perception` is linked only
        // from the change side.
        corpus.subjects = vec![
            verifying_subject("editing", &["refactor-core"]),
            verifying_subject("perception", &[]),
        ];
        corpus.changes = vec![shared];
        corpus.findings = vec![finding(
            "refactor-core",
            1,
            FindingSeverity::Blocker,
            FindingDisposition::Open,
            0,
        )];
        let ctx = context(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );

        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(
            out.iter()
                .map(|v| (v.class, v.subject.as_str()))
                .collect::<Vec<_>>(),
            vec![(FailureClass::OpenBlocker, "refactor-core#1.1")]
        );
        assert!(
            out[0].detail.contains("`editing`") && out[0].detail.contains("`perception`"),
            "{}",
            out[0].detail
        );

        for id in ["editing", "perception"] {
            let subject = latest_subjects(&ctx)
                .into_iter()
                .find(|s| s.subject_id.as_str() == id)
                .unwrap();
            assert_eq!(
                subject_change_ids(&ctx, subject),
                vec![ChangeId::parse("refactor-core").unwrap()],
                "{id}"
            );
            let guard = crate::review_gate::subject_guard(&ctx, subject, subject.status);
            assert_eq!(
                guard
                    .iter()
                    .map(|v| (v.class, v.subject.as_str()))
                    .collect::<Vec<_>>(),
                vec![(FailureClass::OpenBlocker, "refactor-core#1.1")],
                "{id}"
            );
        }
        let holders: Vec<&str> = change_subjects(&ctx, &ChangeId::parse("refactor-core").unwrap())
            .into_iter()
            .map(|s| s.subject_id.as_str())
            .collect();
        assert_eq!(holders, vec!["editing", "perception"]);
    }

    /// The indexed joins answer what the whole-kind scans they replaced
    /// did: the latest generation per key, then the filter, in the same
    /// order, however many generations and repeated names the corpus holds.
    #[test]
    fn the_indexed_joins_match_a_scan_of_the_latest_generations() {
        let base = Utc::now();
        let secs = chrono::Duration::seconds;
        let mut moved = scenario("p.a.01", Some("new"));
        moved.envelope.at = base + secs(5);
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![
            moved,
            scenario("p.a.01", Some("old")),
            scenario("p.a.02", Some("old")),
            scenario("p.b.01", None),
        ];
        let change = |id: &str, subjects: &[&str], offset: i64| {
            let envelope = Envelope::new(
                2,
                RecordKind::Change,
                base + secs(offset),
                Actor::new("canon", RoleId::parse("implementer").unwrap()),
            );
            let mut c = canon_model::Change::new(
                envelope,
                ChangeId::parse(id).unwrap(),
                "t",
                "s",
                canon_model::ChangeStatus::InProgress,
            );
            c.subject_ids = subjects
                .iter()
                .map(|s| SubjectId::parse(*s).unwrap())
                .collect();
            c
        };
        // `c1`'s later generation names `old` and, twice, `new`; `c2` is named by `new`, which lists it too.
        corpus.changes = vec![
            change("c1", &["old"], 0),
            change("c1", &["old", "new", "new"], 1),
            change("c2", &["new"], 2),
            change("c3", &[], 3),
        ];
        corpus.subjects = vec![
            verifying_subject("new", &["c2"]),
            verifying_subject("old", &[]),
        ];
        let ctx = context(corpus, None);

        let latest = latest_by_key(&ctx.scenarios, |s| {
            (s.project_id.clone(), s.scenario_id.clone())
        });
        for id in ["old", "new", "nobody"] {
            let subject = SubjectId::parse(id).unwrap();
            let scanned: Vec<_> = latest
                .iter()
                .filter(|s| s.subject_id.as_ref() == Some(&subject))
                .map(|s| s.scenario_id.as_str())
                .collect();
            let indexed: Vec<_> = subject_scenarios(&ctx, &subject)
                .into_iter()
                .map(|s| s.scenario_id.as_str())
                .collect();
            assert_eq!(indexed, scanned, "{id}");
        }
        assert_eq!(latest_scenarios(&ctx).len(), latest.len());

        let latest_changes_scanned =
            latest_by_key(&ctx.changes, |c| c.change_id.as_str().to_string());
        for subject in latest_subjects(&ctx) {
            let mut ids = subject.change_ids.clone();
            let mut named: Vec<&canon_model::Change> = latest_changes_scanned
                .iter()
                .copied()
                .filter(|c| {
                    c.subject_ids.contains(&subject.subject_id) && !ids.contains(&c.change_id)
                })
                .collect();
            named.sort_by(|a, b| {
                (a.envelope.at, a.change_id.as_str()).cmp(&(b.envelope.at, b.change_id.as_str()))
            });
            ids.extend(named.into_iter().map(|c| c.change_id.clone()));
            assert_eq!(
                subject_change_ids(&ctx, subject),
                ids,
                "{}",
                subject.subject_id.as_str()
            );
        }
        for change in latest_changes(&ctx) {
            let scanned: Vec<&str> = latest_subjects(&ctx)
                .into_iter()
                .filter(|s| subject_change_ids(&ctx, s).contains(&change.change_id))
                .map(|s| s.subject_id.as_str())
                .collect();
            let indexed: Vec<&str> = change_subjects(&ctx, &change.change_id)
                .into_iter()
                .map(|s| s.subject_id.as_str())
                .collect();
            assert_eq!(indexed, scanned, "{}", change.change_id.as_str());
        }
    }

    /// A derived value answers for the corpus it was read from; a caller
    /// that changes a vector says so, and the next read sees the change.
    #[test]
    fn invalidating_a_context_makes_the_next_read_see_a_changed_corpus() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", None)];
        let mut ctx = context(corpus, None);
        assert_eq!(latest_scenarios(&ctx).len(), 1);
        ctx.scenarios.push(scenario("p.a.02", None));
        ctx.invalidate_derived();
        assert_eq!(latest_scenarios(&ctx).len(), 2);
    }

    fn waiver(waived: &[(&str, &str)]) -> StatusOverride {
        StatusOverride {
            to: SubjectStatus::Verifying,
            reason: "reviewer out".into(),
            waived: waived
                .iter()
                .map(|(class, subject)| WaivedViolation {
                    class: class.to_string(),
                    subject: subject.to_string(),
                })
                .collect(),
            actor: Actor::new_unattributed("lead"),
        }
    }

    /// A subject moved under `--override-reason` reports the gaps its
    /// waiver recorded as advisories naming the waiver, not violations,
    /// while it stays at the waived status.
    #[test]
    fn a_waived_subjects_recorded_gaps_are_advisories_not_violations() {
        let mut waived = verifying_subject("live", &["c-live"]);
        waived.status_override = Some(waiver(&[
            ("open-blocker", "c-live#1.1"),
            ("unreviewed-promotion", "p.a.01"),
        ]));
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", Some("live"))];
        corpus.subjects = vec![waived];
        corpus.findings = vec![finding(
            "c-live",
            1,
            FindingSeverity::Blocker,
            FindingDisposition::Open,
            0,
        )];
        let ctx = context(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );

        assert!(SpecCoverageCheck.run(&ctx).is_empty());
        let advisories = crate::review_gate::review_advisories(&ctx).unwrap();
        assert_eq!(advisories.len(), 2);
    }

    /// The bug a class-level waiver had: waiving only the unreviewed
    /// scenario must not also waive a blocker raised afterwards.
    #[test]
    fn a_new_blocker_after_an_unreviewed_only_waiver_is_a_violation() {
        let mut waived = verifying_subject("live", &["c-live"]);
        waived.status_override = Some(waiver(&[("unreviewed-promotion", "p.a.01")]));
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", Some("live"))];
        corpus.subjects = vec![waived];
        corpus.findings = vec![finding(
            "c-live",
            1,
            FindingSeverity::Blocker,
            FindingDisposition::Open,
            0,
        )];
        let ctx = context(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );

        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(
            out.iter()
                .map(|v| (v.class, v.subject.as_str()))
                .collect::<Vec<_>>(),
            vec![(FailureClass::OpenBlocker, "c-live#1.1")]
        );
        let advisories = crate::review_gate::review_advisories(&ctx).unwrap();
        assert_eq!(
            advisories
                .iter()
                .map(|a| a.violation.subject.as_str())
                .collect::<Vec<_>>(),
            vec!["p.a.01"]
        );
    }

    /// A scenario tagged to the subject after the waiver was granted is
    /// not covered by it, though the same class was waived for another.
    #[test]
    fn a_new_unreviewed_scenario_after_a_waiver_is_a_violation() {
        let mut waived = verifying_subject("live", &[]);
        waived.status_override = Some(waiver(&[("unreviewed-promotion", "p.a.01")]));
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![
            scenario("p.a.01", Some("live")),
            scenario("p.a.02", Some("live")),
        ];
        corpus.subjects = vec![waived];
        let ctx = context(
            corpus,
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );

        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(
            out.iter()
                .map(|v| (v.class, v.subject.as_str()))
                .collect::<Vec<_>>(),
            vec![(FailureClass::UnreviewedPromotion, "p.a.02")]
        );
        assert_eq!(
            crate::review_gate::review_advisories(&ctx).unwrap().len(),
            1
        );
    }

    /// A Finding row the ledger read refused blocks as `malformed-evidence`
    /// named by its file, even with no subject in scope: it might be an
    /// open blocker. Other kinds' read problems are not this rule's, and
    /// `block_on_findings: false` turns it off.
    #[test]
    fn an_unreadable_finding_blocks_as_malformed_evidence_naming_its_file() {
        use canon_model::EvidenceViolation;
        let path = "kind=finding/c-live__0001__0001__0123456789ab.json";
        let corpus_violations = vec![
            (
                RecordKind::Finding,
                EvidenceViolation::new(
                    canon_model::FailureClass::Malformed,
                    path,
                    "resolution_sha: fixed with no `resolution_sha`",
                ),
            ),
            (
                RecordKind::Scenario,
                EvidenceViolation::new(
                    canon_model::FailureClass::Malformed,
                    "kind=scenario/x.json",
                    "bad",
                ),
            ),
        ];
        let mut ctx = context(
            Corpus::new(),
            reviewing(RequireReview::DEFAULT_SCOPE.to_vec(), true),
        );
        ctx.corpus_violations = corpus_violations.clone();

        let out = SpecCoverageCheck.run(&ctx);
        assert_eq!(
            out.iter()
                .map(|v| (v.class, v.subject.as_str()))
                .collect::<Vec<_>>(),
            vec![(FailureClass::MalformedEvidence, path)]
        );

        let mut ctx = context(
            Corpus::new(),
            reviewing_with(RequireReview {
                scope: RequireReview::DEFAULT_SCOPE.to_vec(),
                distinct_actor: true,
                block_on_findings: false,
            }),
        );
        ctx.corpus_violations = corpus_violations;
        assert!(crate::review_gate::malformed_findings(&ctx).is_empty());
        // Written at `off`, a rule about blockers still blocks on the record it cannot read.
        ctx.policy.lint = LintPolicy::always("{ rules: { open-blocker: off } }");
        assert_eq!(crate::review_gate::malformed_findings(&ctx).len(), 1);
    }

    #[test]
    fn absent_require_review_reads_neither_reviews_nor_findings() {
        let mut corpus = Corpus::new();
        corpus.scenarios = vec![scenario("p.a.01", Some("live"))];
        corpus.subjects = vec![verifying_subject("live", &["c-live"])];
        corpus.findings = vec![finding(
            "c-live",
            1,
            FindingSeverity::Blocker,
            FindingDisposition::Open,
            0,
        )];
        let ctx = context(corpus, requiring(&[], &[]));
        assert!(SpecCoverageCheck.run(&ctx).is_empty());
        assert!(crate::review_gate::review_advisories(&ctx).is_none());
    }

    /// 0.46: a plan review of a change is the brief's, never a chore's sign-off: with only a plan review a chore still has no change-level review,
    /// and a chore's own review next to it still stands.
    #[test]
    fn a_plan_review_is_not_a_chores_change_review() {
        use canon_model::{PlanReview, PlanVerdict};
        let change = ChangeId::parse("add-cart").unwrap();
        let brief = SpecDigest::of(b"brief");
        let envelope = || {
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("rev", RoleId::parse("reviewer").unwrap()),
            )
        };
        let provenance = || ProvenanceRef::OriginalSpecRef("brief".into());
        let plan = PlanReview {
            round: 1,
            verdict: PlanVerdict::Approve,
            digest: format!("sha256:{}", "a".repeat(64)),
            escalation: None,
        };
        let plan_review = Review::for_plan(
            envelope(),
            project(),
            change.clone(),
            "rev",
            "pin",
            provenance(),
            plan,
        );
        let mut chore = Review::for_change(
            envelope(),
            project(),
            change.clone(),
            "rev-2",
            "pin",
            provenance(),
        );
        chore.pins = Some(canon_model::ReviewPins {
            scenario_digest: brief.clone(),
            scenario_digest_scope: canon_model::PinnedSpec::Brief,
            checks: None,
            evidence: Vec::new(),
        });

        let current = |review: &Review| match &review.pins {
            Some(pins) if pins.scenario_digest == brief => Ok(()),
            _ => Err("another brief".to_string()),
        };
        let mut corpus = Corpus::new();
        corpus.subjects = vec![subject("live", SubjectStatus::Building)];
        corpus.reviews = vec![plan_review.clone()];
        let ctx = context(corpus, None);
        let subject = subject("live", SubjectStatus::Building);
        assert!(
            crate::review_gate::change_review_gap(&ctx, &subject, &change, &current, false, None)
                .is_some(),
            "a plan review alone is no sign-off"
        );

        let mut corpus = Corpus::new();
        corpus.reviews = vec![plan_review, chore];
        let ctx = context(corpus, None);
        assert!(
            crate::review_gate::change_review_gap(&ctx, &subject, &change, &current, false, None)
                .is_none(),
            "the chore's own review stands beside it"
        );
    }
}
