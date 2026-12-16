//! A change's progress through a workflow, computed from its `workflow_event` records in `seq` order (0.58, F4): no
//! other state is kept.
//!
//! A step is **done** when its latest settling event is `done` and, for a step with `verify`, a passing `verify`
//! follows that `done`; **skipped** when it is `skip`; **not selected** when the change's scale level does not select it
//! (and nothing settled it); otherwise **pending**, or **reopened** when an event it had was undone. Done, skipped and
//! not-selected steps satisfy `requires`.
//!
//! Reopening: a `done` or `skip` of a step that was already settled (a revise loop back to it) reopens every step
//! reachable from it along `next` that was settled after its previous settling event; a failing `verify` reopens the
//! step and, the same way, every step reachable from it settled after the `done` it failed. A reopened step stays
//! pending until a new event settles it.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::files::workflow::{ScaleFile, ScaleLevel, StepSelection, StepSelector};
use canon_model::{VerifyVerdict, WorkflowEvent, WorkflowEventKind};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::Effective;

/// Where one step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum StepStatus {
    Done,
    Skipped,
    NotSelected,
    Pending,
    /// Done, waiting for its passing verification: pending for `requires`.
    AwaitingVerification,
    /// Settled once, then reopened: pending for `requires`.
    Reopened,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            StepStatus::Done => "done",
            StepStatus::Skipped => "skipped",
            StepStatus::NotSelected => "not selected",
            StepStatus::Pending => "pending",
            StepStatus::AwaitingVerification => "awaiting verification",
            StepStatus::Reopened => "reopened",
        }
    }

    /// Whether the step satisfies a `requires` that names it.
    pub fn satisfies(self) -> bool {
        matches!(
            self,
            StepStatus::Done | StepStatus::Skipped | StepStatus::NotSelected
        )
    }
}

/// One step of a change's progress.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StepProgress {
    pub step: String,
    pub status: StepStatus,
    /// The event that settled the step (`done` or `skip`), or, for a reopened step, the one that was undone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The passing `verify` of a done step that needs one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_by: Option<String>,
}

/// A change's progress through one workflow version.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowProgress {
    pub workflow: String,
    pub steps: Vec<StepProgress>,
}

impl WorkflowProgress {
    pub fn status(&self, step: &str) -> Option<&StepProgress> {
        self.steps.iter().find(|s| s.step == step)
    }
}

#[derive(Debug, Clone, Default)]
struct Track {
    /// `(seq, kind, event id)` of the event that settles the step now.
    settled: Option<(u32, WorkflowEventKind, String)>,
    verified: Option<String>,
    reopened_from: Option<String>,
}

/// The steps `level` selects in `effective`; every step without a level.
pub fn selected(effective: &Effective, level: Option<&ScaleLevel>) -> BTreeSet<String> {
    let all = || effective.steps.iter().map(|s| s.id.clone()).collect();
    let Some(level) = level else {
        return all();
    };
    match &level.steps {
        None | Some(StepSelection::All(_)) => all(),
        Some(StepSelection::Some(selectors)) => effective
            .steps
            .iter()
            .filter(|step| {
                selectors.iter().any(|selector| match selector {
                    StepSelector::Step(id) => *id == step.id,
                    StepSelector::Labels(labels) => labels
                        .labels
                        .iter()
                        .all(|(k, v)| effective.labels.get(k) == Some(v)),
                })
            })
            .map(|s| s.id.clone())
            .collect(),
    }
}

/// The level of the change's latest `judge` in `scale`, when there is one.
pub fn judged_level<'a>(events: &[WorkflowEvent], scale: &'a ScaleFile) -> Option<&'a ScaleLevel> {
    let judge = latest_judge(events)?;
    let level = judge.level.as_deref()?;
    scale.levels.iter().find(|l| l.id == level)
}

/// The change's latest `judge` event.
pub fn latest_judge(events: &[WorkflowEvent]) -> Option<&WorkflowEvent> {
    events
        .iter()
        .filter(|e| e.event == WorkflowEventKind::Judge)
        .max_by_key(|e| e.seq)
}

/// The progress of one change through `effective`, from `events` (the change's events, any order), with the steps
/// `selection` selects.
pub fn progress(
    effective: &Effective,
    events: &[WorkflowEvent],
    selection: &BTreeSet<String>,
) -> WorkflowProgress {
    let mut ordered: Vec<&WorkflowEvent> = events
        .iter()
        .filter(|e| e.workflow.as_deref() == Some(effective.workflow.as_str()))
        .collect();
    ordered.sort_by_key(|e| e.seq);
    let mut tracks: BTreeMap<String, Track> = effective
        .steps
        .iter()
        .map(|s| (s.id.clone(), Track::default()))
        .collect();
    for event in ordered {
        let Some(step) = event.step.as_deref() else {
            continue;
        };
        if !tracks.contains_key(step) {
            continue;
        }
        let id = event.event_id.to_string();
        match event.event {
            WorkflowEventKind::Done | WorkflowEventKind::Skip => {
                if let Some((previous, _, _)) = tracks[step].settled {
                    reopen_after(effective, &mut tracks, step, previous);
                }
                if let Some(track) = tracks.get_mut(step) {
                    track.settled = Some((event.seq, event.event, id));
                    track.verified = None;
                    track.reopened_from = None;
                }
            }
            WorkflowEventKind::Verify => {
                let Some((done_seq, WorkflowEventKind::Done, done_id)) =
                    tracks[step].settled.clone()
                else {
                    continue;
                };
                match event.verdict {
                    Some(VerifyVerdict::Pass) => {
                        if let Some(track) = tracks.get_mut(step) {
                            track.verified = Some(id);
                        }
                    }
                    Some(VerifyVerdict::Fail) | None => {
                        reopen_after(effective, &mut tracks, step, done_seq);
                        if let Some(track) = tracks.get_mut(step) {
                            track.settled = None;
                            track.verified = None;
                            track.reopened_from = Some(done_id);
                        }
                    }
                }
            }
            WorkflowEventKind::Judge => {}
        }
    }
    let steps = effective
        .steps
        .iter()
        .map(|step| {
            let track = tracks.remove(&step.id).unwrap_or_default();
            let (status, event) = match &track.settled {
                Some((_, WorkflowEventKind::Done, id)) => {
                    if step.verify.is_some() && track.verified.is_none() {
                        (StepStatus::AwaitingVerification, Some(id.clone()))
                    } else {
                        (StepStatus::Done, Some(id.clone()))
                    }
                }
                Some((_, _, id)) => (StepStatus::Skipped, Some(id.clone())),
                None if !selection.contains(&step.id) => (StepStatus::NotSelected, None),
                None => match &track.reopened_from {
                    Some(id) => (StepStatus::Reopened, Some(id.clone())),
                    None => (StepStatus::Pending, None),
                },
            };
            StepProgress {
                step: step.id.clone(),
                status,
                event,
                verified_by: track.verified.filter(|_| status == StepStatus::Done),
            }
        })
        .collect();
    WorkflowProgress {
        workflow: effective.workflow.clone(),
        steps,
    }
}

/// Reopen every step reachable from `from` along `next` (other than `from`) that was settled after `after`.
fn reopen_after(
    effective: &Effective,
    tracks: &mut BTreeMap<String, Track>,
    from: &str,
    after: u32,
) {
    for id in effective.reachable_from(from) {
        if id == from {
            continue;
        }
        if let Some(track) = tracks.get_mut(&id) {
            if let Some((seq, _, event)) = track.settled.clone() {
                if seq > after {
                    track.settled = None;
                    track.verified = None;
                    track.reopened_from = Some(event);
                }
            }
        }
    }
}
