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
//!
//! Coverage (0.61): each workflow's events are replayed on its own track, and [`covered`] lets a workflow that extends
//! another settle, on its own track, the parent's steps it inherits unchanged (see there). Tracks are never merged.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::files::workflow::{
    ScaleFile, ScaleLevel, StepSelection, StepSelector, VerifyMode,
};
use canon_model::{VerifyVerdict, WorkflowEvent, WorkflowEventKind};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Definitions, Effective};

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
    /// Under `verify.mode: all`, the roles that have recorded a passing verify for the current `done` (`role -> event_id`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub verified_roles: BTreeMap<String, String>,
    /// Under `verify.mode: all`, the roles in `verify.role` that still need a passing verify.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_roles: Vec<String>,
    /// The workflow (`<id>@<version>`) that extends this one and settled the step on its own track, which this
    /// workflow's own events have not touched: `status`, `event`, `verifiedBy` and the roles are that track's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub covered_by: Option<String>,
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
    /// Per-role passing verifications for the current `done`: `workflow_role -> (event_id, session_id)`.
    verified_roles: BTreeMap<String, (String, Option<String>)>,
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

/// Whether `to` is a higher version of the workflow of `from` (both `<id>@<version>`), by semver precedence.
pub fn is_newer(from: &str, to: &str) -> bool {
    let (Some((id, old)), Some((to_id, new))) = (from.split_once('@'), to.split_once('@')) else {
        return false;
    };
    id == to_id
        && matches!(
            (semver::Version::parse(old), semver::Version::parse(new)),
            (Ok(old), Ok(new)) if new.cmp_precedence(&old) == std::cmp::Ordering::Greater
        )
}

/// The change's retirements (`canon workflows retire`): each retired version with the latest `retire` event naming it.
/// An event without a newer version of the same workflow or without a rationale retires nothing.
pub fn retirements(events: &[WorkflowEvent]) -> BTreeMap<&str, &WorkflowEvent> {
    let mut found: BTreeMap<&str, &WorkflowEvent> = BTreeMap::new();
    for event in events {
        if event.event != WorkflowEventKind::Retire {
            continue;
        }
        let Some(old) = event.workflow.as_deref() else {
            continue;
        };
        if well_formed_retirement(event) && found.get(old).is_none_or(|held| held.seq < event.seq) {
            found.insert(old, event);
        }
    }
    found
}

/// Whether a `retire` event names a newer version of the same workflow and says why.
pub fn well_formed_retirement(event: &WorkflowEvent) -> bool {
    let (Some(old), Some(new)) = (event.workflow.as_deref(), event.successor.as_deref()) else {
        return false;
    };
    is_newer(old, new)
        && event
            .rationale
            .as_deref()
            .is_some_and(|why| !why.trim().is_empty())
}

/// Replay `events` over `effective` and return the final per-step tracks.
fn replay_tracks(effective: &Effective, events: &[WorkflowEvent]) -> BTreeMap<String, Track> {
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
                    track.verified_roles.clear();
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
                            track.verified = Some(id.clone());
                            if let Some(role) =
                                event.workflow_role.as_deref().filter(|r| !r.is_empty())
                            {
                                let sess = event
                                    .envelope
                                    .actor
                                    .session_id
                                    .as_ref()
                                    .map(ToString::to_string);
                                track.verified_roles.insert(role.to_string(), (id, sess));
                            }
                        }
                    }
                    Some(VerifyVerdict::Fail) | None => {
                        reopen_after(effective, &mut tracks, step, done_seq);
                        if let Some(track) = tracks.get_mut(step) {
                            track.settled = None;
                            track.verified = None;
                            track.verified_roles.clear();
                            track.reopened_from = Some(done_id);
                        }
                    }
                }
            }
            WorkflowEventKind::Judge | WorkflowEventKind::Retire => {}
        }
    }
    tracks
}

/// Whether a verification failed the round of the `done` whose event id is `done`: a fail of the same step recorded after
/// it. A step reopened because an earlier step's round failed has none.
pub fn round_failed(events: &[WorkflowEvent], done: &str) -> bool {
    let Some(done) = events.iter().find(|e| e.event_id.to_string() == done) else {
        return false;
    };
    events.iter().any(|verify| {
        verify.event == WorkflowEventKind::Verify
            && verify.verdict != Some(VerifyVerdict::Pass)
            && verify.seq > done.seq
            && verify.workflow == done.workflow
            && verify.step == done.step
    })
}

/// Active per-role passing verifications for `step_id`'s current `done` (`role -> (event_id, session_id)`).
pub fn current_verified_roles(
    effective: &Effective,
    events: &[WorkflowEvent],
    step_id: &str,
) -> BTreeMap<String, (String, Option<String>)> {
    replay_tracks(effective, events)
        .remove(step_id)
        .map_or_default(|t| t.verified_roles)
}

/// The events of `effective`'s own track that settle its steps now, in the order of `events`: the `done` of each step
/// that [`progress`] shows done or awaiting verification, and that `done`'s current passes, the latest one or, under
/// `verify.mode: all`, the latest of each listed role.
pub fn counted<'e>(effective: &Effective, events: &'e [WorkflowEvent]) -> Vec<&'e WorkflowEvent> {
    let mut tracks = replay_tracks(effective, events);
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for step in &effective.steps {
        let track = tracks.remove(&step.id).unwrap_or_default();
        let Some((_, WorkflowEventKind::Done, done)) = track.settled else {
            continue;
        };
        ids.insert(done);
        if step.verify_mode() == VerifyMode::All {
            let listed = step.verify_roles();
            ids.extend(
                track
                    .verified_roles
                    .into_iter()
                    .filter(|(role, _)| listed.contains(role))
                    .map(|(_, (event, _))| event),
            );
        } else {
            ids.extend(track.verified);
        }
    }
    events
        .iter()
        .filter(|event| ids.contains(&event.event_id.to_string()))
        .collect()
}

/// The steps a new `done` of `step` reopens, in step order; none while nothing settles `step`.
pub fn reopened_by_done(
    effective: &Effective,
    events: &[WorkflowEvent],
    step: &str,
) -> Vec<String> {
    let mut tracks = replay_tracks(effective, events);
    let Some(previous) = tracks
        .get(step)
        .and_then(|track| track.settled.as_ref())
        .map(|(seq, _, _)| *seq)
    else {
        return Vec::new();
    };
    let settled = |tracks: &BTreeMap<String, Track>, id: &str| {
        tracks.get(id).is_some_and(|track| track.settled.is_some())
    };
    let before: Vec<String> = effective
        .steps
        .iter()
        .filter(|s| settled(&tracks, &s.id))
        .map(|s| s.id.clone())
        .collect();
    reopen_after(effective, &mut tracks, step, previous);
    before
        .into_iter()
        .filter(|id| !settled(&tracks, id))
        .collect()
}

/// The progress of one change through `effective`, from `events` (the change's events, any order), with the steps
/// `selection` selects.
pub fn progress(
    effective: &Effective,
    events: &[WorkflowEvent],
    selection: &BTreeSet<String>,
) -> WorkflowProgress {
    let mut tracks = replay_tracks(effective, events);
    let steps = effective
        .steps
        .iter()
        .map(|step| {
            let track = tracks.remove(&step.id).unwrap_or_default();
            let mut verified_roles = BTreeMap::new();
            let mut pending_roles = Vec::new();
            let (status, event) = match &track.settled {
                Some((_, WorkflowEventKind::Done, id)) => {
                    if let Some(verify_spec) = &step.verify {
                        match verify_spec.mode {
                            VerifyMode::Any => {
                                if track.verified.is_none() {
                                    (StepStatus::AwaitingVerification, Some(id.clone()))
                                } else {
                                    (StepStatus::Done, Some(id.clone()))
                                }
                            }
                            VerifyMode::All => {
                                let mut seen = BTreeSet::new();
                                for role in step.verify_roles() {
                                    if !seen.insert(role.clone()) {
                                        continue;
                                    }
                                    if let Some((ev_id, _)) = track.verified_roles.get(&role) {
                                        verified_roles.insert(role, ev_id.clone());
                                    } else {
                                        pending_roles.push(role);
                                    }
                                }
                                if pending_roles.is_empty() && !verified_roles.is_empty() {
                                    (StepStatus::Done, Some(id.clone()))
                                } else {
                                    (StepStatus::AwaitingVerification, Some(id.clone()))
                                }
                            }
                        }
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
                verified_roles,
                pending_roles,
                covered_by: None,
            }
        })
        .collect();
    WorkflowProgress {
        workflow: effective.workflow.clone(),
        steps,
    }
}

/// The progress of one change through `effective`, coverage applied: [`progress`] on `effective`'s own track, then a
/// step that track has not touched ([`touched`]) and that is not satisfied takes the settled status of the nearest
/// workflow with events in `events` that resolves, holds `effective` in its chain and inherits the step unchanged: `done`
/// with its verifications passed, or `skipped` when the step is skippable in `effective`. A step any workflow hands to
/// is never covered. `level` selects the steps of a covering workflow, `selection` those of `effective`.
pub fn covered(
    defs: &Definitions,
    effective: &Effective,
    events: &[WorkflowEvent],
    level: Option<&ScaleLevel>,
    selection: &BTreeSet<String>,
) -> WorkflowProgress {
    let mut own = progress(effective, events, selection);
    let open = |step: &StepProgress| {
        !step.status.satisfies() && !touched(events, &effective.workflow, &step.step)
    };
    if !own.steps.iter().any(open) {
        return own;
    }
    // Steps done under a retired version do not count for another version of its workflow.
    let retired = retirements(events);
    let keys: BTreeSet<&str> = events
        .iter()
        .filter_map(|e| e.workflow.as_deref())
        .filter(|key| {
            !(retired.contains_key(key) && key.split('@').next() == Some(effective.id.as_str()))
        })
        .collect();
    let tracks: Vec<(&Effective, WorkflowProgress)> = descendants(defs, effective, keys)
        .into_iter()
        .map(|c| (c, progress(c, events, &selected(c, level))))
        .collect();
    for (step, status) in effective.steps.iter().zip(own.steps.iter_mut()) {
        if !open(status) || defs.receives_handoff(&effective.workflow, &step.id) {
            continue;
        }
        let cover = tracks
            .iter()
            .filter(|(c, _)| inherits(effective, c, &step.id))
            .find_map(|(c, track)| {
                track
                    .status(&step.id)
                    .filter(|s| {
                        s.status == StepStatus::Done
                            || (s.status == StepStatus::Skipped && step.skippable)
                    })
                    .map(|s| StepProgress {
                        covered_by: Some(c.workflow.clone()),
                        ..s.clone()
                    })
            });
        if let Some(cover) = cover {
            *status = cover;
        }
    }
    own
}

/// The nearest of `workflows` that could cover `step` of `effective` ([`covered`]), whatever its own track holds: it
/// resolves, holds `effective` in its chain and inherits the step unchanged, and no workflow hands to the step.
pub fn could_cover<'d, 'k>(
    defs: &'d Definitions,
    effective: &Effective,
    step: &str,
    workflows: impl IntoIterator<Item = &'k str>,
) -> Option<&'d str> {
    if defs.receives_handoff(&effective.workflow, step) {
        return None;
    }
    descendants(defs, effective, workflows)
        .into_iter()
        .find(|c| inherits(effective, c, step))
        .map(|c| c.workflow.as_str())
}

/// Whether `workflow`'s own track holds a `done`, `skip` or `verify` event of `step` among `events`.
pub fn touched(events: &[WorkflowEvent], workflow: &str, step: &str) -> bool {
    events.iter().any(|e| {
        matches!(
            e.event,
            WorkflowEventKind::Done | WorkflowEventKind::Skip | WorkflowEventKind::Verify
        ) && e.workflow.as_deref() == Some(workflow)
            && e.step.as_deref() == Some(step)
    })
}

/// The workflows among `keys` that resolve and hold `effective` in their chain, `effective` itself excluded, nearest
/// first: by distance along the chain, then by key.
fn descendants<'d, 'k>(
    defs: &'d Definitions,
    effective: &Effective,
    keys: impl IntoIterator<Item = &'k str>,
) -> Vec<&'d Effective> {
    let mut found: Vec<(usize, &Effective)> = keys
        .into_iter()
        .filter(|key| *key != effective.workflow)
        .filter_map(|key| defs.resolve(key).ok())
        .filter_map(|c| {
            c.chain
                .iter()
                .position(|key| *key == effective.workflow)
                .map(|at| (c.chain.len() - at, c))
        })
        .collect();
    found.sort_by(|a, b| (a.0, &a.1.workflow).cmp(&(b.0, &b.1.workflow)));
    found.dedup_by(|a, b| a.1.workflow == b.1.workflow);
    found.into_iter().map(|(_, c)| c).collect()
}

/// Whether `descendant` inherits `step` of `effective` unchanged: its effective step was last defined by `effective` or
/// an ancestor of it. An override, a removal or a re-added step at any level below `effective` breaks it.
fn inherits(effective: &Effective, descendant: &Effective, step: &str) -> bool {
    descendant
        .step(step)
        .is_some_and(|s| effective.chain.contains(&s.defined_in))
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
                    track.verified_roles.clear();
                    track.reopened_from = Some(event);
                }
            }
        }
    }
}
