//! The approval of one brief under a grant, the entries it lists, and the note of edits since the review.

use super::check::{check, Who};
use super::marker::ApprovalDelegation;
use super::standing::{load_context, reviews_hold, Standing};
use super::touches::BriefFacts;
#[cfg(doc)]
use super::unmet::Met;
use super::unmet::Unmet;
use super::{Act, Requires, FLAG};
use crate::cli_error::CliError;
use crate::role::Role;
use canon_gate::GateContext;
use canon_model::files::brief::Touch;
use canon_model::{ChangeId, EditsSinceReview};
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;

/// What an approval under a delegation writes for one brief: the owner's name, the words (canon's, or the approver's own under
/// `requires: approver-reading`) and the marker.
#[derive(Debug, Clone)]
pub struct Granted {
    pub approver: String,
    pub note: String,
    pub delegation: ApprovalDelegation,
    /// [`Met::concerns`], said as warnings once the approval stands.
    pub concerns: Vec<String>,
    /// The risks the entry keeps for a person: what a later mark in the brief is held to (0.62.2).
    pub untouched: Vec<Touch>,
}

/// [`check`] for `canon briefs approve --delegated` as `role` and `who`, with the `note` the call gave: what the `Approved:` line
/// records, or the refusal. `named` says the call gave the digest of the text it approves: without it a brief edited since its plan
/// review is refused (`EDITS_UNSHOWN`), the edits named. The note is the approver's under `requires: approver-reading` and refused
/// under `clean-plan-review`, whose words are canon's.
#[expect(clippy::too_many_arguments, reason = "the parts of one delegated call")]
pub fn evaluate(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &BriefFacts,
    role: Role,
    who: Who<'_>,
    note: Option<&str>,
    named: bool,
) -> Result<Granted, CliError> {
    crate::round_cap::whole_history(ctx, &[change.as_str()])?;
    let grant = standing.grant_for(role, Act::BriefApprove);
    let met = check(ctx, standing, change, brief, grant, Some(who))
        .map_err(|unmet| unmet.error(change))?;
    let grant = grant.expect("`check` refuses a missing entry");
    if let (Some(edits), Some(review), false) = (&met.edits, &met.review, named) {
        return Err(Unmet::new("EDITS_UNSHOWN", Some("/digest"), format!("the brief changed since the plan review the approval rests on (review {}, round {} by `{}`, of the text {}): {edits}; nothing was written. To approve the text as it is now, pass `--digest {change}={}`", review.review_id, review.round, review.reviewer, edits.reviewed, brief.digest)).error(change));
    }
    let edited = met
        .edits
        .as_ref()
        .map_or_default(|edits| format!("; edited since that review: {edits}"));
    let note = match (&met.review, note) {
        (Some(review), None) => format!(
            "clean plan review: round {} approve, no open blocker (review {}){edited}",
            review.round, review.review_id
        ),
        (Some(_), Some(_)) => {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "the entry requires `{}`, so the words of the approval are canon's and {FLAG} takes no --note",
                    grant.requires.as_str()
                ),
            )
            .reason("VALIDATOR")
            .field("/note")
            .hint(atip::Hint::text("drop --note")))
        }
        (None, Some(note)) => note.to_string(),
        (None, None) => {
            return Err(crate::cli_error::refused(
                "APPROVAL_INVALID",
                format!(
                    "the entry requires `{}`: --note says what the approver read and decided",
                    grant.requires.as_str()
                ),
            )
            .field("/note")
            .hint(atip::Hint::text(format!(
                "read `canon briefs get {change} --body`, then run the call again with --note \"<your words>\""
            ))))
        }
    };
    Ok(Granted {
        approver: grant.approver.clone(),
        note,
        delegation: ApprovalDelegation {
            approver: grant.approver.clone(),
            role: role.as_str().to_string(),
            actor: who.actor.to_string(),
            session: Some(who.session.to_string()),
            policy_digest: standing.policy_digest.clone().unwrap_or_default(),
            requires: grant.requires,
            review_id: met.review.map(|review| review.review_id),
            edits: met.edits,
        },
        concerns: met.concerns,
        untouched: grant.scope.untouched.clone().unwrap_or_default(),
    })
}

/// One entry's readiness for one brief, as `briefs get --json` says it (`data.delegation[]`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The role the entry gives the act to.
    pub to: String,
    /// What the entry requires: a clean plan review, or the approver's own reading (0.61.3).
    pub requires: Requires,
    /// Whether the brief may be approved under the entry now.
    pub ready: bool,
    /// The reason `canon briefs approve --delegated` would refuse with; `null` when ready.
    pub unmet: Option<String>,
    /// The plan review the condition read, `null` before one exists and when the entry takes the approver's own reading.
    pub review_id: Option<String>,
    /// What changed in the brief since that review read it (0.68), when the entry is ready all the same (`review_holds:
    /// later-edits`): the approval names the digest of the text read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edits_since_review: Option<EditsSinceReview>,
}

/// Every valid entry of the policy against the brief of `change` (read as `brief`): [`check`] for each, on its own scope.
pub fn entries(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &BriefFacts,
) -> Vec<Entry> {
    standing
        .brief_grants()
        .map(
            |grant| match check(ctx, standing, change, brief, Some(grant), None) {
                Ok(met) => Entry {
                    to: grant.to.as_str().to_string(),
                    requires: grant.requires,
                    ready: true,
                    unmet: None,
                    review_id: met.review.map(|review| review.review_id),
                    edits_since_review: met.edits,
                },
                Err(unmet) => Entry {
                    to: grant.to.as_str().to_string(),
                    requires: grant.requires,
                    ready: false,
                    unmet: Some(unmet.reason.to_string()),
                    review_id: unmet.review_id,
                    edits_since_review: None,
                },
            },
        )
        .collect()
}

/// What `canon briefs get --body` says to the approver of `change`, whose brief reads `text` (0.68): the sections changed since the
/// plan review a delegated approval would rest on. `None` when no entry in force takes the brief with edits, and once an approval is
/// of the text as it is.
pub(crate) fn edits_note(repo: &Path, change: &ChangeId, text: &str) -> Option<String> {
    if !reviews_hold(repo) {
        return None;
    }
    let ctx = load_context(repo).ok()?;
    if crate::brief::approval_in(repo, &ctx.change_states, change, text).covers_text() {
        return None;
    }
    let facts = BriefFacts::read(&ctx, change, text).ok()?;
    let standing = Standing::read(repo);
    let mut grants = standing.brief_grants();
    grants.find_map(|grant| {
        let met = check(&ctx, &standing, change, &facts, Some(grant), None).ok()?;
        let (review, edits) = (met.review?, met.edits?);
        Some(format!("the brief of `{change}` changed since its plan review (review {}, round {} by `{}`, of the text {}): {edits}; a delegated approval of it names the digest of this text (`--digest {change}={}`)", review.review_id, review.round, review.reviewer, edits.reviewed, facts.digest))
    })
}
