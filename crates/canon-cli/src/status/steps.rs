//! The `next:` steps of a subject and the commands they name.

use std::collections::BTreeSet;

use canon_gate::asked::covers;
use canon_gate::lint::{At, Level, RuleId};
use canon_gate::policy::subject_status_name;
use canon_gate::review_gate::{BriefStep, Look, subject_guard};
use canon_gate::review_round_cap::{plan_review_ids, stage_of};
use canon_gate::spec_coverage::{subject_change_ids, subject_scenarios};
use canon_gate::{GateContext, audit};
use canon_model::{
    ChangeId, Finding, FindingStage, ProjectId, Scenario, ScenarioId, Subject, SubjectStatus,
};

use crate::brief::BriefStatus;
use crate::role::Role;
use crate::status::render::review_breakdown;
use crate::status::report::{NextStep, StepActor, SubjectSummary};
use crate::status::subjects::{Joins, counted, next_status, review_target};

/// `canon subjects move <id> --to verifying --reason …`: the reopen command
/// status names for a red shipped subject (0.18 D3).
pub(crate) fn reopen_command(id: &str) -> String {
    format!(
        "canon subjects move {id} --to verifying --reason \"<why it reopens>\" --actor <unit> --session <session>"
    )
}

/// The next scenario number free on `surface` within spec root `project`, beside the `(project, id)` in `taken`.
fn next_number(taken: &[(&ProjectId, &ScenarioId)], project: &str, surface: &str) -> String {
    let max = taken
        .iter()
        .filter(|(of, _)| of.as_str() == project)
        .filter_map(|(_, id)| id.as_str().rsplit_once('.'))
        .filter(|(prefix, _)| *prefix == surface)
        .filter_map(|(_, n)| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{surface}.{:02}", max + 1)
}

/// `canon scenarios create`'s `--project` flag: needed (and refused when
/// absent) only when the repo configures more than one spec root. A
/// known owning root is named exactly; otherwise a placeholder.
pub(crate) fn project_flag(roots: &[ProjectId], project: Option<&str>) -> String {
    if roots.len() <= 1 {
        return String::new();
    }
    format!(" --project {}", project.unwrap_or("<root-id>"))
}

/// The step for the first brief flow step with no scenario or no failure
/// case: `canon scenarios create --id … --flow <F-id>`, which tags the scenario
/// `@flow:<change>.<F-id>` so it covers that step. `hint` is the
/// `(project, <area>.<surface>)` to number the suggested id on, when the
/// subject has one; a flow step that already has a scenario numbers on its
/// surface.
fn flow_step(
    id: &str,
    all: &[&Scenario],
    taken: &[(&ProjectId, &ScenarioId)],
    roots: &[ProjectId],
    summary: &SubjectSummary,
    hint: Option<(String, String)>,
) -> Option<NextStep> {
    let step = summary.flow.iter().find(|step| !step.gaps.is_empty())?;
    let (case, role, gap, title) = if step.scenarios.is_empty() {
        ("happy", Role::Implementer, "no scenario", "<behavior>")
    } else {
        (
            "failure",
            Role::Implementer,
            "no failure case",
            "<what happens on this path>",
        )
    };
    let located = step
        .scenarios
        .first()
        .and_then(|covering| all.iter().find(|s| s.scenario_id.as_str() == covering.id))
        .and_then(|s| {
            s.scenario_id
                .as_str()
                .rsplit_once('.')
                .map(|(surface, _)| (s.project_id.as_str().to_string(), surface.to_string()))
        })
        .or(hint);
    let (suggested, project) = match located {
        Some((project, surface)) => (next_number(taken, &project, &surface), Some(project)),
        None => ("<area>.<surface>.01".to_string(), None),
    };
    Some(NextStep {
        actor: StepActor::Agent,
        role: Some(role),
        command: format!(
            "canon scenarios create --id {suggested} --subject {id} --case {case} --flow {} --title \"{title}\" --actor <unit> --session <session>{}",
            step.id,
            project_flag(roots, project.as_deref())
        ),
        why: format!(
            "{id}: brief flow step {} has {gap}, and the ship guard refuses until it has one; tag it with --flow so it covers the step",
            step.id
        ),
    })
}

/// The briefs the subject answers for that wait for the human (module doc):
/// enforced and not approved, among its governing changes and, with none, its
/// newest adopted change ([`SubjectSummary::briefs`]). A pending draft is not
/// one of them. None where `brief-unapproved` is below `error`.
fn blocking(summary: &SubjectSummary) -> Vec<&BriefStatus> {
    summary
        .briefs
        .iter()
        .filter(|brief| summary.brief_holds && brief.enforced && !brief.approved)
        .collect()
}

/// The planner's polish step for a brief with no blockers and advisories
/// left (0.26 D4): polish it, then run `canon briefs check` again. It never
/// blocks: the human step stays in the list after it.
fn polish_step(id: &str, brief: &BriefStatus, draft: bool) -> Option<NextStep> {
    let (change, counts) = (
        brief.change.as_deref()?,
        brief
            .findings
            .filter(|counts| counts.blockers == 0 && counts.advisories > 0)?,
    );
    let top = brief
        .advisory_rules
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let draft = if draft {
        format!("; it is a pending draft, so {id} is not blocked meanwhile")
    } else {
        String::new()
    };
    Some(NextStep {
        actor: StepActor::Agent,
        role: Some(Role::Planner),
        command: format!(
            "polish the brief in {} (`canon skills get brief-polish`), then run `canon briefs check {change}`",
            crate::served::place(brief.report_in(), brief.report_in())
        ),
        why: format!(
            "{id}: {} advisory finding(s) remain in `{change}` ({top}); the check is clean of blockers, so the human can answer now, but a polished brief is easier to read; advisories never refuse an approval{draft}",
            counts.advisories
        ),
    })
}

/// The steps a standing delegation gives a brief that waits for approval (0.46, [`crate::delegation::steps`]): the plan review it lacks, the fixes it
/// needs, or the delegated approval itself, each for the role that takes it. None without a valid entry under an approved policy. The human's step
/// stays after them: a human may answer for the brief as well.
fn delegation_steps(ctx: &GateContext, brief: &BriefStatus) -> Vec<NextStep> {
    let (Some(change), true) = (
        brief
            .change
            .as_deref()
            .and_then(|change| ChangeId::parse(change).ok()),
        brief.brief_exists,
    ) else {
        return Vec::new();
    };
    crate::delegation::steps(
        ctx,
        &crate::delegation::Standing::read(&ctx.ctx.repo),
        &change,
        brief.brief.as_deref().unwrap_or_default(),
    )
}

pub(crate) fn awaits_brief(summary: &SubjectSummary) -> bool {
    !blocking(summary).is_empty()
}

/// The step the blockers closed `fixed` that wait for a brief review need (0.61.4), one per command: the text is the one `canon gate
/// check` reports, and one review settles every such blocker of a change.
fn brief_review_steps(id: &str, summary: &SubjectSummary) -> Vec<NextStep> {
    let mut groups: Vec<(&BriefStep, Vec<&str>)> = Vec::new();
    for wait in &summary.brief_waits {
        match groups
            .iter_mut()
            .find(|(step, _)| step.command == wait.step.command)
        {
            Some((_, findings)) => findings.push(wait.finding.as_str()),
            None => groups.push((&wait.step, vec![wait.finding.as_str()])),
        }
    }
    groups
        .into_iter()
        .map(|(step, findings)| NextStep {
            actor: StepActor::Agent,
            role: Some(if step.planner {
                Role::Planner
            } else {
                Role::Reviewer
            }),
            command: step.command.clone(),
            why: format!(
                "{id}: blocker finding(s) {} closed `fixed` wait for a brief review: {}",
                findings.join(", "),
                step.text
            ),
        })
        .collect()
}

/// Who fixes the open `blockers`, each with the first one that waits for them (0.68, #442): the planner one of a brief review, the
/// implementer any other. Whoever fixes a blocker closes it `fixed`; the reviewer's part is the look that comes after.
fn blocker_fixers<'a>(ctx: &GateContext, blockers: &[&'a Finding]) -> Vec<(Role, &'a Finding)> {
    let unstaged = blockers
        .iter()
        .any(|finding| finding.stage.is_none() && finding.review_id.is_some());
    let plan_ids = if unstaged {
        plan_review_ids(canon_gate::history::review_history(ctx))
    } else {
        BTreeSet::new()
    };
    let mut fixers: Vec<(Role, &Finding)> = Vec::new();
    for &finding in blockers {
        let role = match stage_of(finding, &plan_ids) {
            FindingStage::Plan => Role::Planner,
            FindingStage::Code => Role::Implementer,
        };
        if fixers.iter().all(|(known, _)| *known != role) {
            fixers.push((role, finding));
        }
    }
    fixers
}

/// The review that is the look at the fix of a blocker closed `fixed` (0.68), one step per command: one review settles every blocker
/// that asks about its scenario.
fn look_steps(id: &str, summary: &SubjectSummary) -> Vec<NextStep> {
    let mut groups: Vec<(&Look, Vec<&str>)> = Vec::new();
    for wait in &summary.look_waits {
        match groups
            .iter_mut()
            .find(|(look, _)| look.command == wait.look.command)
        {
            Some((_, findings)) => findings.push(wait.finding.as_str()),
            None => groups.push((&wait.look, vec![wait.finding.as_str()])),
        }
    }
    groups
        .into_iter()
        .map(|(look, findings)| NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
            command: look.command.clone(),
            why: format!(
                "{id}: blocker finding(s) {} closed `fixed` wait for one look at the fix: {}",
                findings.join(", "),
                look.text
            ),
        })
        .collect()
}

/// What every subject's `next:` rules ([`subject_steps`]) read alike.
#[derive(Clone, Copy)]
pub(crate) struct StepInputs<'a, 'r> {
    pub(crate) ctx: &'a GateContext,
    pub(crate) joins: &'a Joins<'a>,
    pub(crate) all: &'a [&'a Scenario],
    pub(crate) taken: &'a [(&'a ProjectId, &'a ScenarioId)],
    pub(crate) roots: &'a [ProjectId],
    /// One answer approves a brief and the policy only while the policy was never approved.
    pub(crate) policy_never_approved: bool,
    /// What the checks of the move to shipped read, asked only of a subject that move is the next step of.
    pub(crate) ship: crate::subject::ShipReads<'a, 'r>,
}

/// The per-subject `next:` rules (module doc), each producing at most one
/// step. An enforced unapproved brief is the subject's only step; else
/// the gap rules; the status advance only when none fired and
/// `may_advance` (no blocking policy gap). `promote_manual` is whether
/// `canon.yaml` keeps writes staged for `canon gate promote`.
pub(crate) fn subject_steps(
    inputs: &StepInputs<'_, '_>,
    may_advance: bool,
    promote_manual: bool,
    subject: &Subject,
    summary: &SubjectSummary,
    next: &mut Vec<NextStep>,
) {
    let StepInputs {
        ctx,
        joins,
        all,
        taken,
        roots,
        policy_never_approved,
        ship,
    } = *inputs;
    let id = subject.subject_id.as_str();
    let status = subject.status;

    // A blocker of a brief review closed `fixed` keeps the gate red whatever else the subject waits for, its brief's approval included.
    next.extend(brief_review_steps(id, summary));
    // The same review, asked for by a delegation, is not listed twice.
    let listed = |step: &NextStep| {
        summary
            .brief_waits
            .iter()
            .any(|wait| wait.step.command == step.command)
    };

    // A pending draft blocks nothing: its subject keeps building, attesting
    // and shipping for the scope it answers for. While `canon briefs check` has
    // blockers the draft is the planner's to write; once clean, the human is
    // told it awaits an answer.
    for brief in summary.draft_briefs.iter().filter(|brief| brief.enforced) {
        let draft = brief.change.as_deref().unwrap_or_default();
        if let (Some(change), Some(counts)) = (
            brief.change.as_deref(),
            brief.findings.as_ref().filter(|counts| counts.blockers > 0),
        ) {
            next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Planner),
            command: format!("canon briefs check {change}"),
            why: format!("{id}: `{draft}` is a pending draft with {} blocker(s): write the brief in {} until `canon briefs check` is clean; only then does the human answer it; {id} is not blocked meanwhile", counts.blockers, crate::served::place(brief.report_in(), brief.report_in())),
        });
        } else {
            // Advisories never block the human's answer: the planner's
            // polish step comes first, the human step stays after it.
            next.extend(polish_step(id, brief, true));
            next.extend(
                delegation_steps(ctx, brief)
                    .into_iter()
                    .filter(|step| !listed(step)),
            );
            next.push(NextStep {
                actor: StepActor::Human,
                role: None,
                command: format!("show the pending draft's brief in {} to the human and ask; {id} is not blocked meanwhile", crate::served::place(brief.report_in(), brief.report_in())),
                why: format!(
                    "{id}: `{draft}` is a pending draft ({}) and not yet part of the subject's scope: reopen, evidence and ship do not read it until the human approves it or a scenario is tagged `@flow:{draft}.*`, and then the subject cannot ship until the human answers; {}",
                    brief.unanswered(),
                    brief.record()
                ),
            });
        }
    }
    // The pending-draft step is not a gap: it must not hold back the advance.
    let before = next.len();
    let waiting = blocking(summary);
    if !waiting.is_empty() {
        // A brief `canon briefs check` still has blockers for is the planner's
        // to write; the human is asked only once every one is clean (0.22 D4).
        let unclean: Vec<&&BriefStatus> = waiting
            .iter()
            .filter(|brief| {
                brief
                    .findings
                    .as_ref()
                    .is_some_and(|counts| counts.blockers > 0)
            })
            .collect();
        if !unclean.is_empty() {
            for brief in unclean {
                let (Some(change), Some(counts)) =
                    (brief.change.as_deref(), brief.findings.as_ref())
                else {
                    continue;
                };
                next.push(NextStep {
                    actor: StepActor::Agent,
                    role: Some(Role::Planner),
                    command: format!("canon briefs check {change}"),
                    why: format!("{id}: {} blocker(s): write the brief in {} until `canon briefs check` is clean; only then does the human answer it", counts.blockers, crate::served::place(brief.report_in(), brief.report_in())),
                });
            }
            return;
        }
        for brief in &waiting {
            next.extend(polish_step(id, brief, false));
            next.extend(
                delegation_steps(ctx, brief)
                    .into_iter()
                    .filter(|step| !listed(step)),
            );
        }
        let places = waiting
            .iter()
            .map(|brief| crate::served::place(brief.report_in(), brief.report_in()).into_owned())
            .collect::<Vec<_>>()
            .join(", ");
        let named = waiting
            .iter()
            .map(|brief| brief.unanswered())
            .collect::<Vec<_>>()
            .join("; ");
        let tagged = waiting
            .iter()
            .filter_map(|brief| brief.change.as_deref())
            .map(|change| format!("`@flow:{change}.*`"))
            .collect::<Vec<_>>()
            .join(", ");
        let changes = waiting
            .iter()
            .filter_map(|brief| brief.change.as_deref())
            .map(|change| format!("`{change}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let held: Vec<String> = waiting
            .iter()
            .filter_map(|brief| {
                Some(format!(
                    "`{}`: {}",
                    brief.change.as_deref()?,
                    brief.held_scenarios?
                ))
            })
            .collect();
        let held = if held.is_empty() {
            String::new()
        } else {
            format!(
                "; scenarios held, by brief ({}), are skipped by `canon evidence add-all`",
                held.join(", ")
            )
        };
        let (answers, records) = if policy_never_approved {
            (
                "one answer approves brief and policy",
                "one call records the brief and the policy approval",
            )
        } else {
            (
                "one answer approves the brief",
                "one call records the brief's approval",
            )
        };
        next.push(NextStep {
            actor: StepActor::Human,
            role: None,
            command: format!(
                "show the brief in {places} to the human (`canon briefs get <change> --body`) and ask; build and attest nothing that answers to it until the human answers ({answers})"
            ),
            why: format!(
                "{id}: {named} (an older change's approval does not cover a new scope), and the approval is never assumed: `canon evidence add` refuses the scenarios tagged {tagged} and {changes}'s tasks (and {id}'s untagged scenarios not evidenced before {id} adopted its first change, while no adopted change is approved) until it is recorded; {} ({records}){held}",
                crate::brief::record_all(&waiting)
            ),
        });
        return;
    }

    // A shipped subject whose gate went red (0.18 D3) is reopened first:
    // every gap below is follow-up work inside its approved change. One that
    // waits for a brief review alone has no such work: the review clears it.
    if status == SubjectStatus::Shipped && summary.reopens {
        let tasks = match summary
            .briefs
            .last()
            .and_then(|brief| brief.change.as_deref())
        {
            Some(change) => format!(
                "keep the follow-up in its approved change `{change}` (never `canon changes create`)"
            ),
            None => "keep the follow-up in its change".to_string(),
        };
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
            command: reopen_command(id),
            why: format!(
                "{id} is shipped but its gate is red ({}); reopen it, {tasks}, then scenario, evidence and review, and ship it again",
                summary.red.join(", ")
            ),
        });
        return;
    }

    if summary.scenarios + summary.excluded == 0 {
        if let Some(step) = flow_step(id, all, taken, roots, summary, None) {
            next.push(step);
            return;
        }
        let roots_note = if roots.len() > 1 {
            format!(
                " (spec roots: {})",
                roots
                    .iter()
                    .map(ProjectId::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else {
            String::new()
        };
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Implementer),
            command: format!("canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject {id} --case happy --actor <unit> --session <session>{}", project_flag(roots, None)),
            why: format!("{id} owns no scenario; specify its behavior, one scenario per behavior{roots_note}"),
        });
        return;
    }

    let attested = matches!(
        status,
        SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
    );
    let (counted, _) = counted(ctx, subject);
    // A brief flow step with no scenario or no failure case is the more specific
    // scenario to add (the ship guard refuses on it), so it replaces the generic one.
    let hint = summary
        .missing_cases
        .first()
        .map(|gap| (gap.project_id.clone(), gap.surface.clone()))
        .or_else(|| {
            counted.first().and_then(|s| {
                s.scenario_id
                    .as_str()
                    .rsplit_once('.')
                    .map(|(surface, _)| (s.project_id.as_str().to_string(), surface.to_string()))
            })
        });
    if let Some(step) = flow_step(id, all, taken, roots, summary, hint) {
        next.push(step);
    } else if let Some(gap) = summary.missing_cases.first() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Implementer),
            command: format!(
                "canon scenarios create --id {} --title \"<what happens on this path>\" --subject {id} --case {} --actor <unit> --session <session>{}",
                next_number(taken, &gap.project_id, &gap.surface),
                gap.case,
                project_flag(roots, Some(&gap.project_id))
            ),
            why: format!("{id}: {} surface(s) lack a @case:{} scenario (first: {}); add one, never retag an existing scenario", summary.missing_cases.len(), gap.case, gap.surface),
        });
    }

    // Only what holds the subject back is a step: a rule below `error` does not.
    let holds = |rule: RuleId| ctx.policy.lint.now(rule).level.blocks();
    if attested {
        if let Some(first) = counted
            .iter()
            .find(|s| holds(RuleId::EVIDENCE_MISSING) && !joins.verdict_state(s).0)
        {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!(
                    "canon evidence add --scenario {} --project {} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
                    first.scenario_id.as_str(),
                    first.project_id.as_str()
                ),
                why: format!(
                    "{id}: {} of {} scenario(s) have no evidence; attest each{}",
                    summary.scenarios - summary.evidenced,
                    summary.scenarios,
                    if promote_manual { ", then `canon gate promote` (`write.promote: manual`)" } else { "" }
                ),
            });
        }
        // The evidence gate check calls stale because the steps changed (0.68).
        let other: Vec<&Scenario> = counted
            .iter()
            .copied()
            .filter(|_| holds(RuleId::EVIDENCE_STEPS))
            .filter(|s| canon_gate::freshness::evidence_of_other_steps(ctx, s).is_some())
            .collect();
        if let Some(first) = other.first() {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!(
                    "canon evidence add --scenario {} --project {} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
                    first.scenario_id.as_str(),
                    first.project_id.as_str()
                ),
                why: format!("{id}: {} scenario(s) have other steps than their newest evidence is of (first: {}); test the steps they have now and record that", other.len(), first.scenario_id.as_str()),
            });
        }
        // A fixed blocker or an approved chore asks for the whole suite
        // again (0.22 D2); the re-review follows the new evidence.
        if let Some(gap) = summary.reverify.first() {
            for command in gap.commands() {
                next.push(NextStep {
                    actor: StepActor::Agent,
                    role: Some(Role::Implementer),
                    command,
                    why: gap.why(id),
                });
            }
        }
        if let Some(first) = counted.iter().find(|s| {
            holds(RuleId::EVIDENCE_DIVERGENT)
                && joins.verdict_state(s).1
                && !canon_gate::acceptance::is_accepted(ctx, s)
        }) {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!(
                    "canon evidence add --scenario {} --project {} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
                    first.scenario_id.as_str(),
                    first.project_id.as_str()
                ),
                why: format!("{id}: {} scenario(s) have a divergent latest verdict; fix the behavior, then re-attest, or have a reviewer accept the tracked gap (`canon divergences accept`)", summary.divergent),
            });
        }
    }

    // A policy that says nothing of open blockers still has them closed before the subject moves on.
    let blocker = RuleId::OPEN_BLOCKER;
    let open = if holds(blocker) || !ctx.policy.lint.is_written(blocker) {
        joins.blockers_of(&subject_change_ids(ctx, subject))
    } else {
        Vec::new()
    };
    for (role, blocker) in blocker_fixers(ctx, &open) {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(role),
            command: format!(
                "canon findings close {}_{}_{} --disposition fixed --actor <unit> --session <session>",
                blocker.change_id.as_str(),
                blocker.round,
                blocker.seq
            ),
            why: format!("{id}: {} open blocker finding(s) (first: {}); fix it, {}then close it", summary.open_blockers, blocker.summary, crate::served::or("commit, ", "")),
        });
    }

    if let Some((change, why)) = summary.chore_reviews.first() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
            command: format!(
                "canon reviews change {} --project <root> --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<brief>\"",
                change.as_str()
            ),
            why: format!("{id}: {why}"),
        });
    }

    // One review is the look at a fix and the scenario's own: named once.
    let looks = look_steps(id, summary);
    let review_target = review_target(ctx, status).filter(|_| holds(RuleId::REVIEW_MISSING));
    if let Some(target) = review_target {
        let unreviewed: BTreeSet<String> = subject_guard(ctx, subject, target)
            .into_iter()
            .filter(|v| v.rule() == Some(RuleId::REVIEW_MISSING) && v.blocks())
            .map(|v| v.subject)
            .collect();
        if let Some(first) = counted
            .iter()
            .find(|s| joins.verdict_state(s).0 && unreviewed.contains(s.scenario_id.as_str()))
        {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Reviewer),
                command: format!(
                    "canon reviews scenario {1} --project {0} --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<feature file>\"",
                    first.project_id.as_str(),
                    first.scenario_id.as_str()
                ),
                why: format!(
                    "{id}: {} of {} scenario(s) lack a qualifying review{}; review from another session (--session must differ from every evidence session), as an actor other than the evidence actor",
                    summary.scenarios - summary.reviewed,
                    summary.scenarios,
                    review_breakdown(summary)
                ),
            });
        }
    }
    for look in looks {
        if !next[before..]
            .iter()
            .any(|step| step.command == look.command)
        {
            next.push(look);
        }
    }

    // Audits (0.15 D3): a refuted latest audit always blocks; an owed
    // sampled audit blocks once the scope of `audit-missing` holds this status or
    // the next one — the same rule the ship guard applies.
    let now = ctx.policy.lint.settings_at(At::Now);
    let audit_target = [Some(status), next_status(status)]
        .into_iter()
        .flatten()
        .find(|status| {
            now.rule(RuleId::AUDIT_MISSING).level != Level::Off
                && covers(now, RuleId::AUDIT_MISSING, Some(*status))
        })
        .unwrap_or(status);
    let mut audit_gaps = audit::subject_audit_gaps(ctx, subject, audit_target);
    audit_gaps.retain(canon_gate::Violation::blocks);
    let owned = subject_scenarios(ctx, &subject.subject_id);
    let project_of = |scenario: &str| {
        owned
            .iter()
            .find(|s| s.scenario_id.as_str() == scenario)
            .map_or("<root-id>", |s| s.project_id.as_str())
    };
    let audit_command = |scenario: &str| {
        format!(
            "canon evidence audit {scenario} --project {} --evaluator <evaluator> --evaluator-version <version> --evaluator-digest <sha256> --audit-result <confirmed|refuted|indeterminate> --ref \"<evaluator run>\" --role auditor --actor <evaluator>",
            project_of(scenario)
        )
    };
    for (class, why) in [
        (
            canon_gate::FailureClass::FalseSuccess,
            "scenario(s) have a refuted latest audit (false-success); fix the behavior, re-attest, and have the external evaluator re-audit",
        ),
        (
            canon_gate::FailureClass::UncoveredCell,
            "sampled scenario(s) owe an audit; an external evaluator re-audits each, canon only records the result",
        ),
    ] {
        let gaps: Vec<&canon_gate::Violation> =
            audit_gaps.iter().filter(|v| v.class == class).collect();
        if let Some(first) = gaps.first() {
            let command = audit_command(&first.subject);
            next.push(NextStep {
                command,
                why: format!("{id}: {} {why} (first: {})", gaps.len(), first.subject),
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
            });
        }
    }

    // Every gap rule above was silent: the subject may move on (shipped
    // and retired have nowhere to go), unless a policy gap blocks it.
    if next.len() > before || !summary.brief_waits.is_empty() || !may_advance {
        return;
    }
    // The move to shipped is named only when it would be made (0.68, #441): its own checks run here, and the first thing one of them
    // finds is the step instead.
    if status == SubjectStatus::Verifying {
        if let Some((closed, detail)) = crate::policy_approval::closed_failure(&ctx.ctx.repo) {
            // A file that does not read may still hold an approval, so its cause says what to do.
            let command = match closed {
                crate::policy_approval::Closed::Changed => {
                    "canon policy approve --approver <human> --note \"<words>\"".to_string()
                }
                crate::policy_approval::Closed::Unreadable => crate::policy_approval::closed_hint(
                    &ctx.ctx.repo,
                    closed,
                    &format!("canon subjects move {id} --to shipped"),
                ),
            };
            next.push(NextStep {
                actor: StepActor::Human,
                role: None,
                command,
                why: format!("{id}: `canon subjects move {id} --to shipped` refuses now: {detail}"),
            });
            return;
        }
        let refusals = crate::subject::ship_refusals(&ctx.ctx.repo, ctx, &ship, subject);
        if let Some(first) = refusals.first() {
            let more = match refusals.len() - 1 {
                0 => String::new(),
                more => format!(" (and {more} more)"),
            };
            // A round is past the cap, or a record its count needs does not read, which the gate tells with the digests.
            let reason = if first.class == canon_gate::FailureClass::ReviewRoundCap {
                format!(
                    "{} {}: no override waives it; restore a record that does not read, else escalate the open P0/P1 findings to the human and record the next round of that stage with `--escalation <ref>` ({})",
                    first.class.as_str(),
                    first.subject,
                    crate::round_cap::ESCALATION_SHAPES
                )
            } else {
                first.line()
            };
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(
                    first
                        .role()
                        .and_then(Role::parse)
                        .unwrap_or(Role::Orchestrator),
                ),
                command: first.command().unwrap_or("canon gate check").to_string(),
                why: format!(
                    "{id}: `canon subjects move {id} --to shipped` refuses now: {reason}{more}"
                ),
            });
            return;
        }
    }
    if let Some(to) = next_status(status) {
        let to = subject_status_name(to);
        let reviewed = if summary.review_due {
            " and reviewed"
        } else {
            ""
        };
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
            command: format!("canon subjects move {id} --to {to} --actor <unit> --session <session>"),
            why: match status {
                SubjectStatus::Proposed | SubjectStatus::Specced => format!("{id} has its scenarios and every required case; move it on"),
                SubjectStatus::Verifying => {
                    let approved = !summary.briefs.is_empty() && summary.briefs.iter().all(|brief| brief.approved);
                    let brief = match (!summary.pending_drafts.is_empty(), approved) {
                        (true, true) => "the briefs of its scope are approved (the draft is pending)",
                        (true, false) => "no brief of its scope is approved",
                        (false, true) => "the brief is approved",
                        (false, false) => "no brief is written to approve",
                    };
                    format!("{id}: every scenario is evidenced{reviewed}, with no blocker or case gap, and {brief}; ship it yourself unless the brief says the human ships")
                }
                _ => format!("{id}: every scenario is evidenced{reviewed}, with no blocker or case gap"),
            },
        });
    }
}
