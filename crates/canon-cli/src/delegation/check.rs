//! Whether a change meets what a grant requires: blockers, sessions, unanswered findings and concerns.

use super::policy::Grant;
use super::reviews::{counted, new_risk, plan_reviews, recorded_last};
use super::scope::out_of_scope;
use super::standing::Standing;
use super::touches::{ApprovedWorkflow, BriefFacts, approved_workflow, kept_for_a_person};
use super::unmet::{CorruptAuthors, Met, PlanReview, Unmet};
use super::{Act, KEY, QUOTED_LINES, Requires};
use crate::brief_words;
use canon_gate::GateContext;
use canon_gate::history::archived_reviews;
use canon_gate::review_round_cap::{plan_review_ids, stage_of};
use canon_ingest::contract::Standing as BriefStanding;
use canon_model::files::brief::Waiver;
use canon_model::files::policy_yaml::ReviewHolds;
use canon_model::{
    ChangeId, ChangeState, EditsSinceReview, Finding, FindingDisposition, FindingSeverity,
    FindingStage, PlanVerdict, RecordKind, Review, paths,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::TierQuery;
use chrono::{DateTime, Utc};

/// The blocker findings of the plan reviews of a change that can hold up a delegated approval.
struct Blockers {
    /// Neither `fixed` nor `rejected`, as `(<change>_<round>_<seq>, summary)`.
    open: Vec<(String, String)>,
    /// The ids of those of `open` that are staged alone.
    staged: Vec<String>,
    /// Closed as `fixed`, with the time.
    fixed: Vec<((String, String), DateTime<Utc>)>,
}

/// The open blocker findings of the plan reviews of `change`, whichever text of the brief each read (#370): the latest version of each
/// finding of the plan stage that is a `blocker` and is neither `fixed` nor `rejected` (`deferred` is a problem that is still there), as
/// `(<change>_<round>_<seq>, summary)`. A verdict is the latest review's alone, but an open blocker holds until it is closed, whichever
/// reviewer recorded a review later, and two findings of two reviewers under one id are two ([`canon_model::Finding::identity_key`]).
/// One that waits in staging for `canon gate promote` counts as open too, and a close that waits there closes nothing yet.
fn blockers(ctx: &GateContext, change: &ChangeId) -> Blockers {
    let of_change = |finding: &&Finding| {
        &finding.change_id == change && finding.severity == FindingSeverity::Blocker
    };
    let is_open = |finding: &Finding| {
        matches!(
            finding.disposition(),
            FindingDisposition::Open | FindingDisposition::Deferred
        )
    };
    let latest_of = |findings: &[&Finding]| -> Vec<Finding> {
        canon_gate::spec_coverage::latest_by_key(findings, |finding| {
            (finding.round, finding.seq, finding.identity_key())
        })
        .into_iter()
        .map(|finding| (*finding).clone())
        .collect()
    };
    let mut held: Vec<&Finding> = ctx.findings.iter().filter(of_change).collect();
    let mut latest = latest_of(&held);
    let mut staged = Vec::new();
    let waiting = staged_findings(ctx);
    let committed = held.len();
    held.extend(waiting.iter().filter(of_change));
    if held.len() > committed {
        let known: Vec<String> = latest.iter().map(Finding::identity_key).collect();
        for finding in latest_of(&held) {
            let at = known.iter().position(|key| *key == finding.identity_key());
            match at {
                // Reopened in staging: the ledger's version is closed and the staged one is not.
                Some(at) if is_open(&finding) && !is_open(&latest[at]) => latest[at] = finding,
                Some(_) => {}
                None => {
                    staged.push(finding_id(&finding));
                    latest.push(finding);
                }
            }
        }
    }
    latest.retain(|finding| is_open(finding) || finding.disposition() == FindingDisposition::Fixed);
    // A finding that states no stage is of the plan stage when its review is a plan review, archived ones too. The archive is read only
    // for a review the ledger does not hold, so that `canon status` opens it for nothing else.
    let mut plan_ids = plan_review_ids(&ctx.reviews);
    let unheld = latest.iter().any(|finding| {
        finding.stage.is_none()
            && finding
                .review_id
                .is_some_and(|id| !ctx.reviews.iter().any(|r| r.review_id == Some(id)))
    });
    if unheld {
        plan_ids.extend(plan_review_ids(archived_reviews(ctx)));
    }
    let (open, fixed): (Vec<Finding>, Vec<Finding>) = latest
        .into_iter()
        .filter(|finding| stage_of(finding, &plan_ids) == FindingStage::Plan)
        .partition(is_open);
    staged.retain(|id| open.iter().any(|finding| finding_id(finding) == *id));
    let named = |finding: Finding| (finding_id(&finding), finding.summary);
    Blockers {
        open: open.into_iter().map(named).collect(),
        staged,
        fixed: fixed
            .into_iter()
            .map(|finding| {
                let at = finding.fixed_at.unwrap_or(finding.envelope.at);
                (named(finding), at)
            })
            .collect(),
    }
}

/// `<change>_<round>_<seq>`, as `canon findings close` takes it.
fn finding_id(finding: &Finding) -> String {
    format!(
        "{}_{}_{}",
        finding.change_id.as_str(),
        finding.round,
        finding.seq
    )
}

/// The findings that wait in staging. One that does not read is refused before a delegated decision
/// ([`crate::round_cap::whole_history`]).
fn staged_findings(ctx: &GateContext) -> Vec<Finding> {
    let staging = GitTier::new(crate::gate::evidence_staging_dir(&ctx.ctx.ledger_root));
    staging
        .read_shared(&TierQuery::kind(RecordKind::Finding))
        .map_or_default(|read| {
            read.records
                .iter()
                .filter_map(|raw| Finding::from_body(&raw.0).ok())
                .collect()
        })
}

/// Who approves, for the conditions that compare the caller (`SAME_ACTOR`, `SELF_APPROVAL`): the approving actor and its session.
#[derive(Debug, Clone, Copy)]
pub struct Who<'a> {
    pub actor: &'a str,
    pub session: &'a str,
}

/// Whether the brief of `change` (read as `brief`) may be approved under `grant` (module doc): `Ok` names the plan review
/// the approval rests on, or none when the entry takes the approver's own reading, `Err` the first condition that is not met. `who` is
/// the approver; without it (a reader that does not know who will approve) neither the reviewer nor the authors are compared.
pub fn check(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &BriefFacts,
    grant: Option<&Grant>,
    who: Option<Who<'_>>,
) -> Result<Met, Unmet> {
    let Some(grant) = grant else {
        return Err(Unmet::new(
            "NO_GRANT",
            Some("/as"),
            format!(
                "the declared role holds no valid `{}` entry in `{KEY}:` of {}",
                Act::BriefApprove.as_str(),
                paths::POLICY_FILE
            ),
        ));
    };
    if let Some(person) =
        crate::brief::persons_standing(&ctx.ctx.repo, &ctx.change_states, change, &brief.text)
    {
        let when = person
            .envelope
            .at
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let relayed = person
            .relay
            .as_ref()
            .map_or_default(|relay| format!(", {}", crate::relay::describe(relay)));
        let tag =
            |tag: Option<&str>| tag.map_or_else(|| "none".to_string(), |tag| format!("`{tag}`"));
        let read = match approved_workflow(&ctx.change_states, &brief.judge, change, &brief.text) {
            ApprovedWorkflow::Read(read) if read != brief.workflow => Some(read),
            _ => None,
        };
        let retagged = read.as_ref().map_or_default(|read| {
            format!(
                ". The `workflow` of the brief is {} now and was {} then: the tag counts as it was until a person approves the brief again",
                tag(brief.workflow.as_deref()),
                tag(read.as_deref())
            )
        });
        return Err(Unmet {
            unread: read.is_some(),
            ..Unmet::new(
                "PERSON_APPROVED",
                None,
                format!(
                    "`{}` approved the brief at {when}{relayed}, and that approval holds: no new approval of the text is needed, and a delegated one does not take its place{retagged}",
                    person.approver
                ),
            )
        });
    }
    // The scope is read from the policy file as it is now, before the policy's approval: a brief outside it stays outside whatever the
    // owner approves, so it is told first.
    if let Some(unmet) = out_of_scope(ctx, grant, change, Some(brief)) {
        return Err(unmet);
    }
    // A risk marked after a delegated approval that kept it for a person is a person's to answer, also once the policy
    // delegates it: the approval that would clear it cannot be another delegated one.
    let marked = crate::change_state::approved_head(&ctx.change_states, change)
        .and_then(|head| {
            let delegation = crate::brief::delegation_from_record(&head, None)?;
            Some(kept_for_a_person(
                &ctx.ctx.repo,
                &brief.judge,
                &head,
                &delegation,
                &brief.text,
            ))
        })
        .unwrap_or_default();
    if !marked.is_empty() {
        let marked: Vec<&str> = marked.iter().map(|touch| touch.as_str()).collect();
        return Err(Unmet::new(
            "SCOPE_UNTOUCHED",
            None,
            format!(
                "`touches` of `{change}` was marked [{}] after a delegated approval that kept it for a person: a person answers the brief",
                marked.join(", ")
            ),
        ));
    }
    let states: Vec<&ChangeState> = ctx
        .change_states
        .iter()
        .filter(|state| &state.change_id == change)
        .collect();
    let differs = match crate::brief::persons_scope(&ctx.ctx.repo, change, &states, &brief.text) {
        crate::brief::PersonsScope::Kept => None,
        crate::brief::PersonsScope::Changed(since) => Some(format!("changed ({since})")),
        crate::brief::PersonsScope::Unread => {
            Some("cannot be compared, because git or canon.yaml could not be read".to_string())
        }
    };
    if let Some(differs) = differs {
        return Err(Unmet::new(
            "SCOPE_UNTOUCHED",
            None,
            format!(
                "the scope of `{change}` that a person approved {differs}: a person answers the brief, or the approved text is restored"
            ),
        ));
    }
    if !standing.in_force() {
        return Err(Unmet::new(
            "POLICY_UNAPPROVED",
            None,
            format!(
                "{} is not the approved policy (it was never approved, or changed since), so its `{KEY}:` gives no authority",
                paths::POLICY_FILE
            ),
        ));
    }
    let digest = brief.digest.as_str();
    let authors = crate::authors::read(&ctx.ctx.repo, change);
    if let Some(err) = authors.read_error {
        return Err(Unmet {
            corrupt_authors: Some(CorruptAuthors::Unreadable),
            ..Unmet::new(
                "UNATTRIBUTED",
                None,
                crate::authors::AttributionIssue::ReadError(err).message(change, digest),
            )
        });
    }
    if let Some(line) = authors.bad_line {
        return Err(Unmet {
            corrupt_authors: Some(CorruptAuthors::BadLine(line)),
            ..Unmet::new(
                "UNATTRIBUTED",
                None,
                crate::authors::AttributionIssue::BadLine(line).message(change, digest),
            )
        });
    }
    let authors = authors.list;
    if !crate::authors::stands(&authors, &brief.judge, &brief.text) {
        return Err(Unmet::new(
            "UNATTRIBUTED",
            None,
            crate::authors::AttributionIssue::Missing.message(change, digest),
        ));
    }
    if let Some((who, record)) = who.and_then(|who| {
        crate::authors::matching(&authors, &[who.actor], &[who.session]).map(|record| (who, record))
    }) {
        let (field, by) = if record.actor == who.actor {
            ("/actor", format!("actor `{}`", who.actor))
        } else {
            ("/session", format!("session `{}`", who.session))
        };
        return Err(Unmet::new(
            "SELF_APPROVAL",
            Some(field),
            format!(
                "the approving {by} wrote the brief: {}; the author is a third party to the approval",
                record.describe()
            ),
        ));
    }
    let plan_prefix = format!("{}#plan.", change.as_str());
    if let Some(first) =
        canon_gate::review_round_cap::change_violations(ctx, std::slice::from_ref(change))
            .into_iter()
            .find(|v| {
                v.class == canon_gate::FailureClass::ReviewRoundCap
                    && v.blocks()
                    && (v.subject == canon_gate::review_round_cap::SECTION_SUBJECT
                        || v.subject.starts_with(&plan_prefix))
            })
    {
        return Err(Unmet::new("REVIEW_ROUND_CAP", None, first.detail));
    }
    let recorded = plan_reviews(&ctx.reviews, change);
    if grant.requires == Requires::ApproverReading {
        let reviews: Vec<&Review> = recorded
            .iter()
            .copied()
            .filter(|review| matches!(brief.standing_of(review), BriefStanding::Stands { .. }))
            .collect();
        let approving = reviews.last().copied().filter(|latest| {
            latest
                .plan
                .as_ref()
                .is_some_and(|plan| plan.verdict == PlanVerdict::Approve)
        });
        // Where a line is asked about, the approval rests on that review for the answer, so its session counts.
        if unanswered(brief, change, grant, None).is_some()
            && let Some(unmet) = approving.and_then(|review| same_session(review, who))
        {
            return Err(unmet);
        }
        // The answers to the asked lines still take a review: an approve by another, with no open blocker.
        let clean = approving.filter(|latest| {
            !who.is_some_and(|who| {
                who.actor == latest.reviewer || who.actor == latest.envelope.actor.agent_id
            }) && crate::authors::of_reviewer(&authors, latest).is_none()
                && blockers(ctx, change).open.is_empty()
        });
        if let Some(unmet) = unanswered(brief, change, grant, clean) {
            return Err(unmet);
        }
        return Ok(Met {
            review: None,
            edits: None,
            concerns: concerns(ctx, change, &reviews),
        });
    }
    let later_edits = grant.review_holds == ReviewHolds::LaterEdits;
    let Some((latest, changes)) = counted(&brief.judge, &recorded, &brief.text, later_edits) else {
        let newest = if later_edits {
            recorded_last(&recorded)
        } else {
            recorded.last().copied()
        };
        let since = newest.map_or_default(|newest| brief.moved_on(newest));
        return Err(Unmet::new(
            "NO_REVIEW",
            None,
            format!(
                "no plan review is bound to the brief as it is now ({digest}); a review of an older text does not count{since}"
            ),
        ));
    };
    let plan = latest
        .plan
        .as_ref()
        .expect("plan_reviews keeps plan reviews");
    let review_id = latest.review_id.map(|id| id.to_string());
    let unmet = |reason, field, message: String| Unmet {
        review_id: review_id.clone(),
        ..Unmet::new(reason, field, message)
    };
    if plan.verdict != PlanVerdict::Approve {
        return Err(unmet(
            "REVIEW_REVISE",
            None,
            format!(
                "the latest plan review of the brief, round {} by `{}`, says revise",
                plan.round, latest.reviewer
            ),
        ));
    }
    if let Some(actor) = who
        .map(|who| who.actor)
        .filter(|actor| *actor == latest.reviewer || *actor == latest.envelope.actor.agent_id)
    {
        return Err(unmet(
            "SAME_ACTOR",
            Some("/actor"),
            format!(
                "the plan review, round {} by `{}`, is by the actor approving (`{actor}`); the reviewer must be another actor",
                plan.round, latest.reviewer
            ),
        ));
    }
    if let Some(unmet) = same_session(latest, who) {
        return Err(unmet);
    }
    if let Some(record) = crate::authors::of_reviewer(&authors, latest) {
        return Err(unmet(
            "SELF_REVIEW",
            None,
            format!(
                "the plan review {}, round {} by `{}`, is by an author of the brief: {}; an author does not review their own brief",
                review_id.as_deref().unwrap_or("(unrecorded)"),
                plan.round,
                latest.reviewer,
                record.describe()
            ),
        ));
    }
    let quoted = |findings: &[(String, String)]| {
        findings
            .iter()
            .map(|(finding, _)| format!("`{finding}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let Blockers {
        open,
        staged,
        fixed,
    } = blockers(ctx, change);
    if !open.is_empty() {
        let named = quoted(&open);
        let waiting = if staged.is_empty() {
            String::new()
        } else {
            format!(
                "; staged and in no ledger yet, so commit it with `canon gate promote` before you close it: {}",
                staged.join(", ")
            )
        };
        return Err(Unmet {
            findings: open.into(),
            ..unmet(
                "OPEN_BLOCKER",
                None,
                format!(
                    "plan reviews of the change have open blocker finding(s), of this text of the brief or an older one: {named} (the latest review, round {} by `{}`, approves){waiting}",
                    plan.round, latest.reviewer
                ),
            )
        });
    }
    // An edit made after the review may be the fix of a blocker, which then nobody but its author has read.
    if changes.is_some() {
        let unread: Vec<(String, String)> = fixed
            .into_iter()
            .filter(|(_, closed)| *closed >= latest.envelope.at)
            .map(|(finding, _)| finding)
            .collect();
        if !unread.is_empty() {
            let named = quoted(&unread);
            return Err(Unmet {
                findings: unread.into(),
                unread: true,
                ..unmet(
                    "OPEN_BLOCKER",
                    None,
                    format!(
                        "blocker finding(s) of plan reviews were closed as fixed after the latest plan review, round {} by `{}`, and the brief changed since it, so no reviewer has read the fix: {named}",
                        plan.round, latest.reviewer
                    ),
                )
            });
        }
    }
    let mut edits = None;
    if let (true, Some(read)) = (later_edits, &latest.brief_read) {
        if let Some(risk) = new_risk(&brief.text, &brief.words, read, changes.as_ref()) {
            let what = changes
                .as_ref()
                .map_or_else(|| "`touches`".to_string(), ToString::to_string);
            return Err(Unmet {
                unread: !risk.undeclared,
                ..unmet(
                    "EDITS_NEED_REVIEW",
                    None,
                    format!(
                        "the brief changed since the latest plan review, round {} by `{}` ({what}), and the edits need a new one: {}",
                        plan.round, latest.reviewer, risk.why
                    ),
                )
            });
        }
        edits = changes.map(|changes| EditsSinceReview {
            reviewed: plan.digest.clone(),
            kind: changes.kind,
            sections: changes.sections,
        });
    }
    if let Some(unmet) = unanswered(brief, change, grant, Some(latest)) {
        return Err(unmet);
    }
    Ok(Met {
        review: Some(PlanReview {
            review_id: review_id.unwrap_or_default(),
            round: plan.round,
            reviewer: latest.reviewer.clone(),
        }),
        edits,
        concerns: Vec::new(),
    })
}

/// The refusal when `review`, the one an approval would rest on, is not told apart from the caller by its session (0.63.1):
/// it names none, whoever asks, or it names the caller's.
fn same_session(review: &Review, who: Option<Who<'_>>) -> Option<Unmet> {
    let plan = review.plan.as_ref()?;
    let (field, why) = match &review.envelope.actor.session_id {
        None => (
            None,
            "names no session, so it cannot be told from the approving one".to_string(),
        ),
        Some(session) if who.is_some_and(|who| who.session == session.as_str()) => (
            Some("/session"),
            format!("was recorded in the approving session `{session}`, whatever the actor names"),
        ),
        Some(_) => return None,
    };
    Some(Unmet {
        review_id: review.review_id.map(|id| id.to_string()),
        ..Unmet::new(
            "SAME_SESSION",
            field,
            format!(
                "the plan review, round {} by `{}`, {why}",
                plan.round, review.reviewer
            ),
        )
    })
}

/// What the brief of `change` leaves unanswered under `grant` (0.63.1): each line of a kind its `untouched` holds, and a
/// `touches` that names paths and no kind, with no `waive` entry that `review`, the clean review there is, has read.
fn unanswered(
    brief: &BriefFacts,
    change: &ChangeId,
    grant: &Grant,
    review: Option<&Review>,
) -> Option<Unmet> {
    let untouched = grant.scope.untouched.as_deref()?;
    let read = review
        .and_then(|review| review.brief_read.as_ref())
        .and_then(|read| read.answers.as_deref())
        .unwrap_or_default();
    // `None` when a written answer was read, else whether one is written at all.
    let open_answer = |covers: &dyn Fn(&Waiver) -> bool| {
        let mut written = brief
            .answers
            .iter()
            .filter(|answer| covers(answer))
            .peekable();
        let any = written.peek().is_some();
        (!written.any(|answer| read.contains(answer))).then_some(any)
    };
    let mut open = Vec::new();
    let mut unread = true;
    if brief.no_kind
        && let Some(written) = open_answer(&|answer| {
            answer.rule == brief_words::NO_KIND_RULE && answer.section == brief_words::WHOLE_BRIEF
        })
    {
        unread &= written;
        open.push("`touches` names paths and no kind".to_string());
    }
    if open.is_empty() {
        return None;
    }
    let rest = open.len().saturating_sub(QUOTED_LINES);
    let rest = if rest == 0 {
        String::new()
    } else {
        format!("; and {rest} more")
    };
    let quoted = open[..open.len().min(QUOTED_LINES)].join("; ");
    let kept: Vec<&str> = untouched.iter().map(|touch| touch.as_str()).collect();
    Some(Unmet {
        unread,
        review_id: review
            .and_then(|review| review.review_id)
            .map(|id| id.to_string()),
        ..Unmet::new(
            "UNANSWERED_WORDS",
            None,
            format!(
                "entry {} of `{KEY}:` keeps [{}] for a person, and {} line(s) of the brief of `{change}` have no answer a plan review read: {quoted}{rest}",
                grant.index,
                kept.join(", "),
                open.len()
            ),
        )
    })
}

/// What the plan reviews of the change still hold against the brief: the `revise` of the latest of `reviews` (those that stand for the
/// brief, newest last), and every blocker finding of any plan review of the change that is not closed.
fn concerns(ctx: &GateContext, change: &ChangeId, reviews: &[&Review]) -> Vec<String> {
    let revise = reviews.last().and_then(|latest| {
        let plan = latest.plan.as_ref()?;
        (plan.verdict != canon_model::PlanVerdict::Approve).then(|| {
            format!(
                "`{change}`: the latest plan review of the brief, round {} by `{}`, says revise",
                plan.round, latest.reviewer
            )
        })
    });
    revise
        .into_iter()
        .chain(
            blockers(ctx, change)
                .open
                .into_iter()
                .map(|(finding, summary)| {
                    format!("`{change}`: blocker finding `{finding}` is open: {summary}")
                }),
        )
        .collect()
}
