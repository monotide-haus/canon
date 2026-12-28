//! The plan reviews of a change: which one counts, what a new risk asks for, and the next round.

use super::scope::out_of_scope;
use super::standing::{read, reviews_hold};
use super::touches::{risks, BriefFacts};
use super::QUOTED_LINES;
use crate::brief_bind::Judge;
use crate::brief_words;
use crate::brief_words::Words;
use canon_gate::lint::RuleId;
use canon_gate::GateContext;
use canon_ingest::contract;
use canon_ingest::contract::{ContractChanges, Standing as BriefStanding};
use canon_model::files::brief::{BriefRead, Touch};
use canon_model::files::policy_yaml::ReviewHolds;
use canon_model::{ChangeId, PlanVerdict, Review};
use chrono::{DateTime, Utc};

/// The plan reviews of `change` among `reviews`, newest last: by round, then by the time they were recorded. Which of
/// them still stand for the brief is [`review_standing`]'s answer.
pub(crate) fn plan_reviews<'a>(
    reviews: impl IntoIterator<Item = &'a Review>,
    change: &ChangeId,
) -> Vec<&'a Review> {
    let mut reviews: Vec<&Review> = reviews
        .into_iter()
        .filter(|review| review.change_id.as_ref() == Some(change) && review.is_plan())
        .collect();
    reviews.sort_by_key(|review| plan_order(review));
    reviews
}

/// Whether the plan review `review` still stands for the brief `text` (0.62), and when not, what moved: what decides
/// that it counts for a delegated approval, holds a round and settles a blocker of a brief review.
pub(crate) fn review_standing(judge: &Judge, review: &Review, text: &str) -> BriefStanding {
    review
        .plan
        .as_ref()
        .map_or(BriefStanding::Unrecoverable, |plan| {
            judge.standing(&plan.digest, review.brief_read.as_ref(), text)
        })
}

/// The plan review of `reviews` recorded last. A round is no order where later edits count (0.68): without a cap a reviewer
/// new to the change starts at 1.
pub(crate) fn recorded_last<'a>(reviews: &[&'a Review]) -> Option<&'a Review> {
    reviews
        .iter()
        .copied()
        .max_by_key(|review| review.envelope.at)
}

/// The plan review that counts for the brief `text` among `reviews` ([`plan_reviews`]: newest last), and what changed since it
/// read the brief: the newest that stands for the text, unchanged, else, with `later_edits` (0.68), the one recorded last
/// ([`recorded_last`]), whatever its verdict, when it stored the contract it read.
pub(crate) fn counted<'a>(
    judge: &Judge,
    reviews: &[&'a Review],
    text: &str,
    later_edits: bool,
) -> Option<(&'a Review, Option<ContractChanges>)> {
    let standing = reviews.iter().rev().copied().find(|review| {
        matches!(
            review_standing(judge, review, text),
            BriefStanding::Stands { .. }
        )
    });
    if let Some(review) = standing {
        return Some((review, None));
    }
    let newest =
        recorded_last(reviews).filter(|review| later_edits && review.brief_read.is_some())?;
    match review_standing(judge, newest, text) {
        BriefStanding::Changed(changes) => Some((newest, Some(changes))),
        _ => None,
    }
}

/// The plan review among `reviews` ([`plan_reviews`]) that settles a blocker of the brief `text` of `change`: the one an approval
/// would count. Where an entry in force that takes the brief says a review holds through later edits (0.68), one that added no
/// risk is allowed for, and one that did, a value of `touches` alone included, is not.
pub(crate) fn settling_review<'a>(
    ctx: &GateContext,
    judge: &Judge,
    reviews: &[&'a Review],
    change: &ChangeId,
    text: &str,
) -> Option<&'a Review> {
    let (review, changes) = counted(judge, reviews, text, true)?;
    let Some(read) = review
        .brief_read
        .as_ref()
        .filter(|_| holds_for(ctx, change, text))
    else {
        return changes.is_none().then_some(review);
    };
    Words::read(&ctx.ctx.repo)
        .is_ok_and(|words| new_risk(text, &words, read, changes.as_ref()).is_none())
        .then_some(review)
}

/// Whether a plan review of `change` counts for later edits of its brief `text`: an entry in force with `review_holds:
/// later-edits` takes the brief.
fn holds_for(ctx: &GateContext, change: &ChangeId, text: &str) -> bool {
    let repo = ctx.ctx.repo.as_path();
    if !reviews_hold(repo) {
        return false;
    }
    let Ok(facts) = BriefFacts::read(ctx, change, text) else {
        return false;
    };
    read(repo).grants.iter().any(|grant| {
        grant.review_holds == ReviewHolds::LaterEdits
            && out_of_scope(ctx, grant, change, Some(&facts)).is_none()
    })
}

/// What an edit added that the plan review did not read, so that a new one is needed (0.68).
pub(crate) struct NewRisk {
    /// The brief declares no `touches` now, which the author writes before the review.
    pub(crate) undeclared: bool,
    pub(crate) why: String,
}

/// The risk the brief `text` was given since a plan review read `read` of it; `None` when it was given none. `changes` are the
/// edits of its contract: without one only `touches`, which is outside it, can have gained a risk. What can be told is what
/// `touches` lists and, by `words`, what of a changed section speaks of deleting or contacting and was not in it as it stands.
pub(crate) fn new_risk(
    text: &str,
    words: &Words,
    read: &BriefRead,
    changes: Option<&ContractChanges>,
) -> Option<NewRisk> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let brief = canon_ingest::brief::parse(&text);
    let listed = contract::touches_of(&brief);
    if changes.is_none() && listed == read.touches {
        return None;
    }
    let undeclared = listed.is_none();
    let mut why = Vec::new();
    match (&read.touches, &listed) {
        (_, None) => why.push("the brief declares no `touches`".to_string()),
        (None, Some(_)) => why.push("the brief that review read declared no `touches`".to_string()),
        (Some(read), Some(listed)) => {
            let added: Vec<&str> = risks(listed.iter().filter(|entry| !read.contains(entry)))
                .into_iter()
                .map(Touch::as_str)
                .collect();
            if !added.is_empty() {
                why.push(format!(
                    "`touches` lists [{}], which that review did not read",
                    added.join(", ")
                ));
            }
        }
    }
    let mut lines: Vec<brief_words::RiskLine> =
        brief_words::risk_lines(&text, words, &read.required);
    lines.retain(|line| {
        changes.is_some_and(|changes| changes.sections.contains(&line.section))
            && read.risk_lines.as_ref().is_none_or(|known| {
                known
                    .get(&line.section)
                    .is_none_or(|digests| !digests.contains(&line.digest))
            })
    });
    if !lines.is_empty() {
        let what = if read.risk_lines.is_some() {
            "passage(s) about deleting or contacting that review did not read there as they stand"
        } else {
            "passage(s) about deleting or contacting in a changed section, and that review, recorded before the policy had `review_holds: later-edits`, does not say which it read"
        };
        let mut quoted: Vec<String> = lines
            .iter()
            .take(QUOTED_LINES)
            .map(|line| {
                format!(
                    "{} line {} ({}): {}",
                    line.section,
                    line.line,
                    line.touch.as_str(),
                    crate::brief_check::excerpt(&line.text)
                )
            })
            .collect();
        if lines.len() > QUOTED_LINES {
            quoted.push(format!("and {} more", lines.len() - QUOTED_LINES));
        }
        why.push(format!("{} {what}: {}", lines.len(), quoted.join("; ")));
    }
    (!why.is_empty()).then(|| NewRisk {
        undeclared,
        why: why.join("; "),
    })
}

/// What the standing approving review of the brief `text` read (0.62.3): `None` without one. It is the newest plan review of
/// `change` by a reviewer who wrote no version of the brief, an approve of the contract the brief has now. The answer says
/// where that contract lies in `text`: a section `canon.yaml` requires only since is not in it.
pub(crate) fn reviewed(
    ctx: &GateContext,
    change: &ChangeId,
    text: &str,
) -> Option<contract::Layout> {
    let authors = crate::authors::read(&ctx.ctx.repo, change);
    if authors.read_error.is_some() || authors.bad_line.is_some() {
        return None;
    }
    let newest = plan_reviews(&ctx.reviews, change)
        .into_iter()
        .rfind(|review| crate::authors::of_reviewer(&authors.list, review).is_none())?;
    let plan = newest
        .plan
        .as_ref()
        .filter(|plan| plan.verdict == PlanVerdict::Approve)?;
    let sections = Judge::new(&ctx.ctx.repo, change).ok()?.reviewed_sections(
        &plan.digest,
        newest.brief_read.as_ref(),
        text,
    )?;
    Some(contract::layout(text, &sections))
}

/// The order of plan reviews: by round, then by the time they were recorded.
pub(crate) fn plan_order(review: &Review) -> (u32, DateTime<Utc>) {
    (
        review.plan.as_ref().map_or(0, |plan| plan.round),
        review.envelope.at,
    )
}

/// The round a reviewer's next plan review of `change` is. Without a review round cap it is as before 0.61: one after the highest plan
/// review round recorded for it, 1 for the first. Under a review round cap it is the lowest one `canon reviews brief` takes for a
/// brief no plan review bound yet (`round_cap::check`): the plan stage's rounds are its plan reviews, archived ones included, and
/// its plan-stage findings together, so it is 1 for the first, the highest plan round recorded when only plan-stage findings hold
/// it (no plan review does yet), else one after it.
pub fn next_round(ctx: &GateContext, change: &ChangeId) -> u32 {
    if matches!(canon_gate::review_round_cap::cap(&ctx.policy), Ok(None)) {
        return ctx
            .reviews
            .iter()
            .filter(|review| review.change_id.as_ref() == Some(change))
            .filter_map(|review| review.plan.as_ref().map(|plan| plan.round))
            .max()
            .map_or(1, |round| round + 1);
    }
    let reviews: Vec<&Review> = canon_gate::history::review_history(ctx).collect();
    let plan_ids = canon_gate::review_round_cap::plan_review_ids(reviews.iter().copied());
    let Some(highest) = canon_gate::review_round_cap::highest_round(
        change,
        canon_model::FindingStage::Plan,
        reviews.iter().copied(),
        &ctx.findings,
        &plan_ids,
    ) else {
        return 1;
    };
    let reviewed_at_highest = reviews.iter().any(|review| {
        review.change_id.as_ref() == Some(change)
            && review
                .plan
                .as_ref()
                .is_some_and(|plan| plan.round == highest)
    });
    if reviewed_at_highest {
        highest + 1
    } else {
        highest
    }
}

/// The limit of the plan stage of `change` under the policy's review round cap ([`canon_gate::review_round_cap::Limit`]); `None` without one.
fn plan_limit(ctx: &GateContext, change: &ChangeId) -> Option<canon_gate::review_round_cap::Limit> {
    let cap = canon_gate::review_round_cap::cap(&ctx.policy).ok()??;
    let plan_ids =
        canon_gate::review_round_cap::plan_review_ids(canon_gate::history::review_history(ctx));
    Some(canon_gate::review_round_cap::limit_in(
        ctx,
        cap,
        change,
        canon_model::FindingStage::Plan,
        &plan_ids,
    ))
}

/// The round after which the open P0/P1 plan findings of `change` go to the owner: the limit of its plan stage, else the team rule's 3.
pub(crate) fn last_round(ctx: &GateContext, change: &ChangeId) -> u32 {
    plan_limit(ctx, change).map_or(3, |limit| limit.round)
}

/// The `--round` of the next plan review of `change` as the hints print it ([`round_call`]).
pub(crate) fn next_round_call(ctx: &GateContext, change: &ChangeId) -> (String, String) {
    round_call(ctx, change, next_round(ctx, change))
}

/// `--round <round>` as the hints print it, with `--escalation <ref>` when the round is past the limit of the plan stage of `change`
/// (0.61) and `review-rounds` refuses it, and the sentence that says why (empty within it).
pub(crate) fn round_call(ctx: &GateContext, change: &ChangeId, round: u32) -> (String, String) {
    let refused = ctx.policy.lint.now(RuleId::REVIEW_ROUNDS).level.blocks();
    match plan_limit(ctx, change) {
        Some(limit) if refused && round > limit.round => (
            format!("--round {round} --escalation <ref>"),
            format!("; round {round} is past {}: the team rule sends the open P0/P1 findings to the human after round {}, so the round needs an escalation to the human, recorded with `--escalation <ref>` ({})", limit.named(" review rounds"), limit.round, crate::round_cap::ESCALATION_SHAPES),
        ),
        _ => (format!("--round {round}"), String::new()),
    }
}
