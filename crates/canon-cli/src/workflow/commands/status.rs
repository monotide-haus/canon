//! `canon workflows status` and the workflow summary of `canon status` and `canon subjects get`: the judgement,
//! steps, events and tags of a change, and its printing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::{ChangeId, SessionOrigin, WorkflowEvent};
use canon_store::storage::LEDGER_ROOT;
use schemars::JsonSchema;
use serde::Serialize;

use super::progress::{StepProgress, StepStatus, WorkflowProgress};
use super::record::{Context, Workflows};
use super::tags::brief_workflow_tag;
use super::waivers::{WaiverView, waiver_views};
use crate::brief_check::FlowChangesIndex;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

// ------------------------------------------------------------------------------------------------ status

/// A change's scale judgement.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JudgementView {
    pub level: String,
    /// The scale version judged against.
    pub scale: String,
    pub answers: BTreeMap<String, String>,
    pub actor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// How `session` was known; absent is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_origin: Option<SessionOrigin>,
    pub at: String,
    pub event: String,
}

/// One record that carries a workflow tag.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TagView {
    /// `evidence`, `review` or `finding`.
    pub kind: String,
    /// The record's id: a finding's key, a review's id, an evidence record's task or scenario.
    pub record: String,
    pub workflow: String,
    pub step: String,
}

/// One retired version of a change (`canon workflows retire`, 0.62).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetirementView {
    /// The retired version.
    pub workflow: String,
    /// The newer version the change follows instead.
    pub successor: String,
    pub rationale: String,
    /// The person who decided, or the owner who delegated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    pub actor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// How `session` was known; absent is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_origin: Option<SessionOrigin>,
    pub at: String,
    pub event: String,
    /// Set when an agent recorded the person's relayed answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<canon_model::ApprovalRelay>,
    /// Set when a role decided under a delegation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<canon_model::ActDelegation>,
    /// A scale level, the brief or a trigger on a path of its `touches` asks for the retired version, so its steps are
    /// asked again. The status reads no `--diff` range.
    pub asked_again: bool,
}

/// `canon workflows status`: where a change stands.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStatusReport {
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub judgement: Option<JudgementView>,
    /// Each workflow the change follows: the level's `always` ones and those its events and tags name, less the retired.
    pub workflows: Vec<WorkflowProgress>,
    /// The change's events, in `seq` order.
    pub events: Vec<WorkflowEvent>,
    pub tags: Vec<TagView>,
    /// The retired versions, beside the old events and tags that still name them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub retired: Vec<RetirementView>,
    /// The change's waivers, those withdrawn included, in `seq` order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waivers: Vec<WaiverView>,
    /// What writers who did not see each other recorded, where it matters: records of one `seq` of which one replaces the
    /// other or may rest on it, and verifications of a `done` that does not count, each with the call that settles it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub concurrent: Vec<String>,
    /// Retroactive `done` events still awaiting independent follow-up verification (`canon workflows verify --result pass`) (0.85).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub retroactive_follow_ups: Vec<super::super::retroactive::RetroactiveFollowUpView>,
}

impl crate::reports::Report for WorkflowStatusReport {
    /// 1.1 (0.62): the optional `retired`. 1.2 (0.63.1): the optional `concurrent`. 1.3 (0.69): how a session was
    /// known (`session_origin` on an event's actor, `sessionOrigin` on the judgement and a retirement). 1.4 (0.70): the
    /// optional `waivers`. 1.5 (0.85): the optional `retroactiveFollowUps`.
    const SCHEMA_VERSION: &'static str = "1.5";
}

/// The tagged records of `change`: its findings and change reviews, the evidence of its tasks, and the evidence and
/// reviews of the scenarios whose `@flow:` tags name it.
pub(crate) fn change_tags(ctx: &Context<'_>, change: &ChangeId) -> Vec<TagView> {
    ctx.tagged()
        .iter()
        .filter_map(|tagged| {
            Some(TagView {
                kind: tagged.kind.as_str().to_string(),
                record: tagged.id_in(change)?.to_string(),
                workflow: tagged.workflow.clone(),
                step: tagged.step.clone(),
            })
        })
        .collect()
}

/// A change's place in its workflows as `canon status` and `canon subjects get` show it (F3): the scale level, each
/// followed workflow with its steps' states, and how many events and tagged records the change has.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSummary {
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    pub workflows: Vec<WorkflowProgress>,
    pub events: usize,
    pub tags: usize,
}

impl WorkflowSummary {
    /// One line per followed workflow: `delivery@1.0.0: plan done, build pending, ...`.
    pub fn lines(&self) -> Vec<String> {
        let level = self
            .level
            .as_ref()
            .map_or_default(|level| format!(" (scale level {level})"));
        if self.workflows.is_empty() {
            return vec![format!(
                "{} event(s), {} tagged record(s), no defined workflow{level}",
                self.events, self.tags
            )];
        }
        self.workflows
            .iter()
            .map(|workflow| {
                let steps = workflow
                    .steps
                    .iter()
                    .map(|step| format!("{} {}", step.step, step.status.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{}: {steps}{level}", workflow.workflow)
            })
            .collect()
    }
}

/// [`WorkflowSummary`] of `change`; `None` when the repository configures no workflows, or the change has no event and
/// no tagged record, or the definitions cannot be read (`canon workflows check` names why; a status reader never refuses).
pub fn summary(workflows: &Workflows<'_>, change: &ChangeId) -> Option<WorkflowSummary> {
    workflows.config().ok()?.root.as_ref()?;
    let report = status_of(workflows.context().ok()?, change).ok()?;
    if report.events.is_empty() && report.tags.is_empty() {
        return None;
    }
    Some(WorkflowSummary {
        change: report.change,
        level: report.judgement.map(|j| j.level),
        workflows: report.workflows,
        events: report.events.len(),
        tags: report.tags.len(),
    })
}

/// The status report of `change` in `ctx`.
pub fn status_of(ctx: &Context<'_>, change: &ChangeId) -> Result<WorkflowStatusReport, CliError> {
    let events = ctx.change_events(change);
    let tags = change_tags(ctx, change);
    let scale = ctx.defs.scale.as_ref().and_then(|s| s.def.as_ref());
    let judge = super::progress::latest_judge(&events, scale);
    let level = ctx.level(change)?;
    let brief_wf = brief_workflow_tag(&ctx.repo, change);
    let retirements = super::progress::retirements(&events);
    let asked = (!retirements.is_empty())
        .then(|| ctx.asked_for(change))
        .transpose()?
        .unwrap_or_default();
    let released: BTreeSet<&str> = retirements
        .keys()
        .copied()
        .filter(|old| !asked.asks(old))
        .collect();
    let retired: Vec<RetirementView> = retirements
        .iter()
        .map(|(old, event)| RetirementView {
            workflow: (*old).to_string(),
            successor: event.successor.clone().unwrap_or_default(),
            rationale: event.rationale.clone().unwrap_or_default(),
            approver: event.approver.clone(),
            actor: event.envelope.actor.agent_id.clone(),
            session: event
                .envelope
                .actor
                .session_id
                .as_ref()
                .map(ToString::to_string),
            session_origin: event.envelope.actor.session_origin,
            at: event.envelope.at.to_rfc3339(),
            event: event.event_id.to_string(),
            relay: event.relay.clone(),
            delegation: event.delegation.clone(),
            asked_again: !released.contains(old),
        })
        .collect();
    let mut followed: Vec<String> = Vec::new();
    for workflow in level
        .iter()
        .flat_map(|l| l.always.iter().map(|w| w.0.clone()))
        .chain(
            events
                .iter()
                .filter_map(|e| e.workflow.clone())
                .chain(tags.iter().map(|t| t.workflow.clone()))
                .chain(retired.iter().map(|r| r.successor.clone()))
                .chain(brief_wf)
                .filter(|workflow| !released.contains(workflow.as_str())),
        )
    {
        if !followed.contains(&workflow) {
            followed.push(workflow);
        }
    }
    let mut workflows = Vec::new();
    let mut retroactive_follow_ups = Vec::new();
    for workflow in followed {
        if let Some(effective) = ctx.defs.effective.get(&workflow) {
            workflows.push(ctx.progress(change, effective)?);
            retroactive_follow_ups.extend(super::super::retroactive::follow_ups(
                effective, &events,
            ));
        }
    }
    let judgement = judge.map(|j| JudgementView {
        level: j.level.clone().unwrap_or_default(),
        scale: j.scale.clone().unwrap_or_default(),
        answers: j.answers.clone(),
        actor: j.envelope.actor.agent_id.clone(),
        session: j
            .envelope
            .actor
            .session_id
            .as_ref()
            .map(ToString::to_string),
        session_origin: j.envelope.actor.session_origin,
        at: j.envelope.at.to_rfc3339(),
        event: j.event_id.to_string(),
    });
    let concurrent = super::concurrent::notes(ctx, change, &events);
    Ok(WorkflowStatusReport {
        change: change.as_str().to_string(),
        judgement,
        workflows,
        waivers: waiver_views(&events),
        events,
        tags,
        retired,
        concurrent,
        retroactive_follow_ups,
    })
}

/// `canon workflows status <CHANGE>`.
pub fn run_status(repo: &Path, change: &ChangeId, json: bool) -> u8 {
    const CMD: &str = "canon workflows status";
    let repo = resolve_repo_root(repo);
    // the records of the change alone (#374)
    let records = crate::record_scope::Scope::of(&repo, &repo.join(LEDGER_ROOT), change).records;
    let flows = FlowChangesIndex::lazy();
    let ctx = match Context::load(&repo, &records, &flows) {
        Ok(ctx) => ctx,
        Err(error) => return error.emit(CMD, json),
    };
    let report = match status_of(&ctx, change) {
        Ok(report) => report,
        Err(error) => return error.emit(CMD, json),
    };
    if json {
        crate::json_out::data("workflows status", &report);
        return 0;
    }
    println!("change {}", report.change);
    if let Some(j) = &report.judgement {
        let answers: Vec<String> = j.answers.iter().map(|(k, v)| format!("{k}={v}")).collect();
        println!(
            "  scale level {} (scale {}), judged by {} at {}: {}",
            j.level,
            j.scale,
            j.actor,
            j.at,
            answers.join(", ")
        );
    }
    if report.workflows.is_empty() {
        println!("  no workflow: no event or tag names one");
    }
    for workflow in &report.workflows {
        println!("  {}", workflow.workflow);
        for step in &workflow.steps {
            println!(
                "    {:<24} {}{}{}{}",
                step.step,
                step.status.as_str(),
                step.event
                    .as_ref()
                    .map(|e| format!("  ({e})"))
                    .or_else(|| step.decided_by.as_ref().map(|e| format!("  (by {e})")))
                    .unwrap_or_default(),
                sessions_of(step, &report.events),
                step.covered_by
                    .as_ref()
                    .map_or_default(|c| format!("  via {c}"))
            );
        }
    }
    super::waivers::say(&ctx.defs, &report.waivers);
    for tag in &report.tags {
        println!(
            "  tag: {} {} — {} {}",
            tag.kind, tag.record, tag.workflow, tag.step
        );
    }
    for retirement in &report.retired {
        println!(
            "  retired: {} for {} — {} (approved by {}, recorded by {} at {}){}",
            retirement.workflow,
            retirement.successor,
            retirement.rationale,
            retirement.approver.as_deref().unwrap_or("-"),
            retirement.actor,
            retirement.at,
            if retirement.asked_again {
                "; asked again by a scale level, a trigger or the brief"
            } else {
                ""
            }
        );
    }
    for note in &report.concurrent {
        println!("  concurrent: {note}");
    }
    for follow_up in &report.retroactive_follow_ups {
        println!(
            "  retroactive follow-up: {} {} (policy {}, event {}, by {} at {}){}",
            follow_up.workflow,
            follow_up.step,
            follow_up.policy,
            follow_up.event,
            follow_up.actor,
            follow_up.at,
            follow_up
                .rationale
                .as_deref()
                .map_or_default(|r| format!(" — {r}"))
        );
    }
    0
}

/// How the sessions of a done step's `done` and of its passing verifications were known, for its line; empty for any
/// other step.
fn sessions_of(step: &StepProgress, events: &[WorkflowEvent]) -> String {
    if !matches!(
        step.status,
        StepStatus::Done | StepStatus::AwaitingVerification
    ) {
        return String::new();
    }
    let known = |id: &str| {
        events
            .iter()
            .find(|event| event.event_id.to_string() == id)
            .and_then(|event| event.envelope.actor.session_origin)
            .map_or("unknown", SessionOrigin::as_str)
    };
    let Some(done) = step.event.as_deref() else {
        return String::new();
    };
    let mut said = format!("  session {}", known(done));
    if step.verified_roles.is_empty() {
        if let Some(verify) = &step.verified_by {
            said.push_str(&format!(", verified {}", known(verify)));
        }
    } else {
        for (role, verify) in &step.verified_roles {
            said.push_str(&format!(", {role} verified {}", known(verify)));
        }
    }
    said
}
