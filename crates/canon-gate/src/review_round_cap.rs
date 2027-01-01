//! `review-round-cap` (0.61): a review round past the `max_rounds` of the lint rule `review-rounds` needs an escalation.
//!
//! Rounds are counted per change and per stage. The plan stage's rounds are the rounds of the change's plan reviews and
//! of its plan-stage findings together; the code stage's are the rounds of its code-stage findings. A finding's stage is
//! the `stage` it stores, or, for a finding written before 0.61, the one [`stage_of`] derives from its `review_id` the way
//! `canon findings create` decides it: `plan` when it names a plan review, active or archived, `code` otherwise.
//!
//! An escalated record (a plan review with `plan.escalation`, a finding with `escalation`) at round R covers every
//! over-cap round of its change and stage up to and including R. Each over-cap round no escalated record covers is one
//! violation, subject `<change>#<stage>.<round>`. A `policy.yaml` that does not parse, or an unusable setting of the cap,
//! is one violation, subject `reviews` ([`cap`] is the one judgement of both, which the write commands share): whether a
//! cap is set cannot be told, so the check never reads it as none. (In the full gate a wrong entry of `lint:` is named by
//! [`crate::policy_keys`].)
//!
//! Rounds are never judged on part of the history: an archived review record that cannot be read, or a review or finding
//! record of the ledger that does not read, is a violation. In the full gate, a ledger record another check already names
//! (a blocking record problem, a layout problem, an unreadable finding while the policy writes a blocker rule) is
//! left to it, so each bad record is named once; the archive, which no other check reads, is always named here. The ship
//! guard ([`change_violations`]) reads no other check, so for it every such record is a violation of this class.
//!
//! Only open changes are judged: a change whose latest `change_state` decision is `deferred` or `dropped` is not. Whether
//! a change shipped is read from its subjects' move history and its brief's git history, which canon-gate does not read:
//! `canon-cli` drops the violations of a shipped change ([`violation_change`] names the change of each) and judges a change
//! it cannot tell about as open.
//!
//! Without the rule (and with a policy that parses) the check reports nothing and reads no review history. A policy that
//! writes the rule at `off` caps nothing, and a record that does not read still blocks.
//!
//! The approval that turned the cap on, or lowered it, is its start time. A round's time is when its record was first written, a superseded
//! version included. The limit of a stage ([`Limit`]) is then the larger of the cap and one past its highest round
//! recorded before the start, so an earlier round is never past it, and a stage that had reached the cap ends one round
//! later. The gate, the ship guard, the write commands and the delegation hints all take the limit from here.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::{ChangeId, Finding, FindingStage, RecordKind, Review, ReviewId};
use chrono::{DateTime, SecondsFormat, Utc};

use crate::context::{GateCheck, GateContext};
use crate::failure_class::{FailureClass, Violation};
use crate::lint::{At, Level, LintProblem, Options, RuleId, Setting, Since};
use crate::policy::{PolicyDiagnostic, PolicyResolution};

/// The review round cap of a policy: at most `max_rounds` rounds in each stage of a change without an escalation, and, with
/// `since`, only rounds recorded at or after that time judged ([`Limit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewCap {
    pub max_rounds: u32,
    pub since: Option<DateTime<Utc>>,
}

/// The subject of the violation a cap that cannot be read gives.
pub const SECTION_SUBJECT: &str = "reviews";

/// Why the review round cap cannot be read from a policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapUnreadable {
    /// `policy.yaml` does not parse (or cannot be read): whether it sets a cap cannot be told.
    Policy(String),
    /// What sets the cap is wrong: an entry of `lint`, or an old key that is left beside it.
    Section(String),
}

/// The cap `policy` sets, the one judgement the gate, the ship guard and the two round-taking write commands share:
/// `Ok(None)` when the policy parses and `review-rounds` is off (or there is no policy file), `Err` when the file does not
/// parse or what sets the rule is wrong. An unparsable file never turns the cap off. The level is not told: a cap at
/// `warn` or lower is a cap, and who asks judges the round by the level.
pub fn cap(policy: &PolicyResolution) -> Result<Option<ReviewCap>, CapUnreadable> {
    if let Some(detail) = policy
        .diagnostics
        .iter()
        .find_map(|diagnostic| match diagnostic {
            PolicyDiagnostic::Malformed { path, detail } => {
                Some(format!("{}: {detail}", path.display()))
            }
            _ => None,
        })
    {
        return Err(CapUnreadable::Policy(detail));
    }
    if let Some(problem) = wrong_entry(policy) {
        return Err(CapUnreadable::Section(problem.to_string()));
    }
    let lint = &policy.lint;
    let Some(max_rounds) = rounds_of(lint.now(RuleId::REVIEW_ROUNDS)) else {
        return Ok(None);
    };
    // Where the limit began: a change of the level moves nothing, nor does a higher limit that was lowered to this one's.
    let since = match lint.since_when(|then| {
        rounds_of(then.rule(RuleId::REVIEW_ROUNDS)).is_some_and(|n| n <= max_rounds)
    }) {
        // Without an approval the cap holds what is written now, with no round more; the gate judges a recorded round by
        // its own time, and passes over it.
        Since::Beginning | Since::Unapproved => None,
        Since::Approval(at) => Some(at),
    };
    Ok(Some(ReviewCap { max_rounds, since }))
}

/// The cap `setting` puts on the rounds; none at `off`.
fn rounds_of(setting: &Setting) -> Option<u32> {
    match setting.options {
        Options::ReviewRounds { max_rounds } if setting.level != Level::Off => max_rounds,
        _ => None,
    }
}

/// The problem that leaves it unknown whether there is a cap: the rule's own entry, one that holds the rules, or an old key.
fn wrong_entry(policy: &PolicyResolution) -> Option<&LintProblem> {
    const RULE: &str = "lint.rules.review-rounds";
    policy.lint.problems().iter().find(|problem| {
        problem.is_old_key()
            || ["lint", "lint.rules", RULE].contains(&problem.entry.as_str())
            || problem
                .entry
                .strip_prefix(RULE)
                .is_some_and(|rest| rest.starts_with('.'))
    })
}

/// The last round a stage of a change may record without an escalation, and how it was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub round: u32,
    cap: ReviewCap,
    /// The highest round recorded before the cap's start time.
    earlier: Option<u32>,
}

impl Limit {
    /// The limit of `cap` for a stage whose highest round recorded before its start time is `earlier`.
    pub fn new(cap: ReviewCap, earlier: Option<u32>) -> Self {
        Self {
            round: cap
                .max_rounds
                .max(earlier.map_or(0, |round| round.saturating_add(1))),
            cap,
            earlier,
        }
    }

    /// The limit as a message names it, with `unit` after its number (`" review rounds"`, or nothing).
    pub fn named(&self, unit: &str) -> String {
        let ReviewCap { max_rounds, since } = self.cap;
        let Some(since) = since else {
            return format!("the policy's cap of {max_rounds}{unit} (`review-rounds`)");
        };
        let since = since.to_rfc3339_opts(SecondsFormat::AutoSi, true);
        match self.earlier {
            Some(earlier) if self.round > max_rounds => format!(
                "the limit of {}{unit}, one past round {earlier}, the highest recorded before the cap of {max_rounds} began at {since} (`review-rounds`)",
                self.round
            ),
            _ => format!(
                "the policy's cap of {max_rounds}{unit} (`review-rounds`, for rounds since {since})"
            ),
        }
    }
}

/// The limit of `stage` of `change` under `cap`. `reviews` and `findings` are every version on record, superseded ones
/// included: any version written before the start time shows that its round was.
pub fn limit<'a>(
    cap: ReviewCap,
    change: &ChangeId,
    stage: FindingStage,
    reviews: impl IntoIterator<Item = &'a Review>,
    findings: impl IntoIterator<Item = &'a Finding>,
    plan_ids: &BTreeSet<ReviewId>,
) -> Limit {
    let earlier = cap.since.and_then(|since| {
        highest_round(
            change,
            stage,
            reviews
                .into_iter()
                .filter(|review| review.envelope.at < since),
            findings
                .into_iter()
                .filter(|finding| finding.envelope.at < since),
            plan_ids,
        )
    });
    Limit::new(cap, earlier)
}

/// [`limit`] on the records of `ctx`: the archive's finding versions are read only when the cap has a start time.
pub fn limit_in(
    ctx: &GateContext,
    cap: ReviewCap,
    change: &ChangeId,
    stage: FindingStage,
    plan_ids: &BTreeSet<ReviewId>,
) -> Limit {
    let superseded = cap
        .since
        .map_or(&[][..], |_| crate::history::archived_findings(ctx));
    limit(
        cap,
        change,
        stage,
        crate::history::review_history(ctx),
        ctx.findings.iter().chain(superseded),
        plan_ids,
    )
}

/// The ids of the plan reviews among `reviews`.
pub fn plan_review_ids<'a>(reviews: impl IntoIterator<Item = &'a Review>) -> BTreeSet<ReviewId> {
    reviews
        .into_iter()
        .filter(|review| review.is_plan())
        .filter_map(|review| review.review_id)
        .collect()
}

/// The stage of `finding`: the one it stores, else `plan` when its `review_id` is one of `plan_ids` and `code` otherwise.
pub fn stage_of(finding: &Finding, plan_ids: &BTreeSet<ReviewId>) -> FindingStage {
    finding.stage.unwrap_or_else(|| {
        if finding
            .review_id
            .is_some_and(|review_id| plan_ids.contains(&review_id))
        {
            FindingStage::Plan
        } else {
            FindingStage::Code
        }
    })
}

/// The highest round recorded in `stage` of `change`: the plan reviews among `reviews` (plan stage only) and the findings
/// among `findings` whose stage is `stage`. `None` when the stage has no record.
pub fn highest_round<'a>(
    change: &ChangeId,
    stage: FindingStage,
    reviews: impl IntoIterator<Item = &'a Review>,
    findings: impl IntoIterator<Item = &'a Finding>,
    plan_ids: &BTreeSet<ReviewId>,
) -> Option<u32> {
    let review_rounds = reviews
        .into_iter()
        .filter(|_| stage == FindingStage::Plan)
        .filter(|review| review.change_id.as_ref() == Some(change))
        .filter_map(|review| review.plan.as_ref().map(|plan| plan.round));
    let finding_rounds = findings
        .into_iter()
        .filter(|finding| &finding.change_id == change && stage_of(finding, plan_ids) == stage)
        .map(|finding| finding.round);
    review_rounds.chain(finding_rounds).max()
}

/// The change a `review-round-cap` violation names, from its subject `<change>#<stage>.<round>`; `None` for the
/// violation of a malformed section and for any other class.
pub fn violation_change(violation: &Violation) -> Option<ChangeId> {
    if violation.class != FailureClass::ReviewRoundCap {
        return None;
    }
    let (change, _) = violation.subject.split_once('#')?;
    ChangeId::parse(change).ok()
}

/// `review-round-cap` (module doc).
#[derive(Debug)]
pub struct ReviewRoundCapCheck;

impl GateCheck for ReviewRoundCapCheck {
    fn name(&self) -> &'static str {
        "review-round-cap"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        violations(ctx, None)
    }
}

/// The violations of the changes in `changes` alone, and the ones no change owns (an unreadable cap or record): what the
/// ship guard of a subject adds for the changes it answers for.
pub fn change_violations(ctx: &GateContext, changes: &[ChangeId]) -> Vec<Violation> {
    violations(ctx, Some(changes))
}

/// One record that holds a round of a change in a stage.
struct Held {
    round: u32,
    at: DateTime<Utc>,
    escalated: bool,
    label: String,
}

fn violations(ctx: &GateContext, only: Option<&[ChangeId]>) -> Vec<Violation> {
    let cap = match cap(&ctx.policy) {
        // Off, and the records it would read still block where the policy writes it.
        Ok(None) if ctx.policy.lint.is_written(RuleId::REVIEW_ROUNDS) => None,
        Ok(None) => return Vec::new(),
        // The full gate names the entry itself.
        Err(CapUnreadable::Section(_)) if only.is_none() && wrong_entry(&ctx.policy).is_some() => {
            None
        }
        Err(CapUnreadable::Policy(detail)) => {
            return vec![Violation::new(
                FailureClass::ReviewRoundCap,
                SECTION_SUBJECT,
                format!(
                    "policy.yaml does not parse ({detail}); whether it caps review rounds (`review-rounds`) cannot be told, so it is not read as no cap"
                ),
            )];
        }
        Err(CapUnreadable::Section(detail)) => {
            return vec![Violation::new(
                FailureClass::ReviewRoundCap,
                SECTION_SUBJECT,
                format!(
                    "what policy.yaml says of the review round cap is unusable ({detail}); refusing rather than treating it as no cap"
                ),
            )];
        }
        Ok(Some(cap)) => Some(cap),
    };
    // A record the rounds could stand on that does not read: the rounds are not judged on what is left. The full gate names a
    // ledger record another check already names through that check alone (each bad record once); the ship guard reads no
    // other check's output, so for it (`only`) every such record is a `review-round-cap` violation, the blocking ones
    // (tampered, malformed, old layout) included.
    let ship_guard = only.is_some();
    // An old version of a finding tells when its round was recorded, which only a start time asks.
    let superseded_findings = cap.and_then(|cap| cap.since).map_or(&[][..], |_| {
        crate::history::unreadable_archived_findings(ctx)
    });
    let mut out: Vec<Violation> = crate::history::unreadable_archived_reviews(ctx)
        .iter()
        .map(|unreadable| ("review", unreadable))
        .chain(
            superseded_findings
                .iter()
                .map(|unreadable| ("finding", unreadable)),
        )
        .map(|(kind, unreadable)| {
            Violation::new(
                FailureClass::ReviewRoundCap,
                unreadable.subject.clone(),
                format!("an archived {kind} cannot be read ({}); review rounds are never judged on part of the history, so fix or restore it", unreadable.detail),
            )
        })
        .chain(
            ctx.corpus_violations
                .iter()
                .filter(|(kind, violation)| {
                    matches!(kind, RecordKind::Review | RecordKind::Finding)
                        && (ship_guard
                            || !crate::spec_coverage::names_read_problem(ctx, *kind, violation))
                })
                .chain(
                    ctx.review_record_violations
                        .iter()
                        .filter(|_| ship_guard),
                )
                .map(|(kind, violation)| {
                    Violation::new(
                        FailureClass::ReviewRoundCap,
                        violation.subject.clone(),
                        format!("a {} record of the ledger cannot be read ({}: {}); review rounds are never judged on part of the history, so fix or restore it", kind.as_str(), violation.class.as_str(), violation.detail),
                    )
                }),
        )
        .collect();
    let Some(cap) = cap else {
        return out;
    };
    let judged = |change: &ChangeId| {
        only.is_none_or(|changes| changes.contains(change)) && !ctx.set_aside.is_closed(change)
    };
    let reviews: Vec<&Review> = crate::history::review_history(ctx).collect();
    let plan_ids = plan_review_ids(reviews.iter().copied());
    let mut held: BTreeMap<(ChangeId, FindingStage), Vec<Held>> = BTreeMap::new();
    for review in &reviews {
        let (Some(change), Some(plan)) = (&review.change_id, &review.plan) else {
            continue;
        };
        if !judged(change) {
            continue;
        }
        let label = match review.review_id {
            Some(id) => format!("plan review {id} by `{}`", review.reviewer),
            None => format!("plan review by `{}`", review.reviewer),
        };
        held.entry((change.clone(), FindingStage::Plan))
            .or_default()
            .push(Held {
                round: plan.round,
                at: review.envelope.at,
                escalated: plan.escalation.is_some(),
                label,
            });
    }
    for finding in &ctx.findings {
        if !judged(&finding.change_id) {
            continue;
        }
        held.entry((finding.change_id.clone(), stage_of(finding, &plan_ids)))
            .or_default()
            .push(Held {
                round: finding.round,
                at: finding.envelope.at,
                escalated: finding.escalation.is_some(),
                label: format!(
                    "finding {}_{}_{}",
                    finding.change_id.as_str(),
                    finding.round,
                    finding.seq
                ),
            });
    }
    for ((change, stage), records) in held {
        // Most stages never pass the cap itself, so their earlier rounds are not asked for.
        if records.iter().all(|record| record.round <= cap.max_rounds) {
            continue;
        }
        let limit = limit_in(ctx, cap, &change, stage, &plan_ids);
        let covered = records
            .iter()
            .filter(|record| record.escalated)
            .map(|record| record.round)
            .max()
            .unwrap_or(0);
        // A direct human brief approval (not delegated) covers plan-stage rounds recorded at or before it.
        let human_approved_at = (stage == FindingStage::Plan)
            .then(|| {
                ctx.change_states
                    .iter()
                    .filter(|state| {
                        state.change_id == change
                            && state.state == canon_model::ChangeDecision::Approved
                            && state.review_id.is_none()
                            && !state
                                .envelope
                                .authority
                                .as_deref()
                                .is_some_and(|a| a.starts_with("delegation:"))
                            && !state
                                .legacy_line
                                .as_deref()
                                .is_some_and(|line| line.contains("(delegated to "))
                    })
                    .map(|state| state.envelope.at)
                    .max()
            })
            .flatten();
        let mut uncovered: BTreeMap<u32, (DateTime<Utc>, BTreeSet<&str>)> = BTreeMap::new();
        for record in &records {
            if record.round > cap.max_rounds
                && record.round > covered
                && human_approved_at.is_none_or(|approved| record.at > approved)
            {
                let (at, labels) = uncovered
                    .entry(record.round)
                    .or_insert_with(|| (record.at, BTreeSet::new()));
                *at = record.at.min(*at);
                labels.insert(record.label.as_str());
            }
        }
        for (round, (at, labels)) in uncovered {
            let subject = format!("{}#{}.{round}", change.as_str(), stage.as_str());
            if round <= limit.round {
                ctx.pass_over(RuleId::REVIEW_ROUNDS, &subject);
                continue;
            }
            let level = ctx.lint(
                RuleId::REVIEW_ROUNDS,
                || At::Record(at),
                &subject,
                |then| rounds_of(then.rule(RuleId::REVIEW_ROUNDS)).is_some_and(|max| round > max),
            );
            let Some(level) = level else { continue };
            out.push(Violation::new(
                FailureClass::ReviewRoundCap,
                subject,
                format!(
                    "{} round {round} of change `{}` is past {} and no escalated record at round {round} or later covers it ({}); the team rule sends the open blockers to the human after round {}: record the next {} round with `--escalation <GT-<number>|MEM-<id>|https://…>` naming the human's decision",
                    stage.as_str(),
                    change.as_str(),
                    limit.named(""),
                    labels.into_iter().collect::<Vec<_>>().join(", "),
                    limit.round,
                    stage.as_str(),
                ),
            ).lint(RuleId::REVIEW_ROUNDS, level));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use canon_model::{
        Actor, Envelope, FindingSeverity, PlanReview, PlanVerdict, ProjectId, ProvenanceRef, RoleId,
    };
    use canon_store::git_tier::GitTier;
    use canon_store::tier::Tier;

    use crate::context::GateCtx;

    use super::*;

    fn finding(round: u32, seq: u32) -> Finding {
        Finding::new(
            Envelope::new(
                1,
                RecordKind::Finding,
                chrono::Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            ChangeId::parse("c").unwrap(),
            round,
            seq,
            FindingSeverity::Note,
            "r",
            "s",
        )
    }

    #[test]
    fn a_stored_stage_wins_and_a_missing_one_is_derived_from_the_review() {
        let plan_id = ReviewId::new();
        let plan_ids = BTreeSet::from([plan_id]);
        assert_eq!(
            stage_of(&finding(1, 1).raised_in_review(plan_id), &plan_ids),
            FindingStage::Plan
        );
        assert_eq!(stage_of(&finding(1, 1), &plan_ids), FindingStage::Code);
        assert_eq!(
            stage_of(
                &finding(1, 1)
                    .raised_in_review(plan_id)
                    .in_stage(FindingStage::Code),
                &plan_ids
            ),
            FindingStage::Code
        );
    }

    #[test]
    fn the_change_of_a_violation_is_read_from_its_subject() {
        let violation = Violation::new(FailureClass::ReviewRoundCap, "add-login#code.4", "d");
        assert_eq!(
            violation_change(&violation),
            Some(ChangeId::parse("add-login").unwrap())
        );
        let section = Violation::new(FailureClass::ReviewRoundCap, SECTION_SUBJECT, "d");
        assert_eq!(violation_change(&section), None);
    }

    /// F4 Step 5 (finding 3_2): a finding written before 0.61 carries no `stage`, and one that names a plan review the
    /// reviewer's next plan review moved to the archive is still a plan-stage finding, so the gate judges its round in
    /// the plan stage. Read without the archive it would be a code-stage round and the subject `c#code.4`.
    #[test]
    fn a_stage_less_finding_naming_a_plan_review_only_the_archive_holds_is_judged_in_the_plan_stage()
     {
        let dir = tempfile::TempDir::new().unwrap();
        crate::selftest::write_policy_always_in_force(
            dir.path(),
            "lint: { rules: { review-rounds: { level: error, options: { max_rounds: 3 } } } }\n",
        );
        let gate_ctx = GateCtx::from_fixture(dir.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let at = chrono::Utc::now();
        let plan_review = |round: u32, seconds: i64| {
            Review::for_plan(
                Envelope::new(
                    1,
                    RecordKind::Review,
                    at + chrono::Duration::seconds(seconds),
                    Actor::new("r1", RoleId::parse("reviewer").unwrap()),
                ),
                ProjectId::parse("root").unwrap(),
                ChangeId::parse("c").unwrap(),
                "r1",
                "head",
                ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
                PlanReview {
                    round,
                    verdict: PlanVerdict::Revise,
                    digest: format!("sha256:{}", "a".repeat(64)),
                    escalation: None,
                },
            )
            .with_review_id(ReviewId::new())
        };
        let first = plan_review(1, 0);
        let first_id = first.review_id.unwrap();
        tier.write(&first).unwrap();
        tier.write(&plan_review(2, 1)).unwrap();
        tier.write(&finding(4, 1).raised_in_review(first_id))
            .unwrap();

        let gate_context = GateContext::load(
            gate_ctx,
            &canon_policy::SchemaRegistry::load(),
            chrono::Utc::now(),
        )
        .unwrap();
        assert!(
            gate_context
                .reviews
                .iter()
                .all(|review| review.review_id != Some(first_id)),
            "the round-1 plan review is only in the archive"
        );
        assert!(gate_context.findings.iter().all(|f| f.stage.is_none()));
        let subjects: Vec<String> = ReviewRoundCapCheck
            .run(&gate_context)
            .into_iter()
            .map(|violation| violation.subject)
            .collect();
        assert_eq!(subjects, ["c#plan.4"]);
    }

    fn plan_review_at(round: u32, seconds: i64) -> Review {
        Review::for_plan(
            Envelope::new(
                1,
                RecordKind::Review,
                chrono::Utc::now() + chrono::Duration::seconds(seconds),
                Actor::new("r1", RoleId::parse("reviewer").unwrap()),
            ),
            ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r1",
            "head",
            ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
            PlanReview {
                round,
                verdict: PlanVerdict::Revise,
                digest: format!("sha256:{}", "a".repeat(64)),
                escalation: None,
            },
        )
        .with_review_id(ReviewId::new())
    }

    fn fixture(policy: &str) -> (tempfile::TempDir, GateCtx) {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        std::fs::write(dir.path().join(".canon/policy.yaml"), policy).unwrap();
        let gate_ctx = GateCtx::from_fixture(dir.path());
        (dir, gate_ctx)
    }

    fn subjects(gate_ctx: GateCtx) -> Vec<String> {
        let gate_context = GateContext::load(
            gate_ctx,
            &canon_policy::SchemaRegistry::load(),
            chrono::Utc::now(),
        )
        .unwrap();
        ReviewRoundCapCheck
            .run(&gate_context)
            .into_iter()
            .map(|violation| violation.subject)
            .collect()
    }

    /// PR 323 AR-1: an archived round-4 plan review is `c#plan.4`; once the archive's review directory cannot be read (a
    /// symlink in it is a store policy error), the check reports the directory instead of passing on what is left.
    #[cfg(unix)]
    #[test]
    fn an_archive_of_reviews_that_cannot_be_read_never_passes_the_check() {
        let dir = tempfile::TempDir::new().unwrap();
        crate::selftest::write_policy_always_in_force(
            dir.path(),
            "lint: { rules: { review-rounds: { level: error, options: { max_rounds: 3 } } } }\n",
        );
        let gate_ctx = GateCtx::from_fixture(dir.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        tier.write(&plan_review_at(4, 0)).unwrap();
        tier.write(&plan_review_at(1, 1)).unwrap();
        assert_eq!(subjects(gate_ctx.clone()), ["c#plan.4"]);

        let review_dir = dir.path().join(".canon/archive/kind=review");
        std::fs::write(dir.path().join("elsewhere.json"), "{}").unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("elsewhere.json"),
            review_dir.join("linked_00000000.json"),
        )
        .unwrap();
        let after = subjects(gate_ctx);
        assert!(
            !after.is_empty() && after.iter().all(|subject| subject.contains("kind=review")),
            "the unreadable archive is reported, never a clean check: {after:?}"
        );
    }

    /// The cap is one at every level but `off`, approved or not; without an approval it has no start time, so a stage gets no
    /// round past it.
    #[test]
    fn the_rule_caps_rounds_at_every_level_but_off() {
        for level in ["hint", "info", "warn", "error", "off"] {
            let (_dir, gate_ctx) = fixture(&format!(
                "lint: {{ rules: {{ review-rounds: {{ level: {level}, options: {{ max_rounds: 3 }} }} }} }}\n"
            ));
            let policy =
                PolicyResolution::resolve(&gate_ctx.repo, &canon_policy::SchemaRegistry::load());
            let cap = cap(&policy).unwrap();
            assert_eq!(cap.map(|cap| cap.max_rounds), (level != "off").then_some(3));
            assert!(cap.is_none_or(|cap| cap.since.is_none()), "{level}");
        }
        let (_dir, gate_ctx) = fixture("lint: { rules: { review-rounds: error } }\n");
        let policy =
            PolicyResolution::resolve(&gate_ctx.repo, &canon_policy::SchemaRegistry::load());
        assert!(matches!(cap(&policy), Err(CapUnreadable::Section(_))));
    }

    /// PR 323 AR-2: a `policy.yaml` that does not parse cannot say whether it sets a cap, so the check reports it once
    /// (the judgement [`cap`] the write commands share), even with an over-cap round in the ledger.
    #[test]
    fn a_policy_that_does_not_parse_is_one_violation_and_never_no_cap() {
        let (_dir, gate_ctx) = fixture("lint: [unclosed\n");
        GitTier::new(&gate_ctx.ledger_root)
            .write(&finding(4, 1))
            .unwrap();
        let policy =
            PolicyResolution::resolve(&gate_ctx.repo, &canon_policy::SchemaRegistry::load());
        assert!(matches!(cap(&policy), Err(CapUnreadable::Policy(_))));
        assert_eq!(subjects(gate_ctx), [SECTION_SUBJECT]);
    }
}
