//! Which brief review settles a blocker that a brief review raised and that is closed `fixed` (0.61.4, #369).
//!
//! No test verifies text, so such a blocker, when it names no scenario, does not have to wait for new evidence and a look at the fix: a later
//! approving brief review of the same change settles it as well. This module is the review half of the one predicate every
//! reader asks, [`canon_gate::review_gate::FixedBlocker::waits`]; [`attach`] hands it to the gate's context, because it
//! reads what canon-gate does not: the brief, its author records and the change's ship history.
//!
//! # Which blocker
//! One whose `review_id` names a `canon reviews brief` record of the same change, in the ledger or in the archive (a
//! reviewer's next review archives the one before). A finding that names no review, a scenario or chore review, a brief
//! review of another change, or a review that cannot be read keeps the evidence rule. Nothing else is read for those.
//!
//! # Which review settles it
//! The latest brief review that stands for the brief as it is now ([`crate::delegation::review_standing`]: the contract
//! it read is the brief's, 0.62) settles the finding when it says `approve`, is of a later round than the finding and the
//! review that raised it, and is by a reviewer and session no author record made up to that review names. So what keeps a
//! plan review valid keeps the finding settled: an edit outside the contract does, and an edit of a contract section or a
//! later `revise` opens it again. Where an entry in force that takes the brief says a review holds through later edits (0.68,
//! `review_holds: later-edits`), an edit that adds no risk keeps the finding settled too, and one that adds
//! a risk, a value of `touches` alone included, opens it again ([`crate::delegation::settling_review`]).
//!
//! Once the change shipped, as the history proves it ([`crate::change_state::ship_proof`]), any brief
//! review that meets those conditions settles it for good, whatever text it was of and whatever was recorded since.
//!
//! # Fail closed
//! `authors.jsonl` that cannot be read, or that has a line that does not parse, lets no review settle anything: the author
//! that is lost may be the reviewer. Before the ship, neither does a brief that cannot be read, or a review record that
//! cannot be read: it may be the latest review. New evidence, with the look at the fix it owes, still settles the finding.

use std::path::Path;

use canon_gate::history::{archived_reviews, review_history, unreadable_archived_reviews};
use canon_gate::review_gate::{fixed_blockers, BriefReview, BriefStep, FixedBlocker};
use canon_gate::GateContext;
use canon_model::{paths, ChangeId, Finding, FindingStage, PlanVerdict, RecordKind, Review};

use crate::authors::{self, Author};
use crate::brief_bind::Judge;
use crate::change_state::ShipProof;

/// The `reason` of an `open-blocker` that an older brief approval would settle, had the history proven the ship.
const SHIP_UNPROVEN: &str = "ship_unproven";

/// Lets `ctx` judge the blockers of brief reviews, and tell when a scenario was written. Every command that reports or guards
/// on them calls it once after loading.
pub fn attach(ctx: &mut GateContext) {
    ctx.judge_brief_review = Some(judge);
    ctx.scenario_written = Some(crate::set_aside::written);
}

/// The brief reviews' answer for `fixed` (module doc); `None` for a blocker no brief review can settle.
fn judge(ctx: &GateContext, fixed: &FixedBlocker<'_>) -> Option<BriefReview> {
    let after = settling_floor(ctx, fixed.finding)?;
    let change = &fixed.finding.change_id;
    let repo = ctx.ctx.repo.as_path();
    let records = authors::read(repo, change);
    let corrupt = records.corrupt();
    let unreadable = unreadable_review(ctx);
    let brief = brief_now(repo, change);
    // Newest first, so a 0.61 review asks git for history only when the newer ones no longer stand.
    let latest = brief.as_ref().ok().and_then(|(text, judge)| {
        let reviews = crate::delegation::plan_reviews(review_history(ctx), change);
        crate::delegation::settling_review(ctx, judge, &reviews, change, text)
    });
    let short = latest.and_then(|review| falls_short(review, after, &records.list));
    // Set when an older approval would settle the finding, had the history proven the ship.
    let mut unproven = None;
    if corrupt.is_none() {
        if latest.is_some() && short.is_none() && unreadable.is_none() {
            return Some(BriefReview::Settled);
        }
        // Asked last: only a change with a review that could settle the finding has its ship history read.
        let ever_approved = review_history(ctx).any(|review| {
            review.change_id.as_ref() == Some(change)
                && review.is_plan()
                && falls_short(review, after, &records.list).is_none()
        });
        if ever_approved {
            match crate::change_state::ship_proof(ctx, change) {
                ShipProof::Proven => return Some(BriefReview::Settled),
                ShipProof::NotShipped => {}
                ShipProof::Untold { why, cure } => unproven = Some((why, cure)),
            }
        }
    }

    let id = change.as_str();
    // What has to be put right before a review is taken or can settle anything: the command and the words, in order.
    let mut first: Vec<(String, String)> = Vec::new();
    if let Err(why) = &brief {
        first.push((format!("canon briefs get {id}"), why.clone()));
    }
    if let Some(issue) = &corrupt {
        first.push((
            format!("canon briefs get {id}"),
            format!(
                "{}; until then no brief review settles the finding ({})",
                issue.hint(change),
                // A corrupt file names no digest.
                issue.message(change, "")
            ),
        ));
    }
    if let Some(record) = &unreadable {
        first.push((
            "canon gate check".to_string(),
            format!(
                "{} {record}: without it canon cannot tell which brief review is the latest",
                crate::served::or(
                    "fix or restore the review record",
                    "whoever runs the server restores the review record"
                )
            ),
        ));
    }
    if let (None, Ok((body, judge))) = (&corrupt, &brief) {
        if !authors::stands(&records.list, judge, body) {
            // The step reads the brief: canon does not know the planner, and a step has to run as it stands.
            first.push((
                format!("canon briefs get {id}"),
                format!("the planner who wrote the brief records it with `{} {id} --actor <planner id> --session <its session>` (no author record carries the brief as it is now, so a brief review of it is refused)", authors::COMMAND),
            ));
        }
    }

    let mut text = String::new();
    if let Some((why, cure)) = &unproven {
        let cure = match cure {
            // A git command: a server's caller has no repository to run it in.
            Some(command) if command.starts_with("git ") => crate::served::or(
                &format!("`{command}` gives canon what it lacks"),
                "whoever runs the server restores the history",
            )
            .to_string(),
            Some(command) => format!("`{command}` gives canon what it lacks"),
            None => "no command can prove it from this history".to_string(),
        };
        text.push_str(&format!("an older brief review approved, but canon cannot prove that `{id}` shipped, so that approval does not settle the finding ({why}; {cure}); "));
    }
    if let (Some(review), Some(why)) = (latest, &short) {
        text.push_str(&format!(
            "the latest review of the brief as it is now, by `{}`, {why}; ",
            review.reviewer
        ));
    }
    if !first.is_empty() {
        let steps: Vec<&str> = first.iter().map(|(_, words)| words.as_str()).collect();
        text.push_str(&format!("first, {}; then ", steps.join("; then ")));
    }
    let (round, cap) = crate::delegation::round_call(ctx, change, settling_round(ctx, change));
    text.push_str(&format!("an independent reviewer, whose actor and session wrote no version of the brief, reads it with `canon briefs get {id} --body` and records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`; an approve settles the finding{cap}"));
    let planner = !first.is_empty();
    let command = first.into_iter().next().map_or_else(
        || format!("canon briefs get {id} --body"),
        |(command, _)| command,
    );
    Some(BriefReview::Waits(BriefStep {
        command,
        text,
        planner,
        reason: unproven.map(|_| SHIP_UNPROVEN),
    }))
}

/// The round a review has to be later than to settle `finding`: the later of the finding's own and that of the brief review
/// that raised it. `None` when no brief review of the finding's change is on record as the one it names (module doc).
fn settling_floor(ctx: &GateContext, finding: &Finding) -> Option<u32> {
    let id = finding.review_id?;
    // The stage was decided from the review itself when the finding was written, so the archive is not read for it again.
    if finding.stage == Some(FindingStage::Code) {
        return None;
    }
    let named = |review: &&Review| review.review_id == Some(id);
    let review = ctx
        .reviews
        .iter()
        .find(named)
        .or_else(|| archived_reviews(ctx).iter().find(named))?;
    let plan = review.plan.as_ref()?;
    (review.change_id.as_ref() == Some(&finding.change_id)).then_some(plan.round.max(finding.round))
}

/// Why `review` settles no finding whose floor is round `after` ([`settling_floor`]), as the end of a sentence about the
/// review; `None` when it does.
fn falls_short(review: &Review, after: u32, records: &[Author]) -> Option<String> {
    let Some(plan) = &review.plan else {
        return Some("is no brief review".to_string());
    };
    let round = plan.round;
    if plan.verdict != PlanVerdict::Approve {
        return Some(format!(
            "round {round}, says {}, so the planner fixes what it raised",
            plan.verdict.as_str()
        ));
    }
    if round <= after {
        return Some(format!(
            "is of round {round}, and only a round after {after} settles the finding"
        ));
    }
    // Who had written the brief by then: a reviewer who edits it later did review another's text.
    let written = records
        .iter()
        .filter(|record| record.written_by(review.envelope.at));
    authors::of_reviewer(written, review).map(|record| {
        format!(
            "round {round}, is by an author of the brief ({})",
            record.describe()
        )
    })
}

/// The round of the next brief review of `change` that can settle its blockers: the next one of the plan stage
/// ([`crate::delegation::next_round`]), and later than every brief review on record and every blocker a brief review raised,
/// so one review settles them all.
fn settling_round(ctx: &GateContext, change: &ChangeId) -> u32 {
    let reviewed = review_history(ctx)
        .filter(|review| review.change_id.as_ref() == Some(change))
        .filter_map(|review| review.plan.as_ref().map(|plan| plan.round));
    let raised = fixed_blockers(ctx)
        .into_iter()
        .filter(|fixed| &fixed.finding.change_id == change && !fixed.is_scoped())
        .filter_map(|fixed| settling_floor(ctx, fixed.finding));
    reviewed
        .chain(raised)
        .map(|round| round.saturating_add(1))
        .fold(crate::delegation::next_round(ctx, change), u32::max)
}

/// The text of `change`'s brief as it is now and the judge of what its reviews and authors recorded, or what to put
/// right first: until then no brief review settles a finding.
fn brief_now(repo: &Path, change: &ChangeId) -> Result<(String, Judge), String> {
    let named = format!("{}/{}/brief.md", paths::CHANGES_DIR, change.as_str());
    let text = crate::brief::canon_brief(repo, change)
        .ok_or_else(|| format!("`{named}` does not exist"))
        .and_then(|path| {
            canon_store::eio::read_to_string(&path)
                .map_err(|e| format!("`{named}` cannot be read: {e}"))
        })
        .map_err(|why| {
            format!("restore the brief{} ({why}): while it cannot be read no brief review settles the finding", crate::served::in_brief(change.as_str()))
        })?;
    let judge = Judge::new(repo, change).map_err(|e| {
        format!(
            "{}; until then no brief review settles the finding",
            e.message()
        )
    })?;
    Ok((text, judge))
}

/// The first review record, of the ledger or the archive, that does not read, with why.
fn unreadable_review(ctx: &GateContext) -> Option<String> {
    ctx.corpus_violations
        .iter()
        .chain(&ctx.review_record_violations)
        .filter(|(kind, _)| *kind == RecordKind::Review)
        .map(|(_, violation)| (violation.subject.as_str(), violation.detail.as_str()))
        .chain(
            unreadable_archived_reviews(ctx)
                .iter()
                .map(|record| (record.subject.as_str(), record.detail.as_str())),
        )
        .map(|(subject, detail)| format!("`{subject}` ({detail})"))
        .next()
}
