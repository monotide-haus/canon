//! Trigger waivers (0.59, 0.70): which `workflow_event` records waive a trigger, which of them `canon workflows
//! unwaive` withdrew, what a waiver releases, and how `workflows status` and `gate check` say each. No check counts a
//! withdrawn waiver.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::files::workflow::ScaleLevel;
use canon_model::{WorkflowEvent, WorkflowEventId, WorkflowEventKind};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::Definitions;

/// The trigger `event` waives, for good (`waived_trigger`) or for one pull request (`waived_once`).
pub fn waived_trigger(event: &WorkflowEvent) -> Option<&str> {
    event
        .waived_trigger
        .as_deref()
        .or(event.waived_once.as_deref())
}

/// The waiver events `events`, one change's, withdraw (`canon workflows unwaive`, 0.70). No check counts one of them.
pub fn withdrawn_waivers(events: &[WorkflowEvent]) -> BTreeSet<WorkflowEventId> {
    events
        .iter()
        .flat_map(|event| event.withdraws.iter().copied())
        .collect()
}

/// The events that leave a change with something recorded: all but the withdrawals and the waivers they withdraw
/// (0.70), so that a waiver recorded by mistake and withdrawn leaves the change as it was.
pub fn counted(events: &[WorkflowEvent]) -> impl Iterator<Item = &WorkflowEvent> {
    let withdrawn = withdrawn_waivers(events);
    events.iter().filter(move |event| {
        event.withdraws.is_empty()
            && !(waived_trigger(event).is_some() && withdrawn.contains(&event.event_id))
    })
}

/// The waivers of `trigger` among `events` that are not withdrawn yet, whether or not they still may waive it.
pub fn standing_waivers(events: &[WorkflowEvent], trigger: &str) -> Vec<WorkflowEventId> {
    let withdrawn = withdrawn_waivers(events);
    events
        .iter()
        .filter(|event| {
            waived_trigger(event) == Some(trigger) && !withdrawn.contains(&event.event_id)
        })
        .map(|event| event.event_id)
        .collect()
}

/// The `workflow_event` records among `events` that validly waive a trigger (0.59 F1) and are not withdrawn, with the
/// trigger's id.
pub fn valid_waivers<'a>(
    defs: &'a Definitions,
    events: &'a [WorkflowEvent],
) -> impl Iterator<Item = (&'a str, &'a WorkflowEvent)> {
    let withdrawn = withdrawn_waivers(events);
    events.iter().filter_map(move |event| {
        let trigger_id = waived_trigger(event)?;
        if withdrawn.contains(&event.event_id) {
            return None;
        }
        if event.event != WorkflowEventKind::Skip
            || event.workflow.is_some()
            || event.step.is_some()
            || (event.waived_trigger.is_some() && event.waived_once.is_some())
        {
            return None;
        }
        let trigger = defs.config.triggers.iter().find(|t| t.id == trigger_id)?;
        let role_ok = event
            .workflow_role
            .as_deref()
            .is_some_and(|r| trigger.waive_roles.iter().any(|allowed| allowed == r));
        let rationale_ok = event
            .rationale
            .as_deref()
            .map(str::trim)
            .is_some_and(|r| !r.is_empty());
        let approval_ok = !trigger.require_approval_ref
            || event
                .approval_ref
                .as_deref()
                .map(str::trim)
                .is_some_and(|r| !r.is_empty());
        (role_ok && rationale_ok && approval_ok).then_some((trigger.id.as_str(), event))
    })
}

/// The trigger ids validly waived for good, not for one pull request.
pub fn valid_waived_for_good(defs: &Definitions, events: &[WorkflowEvent]) -> BTreeSet<String> {
    valid_waivers(defs, events)
        .filter(|(_, event)| event.waived_once.is_none())
        .map(|(trigger, _)| trigger.to_string())
        .collect()
}

/// Trigger ids validly waived by committed `workflow_event` records in `events` (0.59 F1), those for one pull request
/// included: outside a pull request check they waive like any other.
pub fn valid_waived_triggers(defs: &Definitions, events: &[WorkflowEvent]) -> BTreeSet<String> {
    valid_waivers(defs, events)
        .map(|(trigger, _)| trigger.to_string())
        .collect()
}

/// The workflows a waiver released from a change (0.62.3), each with the waived trigger that asked for it: a waived
/// trigger names them, and no scale level, brief `workflow:` (`brief`) or unwaived trigger (`forced`) asks for them. A
/// release discards no record.
pub fn released_by_waiver<'a>(
    defs: &'a Definitions,
    waived: &BTreeSet<String>,
    level: Option<&ScaleLevel>,
    brief: Option<&str>,
    forced: &BTreeSet<String>,
) -> BTreeMap<&'a str, &'a str> {
    defs.config
        .triggers
        .iter()
        .filter(|trigger| waived.contains(&trigger.id))
        .flat_map(|trigger| {
            trigger
                .require_workflows
                .iter()
                .map(|wf| (wf.0.as_str(), trigger.id.as_str()))
        })
        .filter(|(wf, _)| {
            !forced.contains(*wf)
                && brief != Some(*wf)
                && !level.is_some_and(|level| level.always.iter().any(|always| always.0 == *wf))
        })
        .collect()
}

/// One waiver of a change (`canon workflows waive`), standing or withdrawn (0.70).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WaiverView {
    pub trigger: String,
    /// The workflow role that waived.
    pub role: String,
    /// The `waive_reasons` entry it stands on; absent when it names none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// External approval reference recorded on the waiver, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_ref: Option<String>,
    pub rationale: String,
    /// Recorded with `--one-pr`.
    pub one_pr: bool,
    /// Pull request bound to this `--one-pr` waiver (`--pull-request`), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<String>,
    pub actor: String,
    pub at: String,
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<WithdrawalView>,
}

/// Who withdrew a waiver (`canon workflows unwaive`), when and why.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalView {
    pub actor: String,
    pub at: String,
    pub rationale: String,
    pub event: String,
}

/// The waivers `events`, one change's, hold, each with its withdrawal.
pub fn waiver_views(events: &[WorkflowEvent]) -> Vec<WaiverView> {
    events
        .iter()
        .filter_map(|event| {
            let trigger = waived_trigger(event)?;
            let withdrawn = events
                .iter()
                .find(|later| later.withdraws.contains(&event.event_id))
                .map(|later| WithdrawalView {
                    actor: later.envelope.actor.agent_id.clone(),
                    at: later.envelope.at.to_rfc3339(),
                    rationale: later.rationale.clone().unwrap_or_default(),
                    event: later.event_id.to_string(),
                });
            Some(WaiverView {
                trigger: trigger.to_string(),
                role: event.workflow_role.clone().unwrap_or_default(),
                reason: event.waive_reason.clone(),
                approval_ref: event.approval_ref.clone(),
                rationale: event.rationale.clone().unwrap_or_default(),
                one_pr: event.waived_once.is_some(),
                pull_request: event.waived_pr.clone(),
                actor: event.envelope.actor.agent_id.clone(),
                at: event.envelope.at.to_rfc3339(),
                event: event.event_id.to_string(),
                withdrawn,
            })
        })
        .collect()
}

/// What a waiver's line says of its reason: the one it names, `reason not named` where its trigger declares
/// `waive_reasons` (`asked`) and it names none, else nothing.
pub fn reason_words(reason: Option<&str>, asked: bool) -> String {
    match reason {
        Some(reason) => format!(", reason {reason}"),
        None if asked => ", reason not named".to_string(),
        None => String::new(),
    }
}

/// The `waivers:` lines of `canon workflows status`.
pub fn say(defs: &Definitions, waivers: &[WaiverView]) {
    if waivers.is_empty() {
        return;
    }
    println!("  waivers:");
    for waiver in waivers {
        let asked = defs
            .config
            .triggers
            .iter()
            .any(|t| t.id == waiver.trigger && !t.waive_reasons.is_empty());
        let scope = match (waiver.one_pr, waiver.pull_request.as_deref()) {
            (true, Some(pr)) => format!(", for pull request {pr}"),
            (true, None) => ", for one pull request".to_string(),
            (false, _) => String::new(),
        };
        println!(
            "    {} by {}{}{} — {} ({}){}",
            waiver.trigger,
            waiver.role,
            reason_words(waiver.reason.as_deref(), asked),
            scope,
            waiver.rationale,
            waiver.event,
            waiver.withdrawn.as_ref().map_or_default(|w| format!(
                "; withdrawn by {} at {}: {} ({})",
                w.actor, w.at, w.rationale, w.event
            ))
        );
    }
}
