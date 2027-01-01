//! Retroactive workflow step detection, policy enforcement, and follow-up tracking (0.85).
//!
//! A step recorded via `canon workflows done` is retroactive when:
//! 1. The caller explicitly passed `--retroactive --rationale <why>`, OR
//! 2. The step is currently unsettled (so a normal revise loop re-running a settled step is never
//!    flagged) and either:
//!    - a downstream step reachable along `next` is already settled (`done`, `awaiting-verification`,
//!      or `skipped`), OR
//!    - the step is non-terminal (`!step.next.is_empty()`) and the change already has recorded
//!      `evidence` in the ledger.
//!
//! The step's `retroactive` policy (`follow-up` by default, `require-approval`, or `disallow`)
//! decides whether the write proceeds with a non-blocking `WORKFLOW_STEP_RETROACTIVE` warning and
//! a follow-up entry on `canon workflows status`, requires explicit `--retroactive --rationale` plus
//! independent `canon workflows verify`, or is refused outright.

use std::collections::BTreeSet;

use canon_model::files::workflow::RetroactivePolicy;
use canon_model::{ChangeId, WorkflowEvent, WorkflowEventKind};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Effective, Step};
use super::progress::StepStatus;
use super::record::Context;
use crate::cli_error::CliError;

/// Result of inspecting whether a `workflows done` call is retroactive.
#[derive(Debug, Clone)]
pub struct RetroactiveDetection {
    pub retroactive: bool,
    pub causes: Vec<String>,
}

/// One retroactive `done` event still awaiting independent follow-up verification on `canon workflows status`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetroactiveFollowUpView {
    pub workflow: String,
    pub step: String,
    pub policy: String,
    pub event: String,
    pub actor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
}

/// Steps strictly downstream of `from`: reachable via forward `next` edges (skipping revise-loop
/// back-edges to earlier steps in `effective.steps`) or via explicit `requires` dependencies.
fn forward_downstream(effective: &Effective, from: &str) -> BTreeSet<String> {
    let pos: std::collections::BTreeMap<&str, usize> = effective
        .steps
        .iter()
        .enumerate()
        .map(|(idx, s)| (s.id.as_str(), idx))
        .collect();
    let mut seen = BTreeSet::new();
    let mut todo: Vec<&str> = vec![from];
    while let Some(cur) = todo.pop() {
        let Some(&cur_idx) = pos.get(cur) else {
            continue;
        };
        if let Some(step) = effective.step(cur) {
            for next in &step.next {
                if pos.get(next.as_str()).is_some_and(|&idx| idx > cur_idx)
                    && seen.insert(next.clone())
                {
                    todo.push(next.as_str());
                }
            }
        }
        for other in &effective.steps {
            if other.requires.iter().any(|req| req == cur) && seen.insert(other.id.clone()) {
                todo.push(other.id.as_str());
            }
        }
    }
    seen.remove(from);
    seen
}

/// Detect whether recording `step` done in `effective` for `change` is retroactive.
pub fn detect(
    ctx: &Context<'_>,
    change: &ChangeId,
    effective: &Effective,
    step: &Step,
    explicit_retroactive: bool,
) -> Result<RetroactiveDetection, CliError> {
    let mut causes = Vec::new();
    if explicit_retroactive {
        causes.push("explicit `--retroactive`".to_string());
    }
    let own = ctx.own_progress(change, effective)?;
    let already_settled = own.status(&step.id).is_some_and(|s| {
        matches!(
            s.status,
            StepStatus::Done | StepStatus::AwaitingVerification | StepStatus::Skipped
        )
    });
    if !already_settled {
        let downstream: BTreeSet<String> = forward_downstream(effective, &step.id);
        let settled_downstream: Vec<String> = effective
            .steps
            .iter()
            .filter(|other| other.id != step.id && downstream.contains(&other.id))
            .filter(|other| {
                own.status(&other.id).is_some_and(|s| {
                    matches!(
                        s.status,
                        StepStatus::Done | StepStatus::AwaitingVerification | StepStatus::Skipped
                    )
                })
            })
            .map(|other| other.id.clone())
            .collect();
        if !settled_downstream.is_empty() {
            causes.push(format!(
                "downstream step(s) already settled: {}",
                settled_downstream.join(", ")
            ));
        }
        if !step.next.is_empty() && ctx.has_change_evidence(change)? {
            causes.push("change already has recorded evidence".to_string());
        }
    }
    Ok(RetroactiveDetection {
        retroactive: !causes.is_empty(),
        causes,
    })
}

const fn warning(code: &'static str, message: String) -> (&'static str, String) {
    (code, message)
}

/// Enforce `step.retroactive` policy for a detected retroactive `workflows done` call.
/// Returns `Ok(Some((warning_code, message)))` when the write should proceed with a warning.
pub fn enforce_policy(
    change: &ChangeId,
    effective: &Effective,
    step: &Step,
    explicit_retroactive: bool,
    rationale: Option<&str>,
    detection: &RetroactiveDetection,
) -> Result<Option<(&'static str, String)>, CliError> {
    if !detection.retroactive {
        return Ok(None);
    }
    let why = detection.causes.join("; ");
    let verify_cmd = format!(
        "canon workflows verify {} --workflow {} --step {} --result pass",
        change.as_str(),
        effective.workflow,
        step.id
    );
    match step.retroactive {
        RetroactivePolicy::Disallow => Err(super::define::refusal(
            "WORKFLOW_STEP_CONFLICT",
            "WORKFLOW_STEP_RETROACTIVE_DISALLOWED",
            format!(
                "step `{}` of `{}` disallows retroactive recording (`retroactive: disallow`; detected: {why})",
                step.id, effective.workflow
            ),
        )
        .field(if explicit_retroactive {
            "/retroactive"
        } else {
            "/step"
        })
        .hint(atip::Hint::text(
            "record steps with `retroactive: disallow` in order before settling downstream steps or recording change evidence",
        ))),
        RetroactivePolicy::RequireApproval => {
            if !explicit_retroactive || rationale.is_none_or(|r| r.trim().is_empty()) {
                return Err(super::define::refusal(
                    "WORKFLOW_STEP_CONFLICT",
                    "WORKFLOW_STEP_RETROACTIVE_APPROVAL_REQUIRED",
                    format!(
                        "step `{}` of `{}` requires explicit retroactive recording (`retroactive: require-approval`; detected: {why})",
                        step.id, effective.workflow
                    ),
                )
                .field("/retroactive")
                .hint(atip::Hint::text(format!(
                    "re-run with `--retroactive --rationale <why>`, then have another session run `{verify_cmd}`"
                ))));
            }
            Ok(Some(warning(
                "WORKFLOW_STEP_RETROACTIVE",
                format!(
                    "step `{}` of `{}` recorded retroactively ({why}); independent verification is required to settle it: `{verify_cmd}`",
                    step.id, effective.workflow
                ),
            )))
        }
        RetroactivePolicy::FollowUp => Ok(Some(warning(
            "WORKFLOW_STEP_RETROACTIVE",
            format!(
                "step `{}` of `{}` recorded retroactively ({why}); clear this follow-up with independent verification: `{verify_cmd}`",
                step.id, effective.workflow
            ),
        ))),
    }
}

/// Retroactive `done` events of `effective` that are currently settling their step and have not yet
/// received a passing independent verification.
pub fn follow_ups(effective: &Effective, events: &[WorkflowEvent]) -> Vec<RetroactiveFollowUpView> {
    super::progress::settling(effective, events)
        .into_iter()
        .filter(|settled| {
            settled.event.event == WorkflowEventKind::Done
                && settled.event.retroactive
                && settled.passes.is_empty()
        })
        .map(|settled| RetroactiveFollowUpView {
            workflow: effective.workflow.clone(),
            step: settled.step.id.clone(),
            policy: settled.step.retroactive.as_str().to_string(),
            event: settled.event.event_id.to_string(),
            actor: settled.event.envelope.actor.agent_id.clone(),
            session: settled
                .event
                .envelope
                .actor
                .session_id
                .as_ref()
                .map(ToString::to_string),
            at: settled.event.envelope.at.to_rfc3339(),
            rationale: settled.event.rationale.clone(),
        })
        .collect()
}
