//! `spec_coverage.require_review` (issue #2): "done" needs an independent
//! review, and no open blocker finding.
//!
//! Without this, a subject could reach `verifying`/`shipped` on evidence
//! its own implementer attested to: `require_evidence` counts any
//! evidence record, and `trust_required` keys on an evidence record's
//! class, so neither notices that nobody else ever looked. This module
//! is the one place the review rule lives. [`crate::spec_coverage`]'s
//! check reports it through `canon gate check`, and `canon subjects
//! move` runs the same per-subject rule ([`subject_guard`]) before it
//! writes a transition.
//!
//! # What counts as a qualifying review
//! The reviews of the scenario's `(project_id, scenario_id)` are folded to
//! the LATEST per `reviewer` first, with the store's supersession order
//! (`at`, then `schema`, then content digest). A reviewer's later review
//! replaces their earlier one, so a reviewer who signed and then recorded
//! `indeterminate` no longer counts as signing. One of those latest
//! reviews must:
//! - be `signed` (0.15 D4). `indeterminate` and `unavailable` are gaps
//!   with their own detail, never an approval and never a rejection.
//! - still match what it pinned (0.15 D1, reshaped by 0.23 D5): the
//!   scenario's current digest of the kind it pinned — its own
//!   `scenario_digest` when the record had one at review time, else the
//!   file-wide `source_digest` — and what the latest evidence per role says
//!   now, its verdict and the identity of the checks it bound
//!   ([`crate::freshness`]). Evidence recorded again with the same verdict
//!   from the same checks leaves the review current. Otherwise it is a
//!   stale review, and the detail names whether the spec, the evidence, or
//!   both changed. A review pinned before 0.23 (to evidence record ids, or
//!   to nothing) is not comparable: it is stale until `canon migrate`
//!   rewrites it, which it does only for one it can show is still current.
//! - with `distinct_actor`, have a `reviewer` and an envelope actor that
//!   both differ from every actor on that scenario's evidence records, and
//!   when its envelope carries a `session_id`, that session must differ
//!   from every `session_id` on those evidence records. A record without a
//!   session never matches one, so records written before sessions were
//!   recorded keep counting by actor alone.
//!
//! Review carries no verdict about the behavior: the `verifying → shipped`
//! ship gate already refuses missing and `divergent` verdicts, and that
//! stays the verdict rule.
//!
//! # Open blockers
//! A [`Finding`] is folded to its latest version per natural key
//! `(change_id, round, seq)` first, with the same supersession rule
//! `canon report`'s `finding_latest` SQL applies (`version_rank`, which is
//! [`canon_store::fold::fold_latest_by_key`]'s ordering). A finding that
//! was raised `open` and later closed as `fixed`/`rejected`/`deferred`
//! therefore no longer counts. One whose latest version is still `open`
//! with severity `blocker`, on a change an in-scope subject adopted
//! ([`subject_change_ids`]: its `change_ids` and every change whose
//! `subject_ids` names it), is an `open-blocker` violation. A change
//! shared by several subjects gates each of them.
//!
//! # Fixed blockers need re-verification (0.22 D2, #72)
//! A blocker whose latest disposition is `fixed` keeps blocking, as an
//! `open-blocker` violation, until every evidenced scenario of each
//! subject holding its change has an evidence record newer than the
//! finding's `fixed` record (when it was closed, [`fixed_blockers`]):
//! evidence recorded before the fix cannot verify it. A finding that
//! names its scenarios ([`Finding::scenario_ids`], 0.24.1, #87) asks only
//! those; one that names none asks every evidenced scenario.
//! [`crate::freshness::scenarios_without_evidence_after`] is that rule. A
//! scenario review stays current when the new evidence says the same
//! thing (0.23 D5); the finding's close is the reviewer's step. The chore
//! trigger (a chore change approved on the subject) reads the same rule
//! from `canon subjects move`, and asks for one change-level review
//! instead of a re-review per scenario ([`change_review_gap`]).
//!
//! # Somebody else looks at the fix once (0.68, #438)
//! The same checks passing again leave the old review current, so evidence
//! alone shipped a fix nobody but its author had read. A blocker whose
//! record carries [`Finding::first_fixed`] therefore also waits for one
//! look, before or after the new evidence. Whether a record is that look is
//! decided once, when it is recorded, from what was on record then
//! ([`fixes_read`], [`closed_after_reading`]), and written on it
//! ([`Review::fixes_seen`], `first_fixed.looked`). It is
//! - a signed review of one scenario the blocker names, or, when it names
//!   none that is still required, of any scenario of a subject holding its
//!   change; a review of the change itself (a chore's) is one too;
//! - or a `fixed` close whose caller declared the reviewer's role and its
//!   session;
//! - with `distinct_actor`, by nobody who had by then recorded evidence of
//!   it, superseded evidence included, or closed the blocker `fixed` without
//!   the reviewer's role: by actor or session.
//!
//! One thing is only known later: who records the evidence the blocker
//! still waits for. Whoever looked and then records the first of it had
//! written the fix, so that look does not count ([`FixedBlocker::standing`]).
//! From that evidence on the look is final, and nothing recorded after it
//! takes it back; so no settled blocker opens again.
//!
//! Only the records are compared, never the commits, so a squash merge asks
//! nothing again. A finding without the mark (closed before 0.68, or by an
//! older canon) is asked for nothing new.
//!
//! # A brief review settles its own blockers (0.61.4, #369)
//! No test verifies text, so a `fixed` blocker that came out of a brief
//! review and names no scenario is settled by newer evidence (and, from 0.68,
//! the look above), or by a later approving brief review, which is a look
//! itself. [`FixedBlocker::waits`] is the one
//! answer of both halves: the corpus rule, the subject guard and `canon
//! status` all read it. The review half needs the brief, its author records
//! and the change's ship history, which this crate does not read, so it is
//! asked through [`GateContext::judge_brief_review`], and only once evidence
//! has not settled the finding.
//!
//! A Finding row the ledger read refused (unparseable, schema-invalid,
//! misfiled) is a `malformed-evidence` violation naming its file, for
//! every subject, and no waiver covers it. The rule cannot tell whether
//! the row it could not read is an open blocker, or a newer version that
//! reopened one, so it fails closed. A Review row the read refused needs
//! no such rule: dropping it can only remove a review, which leaves its
//! scenario `unreviewed-promotion`, never cleared.
//!
//! # Waivers
//! `canon subjects move --override-reason` records a
//! [`StatusOverride`] on the subject listing exactly the violations it
//! let through, as `(class, subject)` pairs. While the subject stays at
//! the status the waiver was granted for, a violation matching one of
//! those pairs is reported as a [`ReviewAdvisory`] naming the waiver.
//! Anything else stays a violation: a blocker raised after the waiver, or
//! a scenario tagged to the subject later, was never waived. A waiver is
//! visible, never silent, and never wider than what it named.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::PoisonError;

use chrono::{DateTime, Utc};

use canon_model::{
    Actor, ChangeId, CheckPin, EvidenceRecord, Finding, FindingDisposition, FindingSeverity,
    FirstFixed, FixSeen, PinnedSpec, RecordKind, Review, Scenario, SessionId, StatusOverride,
    Subject, SubjectId, SubjectStatus,
};

use crate::context::{GateCheck, GateContext};
use crate::failure_class::{FailureClass, Violation};
use crate::freshness::{
    current_checks, drift, scenario_evidence, scenarios_without_evidence_after, Drift,
};
use crate::history::{archived_evidence_naming, archived_findings, archived_reviews};
use crate::policy::{subject_status_name, RequireReview, SpecCoverage};
use crate::spec_coverage::{
    latest_by_key, latest_scenario, latest_scenarios, latest_subjects, scope_decision,
    subject_change_ids, subject_scenarios, ScopeDecision,
};

/// One review gap a recorded waiver let through: reported by `canon gate
/// check` as an advisory, never as a violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewAdvisory {
    /// The violation this would have been without the waiver.
    pub violation: Violation,
    /// The subject whose waiver covers it.
    pub subject_id: SubjectId,
    pub waiver: StatusOverride,
}

impl ReviewAdvisory {
    /// `<class> <subject> — <detail> [waiver: …]`, the advisory
    /// counterpart of [`Violation::line`].
    pub fn line(&self) -> String {
        format!(
            "{} [waiver: subject `{}` moved to {} by `{}`: {}]",
            self.violation.line(),
            self.subject_id.as_str(),
            subject_status_name(self.waiver.to),
            self.waiver.actor.agent_id,
            self.waiver.reason
        )
    }
}

/// The two halves of one evaluation.
#[derive(Debug, Default)]
pub(crate) struct Evaluation {
    pub violations: Vec<Violation>,
    pub advisories: Vec<ReviewAdvisory>,
}

/// The active `require_review` settings and the `exclude_lanes` they are
/// applied with, or `None` when the policy does not ask for review.
pub fn active_require_review(ctx: &GateContext) -> Option<(&RequireReview, &[String])> {
    match &ctx.policy.spec_coverage {
        Some(SpecCoverage::Active {
            require_review: Some(require_review),
            exclude_lanes,
            ..
        }) => Some((require_review, exclude_lanes.as_slice())),
        _ => None,
    }
}

/// Every in-scope advisory `canon gate check` prints below its
/// violations. `None` when `require_review` is not active.
pub fn review_advisories(ctx: &GateContext) -> Option<Vec<ReviewAdvisory>> {
    let (require_review, exclude_lanes) = active_require_review(ctx)?;
    Some(evaluate(ctx, require_review, exclude_lanes).advisories)
}

/// The corpus-wide rule `canon gate check` applies.
pub(crate) fn evaluate(
    ctx: &GateContext,
    require_review: &RequireReview,
    exclude_lanes: &[String],
) -> Evaluation {
    let subjects: BTreeMap<&str, &Subject> = latest_subjects(ctx)
        .into_iter()
        .map(|s| (s.subject_id.as_str(), s))
        .collect();
    let status: BTreeMap<&str, SubjectStatus> =
        subjects.iter().map(|(id, s)| (*id, s.status)).collect();
    // The waiver of `id`'s subject, if it recorded exactly `violation`.
    let waiver_for = |id: &str, violation: &Violation| {
        subjects
            .get(id)
            .and_then(|s| current_waiver(s))
            .filter(|w| w.covers(violation.class.as_str(), &violation.subject))
    };

    let mut outcome = Evaluation::default();
    for scenario in latest_scenarios(ctx) {
        // A scenario naming a subject no record carries has no status
        // that could put it in scope; `spec_coverage` reports the
        // dangling link itself.
        if !matches!(
            scope_decision(&require_review.scope, scenario.subject_id.as_ref(), &status),
            ScopeDecision::InScope
        ) {
            continue;
        }
        if is_excluded(scenario, exclude_lanes) {
            continue;
        }
        let Some(ReviewGap { violation, .. }) =
            review_gap(ctx, scenario, require_review.distinct_actor)
        else {
            continue;
        };
        match scenario
            .subject_id
            .as_ref()
            .and_then(|id| waiver_for(id.as_str(), &violation).map(|w| (id, w)))
        {
            Some((subject_id, waiver)) => outcome.advisories.push(ReviewAdvisory {
                violation,
                subject_id: subject_id.clone(),
                waiver: waiver.clone(),
            }),
            None => outcome.violations.push(violation),
        }
    }
    // Never waivable: a waiver names violations by subject, and nobody
    // can know which subject an unreadable finding belongs to.
    outcome
        .violations
        .extend(malformed_findings(ctx, require_review));

    if require_review.block_on_findings {
        // A change can belong to several subjects. Its blocker is waived
        // only when EVERY in-scope subject holding it recorded that exact
        // blocker in its waiver.
        let mut holders: BTreeMap<ChangeId, Vec<&Subject>> = BTreeMap::new();
        for subject in subjects
            .values()
            .filter(|s| require_review.covers(s.status))
        {
            for change_id in subject_change_ids(ctx, subject) {
                holders.entry(change_id).or_default().push(subject);
            }
        }
        for finding in open_blockers(ctx) {
            let Some(holding) = holders.get(&finding.change_id) else {
                continue;
            };
            let names: Vec<&str> = holding.iter().map(|s| s.subject_id.as_str()).collect();
            let violation = open_blocker_violation(finding, &names);
            let waived: Option<(&Subject, &StatusOverride)> = holding
                .iter()
                .map(|s| waiver_for(s.subject_id.as_str(), &violation).map(|w| (*s, w)))
                .collect::<Option<Vec<_>>>()
                .and_then(|all| all.into_iter().next());
            match waived {
                Some((subject, waiver)) => {
                    outcome.advisories.push(ReviewAdvisory {
                        violation,
                        subject_id: subject.subject_id.clone(),
                        waiver: waiver.clone(),
                    });
                }
                None => outcome.violations.push(violation),
            }
        }
        for fixed in fixed_blockers(ctx) {
            let Some(holding) = holders.get(&fixed.finding.change_id) else {
                continue;
            };
            let ids: Vec<&SubjectId> = holding.iter().map(|s| &s.subject_id).collect();
            let Some(waits) = fixed.waits(ctx, &ids, require_review.distinct_actor) else {
                continue;
            };
            let names: Vec<&str> = holding.iter().map(|s| s.subject_id.as_str()).collect();
            let violation = fixed_blocker_violation(ctx, &fixed, &names, &waits);
            let waived: Option<(&Subject, &StatusOverride)> = holding
                .iter()
                .map(|s| waiver_for(s.subject_id.as_str(), &violation).map(|w| (*s, w)))
                .collect::<Option<Vec<_>>>()
                .and_then(|all| all.into_iter().next());
            match waived {
                Some((subject, waiver)) => {
                    outcome.advisories.push(ReviewAdvisory {
                        violation,
                        subject_id: subject.subject_id.clone(),
                        waiver: waiver.clone(),
                    });
                }
                None => outcome.violations.push(violation),
            }
        }
    }
    outcome
}

/// The per-subject rule `canon subjects move` applies before moving
/// `subject` into a status `require_review.scope` covers: every
/// scenario the subject owns needs a qualifying review, and (with
/// `block_on_findings`) none of its adopted changes
/// ([`subject_change_ids`]) may carry an open blocker. The same
/// [`review_gap`] and [`open_blockers`] the corpus-wide rule uses, so
/// the guard and `canon gate check` cannot disagree.
pub fn subject_guard(
    ctx: &GateContext,
    require_review: &RequireReview,
    exclude_lanes: &[String],
    subject: &Subject,
) -> Vec<Violation> {
    let subject_id = &subject.subject_id;
    let mut violations: Vec<Violation> = subject_scenarios(ctx, subject_id)
        .into_iter()
        .filter(|s| !is_excluded(s, exclude_lanes))
        .filter_map(|s| review_gap(ctx, s, require_review.distinct_actor).map(|gap| gap.violation))
        .collect();
    if require_review.block_on_findings {
        let changes: BTreeSet<ChangeId> = subject_change_ids(ctx, subject).into_iter().collect();
        violations.extend(
            open_blockers(ctx)
                .into_iter()
                .filter(|f| changes.contains(&f.change_id))
                .map(|f| open_blocker_violation(f, &[subject_id.as_str()])),
        );
        violations.extend(
            waiting_blockers(ctx, subject, require_review.distinct_actor)
                .iter()
                .map(|(fixed, waits)| {
                    fixed_blocker_violation(ctx, fixed, &[subject_id.as_str()], waits)
                }),
        );
    }
    violations
}

/// One `malformed-evidence` violation per Finding row the ledger read
/// refused, named by its ledger file (module doc), when
/// `block_on_findings` is on. Empty otherwise. Both `canon gate check`
/// and `canon subjects move` refuse on these, and neither lets
/// `--override-reason` waive them.
pub fn malformed_findings(ctx: &GateContext, require_review: &RequireReview) -> Vec<Violation> {
    if !require_review.block_on_findings {
        return Vec::new();
    }
    ctx.corpus_violations
        .iter()
        .filter(|(kind, _)| *kind == RecordKind::Finding)
        .map(|(_, violation)| {
            Violation::new(
                FailureClass::MalformedEvidence,
                violation.subject.clone(),
                format!(
                    "unreadable finding record: {} ({}); require_review.block_on_findings cannot tell whether it is an open blocker, so the gate fails closed — fix or remove the record",
                    violation.detail,
                    violation.class.as_str()
                ),
            )
        })
        .collect()
}

/// The waiver a subject's latest record carries, if it was granted for
/// the status the subject is still at.
fn current_waiver(subject: &Subject) -> Option<&StatusOverride> {
    subject
        .status_override
        .as_ref()
        .filter(|w| w.to == subject.status)
}

fn is_excluded(scenario: &Scenario, exclude_lanes: &[String]) -> bool {
    scenario
        .lane
        .as_ref()
        .is_some_and(|lane| exclude_lanes.contains(lane))
}

/// Why a scenario has no qualifying review (module doc), most actionable
/// first: `canon status` counts the kinds, the gate reports the detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewGapKind {
    /// No review record at all.
    Missing,
    /// Every latest review is `indeterminate` or `unavailable` (D4).
    Unsigned,
    /// Every signed latest review is pinned to a spec or evidence that
    /// has since changed (D1).
    Stale,
    /// A current signed review exists, but none by an actor and session
    /// other than the evidence's (`distinct_actor`).
    NotDistinct,
}

/// One scenario's review gap: its kind and the `unreviewed-promotion`
/// violation the gate reports for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewGap {
    pub kind: ReviewGapKind,
    pub violation: Violation,
}

/// The latest scenario review per `reviewer` of `(project_id, scenario_id)`
/// (module doc), in reviewer order.
fn latest_reviews<'a>(ctx: &'a GateContext, scenario: &Scenario) -> Vec<&'a Review> {
    let key = (scenario.project_id.clone(), scenario.scenario_id.clone());
    ctx.review_fold()
        .by_scenario
        .get(&key)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.reviews[i])
        .collect()
}

/// The in-effect reviews: the latest per `(project_id, scenario_id or
/// change_id, reviewer)`, the fold every review rule reads (module doc).
pub fn in_effect_reviews(ctx: &GateContext) -> Vec<&Review> {
    ctx.review_fold()
        .in_effect
        .iter()
        .map(|&i| &ctx.reviews[i])
        .collect()
}

/// The in-effect reviews that are still current (0.18 D5): every
/// [`in_effect_reviews`] entry except a scenario review that no longer
/// describes its live scenario ([`drift`]). A stale review is superseded:
/// the gate reads the scenario's newer review in its place, or reports the
/// gap itself (`unreviewed-promotion`), so nothing the stale one bound is
/// still claimed. A review whose scenario has no live record to compare it
/// with is kept, as is a change-level review (its currency is the chore
/// rule's): dropping either would only ever skip a check. Review artifacts
/// are re-checked over exactly these ([`crate::artifact_store`]).
pub fn current_reviews(ctx: &GateContext) -> Vec<&Review> {
    let current = ctx.derived.current_reviews.get_or_init(|| {
        let scenarios = ctx.scenario_fold();
        let mut checks: BTreeMap<
            (&canon_model::ProjectId, &canon_model::ScenarioId),
            Vec<CheckPin>,
        > = BTreeMap::new();
        let mut current = Vec::new();
        for &i in &ctx.review_fold().in_effect {
            let review = &ctx.reviews[i];
            let Some(scenario_id) = &review.scenario_id else {
                current.push(i);
                continue;
            };
            let key = (&review.project_id, scenario_id);
            let Some(&at) = scenarios
                .by_key
                .get(&(review.project_id.clone(), scenario_id.clone()))
            else {
                current.push(i);
                continue;
            };
            let scenario = &ctx.scenarios[at];
            let now = checks
                .entry(key)
                .or_insert_with(|| current_checks(ctx, scenario));
            if drift(review.pins.as_ref(), scenario, now).is_none() {
                current.push(i);
            }
        }
        current
    });
    current.iter().map(|&i| &ctx.reviews[i]).collect()
}

/// The scenarios whose in-effect review predates 0.23 review pinning (it
/// pins evidence record ids, or nothing), sorted. The gate does not count
/// such a review; `canon migrate` rewrites it if it can show it is still current.
pub fn unmigrated_review_scenarios(ctx: &GateContext) -> Vec<String> {
    let live: BTreeSet<(&canon_model::ProjectId, &canon_model::ScenarioId)> = latest_scenarios(ctx)
        .into_iter()
        .map(|s| (&s.project_id, &s.scenario_id))
        .collect();
    // A scenario another review already covers is owed nothing: the old
    // review `canon migrate` left stale beside it is only history.
    let covered: BTreeSet<(&canon_model::ProjectId, &canon_model::ScenarioId)> =
        current_reviews(ctx)
            .into_iter()
            .filter_map(|r| r.scenario_id.as_ref().map(|id| (&r.project_id, id)))
            .collect();
    let ids: BTreeSet<String> = in_effect_reviews(ctx)
        .into_iter()
        .filter(|r| {
            r.scenario_id
                .as_ref()
                .is_none_or(|id| !covered.contains(&(&r.project_id, id)))
        })
        .filter(|r| r.pins.as_ref().is_none_or(|p| p.checks.is_none()))
        .filter_map(|r| {
            r.scenario_id
                .as_ref()
                .filter(|id| live.contains(&(&r.project_id, id)))
                .map(|id| id.as_str().to_string())
        })
        .collect();
    ids.into_iter().collect()
}

/// The one advisory line `canon gate check`, `canon subjects move` and
/// `canon status` print about reviews [`unmigrated_review_scenarios`]
/// names, or `None` when there are none or `require_review` is not
/// active.
pub fn unmigrated_review_note(ctx: &GateContext) -> Option<String> {
    active_require_review(ctx)?;
    let ids = unmigrated_review_scenarios(ctx);
    if ids.is_empty() {
        return None;
    }
    let shown = ids
        .iter()
        .take(5)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let more = if ids.len() > 5 {
        format!(", … {} more", ids.len() - 5)
    } else {
        String::new()
    };
    Some(format!(
        "{} scenario(s) have a review that predates 0.23 review pinning ({shown}{more}); such a review does not count. `canon migrate` rewrites it only if it can show the review is still current; otherwise review the scenario again (`canon reviews scenario`)",
        ids.len()
    ))
}

/// `Some(gap)` when `scenario` has no qualifying review (module doc),
/// naming which rule failed. When several latest reviews fail for
/// different reasons, the one closest to qualifying is reported: a
/// current signed review failing only `distinct_actor`, then a stale
/// signed review, then non-signed outcomes.
pub fn review_gap(
    ctx: &GateContext,
    scenario: &Scenario,
    distinct_actor: bool,
) -> Option<ReviewGap> {
    let subject = scenario.scenario_id.as_str();
    let gap = |kind, detail: String| {
        Some(ReviewGap {
            kind,
            violation: Violation::new(FailureClass::UnreviewedPromotion, subject, detail).process(),
        })
    };
    let reviews = latest_reviews(ctx, scenario);
    if reviews.is_empty() {
        return gap(
            ReviewGapKind::Missing,
            "no review record for this scenario; spec_coverage.require_review wants an independent review (`canon reviews scenario`) once its subject is claimed done".to_string(),
        );
    }
    let now = current_checks(ctx, scenario);
    let (signed, unsigned): (Vec<&Review>, Vec<&Review>) =
        reviews.into_iter().partition(|r| r.outcome.is_signed());
    let mut stale: Vec<(&Review, Drift)> = Vec::new();
    let mut fresh: Vec<&Review> = Vec::new();
    for review in signed {
        match drift(review.pins.as_ref(), scenario, &now) {
            Some(changed) => stale.push((review, changed)),
            None => fresh.push(review),
        }
    }

    if !fresh.is_empty() {
        if !distinct_actor {
            return None;
        }
        let evidence = scenario_evidence(ctx, scenario);
        let evidence_actors: BTreeSet<&str> = evidence
            .iter()
            .map(|e| e.envelope.actor.agent_id.as_str())
            .collect();
        let evidence_sessions: BTreeSet<&str> = evidence
            .iter()
            .filter_map(|e| e.envelope.actor.session_id.as_ref())
            .map(canon_model::SessionId::as_str)
            .collect();
        let distinct_actors = |r: &Review| {
            !evidence_actors.contains(r.reviewer.as_str())
                && !evidence_actors.contains(r.envelope.actor.agent_id.as_str())
        };
        let distinct_session = |r: &Review| {
            r.envelope
                .actor
                .session_id
                .as_ref()
                .is_none_or(|s| !evidence_sessions.contains(s.as_str()))
        };
        if fresh
            .iter()
            .any(|&r| distinct_actors(r) && distinct_session(r))
        {
            return None;
        }
        let actors = evidence_actors
            .iter()
            .map(|a| format!("`{a}`"))
            .collect::<Vec<_>>()
            .join(", ");
        // A review by another actor that still failed did so on the session
        // rule alone; name it, or the operator is told the actors collide
        // when they do not.
        let shared_sessions: BTreeSet<&str> = fresh
            .iter()
            .filter(|&&r| distinct_actors(r))
            .filter_map(|r| r.envelope.actor.session_id.as_ref())
            .map(canon_model::SessionId::as_str)
            .collect();
        let detail = if shared_sessions.is_empty() {
            format!(
                "every review of this scenario is by an actor that also attested its evidence ({actors}); spec_coverage.require_review.distinct_actor wants a reviewer other than the evidence actor"
            )
        } else {
            let sessions = shared_sessions
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "every review of this scenario is by an actor that also attested its evidence ({actors}) or from a session that did ({sessions}); spec_coverage.require_review.distinct_actor wants a reviewer other than the evidence actor, in a session other than any evidence session"
            )
        };
        return gap(ReviewGapKind::NotDistinct, detail);
    }

    if !stale.is_empty() {
        let who = |keep: &dyn Fn(&Drift) -> bool| {
            stale
                .iter()
                .filter(|(_, d)| keep(d))
                .map(|(r, _)| format!("`{}`", r.reviewer))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut parts = Vec::new();
        let unmigrated = who(&|d| d.unmigrated);
        if !unmigrated.is_empty() {
            parts.push(format!(
                "review by {unmigrated} predates 0.23 review pinning (it pins evidence records, or nothing) and does not count: `canon migrate` rewrites it only if it can show the review is still current"
            ));
        }
        let moved = stale
            .iter()
            .filter(|(_, d)| !d.unmigrated)
            .map(|(_, d)| d)
            .collect::<Vec<_>>();
        if !moved.is_empty() {
            let scenario_spec = moved.iter().any(|d| d.spec == Some(PinnedSpec::Scenario));
            let file_spec = moved.iter().any(|d| d.spec == Some(PinnedSpec::File));
            let evidence = moved.iter().any(|d| d.evidence);
            let spec_what = match (scenario_spec, file_spec) {
                (true, false) => Some("the scenario's digest"),
                (false, true) => Some("the .feature file's source digest"),
                (true, true) => Some("the scenario's digest, or the .feature file's source digest a file-pinned review saw,"),
                (false, false) => None,
            };
            let changed = match (spec_what, evidence) {
                (Some(what), true) => format!("its spec and its evidence changed ({what} is not the pinned one, and the latest evidence says a different verdict or names different checks)"),
                (Some(what), false) => format!("its spec changed ({what} is not the pinned one)"),
                (None, _) => "its evidence changed (the latest evidence says a different verdict or names different checks than the review saw)".to_string(),
            };
            parts.push(format!(
                "stale review by {}: {changed} since the review",
                who(&|d| !d.unmigrated)
            ));
        }
        return gap(ReviewGapKind::Stale, format!("{}; a review counts only while what it saw is current — review it again (`canon reviews scenario`)", parts.join("; ")));
    }

    let outcomes = unsigned
        .iter()
        .map(|r| format!("`{}` {}", r.reviewer, r.outcome.as_str()))
        .collect::<Vec<_>>()
        .join(", ");
    gap(
        ReviewGapKind::Unsigned,
        format!(
            "no signed review: the latest review recorded no sign-off ({outcomes}); an indeterminate or unavailable review is a gap, never an approval — run the review again and record `--review-outcome signed`"
        ),
    )
}

/// Active ledger findings whose `(change_id, round, seq)` id is shared by two or
/// more distinct findings (different [`Finding::identity_key()`]). Multiple versions
/// of the same finding across disposition transitions share one `identity_key()` and
/// fold into one entry, so they never collide.
pub fn duplicate_finding_ids(ctx: &GateContext) -> Vec<Violation> {
    let mut by_id: BTreeMap<(&str, u32, u32), Vec<&Finding>> = BTreeMap::new();
    let mut max_seq_by_round: BTreeMap<(&str, u32), u32> = BTreeMap::new();
    for finding in &ctx.findings {
        let entry = max_seq_by_round
            .entry((finding.change_id.as_str(), finding.round))
            .or_insert(0);
        if finding.seq > *entry {
            *entry = finding.seq;
        }
    }
    for &i in ctx.finding_fold() {
        let finding = &ctx.findings[i];
        by_id
            .entry((finding.change_id.as_str(), finding.round, finding.seq))
            .or_default()
            .push(finding);
    }
    let mut violations = Vec::new();
    for ((change_id, round, seq), mut group) in by_id {
        if group.len() < 2 {
            continue;
        }
        group.sort_by(|a, b| {
            a.reviewer
                .cmp(&b.reviewer)
                .then_with(|| a.summary.cmp(&b.summary))
                .then_with(|| a.envelope.at.cmp(&b.envelope.at))
        });
        let next_seq = max_seq_by_round
            .get(&(change_id, round))
            .copied()
            .unwrap_or(seq)
            .saturating_add(1);
        let details = group
            .iter()
            .map(|f| {
                let severity = match f.severity {
                    FindingSeverity::Blocker => "blocker",
                    FindingSeverity::ShouldFix => "should-fix",
                    FindingSeverity::Note => "note",
                };
                format!(
                    "reviewer `{}` ({}, {}, \"{}\")",
                    f.reviewer,
                    severity,
                    f.disposition().as_str(),
                    f.summary
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        violations.push(Violation::new(
            FailureClass::FindingIdConflict,
            format!("{change_id}#{round}.{seq}"),
            format!(
                "`{change_id}_{round}_{seq}` is shared by {} distinct findings in the active ledger ({details}); re-record one with `canon findings create --change {change_id} --round {round} --seq {next_seq} ...` and remove its colliding record file",
                group.len()
            ),
        ));
    }
    violations
}

/// Unconditional gate check flagging distinct findings that collide on one
/// `(change_id, round, seq)` id in the active ledger, regardless of policy
/// settings or disposition.
#[derive(Debug)]
pub struct FindingIdConflictCheck;

impl GateCheck for FindingIdConflictCheck {
    fn name(&self) -> &'static str {
        "finding-id-conflict"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        duplicate_finding_ids(ctx)
    }
}

/// The latest version of every Finding per `(change_id, round, seq)`
/// whose disposition is still `open` and whose severity is `blocker`,
/// in natural-key order.
pub fn open_blockers(ctx: &GateContext) -> Vec<&Finding> {
    ctx.finding_fold()
        .iter()
        .map(|&i| &ctx.findings[i])
        .filter(|f| {
            f.severity == FindingSeverity::Blocker && f.disposition() == FindingDisposition::Open
        })
        .collect()
}

fn open_blocker_violation(finding: &Finding, subjects: &[&str]) -> Violation {
    let subjects = subjects
        .iter()
        .map(|s| format!("`{s}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Violation::new(
        FailureClass::OpenBlocker,
        format!("{}#{}.{}", finding.change_id.as_str(), finding.round, finding.seq),
        format!(
            "open blocker finding by `{}` on change `{}` (subject {subjects}): {}; fix it and `canon findings close <change>_<n>_<n> --disposition fixed`, or have a reviewer close it as rejected or deferred",
            finding.reviewer,
            finding.change_id.as_str(),
            finding.summary
        ),
    )
    .process()
}

/// A blocker whose latest disposition is `fixed` (module doc).
#[derive(Debug, Clone, Copy)]
pub struct FixedBlocker<'a> {
    /// Its latest version: the `fixed` one.
    pub finding: &'a Finding,
    /// When it was closed `fixed`: the `at` of its latest record. A fix
    /// is re-verified by evidence recorded after this.
    pub closed: DateTime<Utc>,
    /// The finding's position in `ctx.findings`.
    position: usize,
}

/// What a blocker closed `fixed` still waits for ([`FixedBlocker::waits`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Waits<'c> {
    /// Evidence recorded after the close, for each `(project_id, scenario_id)`, sorted, and the look at the fix when
    /// that is missing too.
    Evidence(Vec<(&'c str, &'c str)>, Option<Look>),
    /// The look at the fix alone.
    Look(Look),
    /// A brief review: the step to take next.
    BriefReview(BriefStep),
}

/// The one review of a fix by somebody who did not write it (0.68, module doc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// The review command that gives it.
    pub command: String,
    /// The whole step in words: the text every reader prints.
    pub text: String,
}

/// What the brief reviews of a change say about one of its blockers closed
/// `fixed`, for a blocker a brief review can settle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BriefReview {
    /// An approving brief review settles it.
    Settled,
    /// None does yet.
    Waits(BriefStep),
}

/// The step a blocker that waits for a brief review needs next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefStep {
    /// The canon command that starts the step.
    pub command: String,
    /// The whole step in words, the review it leads to included: the text every reader prints.
    pub text: String,
    /// Whether the planner takes it, before any reviewer can.
    pub planner: bool,
    /// The violation's `reason`, for a wait a reader counts apart from the others.
    pub reason: Option<&'static str>,
}

/// Judges a blocker closed `fixed` by the brief reviews of its change; `None`
/// for one no brief review can settle, which keeps the evidence rule.
pub type JudgeBriefReview = fn(&GateContext, &FixedBlocker<'_>) -> Option<BriefReview>;

impl FixedBlocker<'_> {
    /// `<change>#<round>.<seq>`: the subject of the violation that reports it.
    pub fn id(&self) -> String {
        format!(
            "{}#{}.{}",
            self.finding.change_id.as_str(),
            self.finding.round,
            self.finding.seq
        )
    }

    /// Whether the finding names the scenarios it is about
    /// ([`Finding::scenario_ids`]), so only those need fresh evidence.
    pub fn is_scoped(&self) -> bool {
        !self.finding.scenario_ids.is_empty()
    }

    /// What the finding still waits for on `subjects`, which hold its change;
    /// `None` once it is settled. The one answer the corpus rule, the subject
    /// guard and `canon status` all read, so they cannot disagree.
    ///
    /// Evidence newer than the close for every scenario it asks, and the look
    /// at the fix where one is owed ([`Self::look`]), settle any finding. Only
    /// when one is missing are the brief reviews asked, for a finding that
    /// names no scenario.
    pub fn waits<'c>(
        &self,
        ctx: &'c GateContext,
        subjects: &[&SubjectId],
        distinct_actor: bool,
    ) -> Option<Waits<'c>> {
        let unmet: BTreeSet<(&'c str, &'c str)> = subjects
            .iter()
            .flat_map(|subject| self.unmet(ctx, subject))
            .map(|s| (s.project_id.as_str(), s.scenario_id.as_str()))
            .collect();
        let look = self.look(ctx, distinct_actor);
        if unmet.is_empty() && look.is_none() {
            return None;
        }
        match self.brief_review(ctx) {
            Some(BriefReview::Settled) => None,
            Some(BriefReview::Waits(step)) => Some(Waits::BriefReview(step)),
            None => Some(match look {
                Some(look) if unmet.is_empty() => Waits::Look(look),
                look => Waits::Evidence(unmet.into_iter().collect(), look),
            }),
        }
    }

    /// The look at the fix that is still owed (module doc); `None` when one was taken, when the record carries no
    /// [`Finding::first_fixed`], and when there is no scenario to review.
    pub fn look(&self, ctx: &GateContext, distinct_actor: bool) -> Option<Look> {
        let first = self.owed(ctx)?;
        let asked = Asked::of(ctx, self.finding);
        let scenario = asked.scenarios.first()?;
        let command = format!(
            "canon reviews scenario {} --project {} --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<feature file>\"",
            scenario.scenario_id.as_str(),
            scenario.project_id.as_str()
        );
        let commit = self
            .finding
            .resolution_sha()
            .map_or_else(String::new, |sha| format!(" (commit {})", sha.as_str()));
        let others = match asked.scenarios.len() - 1 {
            0 => String::new(),
            more => format!(", or the same for one of {more} other scenario(s) it is about"),
        };
        let who = if distinct_actor {
            "a reviewer who never recorded evidence of it nor closed the finding"
        } else {
            "a reviewer"
        };
        let stamp = |at: DateTime<Utc>| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let own_look = self
            .looks(ctx, first)
            .find(|look| self.standing(ctx, first, look) == Standing::Void)
            .map(|look| {
                format!(
                    " (`{}` looked at it and then recorded the new evidence itself, so that look does not count)",
                    look.by()
                )
            });
        let earlier = own_look.unwrap_or_else(|| {
            ctx.reviews
                .iter()
                .filter(|review| {
                    review.outcome.is_signed()
                        && review.envelope.at <= first.at
                        && asked.takes(ctx, self.finding, review)
                })
                .max_by_key(|review| review.envelope.at)
                .map_or_else(String::new, |review| {
                    format!(
                    " (the review of {}, by `{}`, is of {}, before the finding was closed at {})",
                    review.target(),
                    review.reviewer,
                    stamp(review.envelope.at),
                    stamp(first.at)
                )
                })
        });
        Some(Look {
            text: format!("{who} reads the fix{commit} and records one signed review: `{command}`{others}{earlier}; new evidence does not stand in for it, and one review settles every blocker closed before it that asks about that scenario"),
            command,
        })
    }

    /// The mark of a fix nobody but its author is on record as having read.
    fn owed(&self, ctx: &GateContext) -> Option<&FirstFixed> {
        let first = self.finding.first_fixed.as_ref()?;
        self.looks(ctx, first)
            .all(|look| self.standing(ctx, first, &look) == Standing::Void)
            .then_some(first)
    }

    /// The looks on record at the fix `first` marks. The archive is asked last: an older canon moves a look there when its
    /// reviewer reviews the scenario again.
    fn looks<'s>(
        &'s self,
        ctx: &'s GateContext,
        first: &'s FirstFixed,
    ) -> impl Iterator<Item = Taken<'s>> {
        let seen = FixSeen {
            finding: self.id(),
            first_fixed: first.at,
        };
        first
            .looked
            .then_some(Taken::Close(first))
            .into_iter()
            .chain(
                ctx.reviews
                    .iter()
                    .chain(std::iter::once_with(move || archived_reviews(ctx)).flatten())
                    .filter(move |review| review.fixes_seen.contains(&seen))
                    .map(Taken::Review),
            )
    }

    /// Whether `look` counts, now that evidence came after it (module doc). Only a scenario the blocker waits for is asked, one
    /// evidenced before the fix: until its first evidence after the fix the blocker is unsettled, so no answer reopens it.
    fn standing(&self, ctx: &GateContext, first: &FirstFixed, look: &Taken<'_>) -> Standing {
        if !apart(ctx) {
            return Standing::Final;
        }
        let asked = Asked::of(ctx, self.finding);
        let reviewed = match look {
            Taken::Review(review) => reviewed_scenario(ctx, review),
            Taken::Close(_) => None,
        };
        let about: &[&Scenario] = match (look, &reviewed) {
            // Its scenario is gone: nothing is evidenced any more.
            (Taken::Review(review), None) if review.scenario_id.is_some() => &[],
            (_, Some(scenario)) => std::slice::from_ref(scenario),
            (_, None) => asked.scenarios.as_slice(),
        };
        about
            .iter()
            .filter(|scenario| self.waits_for_evidence_of(ctx, scenario))
            .map(|scenario| first_evidence(ctx, scenario, first.at, look))
            .min()
            .unwrap_or(Standing::Final)
    }

    /// Whether the blocker asks evidence of `scenario` ([`Self::unmet`]).
    fn waits_for_evidence_of(&self, ctx: &GateContext, scenario: &Scenario) -> bool {
        (!self.is_scoped() || self.finding.scenario_ids.contains(&scenario.scenario_id))
            && scenario
                .subject_id
                .as_ref()
                .is_some_and(|subject| holders(ctx, self.finding).contains(&subject))
    }

    /// The scenarios of `subject` that still wait on evidence recorded
    /// after the close: the evidenced ones the finding names, or, when it
    /// names none, every evidenced one ([`scenarios_without_evidence_after`]).
    fn unmet<'c>(&self, ctx: &'c GateContext, subject: &SubjectId) -> Vec<&'c Scenario> {
        let mut unmet = scenarios_without_evidence_after(ctx, subject, self.closed);
        if self.is_scoped() {
            unmet.retain(|s| self.finding.scenario_ids.contains(&s.scenario_id));
        }
        unmet
    }

    /// What the brief reviews say ([`GateContext::judge_brief_review`]), asked once per finding and context.
    fn brief_review(&self, ctx: &GateContext) -> Option<BriefReview> {
        if self.is_scoped() {
            return None;
        }
        let judge = ctx.judge_brief_review?;
        let known = ctx
            .derived
            .brief_reviews
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&self.position)
            .cloned();
        if let Some(known) = known {
            return known;
        }
        // Judged with the lock released: the judge reads the context itself.
        let judged = judge(ctx, self);
        ctx.derived
            .brief_reviews
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(self.position, judged.clone());
        judged
    }
}

/// Every blocker finding whose latest disposition is `fixed`, each with
/// the time it was closed (the `at` of that latest record).
pub fn fixed_blockers(ctx: &GateContext) -> Vec<FixedBlocker<'_>> {
    ctx.finding_fold()
        .iter()
        .map(|&position| (position, &ctx.findings[position]))
        .filter(|(_, f)| {
            f.severity == FindingSeverity::Blocker && f.disposition() == FindingDisposition::Fixed
        })
        .map(|(position, finding)| FixedBlocker {
            finding,
            closed: finding.fixed_at.unwrap_or(finding.envelope.at),
            position,
        })
        .collect()
}

/// The blockers closed `fixed` on the changes of `subject` that are not
/// settled for it, each with what it waits for ([`FixedBlocker::waits`]).
pub fn waiting_blockers<'c>(
    ctx: &'c GateContext,
    subject: &Subject,
    distinct_actor: bool,
) -> Vec<(FixedBlocker<'c>, Waits<'c>)> {
    let changes = subject_change_ids(ctx, subject);
    fixed_blockers(ctx)
        .into_iter()
        .filter(|fixed| changes.contains(&fixed.finding.change_id))
        .filter_map(|fixed| {
            let waits = fixed.waits(ctx, &[&subject.subject_id], distinct_actor)?;
            Some((fixed, waits))
        })
        .collect()
}

/// The scenarios a blocker is about, over every subject holding its change: one look at the fix is enough for a change
/// several subjects share.
struct Asked<'c> {
    /// The required ones it names; when there is none, every evidenced one.
    scenarios: Vec<&'c Scenario>,
    /// The holders, when it names none that is required: a review of any scenario of theirs is a look.
    any_of: Vec<&'c SubjectId>,
}

/// The subjects holding the change of `finding`.
fn holders<'c>(ctx: &'c GateContext, finding: &Finding) -> Vec<&'c SubjectId> {
    ctx.change_subject_fold()
        .get(&finding.change_id)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.subjects[i].subject_id)
        .collect()
}

/// A record that was the look at a fix when it was made.
enum Taken<'c> {
    Close(&'c FirstFixed),
    Review(&'c Review),
}

impl Taken<'_> {
    fn by(&self) -> &str {
        match self {
            Self::Close(first) => first.by.agent_id.as_str(),
            Self::Review(review) => review.reviewer.as_str(),
        }
    }

    fn is_by(&self, actor: &Actor) -> bool {
        match self {
            Self::Close(first) => same_hand(&first.by, actor),
            Self::Review(review) => wrote(review, actor),
        }
    }
}

/// What the evidence after a fix says of a look at it; of several scenarios the least counts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    /// Its author recorded that evidence first.
    Void,
    /// There is none yet, so it counts for now.
    Open,
    /// It counts for good.
    Final,
}

/// Whether `actor` wrote `review`: as its reviewer, as its author, or from its session.
fn wrote(review: &Review, actor: &Actor) -> bool {
    review.reviewer == actor.agent_id || same_hand(&review.envelope.actor, actor)
}

fn reviewed_scenario<'c>(ctx: &'c GateContext, review: &Review) -> Option<&'c Scenario> {
    latest_scenario(ctx, &review.project_id, review.scenario_id.as_ref()?)
}

impl<'c> Asked<'c> {
    fn of(ctx: &'c GateContext, finding: &Finding) -> Self {
        let holders = holders(ctx, finding);
        let mut scenarios: Vec<&'c Scenario> = holders
            .iter()
            .flat_map(|subject| subject_scenarios(ctx, subject))
            .collect();
        if scenarios
            .iter()
            .any(|s| finding.scenario_ids.contains(&s.scenario_id))
        {
            scenarios.retain(|s| finding.scenario_ids.contains(&s.scenario_id));
            return Self {
                scenarios,
                any_of: Vec::new(),
            };
        }
        scenarios.retain(|s| !scenario_evidence(ctx, s).is_empty());
        Self {
            scenarios,
            any_of: holders,
        }
    }

    /// Whether `review` is of something `finding` is about. A scenario retired since counts.
    fn takes(&self, ctx: &GateContext, finding: &Finding, review: &Review) -> bool {
        let Some(id) = &review.scenario_id else {
            return review.change_id.as_ref() == Some(&finding.change_id) && !review.is_plan();
        };
        finding.scenario_ids.contains(id)
            || latest_scenario(ctx, &review.project_id, id)
                .and_then(|s| s.subject_id.as_ref())
                .is_some_and(|subject| self.any_of.contains(&subject))
    }
}

/// The same actor, by name or by session.
fn same_hand(a: &Actor, b: &Actor) -> bool {
    a.agent_id == b.agent_id || (a.session_id.is_some() && a.session_id == b.session_id)
}

fn as_reviewer(actor: &Actor) -> bool {
    actor
        .role
        .as_ref()
        .is_some_and(|role| role.as_str() == "reviewer")
}

fn is_of(evidence: &EvidenceRecord, scenario: &Scenario) -> bool {
    evidence.scenario_id.as_ref() == Some(&scenario.scenario_id)
        && evidence
            .project_id
            .as_ref()
            .is_none_or(|project| *project == scenario.project_id)
}

/// Whether `test` holds of an evidence record of `scenario`, superseded and archived ones included: what somebody else
/// recorded later does not make its author another person. The archive is read only when no other record answers.
fn any_evidence(
    ctx: &GateContext,
    scenario: &Scenario,
    mut test: impl FnMut(&EvidenceRecord) -> bool,
) -> bool {
    scenario_evidence(ctx, scenario).into_iter().any(&mut test)
        || archived_evidence_naming(ctx, &scenario.scenario_id)
            .iter()
            .any(|e| is_of(e, scenario) && test(e))
}

/// Whether evidence of `scenario` was ever recorded by an actor `own` knows. `staged` is the evidence that waits for
/// `canon gate promote`: it is recorded too.
fn evidenced_by(
    ctx: &GateContext,
    staged: &[EvidenceRecord],
    scenario: &Scenario,
    own: &impl Fn(&Actor) -> bool,
) -> bool {
    staged
        .iter()
        .any(|e| is_of(e, scenario) && own(&e.envelope.actor))
        || any_evidence(ctx, scenario, |e| own(&e.envelope.actor))
}

/// What the evidence of `scenario` says of `look` at a fix closed at `fixed`: its first record after that decides. With none
/// before it either, no old review of the scenario counts and the blocker waits for nothing there.
fn first_evidence(
    ctx: &GateContext,
    scenario: &Scenario,
    fixed: DateTime<Utc>,
    look: &Taken<'_>,
) -> Standing {
    let mut before = false;
    let mut first: Option<(DateTime<Utc>, bool)> = None;
    any_evidence(ctx, scenario, |e| {
        let at = e.envelope.at;
        if at <= fixed {
            before = true;
        } else if first.is_none_or(|(earliest, _)| at < earliest) {
            first = Some((at, look.is_by(&e.envelope.actor)));
        }
        false
    });
    match first {
        _ if !before => Standing::Final,
        None => Standing::Open,
        Some((_, true)) => Standing::Void,
        Some((_, false)) => Standing::Final,
    }
}

/// Whether an actor `own` knows closed `finding` as `fixed` without declaring the reviewer's role, at any time.
fn closed_by(ctx: &GateContext, finding: &Finding, own: &impl Fn(&Actor) -> bool) -> bool {
    let first = finding.first_fixed.as_ref();
    let identity = finding.identity_key();
    first.is_some_and(|first| !as_reviewer(&first.by) && own(&first.by))
        || ctx
            .findings
            .iter()
            .chain(archived_findings(ctx))
            .filter(|version| {
                (&version.change_id, version.round, version.seq)
                    == (&finding.change_id, finding.round, finding.seq)
                    && version.disposition() == FindingDisposition::Fixed
                    // the first close is judged by the role its mark says was declared
                    && first.is_none_or(|first| first.at != version.envelope.at)
                    && version.identity_key() == identity
            })
            .any(|version| {
                let closer = &version.envelope.actor;
                !as_reviewer(closer) && own(closer)
            })
}

/// Whether the policy asks for a reviewer apart from the author. So it does where it asks for no review yet: a look
/// recorded there counts once it does.
fn apart(ctx: &GateContext) -> bool {
    active_require_review(ctx).is_none_or(|(rr, _)| rr.distinct_actor)
}

/// Whether `session` ever recorded evidence of a scenario `finding` is about: those it names, else every evidenced one of
/// the subjects holding its change. Whoever did wrote the fix, and does not overturn another's blocker (0.68, #440).
/// `staged` is the evidence that waits for promotion.
pub fn session_attested(
    ctx: &GateContext,
    staged: &[EvidenceRecord],
    finding: &Finding,
    session: &SessionId,
) -> bool {
    let own = |actor: &Actor| actor.session_id.as_ref() == Some(session);
    Asked::of(ctx, finding)
        .scenarios
        .iter()
        .any(|s| evidenced_by(ctx, staged, s, &own))
}

/// Whether a `fixed` close of `finding` by `closer`, not recorded yet, is the look at the fix (module doc). `closer` has the
/// role the call declared, and `staged` is the evidence that waits for promotion.
pub fn closed_after_reading(
    ctx: &GateContext,
    staged: &[EvidenceRecord],
    finding: &Finding,
    closer: &Actor,
) -> bool {
    let own = |actor: &Actor| same_hand(actor, closer);
    as_reviewer(closer)
        && closer.session_id.is_some()
        && !(apart(ctx)
            && (closed_by(ctx, finding, &own)
                || Asked::of(ctx, finding)
                    .scenarios
                    .iter()
                    .any(|s| evidenced_by(ctx, staged, s, &own))))
}

/// The blockers closed `fixed` whose fix `review`, not recorded yet, is a look at (module doc): what it records as
/// [`Review::fixes_seen`]. One that has a look is among them only while that look, of somebody else, may still turn out to be
/// the author's. `staged` is the evidence that waits for promotion.
pub fn fixes_read<'c>(
    ctx: &'c GateContext,
    staged: &[EvidenceRecord],
    review: &Review,
) -> Vec<FixedBlocker<'c>> {
    if !review.outcome.is_signed() {
        return Vec::new();
    }
    let own = |actor: &Actor| wrote(review, actor);
    let reviewed = reviewed_scenario(ctx, review);
    let apart = apart(ctx);
    fixed_blockers(ctx)
        .into_iter()
        .filter(|fixed| {
            fixed.finding.first_fixed.as_ref().is_some_and(|first| {
                fixed
                    .looks(ctx, first)
                    .all(|look| match fixed.standing(ctx, first, &look) {
                        Standing::Void => true,
                        Standing::Open => {
                            !(look.by() == review.reviewer || look.is_by(&review.envelope.actor))
                        }
                        Standing::Final => false,
                    })
            })
        })
        .filter(|fixed| {
            let asked = Asked::of(ctx, fixed.finding);
            let about = reviewed
                .as_ref()
                .map_or(asked.scenarios.as_slice(), std::slice::from_ref);
            asked.takes(ctx, fixed.finding, review)
                && !(apart
                    && (closed_by(ctx, fixed.finding, &own)
                        || about.iter().any(|s| evidenced_by(ctx, staged, s, &own))))
        })
        .collect()
}

/// The report files `scenario` of spec root `project` bound to its latest
/// evidence, as `<format>:<path>` words (`junit:reports/a.xml`), sorted, each
/// once. Empty when that evidence bound no report.
fn latest_report_words(ctx: &GateContext, project: &str, scenario: &str) -> BTreeSet<String> {
    let evidence: Vec<&canon_model::EvidenceRecord> = ctx
        .evidence_index()
        .by_scenario
        .get(scenario)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.evidence[i])
        .filter(|e| e.project_id.as_ref().is_none_or(|p| p.as_str() == project))
        .collect();
    let Some(latest) = crate::freshness::latest_evidence(&evidence) else {
        return BTreeSet::new();
    };
    latest
        .attachments
        .iter()
        .filter_map(|a| {
            let format = serde_json::to_value(a.format?).ok()?;
            Some(format!("{}:{}", format.as_str()?, a.path))
        })
        .collect()
}

/// The ONE batch command that records the suite again (0.28 D11): `canon
/// evidence add-all` with a `--report` for every report file bound
/// to the latest evidence of `scenarios` (`(project_id, scenario_id)` pairs),
/// as the roles a re-verification runs under. Never a per-scenario loop.
/// `--project` is added only when the repo has several spec roots
/// (`multi_root`), where it is required, and then once per root that has
/// evidenced scenarios: one command each, in root order. A root whose
/// evidence bound no report has no command (the caller says to pass its
/// `--report`s).
pub fn batch_commands(
    ctx: &GateContext,
    scenarios: &[(&str, &str)],
    multi_root: bool,
) -> Vec<String> {
    let mut roots: Vec<(&str, BTreeSet<String>)> = Vec::new();
    for (project, scenario) in scenarios {
        let words = latest_report_words(ctx, project, scenario);
        match roots.iter_mut().find(|(p, _)| p == project) {
            Some((_, all)) => all.extend(words),
            None => roots.push((project, words)),
        }
    }
    roots
        .into_iter()
        .filter(|(_, reports)| !reports.is_empty())
        .map(|(project, reports)| {
            let mut command = String::from("canon evidence add-all");
            if multi_root {
                command.push_str(&format!(" --project {project}"));
            }
            for word in reports {
                command.push_str(&format!(" --report {}", crate::audit::shell_quote(&word)));
            }
            command.push_str(" --role implementer");
            command
        })
        .collect()
}

/// What a re-verification refusal says, ending in the command that
/// clears it ([`batch_commands`]). `scenarios` are `(project_id, scenario_id)` pairs.
pub fn reverify_remedy(ctx: &GateContext, scenarios: &[(&str, &str)], multi_root: bool) -> String {
    let commands = batch_commands(ctx, scenarios, multi_root);
    let how = match commands.as_slice() {
        [] => "record the evidence again with `canon evidence add-all` and one --report for each test report of the suite (junit:, cucumber: or swift-testing: followed by its path; add --project when the repo has several spec roots)".to_string(),
        [one] => format!("record the evidence again with `{one}`"),
        many => format!("record the evidence again, once per spec root: {}", many.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join("; ")),
    };
    format!("{how}; a scenario review stays current when the verdict and the checks are the same, and a changed verdict or check stales it")
}

/// The re-verification remedy of a finding that names its scenarios: the
/// per-scenario `canon evidence add` (it takes one `--scenario`, and
/// no filter on a batch), once for each scenario, grouped by spec root so
/// each command carries its own `--project`. Not the whole-suite batch.
pub fn scoped_reverify_remedy(scenarios: &[(&str, &str)]) -> String {
    let mut roots: Vec<(&str, Vec<&str>)> = Vec::new();
    for (project, id) in scenarios {
        match roots.iter_mut().find(|(p, _)| p == project) {
            Some((_, ids)) => ids.push(id),
            None => roots.push((project, vec![id])),
        }
    }
    if roots.is_empty() {
        roots.push(("<root>", vec!["<scenario-id>"]));
    }
    let commands = roots
        .iter()
        .map(|(project, ids)| {
            let ids = ids.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
            format!("`canon evidence add --project {project} --scenario <id> --report <junit|cucumber|swift-testing>:<path> --role implementer` for each of {ids}")
        })
        .collect::<Vec<_>>()
        .join("; and ");
    format!(
        "record the evidence again for {SCOPED_MARK} with {commands}; the rest of the suite needs nothing; a scenario review stays current when the verdict and the checks are the same, and a changed verdict or check stales it"
    )
}

/// `<first three>, … N more`: the scenarios a re-verification names.
pub fn reverify_scenarios(scenarios: &[(&str, &str)]) -> String {
    let shown = scenarios
        .iter()
        .take(3)
        .map(|(_, id)| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(", ");
    match scenarios.len().saturating_sub(3) {
        0 => shown,
        more => format!("{shown}, … {more} more"),
    }
}

/// How many spec roots the indexed scenarios come from: the gate does not read
/// `canon.yaml`, so this stands in for "the repo has several spec roots".
fn distinct_projects(ctx: &GateContext) -> usize {
    ctx.scenarios
        .iter()
        .map(|s| s.project_id.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}

/// Whether `violation` is a re-verification refusal ([`reverify_remedy`]),
/// so a caller can add the batch command as the refusal's hint.
pub fn is_reverify(violation: &Violation) -> bool {
    violation.detail.contains(REVERIFY_MARK)
}

/// Whether `violation` is a re-verification refusal that names only the
/// scenarios its finding is about ([`scoped_reverify_remedy`]).
pub fn is_scoped_reverify(violation: &Violation) -> bool {
    violation.detail.contains(SCOPED_MARK)
}

const SCOPED_MARK: &str = "the scenarios the finding names";

const REVERIFY_MARK: &str = "no evidence recorded after";

/// The brief review step a refusal names ([`BriefStep::text`]) when its
/// finding waits for a brief review; `None` for any other violation.
pub fn brief_review_step(violation: &Violation) -> Option<&str> {
    violation
        .detail
        .split_once(BRIEF_REVIEW_MARK)
        .map(|(_, step)| step)
}

const BRIEF_REVIEW_MARK: &str = "is closed `fixed` and waits for a brief review: ";

/// The look a refusal names ([`Look::text`]) when its blocker waits for one, alone or beside new evidence; `None` for any
/// other violation.
pub fn look_step(violation: &Violation) -> Option<&str> {
    violation.detail.split_once(LOOK_MARK).map(|(_, step)| step)
}

const LOOK_MARK: &str = "waits for one look at its fix: ";

fn fixed_blocker_violation(
    ctx: &GateContext,
    fixed: &FixedBlocker<'_>,
    subjects: &[&str],
    waits: &Waits<'_>,
) -> Violation {
    let finding = fixed.finding;
    let subjects = subjects
        .iter()
        .map(|s| format!("`{s}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let state = match waits {
        Waits::BriefReview(step) => format!("{BRIEF_REVIEW_MARK}{}", step.text),
        Waits::Look(look) => format!("is closed `fixed` and {LOOK_MARK}{}", look.text),
        Waits::Evidence(unmet, look) => format!(
            "is closed `fixed` but not re-verified: {} evidenced scenario(s) ({}) have {REVERIFY_MARK} the finding was closed `fixed` ({}); {}{}",
            unmet.len(),
            reverify_scenarios(unmet),
            fixed.closed.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            if fixed.is_scoped() { scoped_reverify_remedy(unmet) } else { reverify_remedy(ctx, unmet, distinct_projects(ctx) > 1) },
            look.as_ref().map_or_else(String::new, |look| format!("; it also {LOOK_MARK}{}", look.text))
        ),
    };
    let violation = Violation::new(
        FailureClass::OpenBlocker,
        fixed.id(),
        format!(
            "blocker finding by `{}` on change `{}` (subject {subjects}) {state}",
            finding.reviewer,
            finding.change_id.as_str(),
        ),
    )
    .process();
    match waits {
        Waits::BriefReview(BriefStep {
            reason: Some(reason),
            ..
        }) => violation.with_reason(*reason),
        _ => violation,
    }
}

/// The change-level reviews of `change` that are a chore's sign-off: a plan review (0.46, `plan`) is the brief's, never a chore's.
fn chore_reviews<'a>(ctx: &'a GateContext, change: &ChangeId) -> Vec<&'a Review> {
    ctx.reviews
        .iter()
        .filter(|r| r.change_id.as_ref() == Some(change) && !r.is_plan())
        .collect()
}

/// Why a chore change has no qualifying change-level review (0.23 D5), or
/// `None` when it has one. The reviews of `change` are folded to the latest
/// per reviewer; one must be `signed`, pin the brief ([`PinnedSpec::Brief`])
/// in a way `current` accepts, and, with `distinct_actor`, be by a reviewer
/// and an actor that attested none of the evidence of `subject`'s scenarios,
/// nor from one of its sessions. Whether a brief pin still stands is the
/// caller's judgement, since a pin of canon 0.61 may need the brief's history
/// (0.62): `current` says why one no longer does.
///
/// With `on_tree` (0.37), the code tree a chore's approval recorded and that is
/// still the current one, the review must also have seen that code
/// ([`Review::code_tree`]): the chore asks for no evidence because the human
/// approved it over this code, so the review that stands for it is a review of
/// this code. A review of other code (the chore's code arrived after it, and the
/// same brief was approved again) no longer counts, nor does one that recorded
/// no tree.
pub fn change_review_gap(
    ctx: &GateContext,
    subject: &Subject,
    change: &ChangeId,
    current: &dyn Fn(&Review) -> Result<(), String>,
    distinct_actor: bool,
    on_tree: Option<&str>,
) -> Option<String> {
    let reviews = chore_reviews(ctx, change);
    let reviews: Vec<&Review> = latest_by_key(&reviews, |r| r.reviewer.clone())
        .into_iter()
        .copied()
        .collect();
    if reviews.is_empty() {
        return Some(format!(
            "no review of change `{}` (a chore needs one change-level review)",
            change.as_str()
        ));
    }
    let (signed, unsigned): (Vec<&Review>, Vec<&Review>) =
        reviews.into_iter().partition(|r| r.outcome.is_signed());
    let mut standing: Vec<&Review> = Vec::new();
    let mut stale: Vec<String> = Vec::new();
    for review in signed {
        let judged = match &review.pins {
            Some(pins) if pins.scenario_digest_scope == PinnedSpec::Brief => current(review),
            _ => Err("it pins no brief".to_string()),
        };
        match judged {
            Ok(()) => standing.push(review),
            Err(why) => stale.push(format!("`{}` ({why})", review.reviewer)),
        }
    }
    if standing.is_empty() {
        if !stale.is_empty() {
            return Some(format!(
                "stale review of change `{}` by {}; review the chore again",
                change.as_str(),
                stale.join(", ")
            ));
        }
        let outcomes = unsigned
            .iter()
            .map(|r| format!("`{}` {}", r.reviewer, r.outcome.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        return Some(format!(
            "no signed review of change `{}`: the latest review recorded no sign-off ({outcomes})",
            change.as_str()
        ));
    }
    let standing: Vec<&Review> = match on_tree {
        None => standing,
        Some(tree) => {
            let (on_code, other): (Vec<&Review>, Vec<&Review>) = standing
                .into_iter()
                .partition(|r| r.code_tree.as_deref() == Some(tree));
            if on_code.is_empty() {
                let who = other
                    .iter()
                    .map(|r| format!("`{}`", r.reviewer))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Some(format!(
                    "the review of change `{}` by {who} saw other code than the approval it stands on (code tree {tree}): the chore was approved again over code that came after the review; review the chore again",
                    change.as_str()
                ));
            }
            on_code
        }
    };
    if !distinct_actor {
        return None;
    }
    let evidence: Vec<&canon_model::EvidenceRecord> =
        crate::spec_coverage::subject_scenarios(ctx, &subject.subject_id)
            .into_iter()
            .flat_map(|s| scenario_evidence(ctx, s))
            .collect();
    let actors: BTreeSet<&str> = evidence
        .iter()
        .map(|e| e.envelope.actor.agent_id.as_str())
        .collect();
    let sessions: BTreeSet<&str> = evidence
        .iter()
        .filter_map(|e| e.envelope.actor.session_id.as_ref())
        .map(canon_model::SessionId::as_str)
        .collect();
    let independent = |r: &Review| {
        !actors.contains(r.reviewer.as_str())
            && !actors.contains(r.envelope.actor.agent_id.as_str())
            && r.envelope
                .actor
                .session_id
                .as_ref()
                .is_none_or(|s| !sessions.contains(s.as_str()))
    };
    if standing.iter().any(|r| independent(r)) {
        return None;
    }
    Some(format!(
        "every review of change `{}` is by an actor, or from a session, that also attested the subject's evidence; spec_coverage.require_review.distinct_actor wants an independent reviewer",
        change.as_str()
    ))
}
