//! The steps `status` and `briefs check` show for a change a role may approve, and the warnings of the policy.

use super::KEY;
use super::check::check;
use super::policy::Grant;
use super::reviews::{last_round, next_round_call};
use super::standing::{Standing, read};
use super::touches::facts_of;
use super::unmet::{CorruptAuthors, Met, Unmet};
use crate::role::Role;
use canon_gate::GateContext;
use canon_model::{ChangeId, paths};
use std::path::Path;

/// The `canon status` steps a delegation gives one brief waiting for approval (`brief`, a path relative to `repo`): the step the state
/// of the plan review calls for, ahead of the human's. Each entry is judged on its own scope (0.53): an entry the brief is outside of gives
/// no step, and a brief outside every entry gets none, so the human's step stays alone. None while no entry stands (an invalid entry, an
/// unapproved policy, no entry).
pub fn steps(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &str,
) -> Vec<crate::status::NextStep> {
    use crate::status::{NextStep, StepActor};
    if !standing.in_force() {
        return Vec::new();
    }
    let Some(facts) = facts_of(ctx, change, brief) else {
        return Vec::new();
    };
    let id = change.as_str();
    let judged: Vec<(&Grant, Result<Met, Unmet>)> = standing
        .brief_grants()
        .map(|grant| {
            (
                grant,
                check(ctx, standing, change, &facts, Some(grant), None),
            )
        })
        .collect();
    let approvals: Vec<NextStep> = judged
        .iter()
        .filter_map(|(grant, result)| {
            let met = result.as_ref().ok()?;
            let to = grant.to.as_str();
            let (command, why) = match (&met.review, &met.edits) {
                (Some(review), Some(edits)) => (
                    format!("canon briefs get {id} --body"),
                    format!("`{id}`: the policy delegates the approval to {to} for {} (delegation), and the latest plan review (round {}, review {}) is an approve that holds through later edits; the brief changed since: {edits}. Read those sections, then record the approval with `canon briefs approve {id} --as {to} --delegated --digest {id}=<the digest it printed>` (your actor id is `--actor <id>`, or CANON_ACTOR when it is set); an edit that spends money or needs a person's hands goes to a new plan review first", grant.approver, review.round, review.review_id),
                ),
                (Some(review), None) => (
                    format!("canon briefs approve {id} --as {to} --delegated"),
                    format!("`{id}`: the policy delegates the approval to {to} for {} (delegation), and the latest plan review of the brief (round {}, review {}) is an approve with no open blocker; one call records it, and no human answer is needed (your actor id is `--actor <id>`, or CANON_ACTOR when it is set)", grant.approver, review.round, review.review_id),
                ),
                (None, _) => (
                    format!("canon briefs get {id} --body"),
                    format!("`{id}`: the policy delegates the approval to {to} for {} (delegation) on its own reading, so no plan review and no human answer is needed: read the brief, then record it with `canon briefs approve {id} --as {to} --actor <your actor id> --delegated --note \"<your words>\"`; the actor and the session that wrote the brief are refused", grant.approver),
                ),
            };
            Some(NextStep {
                command,
                why,
                actor: StepActor::Agent,
                role: Some(grant.to),
            })
        })
        .collect();
    if !approvals.is_empty() {
        return approvals;
    }
    let Some(unmet) = judged
        .iter()
        .find_map(|(_, result)| result.as_ref().err().filter(|unmet| !unmet.is_scope()))
    else {
        return Vec::new();
    };
    if unmet.reason == "PERSON_APPROVED" {
        return Vec::new();
    }
    if unmet.reason == "SELF_REVIEW" || unmet.reason == "SAME_SESSION" {
        let (round, cap) = next_round_call(ctx, change);
        return vec![NextStep {
            command: format!("canon briefs get {id} --body"),
            why: format!(
                "`{id}`: {}; an independent reviewer, whose actor and session wrote no version of the brief, reads it, then records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}",
                unmet.message
            ),
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
        }];
    }
    if let (true, Some(corrupt)) = (unmet.reason == "UNATTRIBUTED", unmet.corrupt_authors) {
        let repair = match corrupt {
            CorruptAuthors::Unreadable => crate::authors::file_repair_hint(change),
            CorruptAuthors::BadLine(line) => crate::authors::repair_hint(change, line),
        };
        return vec![NextStep {
            command: format!("canon briefs get {id}"),
            why: format!("`{id}`: {}; {repair}", unmet.message),
            actor: StepActor::Agent,
            role: Some(Role::Planner),
        }];
    }
    if unmet.reason == "UNATTRIBUTED" {
        return vec![NextStep {
            command: format!("canon briefs attribute {id}"),
            why: format!(
                "`{id}`: the policy delegates the approval of the brief (delegation), and no author record of the change carries the brief as it is now; the planner who wrote it records itself with `canon briefs attribute {id} --actor <planner id> --session <its session>` (your actor id is `--actor <id>`, or CANON_ACTOR when it is set; your session id `--session <id>`, or CANON_SESSION); the brief's text does not change, so a plan review bound to it stays valid"
            ),
            actor: StepActor::Agent,
            role: Some(Role::Planner),
        }];
    }
    if unmet.reason == "EDITS_NEED_REVIEW" {
        let (round, cap) = next_round_call(ctx, change);
        let review = format!(
            "an independent reviewer, in another session, reads `canon briefs get {id} --body` and records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}"
        );
        return vec![if unmet.unread {
            NextStep {
                command: format!("canon briefs get {id} --body"),
                why: format!("`{id}`: {}; {review}", unmet.message),
                actor: StepActor::Agent,
                role: Some(Role::Reviewer),
            }
        } else {
            NextStep {
                command: format!("canon briefs check {id}"),
                why: format!(
                    "`{id}`: {}; write `touches` in the frontmatter{} (`[]` for none of the four), then {review}",
                    unmet.message,
                    crate::served::in_brief(id)
                ),
                actor: StepActor::Agent,
                role: Some(Role::Planner),
            }
        }];
    }
    if unmet.reason == "UNANSWERED_WORDS" {
        let (round, cap) = next_round_call(ctx, change);
        let review = format!(
            "an independent reviewer, in another session, reads `canon briefs get {id} --body` and records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}"
        );
        return vec![if unmet.unread {
            NextStep {
                command: format!("canon briefs get {id} --body"),
                why: format!(
                    "`{id}`: {}; the brief answers them, and no review has read the answers: {review}",
                    unmet.message
                ),
                actor: StepActor::Agent,
                role: Some(Role::Reviewer),
            }
        } else {
            NextStep {
                command: format!("canon briefs check {id}"),
                why: format!(
                    "`{id}`: {}; answer each in the brief{} (a `waive` entry with `match` and `reason`, or the kind in `touches`, which leaves the brief to a person), then {review}",
                    unmet.message,
                    crate::served::in_brief(id)
                ),
                actor: StepActor::Agent,
                role: Some(Role::Planner),
            }
        }];
    }
    if unmet.reason == "NO_REVIEW" {
        return vec![NextStep {
            command: format!("canon briefs get {id} --body"),
            why: {
                let (round, cap) = next_round_call(ctx, change);
                format!(
                    "`{id}`: the policy delegates the approval of the brief (delegation) to an independent plan review, and no review is bound to the brief as it is now: a reviewer in a separate session reads it, then records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise` and each finding with `canon findings create --change {id} --review <review id> --severity blocker|should-fix|note` (P0 and P1 are blocker, P2 should-fix, P3 note){cap}"
                )
            },
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
        }];
    }
    if unmet.reason == "OPEN_BLOCKER" && unmet.unread {
        let (round, cap) = next_round_call(ctx, change);
        return vec![NextStep {
            command: format!("canon briefs get {id} --body"),
            why: format!(
                "`{id}`: {}; an independent reviewer, in another session, reads the brief, then records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}",
                unmet.message
            ),
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
        }];
    }
    if unmet.reason == "OPEN_BLOCKER" {
        // The latest review approves, so closing what it left open is all there is to do while the contract stays.
        let (round, cap) = next_round_call(ctx, change);
        return vec![NextStep {
            command: format!("canon findings list --change {id} --open"),
            why: format!(
                "`{id}`: the delegated approval waits for an open blocker ({}); fix what each names and close it (`canon findings close {id}_<n>_<k> --disposition fixed`), or a reviewer closes it as rejected; the approving review still counts while the contract stays as it is, and after an edit of it an independent reviewer records the next round with `canon reviews brief {id} {round}`{cap}",
                unmet.message
            ),
            actor: StepActor::Agent,
            role: Some(Role::Planner),
        }];
    }
    vec![NextStep {
        command: format!("canon briefs check {id}"),
        why: {
            let (round, cap) = next_round_call(ctx, change);
            let last = last_round(ctx, change);
            // A revise still standing is one the brief's contract did not move since: its fix, if made, was outside it.
            let outside = if unmet.reason == "REVIEW_REVISE" {
                "; after a revise over text outside the contract (Materials, a waive, other frontmatter) the verdict stands through the fix, so the reviewer closes the findings and records that next round"
            } else {
                ""
            };
            format!(
                "`{id}`: the plan review does not clear the brief for the delegated approval ({}: {}); fix the brief{} for each blocker finding (`canon findings list {id}`), close the findings, run `canon briefs check {id}`, then an independent reviewer in a new session records the next round with `canon reviews brief {id} {round}`{outside}; if P0 or P1 findings remain after round {last}, stop and report to the owner{cap}",
                unmet.reason,
                unmet.message,
                crate::served::in_brief(id)
            )
        },
        actor: StepActor::Agent,
        role: Some(Role::Planner),
    }]
}

/// The warnings `canon status` and `canon init-check` say about `delegation:` of the policy at `repo`: one `DELEGATION_INVALID` per
/// entry (or for the key) that gives no authority, with the entry's position as `field`.
pub fn warnings(repo: &Path) -> Vec<crate::json_out::Warning> {
    read(repo)
        .problems
        .into_iter()
        .map(|problem| {
            let mut warning = crate::json_out::Warning::new("DELEGATION_INVALID", format!("`{KEY}` in {}: {}; it gives no authority until the key is fixed and a human approves the policy with `canon policy approve`", paths::POLICY_FILE, problem.message));
            warning.field = Some(problem.field);
            warning
        })
        .collect()
}
