//! What a brief declares it touches, and which of it stays with a person.

use super::marker::ApprovalDelegation;
use super::reviews::{plan_order, recorded_last, review_standing};
use super::scope::out_of_scope;
use super::standing::{read, reviews_hold};
use super::Act;
use crate::brief_bind::Judge;
use crate::brief_words::{Asked, Words};
use crate::cli_error::CliError;
use crate::{brief_bind, brief_words, policy_approval};
use canon_gate::GateContext;
use canon_ingest::contract;
use canon_ingest::contract::Standing as BriefStanding;
use canon_model::files::brief::{Kind, Touch, TouchEntry, Waiver};
use canon_model::{paths, ChangeDecision, ChangeId, ChangeState, PlanVerdict, Review};
use std::path::Path;

/// What the approval judgement reads of a brief (0.53): the digest of its contract and its kind now, and the `touches` it is held
/// to, which are what it lists and what was read of it (0.62). Never from the ledger's `Change` record, which holds the text of the
/// day the change was imported.
#[derive(Debug)]
pub struct BriefFacts {
    pub digest: String,
    pub kind: Kind,
    /// The risk values the scope is judged on; `None` when nothing declares `touches`.
    pub touches: Option<Vec<Touch>>,
    /// The risk values read of the brief that it no longer lists.
    pub(crate) released: Vec<Touch>,
    /// The brief declares an empty `touches` where what was read of it had none.
    pub(crate) declared_since: bool,
    /// The lines that speak of deleting or contacting, the brief's own answers to them, and whether its `touches` names
    /// paths and no kind (0.63.1).
    pub(crate) asked: Vec<Asked>,
    pub(crate) answers: Vec<Waiver>,
    pub(crate) no_kind: bool,
    /// The frontmatter's `workflow`.
    pub(crate) workflow: Option<String>,
    pub(crate) words: Words,
    pub(crate) text: String,
    pub(crate) judge: Judge,
}

impl BriefFacts {
    /// The facts of the brief `text` of `change` in the repository `ctx` was loaded from.
    pub fn read(ctx: &GateContext, change: &ChangeId, text: &str) -> Result<Self, CliError> {
        let repo = ctx.ctx.repo.as_path();
        let (digest, now) = brief_bind::bind(repo, text)?;
        let kind = now.contract.kind;
        let judge = Judge::with_required(repo, change, now.required);
        let held = held_touches(&ctx.change_states, &ctx.reviews, &judge, change, text);
        let (entries, released, declared_since) = match held {
            Held::Nothing => (now.touches, Vec::new(), false),
            Held::Read(held) => {
                let kept = contract::kept_touches(held.as_deref(), now.touches.as_deref());
                let released = risks(contract::released_touches(
                    held.as_deref(),
                    now.touches.as_deref(),
                ));
                // Declaring that nothing is touched is accepted by whoever reads the brief, never by the edit itself.
                let declared_since = held.is_none() && kept.as_ref().is_some_and(Vec::is_empty);
                (kept.filter(|_| !declared_since), released, declared_since)
            }
        };
        let words = Words::read(repo)?;
        let unix = text.replace("\r\n", "\n").replace('\r', "\n");
        let parsed = canon_ingest::brief::parse(&unix);
        Ok(Self {
            digest,
            kind,
            touches: entries.map(|entries| risks(&entries)),
            released,
            declared_since,
            asked: brief_words::asked(&unix, &parsed, &words),
            answers: brief_words::answers(&parsed),
            no_kind: brief_words::names_no_kind(&parsed),
            workflow: now.workflow,
            words,
            text: text.to_string(),
            judge,
        })
    }

    /// Whether the plan review `review` still stands for the brief, and when not, what moved.
    pub(crate) fn standing_of(&self, review: &Review) -> BriefStanding {
        review_standing(&self.judge, review, &self.text)
    }

    /// What a `NO_REVIEW` adds about the newest plan review: the sections changed since it read the brief.
    pub(crate) fn moved_on(&self, newest: &Review) -> String {
        let round = newest.plan.as_ref().map_or(0, |plan| plan.round);
        let why = match self.standing_of(newest) {
            BriefStanding::Changed(changes) => {
                format!("changed since it read the brief: {changes}")
            }
            BriefStanding::Unrecoverable => {
                brief_bind::unrecoverable(self.judge.shallow()).to_string()
            }
            BriefStanding::Stands { .. } => return String::new(),
        };
        format!(
            "; the newest, round {round} by `{}`: {why}",
            newest.reviewer
        )
    }
}

/// The four risk values among `entries`; paths are the workflow triggers' matter.
pub(crate) fn risks<'a>(entries: impl IntoIterator<Item = &'a TouchEntry>) -> Vec<Touch> {
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            TouchEntry::Risk(touch) => Some(*touch),
            TouchEntry::Path(_) => None,
        })
        .collect()
}

/// The risks the brief `text` marks in `touches` that its delegated approval `head` did not read and that its delegation
/// kept for a person when it was given (0.62.2). A later edit of the policy takes none away: the approval records them, and
/// for one that does not (canon before 0.62.2) they are those of the policy it was given under, or every risk once that
/// policy is no longer the one in the repository. A `touches` that does not parse counts as marking every risk.
pub(crate) fn kept_for_a_person(
    repo: &Path,
    judge: &Judge,
    head: &ChangeState,
    delegation: &ApprovalDelegation,
    text: &str,
) -> Vec<Touch> {
    let brief = canon_ingest::brief::parse(text);
    let mut marked = if canon_ingest::brief::touches_unread(&brief, text) {
        Touch::ALL.to_vec()
    } else {
        risks(&contract::touches_of(&brief).unwrap_or_default())
    };
    if marked.is_empty() {
        return marked;
    }
    let approved = head
        .brief_digest
        .as_deref()
        .and_then(|recorded| judge.touches_read(recorded, head.brief_read.as_ref(), text))
        .flatten()
        .unwrap_or_default();
    marked.retain(|touch| !approved.contains(&TouchEntry::Risk(*touch)));
    if marked.is_empty() {
        return marked;
    }
    let kept = head.untouched.clone().unwrap_or_else(|| {
        std::fs::read(repo.join(paths::POLICY_FILE))
            .ok()
            .filter(|bytes| policy_approval::policy_digest(bytes) == delegation.policy_digest)
            .and_then(|_| {
                let grant = read(repo).grants.into_iter().find(|grant| {
                    grant.act == Act::BriefApprove && grant.to.as_str() == delegation.role
                })?;
                Some(grant.scope.untouched.unwrap_or_default())
            })
            .unwrap_or_else(|| Touch::ALL.to_vec())
    });
    marked.retain(|touch| kept.contains(touch));
    marked
}

/// Why the brief of `change` at `brief`, approved under `delegation` and edited since, is outside that role's entry now;
/// `None` while it is inside.
pub(crate) fn outside(
    ctx: &GateContext,
    delegation: &ApprovalDelegation,
    change: &ChangeId,
    brief: &str,
) -> Option<String> {
    let declared = read(&ctx.ctx.repo);
    let grant = declared
        .grants
        .iter()
        .find(|grant| grant.act == Act::BriefApprove && grant.to.as_str() == delegation.role)?;
    let facts = facts_of(ctx, change, brief)?;
    out_of_scope(ctx, grant, change, Some(&facts)).map(|unmet| unmet.message)
}

/// What was read of a brief that holds its `touches` ([`held_touches`]).
#[derive(Debug)]
pub(crate) enum Held {
    /// Nothing holds a list: no approval and no approving plan review that stands, or the text an approval read cannot be had.
    Nothing,
    /// What was read of the brief; `None` when it had no `touches`.
    Read(Option<Vec<TouchEntry>>),
}

/// The `workflow` frontmatter key the approval of a brief read ([`approved_workflow`]).
#[derive(Debug)]
pub(crate) enum ApprovedWorkflow {
    /// No approval stands recorded.
    Unapproved,
    /// What the newest approval read; `None` when it named no workflow.
    Read(Option<String>),
    /// An approval of 0.61 whose text is gone.
    Unrecoverable,
}

/// The `workflow` tag of `change`'s brief as its newest approval read it, void or not (0.62): an edit of the tag counts
/// only once the brief is approved again. `text` is the brief now.
pub(crate) fn approved_workflow(
    states: &[ChangeState],
    judge: &Judge,
    change: &ChangeId,
    text: &str,
) -> ApprovedWorkflow {
    let Some(approval) = newest_approval(states, change) else {
        return ApprovedWorkflow::Unapproved;
    };
    approval
        .brief_digest
        .as_deref()
        .and_then(|recorded| judge.workflow_read(recorded, approval.brief_read.as_ref(), text))
        .map_or(ApprovedWorkflow::Unrecoverable, ApprovedWorkflow::Read)
}

fn newest_approval<'a>(states: &'a [ChangeState], change: &ChangeId) -> Option<&'a ChangeState> {
    states
        .iter()
        .filter(|state| &state.change_id == change && state.state == ChangeDecision::Approved)
        .max_by_key(|state| state.envelope.at)
}

/// The `touches` the brief `text` of `change` is held to by what was read of it (0.62): those of its newest approval, a person's
/// or a delegate's, void or not; with none, those of the newest approving plan review that stands, or, where a review holds through
/// later edits (0.68), of the newest approving one. A plan review never replaces what an approval read. `states` and `reviews` are
/// the ledger's `change_state` and `Review` records.
pub(crate) fn held_touches(
    states: &[ChangeState],
    reviews: &[Review],
    judge: &Judge,
    change: &ChangeId,
    text: &str,
) -> Held {
    if let Some(approval) = newest_approval(states, change) {
        return approval
            .brief_digest
            .as_deref()
            .and_then(|recorded| judge.touches_read(recorded, approval.brief_read.as_ref(), text))
            .map_or(Held::Nothing, Held::Read);
    }
    let mut approving: Vec<&Review> = reviews
        .iter()
        .filter(|review| {
            review.change_id.as_ref() == Some(change)
                && review
                    .plan
                    .as_ref()
                    .is_some_and(|plan| plan.verdict == PlanVerdict::Approve)
        })
        .collect();
    approving.sort_by_key(|review| plan_order(review));
    approving
        .iter()
        .rev()
        .find_map(|review| match review_standing(judge, review, text) {
            BriefStanding::Stands { touches } => Some(touches),
            _ => None,
        })
        .or_else(|| {
            let read = recorded_last(&approving)?.brief_read.as_ref()?;
            reviews_hold(judge.repo()).then(|| read.touches.clone())
        })
        .map_or(Held::Nothing, Held::Read)
}

/// The facts of the brief of `change` at `brief` (a path relative to the repository), as `canon briefs get --body` reads it.
pub fn facts_of(ctx: &GateContext, change: &ChangeId, brief: &str) -> Option<BriefFacts> {
    let text = std::fs::read_to_string(ctx.ctx.repo.join(brief)).ok()?;
    BriefFacts::read(ctx, change, &text).ok()
}
