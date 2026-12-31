//! The blockers closed `fixed`: what each still waits for before it stops blocking, and who may look at the fix.

use std::collections::BTreeSet;
use std::sync::PoisonError;

use chrono::{DateTime, Utc};

use canon_model::{
    Actor, EvidenceRecord, Finding, FindingDisposition, FindingSeverity, FirstFixed, FixSeen,
    Review, Scenario, SessionId, Subject, SubjectId,
};

use crate::context::GateContext;
use crate::failure_class::{FailureClass, Violation};
use crate::freshness::{no_evidence_after, scenario_evidence, scenarios_without_evidence_after};
use crate::history::{archived_evidence_naming, archived_findings, archived_reviews};
use crate::lint::{At, Level, RuleId};
use crate::remedy::{
    BRIEF_REVIEW_MARK, LOOK_MARK, REVERIFY_MARK, distinct_projects, reverify_remedy,
    reverify_scenarios, scoped_reverify_remedy,
};
use crate::spec_coverage::{latest_scenario, subject_change_ids, subject_scenarios};

use super::{finding_subject, wants_distinct_actor};

/// A blocker whose latest disposition is `fixed` ([`super`]).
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

/// The one review of a fix by somebody who did not write it (0.68, [`super`]).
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
        finding_subject(self.finding)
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

    /// The look at the fix that is still owed ([`super`]); `None` when one was taken, when the record carries no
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
        let earlier = ctx
            .reviews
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
            });
        Some(Look {
            text: format!(
                "{who} reads the fix{commit} and records one signed review: `{command}`{others}{earlier}; new evidence does not stand in for it, and one review settles every blocker closed before it that asks about that scenario"
            ),
            command,
        })
    }

    /// The mark of a fix nobody is on record as having read.
    fn owed(&self, ctx: &GateContext) -> Option<&FirstFixed> {
        let first = self.finding.first_fixed.as_ref()?;
        (!first.looked && self.looks(ctx, first).next().is_none()).then_some(first)
    }

    /// The reviews on record that are the look at the fix `first` marks. The archive is asked last: an older canon moves a look
    /// there when its reviewer reviews the scenario again.
    fn looks<'s>(
        &self,
        ctx: &'s GateContext,
        first: &FirstFixed,
    ) -> impl Iterator<Item = &'s Review> {
        let seen = FixSeen {
            finding: self.id(),
            first_fixed: first.at,
        };
        ctx.reviews
            .iter()
            .chain(std::iter::once_with(move || archived_reviews(ctx)).flatten())
            .filter(move |review| review.fixes_seen.contains(&seen))
    }

    /// Whether the blocker still waits for evidence of `scenario`, as [`Self::unmet`] says of a whole subject.
    fn waits_for_evidence_of(&self, ctx: &GateContext, scenario: &Scenario) -> bool {
        (!self.is_scoped() || self.finding.scenario_ids.contains(&scenario.scenario_id))
            && scenario
                .subject_id
                .as_ref()
                .is_some_and(|subject| holders(ctx, self.finding).contains(&subject))
            && no_evidence_after(ctx, scenario, self.closed)
            && self.brief_review(ctx) != Some(BriefReview::Settled)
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

/// Whether `actor` wrote `review`: as its reviewer, as its author, or from its session.
fn wrote(review: &Review, actor: &Actor) -> bool {
    review.reviewer == actor.agent_id || same_hand(&review.envelope.actor, actor)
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

/// Whether evidence of `scenario` was ever recorded by an actor `own` knows, superseded and archived records included: what
/// somebody else recorded later does not make its author another person. `staged` is the evidence that waits for
/// `canon gate promote`: it is recorded too.
fn evidenced_by(
    ctx: &GateContext,
    staged: &[EvidenceRecord],
    scenario: &Scenario,
    own: &impl Fn(&Actor) -> bool,
) -> bool {
    let theirs = |e: &EvidenceRecord| is_of(e, scenario) && own(&e.envelope.actor);
    staged.iter().any(theirs)
        || scenario_evidence(ctx, scenario).into_iter().any(theirs)
        || archived_evidence_naming(ctx, &scenario.scenario_id)
            .iter()
            .any(theirs)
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
    let lint = &ctx.policy.lint;
    [RuleId::BLOCKER_UNVERIFIED, RuleId::REVIEW_MISSING]
        .into_iter()
        .find(|rule| lint.is_written(*rule))
        .is_none_or(|rule| wants_distinct_actor(lint.settings_at(At::Now), rule))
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

/// Whether a `fixed` close of `finding` by `closer`, not recorded yet, is the look at the fix ([`super`]). `closer` has the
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

/// The blockers closed `fixed` that `recorder` looked at and that still wait for evidence of `scenario`: whoever read a fix does
/// not record that evidence first ([`super`]). Empty where the gate asks for no look by somebody apart from the author.
pub fn looks_by<'c>(
    ctx: &'c GateContext,
    scenario: &Scenario,
    recorder: &Actor,
) -> Vec<FixedBlocker<'c>> {
    let lint = &ctx.policy.lint;
    let rule = RuleId::BLOCKER_UNVERIFIED;
    if lint.now(rule).level == Level::Off || !wants_distinct_actor(lint.settings_at(At::Now), rule)
    {
        return Vec::new();
    }
    fixed_blockers(ctx)
        .into_iter()
        .filter(|fixed| {
            fixed.finding.first_fixed.as_ref().is_some_and(|first| {
                fixed.waits_for_evidence_of(ctx, scenario)
                    && ((first.looked && same_hand(&first.by, recorder))
                        || fixed
                            .looks(ctx, first)
                            .any(|review| wrote(review, recorder)))
            })
        })
        .collect()
}

/// The blockers closed `fixed` whose fix `review`, not recorded yet, is the one look at ([`super`]): what it records as
/// [`Review::fixes_seen`]. `staged` is the evidence that waits for promotion.
pub fn fixes_read<'c>(
    ctx: &'c GateContext,
    staged: &[EvidenceRecord],
    review: &Review,
) -> Vec<FixedBlocker<'c>> {
    if !review.outcome.is_signed() {
        return Vec::new();
    }
    let own = |actor: &Actor| wrote(review, actor);
    let reviewed = review
        .scenario_id
        .as_ref()
        .and_then(|id| latest_scenario(ctx, &review.project_id, id));
    let apart = apart(ctx);
    fixed_blockers(ctx)
        .into_iter()
        .filter(|fixed| fixed.owed(ctx).is_some())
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

pub(crate) fn fixed_blocker_violation(
    ctx: &GateContext,
    fixed: &FixedBlocker<'_>,
    subjects: &[&str],
    waits: &Waits<'_>,
    level: Level,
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
            fixed
                .closed
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            if fixed.is_scoped() {
                scoped_reverify_remedy(unmet)
            } else {
                reverify_remedy(ctx, unmet, distinct_projects(ctx) > 1)
            },
            look.as_ref().map_or_else(String::new, |look| format!(
                "; it also {LOOK_MARK}{}",
                look.text
            ))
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
    .lint(RuleId::BLOCKER_UNVERIFIED, level);
    match waits {
        Waits::BriefReview(BriefStep {
            reason: Some(reason),
            ..
        }) => violation.with_reason(*reason),
        _ => violation,
    }
}
