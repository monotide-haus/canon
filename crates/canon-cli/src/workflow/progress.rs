//! A change's progress through a workflow, computed from its `workflow_event` records (0.58, F4): no other state is kept.
//!
//! Order (0.63.1): `seq` is a logical clock, one past the highest its writer saw, so two clones may give two events of a
//! change one number. Every clone reads them alike: by `seq`; inside one `seq` what verifies, or settles a step no lower
//! `seq` left settled, comes before what settles a settled step anew; there a verification comes before a `skip` and a
//! `skip` before a `done`; then the time written and the id. A `verify` that names the `done` it read counts for that
//! `done` alone.
//!
//! A step is **done** when its latest settling event is `done` and, for a step with `verify`, a passing `verify`
//! follows that `done`; **skipped** when it is `skip`; **not selected** when the change's scale level does not select it
//! (and nothing settled it); otherwise **pending**, or **reopened** when an event it had was undone. A step left open so
//! is **not needed** while its `notNeededWhen` condition holds ([`leave_out`]). Done, skipped, not-selected and
//! not-needed steps satisfy `requires`.
//!
//! Reopening: a `done` or `skip` of a step that was already settled (a revise loop back to it) reopens every step
//! reachable from it along `next` that was settled after its previous settling event; a failing `verify` reopens the
//! step and, the same way, every step reachable from it settled after the `done` it failed. A reopened step stays
//! pending until a new event settles it.
//!
//! Coverage (0.61): each workflow's events are replayed on its own track, and [`covered`] lets a workflow that extends
//! another settle, on its own track, the parent's steps it inherits unchanged (see there). Tracks are never merged.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::files::workflow::{
    RetroactivePolicy, ScaleFile, ScaleLevel, StepSelection, StepSelector, VerifyMode,
};
use canon_model::{ChangeId, VerifyVerdict, WorkflowEvent, WorkflowEventId, WorkflowEventKind};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Definitions, Effective, Step};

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
    /// Its `notNeededWhen` condition holds, or a step that names it in one was recorded done: satisfies `requires`,
    /// never counted as done.
    NotNeeded,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            StepStatus::Done => "done",
            StepStatus::Skipped => "skipped",
            StepStatus::NotSelected => "not selected",
            StepStatus::NotNeeded => "not needed",
            StepStatus::Pending => "pending",
            StepStatus::AwaitingVerification => "awaiting verification",
            StepStatus::Reopened => "reopened",
        }
    }

    /// Whether the step satisfies a `requires` that names it.
    pub fn satisfies(self) -> bool {
        matches!(
            self,
            StepStatus::Done
                | StepStatus::Skipped
                | StepStatus::NotSelected
                | StepStatus::NotNeeded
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
    /// Of a step not needed: the `done` that decided it. That is the one of the step its condition names, or, for the
    /// step so named, the first one of a step it was to replace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<String>,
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

/// The step whose predecessors are asked about when it is taken up: by a `workflows done` of it, and by a hand-over into
/// the work stage of the same name.
pub const BUILD_STEP: &str = "build";

/// What is said of [`BUILD_STEP`] taken up while steps that lead to it are unfinished: those that name it in `next` and do
/// not require it. One that does, directly or through others, points back from after it: a revise loop. `None` when none is.
pub fn build_early(
    change: &ChangeId,
    effective: &Effective,
    progress: &WorkflowProgress,
) -> Option<String> {
    let open: Vec<&str> = effective
        .steps
        .iter()
        .filter(|step| step.next.iter().any(|next| next == BUILD_STEP))
        .filter(|step| !requires_step(effective, step, BUILD_STEP))
        .filter(|step| {
            progress
                .status(&step.id)
                .is_some_and(|found| !found.status.satisfies())
        })
        .map(|step| step.id.as_str())
        .collect();
    (!open.is_empty()).then(|| {
        format!(
            "change `{}` takes up `{BUILD_STEP}` of `{}` with unfinished steps that lead to it: `{}`",
            change.as_str(),
            effective.workflow,
            open.join("`, `")
        )
    })
}

/// Whether `step` of `effective` requires `other`, directly or through the steps it requires.
fn requires_step(effective: &Effective, step: &Step, other: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<&str> = step.requires.iter().map(String::as_str).collect();
    while let Some(id) = todo.pop() {
        if id == other {
            return true;
        }
        if seen.insert(id)
            && let Some(step) = effective.step(id)
        {
            todo.extend(step.requires.iter().map(String::as_str));
        }
    }
    false
}

#[derive(Debug, Clone, Default)]
struct Track<'e> {
    /// The `done` or `skip` that settles the step now.
    settled: Option<&'e WorkflowEvent>,
    /// The latest passing `verify` of the current `done`.
    verified: Option<&'e WorkflowEvent>,
    /// Per-role passing verifications of the current `done`, by workflow role.
    verified_roles: BTreeMap<&'e str, &'e WorkflowEvent>,
    /// Every passing verification of the current `done`, a superseded one included.
    passed: Vec<&'e WorkflowEvent>,
    reopened_from: Option<&'e WorkflowEvent>,
}

impl<'e> Track<'e> {
    /// The `done` that settles the step now; `None` while nothing or a `skip` does.
    fn done(&self) -> Option<&'e WorkflowEvent> {
        self.settled
            .filter(|event| event.event == WorkflowEventKind::Done)
    }

    fn unsettle(&mut self, from: Option<&'e WorkflowEvent>) {
        self.settled = None;
        self.verified = None;
        self.verified_roles.clear();
        self.passed.clear();
        self.reopened_from = from;
    }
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

/// The one order of a change's events: by `seq`, then the time written, then the id.
pub fn order(event: &WorkflowEvent) -> (u32, DateTime<Utc>, WorkflowEventId) {
    (event.seq, event.envelope.at, event.event_id)
}

/// The level of the change's latest `judge` in `scale`, when there is one.
pub fn judged_level<'a>(events: &[WorkflowEvent], scale: &'a ScaleFile) -> Option<&'a ScaleLevel> {
    let judge = latest_judge(events, Some(scale))?;
    let level = judge.level.as_deref()?;
    scale.levels.iter().find(|l| l.id == level)
}

/// The change's latest `judge` event: of two with one `seq`, the one of the heavier level (`scale` lists them from
/// lightest to heaviest), then the later one.
pub fn latest_judge<'e>(
    events: &'e [WorkflowEvent],
    scale: Option<&ScaleFile>,
) -> Option<&'e WorkflowEvent> {
    let weight = |event: &WorkflowEvent| {
        scale.and_then(|scale| {
            scale
                .levels
                .iter()
                .position(|level| Some(&level.id) == event.level.as_ref())
        })
    };
    events
        .iter()
        .filter(|e| e.event == WorkflowEventKind::Judge)
        .max_by_key(|e| (e.seq, weight(e), order(e)))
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
        if well_formed_retirement(event)
            && found.get(old).is_none_or(|held| order(held) < order(event))
        {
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

/// The change's closed legacy workflows (`canon workflows close`): each closed version with the latest `close` event
/// naming it. An event without a `<id>@<version>` workflow or without a rationale closes nothing.
pub fn closures(events: &[WorkflowEvent]) -> BTreeMap<&str, &WorkflowEvent> {
    let mut found: BTreeMap<&str, &WorkflowEvent> = BTreeMap::new();
    for event in events {
        if event.event != WorkflowEventKind::Close {
            continue;
        }
        let Some(wf) = event.workflow.as_deref() else {
            continue;
        };
        if well_formed_close(event) && found.get(wf).is_none_or(|held| order(held) < order(event)) {
            found.insert(wf, event);
        }
    }
    found
}

/// Whether a `close` event names a workflow version (`<id>@<version>`) and says why.
pub fn well_formed_close(event: &WorkflowEvent) -> bool {
    event.workflow.as_deref().is_some_and(|wf| {
        wf.split_once('@')
            .is_some_and(|(id, ver)| !id.is_empty() && !ver.is_empty())
    }) && event
        .rationale
        .as_deref()
        .is_some_and(|why| !why.trim().is_empty())
}

/// Where `event` is read among those of its `seq`, `tracks` being where the lower numbers left the steps.
fn rank(tracks: &BTreeMap<&str, Track<'_>>, event: &WorkflowEvent) -> (bool, u8) {
    let kind = match event.event {
        WorkflowEventKind::Skip => 1,
        WorkflowEventKind::Done => 2,
        WorkflowEventKind::Verify
        | WorkflowEventKind::Judge
        | WorkflowEventKind::Retire
        | WorkflowEventKind::Close => 0,
    };
    let step = event.step.as_deref().unwrap_or_default();
    let anew = kind > 0
        && tracks
            .get(step)
            .is_some_and(|track| track.settled.is_some());
    (anew, kind)
}

/// Replay `events` over `effective` and return the final per-step tracks.
fn replay_tracks<'e>(
    effective: &'e Effective,
    events: &'e [WorkflowEvent],
) -> BTreeMap<&'e str, Track<'e>> {
    let mut tracks: BTreeMap<&str, Track<'_>> = effective
        .steps
        .iter()
        .map(|s| (s.id.as_str(), Track::default()))
        .collect();
    let mut ordered: Vec<&WorkflowEvent> = events
        .iter()
        .filter(|e| e.workflow.as_deref() == Some(effective.workflow.as_str()))
        .collect();
    ordered.sort_by_key(|e| order(e));
    for group in ordered.chunk_by_mut(|one, other| one.seq == other.seq) {
        // every rank is taken from the tracks as the lower numbers left them, before any event of this one applies
        if group.len() > 1 {
            group.sort_by_cached_key(|event| rank(&tracks, event));
        }
        for &event in group.iter() {
            apply(effective, &mut tracks, event);
        }
    }
    tracks
}

fn apply<'e>(
    effective: &Effective,
    tracks: &mut BTreeMap<&'e str, Track<'e>>,
    event: &'e WorkflowEvent,
) {
    let Some(step) = event.step.as_deref() else {
        return;
    };
    let Some(current) = tracks.get(step) else {
        return;
    };
    match event.event {
        WorkflowEventKind::Done | WorkflowEventKind::Skip => {
            if let Some(previous) = current.settled {
                reopen_after(effective, tracks, step, previous.seq);
            }
            if let Some(track) = tracks.get_mut(step) {
                track.unsettle(None);
                track.settled = Some(event);
            }
        }
        WorkflowEventKind::Verify => {
            let Some(done) = current.done() else {
                return;
            };
            if event.verifies.is_some_and(|read| read != done.event_id) {
                return;
            }
            match event.verdict {
                Some(VerifyVerdict::Pass) => {
                    if let Some(track) = tracks.get_mut(step) {
                        track.verified = Some(event);
                        track.passed.push(event);
                        if let Some(role) = event.workflow_role.as_deref().filter(|r| !r.is_empty())
                        {
                            track.verified_roles.insert(role, event);
                        }
                    }
                }
                Some(VerifyVerdict::Fail) | None => {
                    reopen_after(effective, tracks, step, done.seq);
                    if let Some(track) = tracks.get_mut(step) {
                        track.unsettle(Some(done));
                    }
                }
            }
        }
        WorkflowEventKind::Judge | WorkflowEventKind::Retire | WorkflowEventKind::Close => {}
    }
}

/// Whether a verification failed the round of the `done` whose event id is `done`: a fail that names it, or, naming
/// none, a fail of the same step with a higher `seq`. A step reopened because an earlier step's round failed has none.
pub fn round_failed(events: &[WorkflowEvent], done: &str) -> bool {
    let Some(done) = events.iter().find(|e| e.event_id.to_string() == done) else {
        return false;
    };
    events.iter().any(|verify| {
        verify.event == WorkflowEventKind::Verify
            && verify.verdict != Some(VerifyVerdict::Pass)
            && verify
                .verifies
                .map_or(verify.seq > done.seq, |read| read == done.event_id)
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
        .map_or_default(|track| {
            track
                .verified_roles
                .into_iter()
                .map(|(role, event)| {
                    let session = event.envelope.actor.session_id.as_ref();
                    let held = (event.event_id.to_string(), session.map(ToString::to_string));
                    (role.to_string(), held)
                })
                .collect()
        })
}

/// What settles one step now on its workflow's own track.
#[derive(Debug)]
pub struct Settling<'e> {
    pub step: &'e Step,
    /// The `done` or `skip`.
    pub event: &'e WorkflowEvent,
    /// A `done`'s current passes, in the order read: the latest one or, under `verify.mode: all`, the latest of each
    /// listed role.
    pub passes: Vec<&'e WorkflowEvent>,
    /// Every passing verification of the `done`, superseded ones included, in the order read: who verified is judged on
    /// all of them.
    pub every_pass: Vec<&'e WorkflowEvent>,
}

/// The events of `effective`'s own track that settle its steps now, in step order: what progress shows, and what the
/// gate and the role rules judge.
pub fn settling<'e>(effective: &'e Effective, events: &'e [WorkflowEvent]) -> Vec<Settling<'e>> {
    let mut tracks = replay_tracks(effective, events);
    effective
        .steps
        .iter()
        .filter_map(|step| {
            let track = tracks.remove(step.id.as_str())?;
            let event = track.settled?;
            let mut passes: Vec<&WorkflowEvent> = if step.verify_mode() == VerifyMode::All {
                let listed = step.verify_roles();
                track
                    .verified_roles
                    .into_iter()
                    .filter(|(role, _)| listed.iter().any(|name| name == role))
                    .map(|(_, event)| event)
                    .collect()
            } else {
                track.verified.into_iter().collect()
            };
            passes.sort_by_key(|e| order(e));
            Some(Settling {
                step,
                event,
                passes,
                every_pass: track.passed,
            })
        })
        .collect()
}

/// The `done`s of [`settling`] and their passes, in the order of `events`.
pub fn counted<'e>(effective: &Effective, events: &'e [WorkflowEvent]) -> Vec<&'e WorkflowEvent> {
    let ids: BTreeSet<WorkflowEventId> = settling(effective, events)
        .into_iter()
        .filter(|settled| settled.event.event == WorkflowEventKind::Done)
        .flat_map(|settled| std::iter::once(settled.event).chain(settled.passes))
        .map(|event| event.event_id)
        .collect();
    events
        .iter()
        .filter(|event| ids.contains(&event.event_id))
        .collect()
}

/// Whether `event` is a `done` or `skip` of `effective`'s own track.
fn settles(effective: &Effective, event: &WorkflowEvent) -> bool {
    matches!(
        event.event,
        WorkflowEventKind::Done | WorkflowEventKind::Skip
    ) && event.workflow.as_deref() == Some(effective.workflow.as_str())
}

/// The `done`s and `skip`s that share the `seq` of the one of their step that settles it now, and so were written
/// without seeing it: `(the one that counts, the other)`.
pub fn replaced<'e>(
    effective: &'e Effective,
    events: &'e [WorkflowEvent],
) -> Vec<(&'e WorkflowEvent, &'e WorkflowEvent)> {
    settling(effective, events)
        .into_iter()
        .flat_map(|settled| {
            let counted = settled.event;
            events
                .iter()
                .filter(move |other| {
                    settles(effective, other)
                        && other.seq == counted.seq
                        && other.step == counted.step
                        && other.event_id != counted.event_id
                })
                .map(move |other| (counted, other))
        })
        .collect()
}

/// Two steps of which one is reached from the other along `next`, both settled anew at one `seq` and neither since:
/// which was read first is decided by the time written. `(the earlier step's event, the later step's)`.
pub fn redone_beside<'e>(
    effective: &Effective,
    events: &'e [WorkflowEvent],
) -> Vec<(&'e WorkflowEvent, &'e WorkflowEvent)> {
    // each step's latest `done` or `skip`, and the `seq` of its first one
    let mut steps: BTreeMap<&str, (u32, &WorkflowEvent)> = BTreeMap::new();
    for event in events.iter().filter(|e| settles(effective, e)) {
        let Some(step) = event.step.as_deref() else {
            continue;
        };
        let (first, latest) = steps.entry(step).or_insert((event.seq, event));
        *first = (*first).min(event.seq);
        if order(latest) < order(event) {
            *latest = event;
        }
    }
    // in step order, each with whether it settled its step anew
    let latest: Vec<(&str, &WorkflowEvent)> = effective
        .steps
        .iter()
        .filter_map(|step| {
            let (first, latest) = steps.get(step.id.as_str())?;
            (*first < latest.seq).then_some((step.id.as_str(), *latest))
        })
        .collect();
    let mut out = Vec::new();
    for (at, (step, event)) in latest.iter().enumerate() {
        for (later_step, later) in &latest[at + 1..] {
            if event.seq != later.seq {
                continue;
            }
            if effective.reachable_from(step).contains(*later_step) {
                out.push((*event, *later));
            } else if effective.reachable_from(later_step).contains(*step) {
                out.push((*later, *event));
            }
        }
    }
    out
}

/// The verifications, not older than the `done` that settles their step now, that name another `done`, for the steps
/// awaiting verification: `(that verification, the done that counts)`.
pub fn set_aside<'e>(
    repo: &Path,
    effective: &'e Effective,
    events: &'e [WorkflowEvent],
) -> Vec<(&'e WorkflowEvent, &'e WorkflowEvent)> {
    let awaiting: BTreeSet<String> = progress(repo, effective, events, &selected(effective, None))
        .steps
        .into_iter()
        .filter(|step| step.status == StepStatus::AwaitingVerification)
        .filter_map(|step| step.event)
        .collect();
    settling(effective, events)
        .into_iter()
        .filter(|settled| awaiting.contains(&settled.event.event_id.to_string()))
        .flat_map(|settled| {
            let done = settled.event;
            events
                .iter()
                .filter(move |verify| {
                    verify.event == WorkflowEventKind::Verify
                        && verify.seq >= done.seq
                        && verify.workflow == done.workflow
                        && verify.step == done.step
                        && verify.verifies.is_some_and(|read| read != done.event_id)
                })
                .map(move |verify| (verify, done))
        })
        .collect()
}

/// The steps a new `done` of `step` reopens, in step order; none while nothing settles `step`.
pub fn reopened_by_done(
    effective: &Effective,
    events: &[WorkflowEvent],
    step: &str,
) -> Vec<String> {
    let mut tracks = replay_tracks(effective, events);
    let Some(previous) = tracks.get(step).and_then(|track| track.settled) else {
        return Vec::new();
    };
    let settled = |tracks: &BTreeMap<&str, Track<'_>>, id: &str| {
        tracks.get(id).is_some_and(|track| track.settled.is_some())
    };
    let before: Vec<String> = effective
        .steps
        .iter()
        .filter(|s| settled(&tracks, &s.id))
        .map(|s| s.id.clone())
        .collect();
    reopen_after(effective, &mut tracks, step, previous.seq);
    before
        .into_iter()
        .filter(|id| !settled(&tracks, id))
        .collect()
}

/// The progress of one change through `effective`, from `events` (the change's events, any order), with the steps
/// `selection` selects. `repo` holds the receipts a condition reads.
pub fn progress(
    repo: &Path,
    effective: &Effective,
    events: &[WorkflowEvent],
    selection: &BTreeSet<String>,
) -> WorkflowProgress {
    let mut tracks = replay_tracks(effective, events);
    let mut steps: Vec<StepProgress> = effective
        .steps
        .iter()
        .map(|step| {
            let track = tracks.remove(step.id.as_str()).unwrap_or_default();
            let id = |event: &WorkflowEvent| event.event_id.to_string();
            let mut verified_roles = BTreeMap::new();
            let mut pending_roles = Vec::new();
            let (status, event) = match track.settled {
                Some(done) if done.event == WorkflowEventKind::Done => {
                    let verified = match step.verify.as_ref().map(|verify| verify.mode) {
                        None => {
                            !(done.retroactive
                                && step.retroactive == RetroactivePolicy::RequireApproval)
                                || track.verified.is_some()
                        }
                        Some(VerifyMode::Any) => track.verified.is_some(),
                        Some(VerifyMode::All) => {
                            let mut seen = BTreeSet::new();
                            for role in step.verify_roles() {
                                if !seen.insert(role.clone()) {
                                    continue;
                                }
                                if let Some(pass) = track.verified_roles.get(role.as_str()) {
                                    verified_roles.insert(role, id(pass));
                                } else {
                                    pending_roles.push(role);
                                }
                            }
                            pending_roles.is_empty() && !verified_roles.is_empty()
                        }
                    };
                    let status = if verified {
                        StepStatus::Done
                    } else {
                        StepStatus::AwaitingVerification
                    };
                    (status, Some(id(done)))
                }
                Some(skip) => (StepStatus::Skipped, Some(id(skip))),
                None if !selection.contains(&step.id) => (StepStatus::NotSelected, None),
                None => match track.reopened_from {
                    Some(undone) => (StepStatus::Reopened, Some(id(undone))),
                    None => (StepStatus::Pending, None),
                },
            };
            StepProgress {
                step: step.id.clone(),
                status,
                event,
                verified_by: track
                    .verified
                    .filter(|_| status == StepStatus::Done)
                    .map(id),
                verified_roles,
                pending_roles,
                covered_by: None,
                decided_by: None,
            }
        })
        .collect();
    leave_out(repo, effective, events, &mut steps);
    WorkflowProgress {
        workflow: effective.workflow.clone(),
        steps,
    }
}

/// The first `done` recorded of a step that `named` replaces (`notNeededWhen: {step: named}`). From then on `named`
/// replaces nothing, and is not needed itself.
pub fn first_replaced<'e>(
    effective: &Effective,
    events: &'e [WorkflowEvent],
    named: &str,
) -> Option<&'e WorkflowEvent> {
    events
        .iter()
        .filter(|event| {
            event.event == WorkflowEventKind::Done
                && event.workflow.as_deref() == Some(effective.workflow.as_str())
                && event
                    .step
                    .as_deref()
                    .and_then(|id| effective.step(id))
                    .and_then(|step| step.not_needed_when.as_ref())
                    .is_some_and(|when| when.key.is_none() && when.step == named)
        })
        .min_by_key(|event| order(event))
}

/// Why a receipt condition on the done step `named` does not hold.
#[derive(Debug)]
pub enum Unmet<'e> {
    /// The step recorded no artifact.
    NoReceipt,
    /// The event whose artifact does not hold the value under the key.
    Receipt(&'e WorkflowEvent),
}

/// `None` when every receipt of the done step `named` holds `equals` under `key`: the artifacts of its `done` and of
/// the verifications that count, each as it was recorded.
pub fn unmet<'e>(
    repo: &Path,
    events: &'e [WorkflowEvent],
    named: &StepProgress,
    key: &str,
    equals: &str,
) -> Option<Unmet<'e>> {
    let passes: Vec<&String> = if named.verified_roles.is_empty() {
        named.verified_by.iter().collect()
    } else {
        named.verified_roles.values().collect()
    };
    let mut receipts = named
        .event
        .iter()
        .chain(passes)
        .filter_map(|id| events.iter().find(|e| e.event_id.to_string() == *id))
        .filter(|event| event.evidence_digest.is_some())
        .peekable();
    if receipts.peek().is_none() {
        return Some(Unmet::NoReceipt);
    }
    receipts
        .find(|event| !super::artifact::holds(repo, event, key, equals))
        .map(Unmet::Receipt)
}

/// Apply `notNeededWhen` to the replayed `steps` of `effective`. Only a step nothing has settled is left out, or one
/// that is not skippable and holds a `skip`; such a `skip` settles nothing while the step is needed.
fn leave_out(
    repo: &Path,
    effective: &Effective,
    events: &[WorkflowEvent],
    steps: &mut [StepProgress],
) {
    if effective.steps.iter().all(|s| s.not_needed_when.is_none()) {
        return;
    }
    // Each step's decider, read before any step changes.
    let decided: Vec<Option<String>> = effective
        .steps
        .iter()
        .map(|step| {
            let Some(when) = &step.not_needed_when else {
                return first_replaced(effective, events, &step.id)
                    .map(|done| done.event_id.to_string());
            };
            let named = steps
                .iter()
                .find(|s| s.step == when.step && s.status == StepStatus::Done)?;
            let holds = match (&when.key, &when.equals) {
                (Some(key), Some(equals)) => unmet(repo, events, named, key, equals).is_none(),
                _ => first_replaced(effective, events, &when.step).is_none(),
            };
            named.event.clone().filter(|_| holds)
        })
        .collect();
    for ((step, status), decided_by) in effective.steps.iter().zip(steps.iter_mut()).zip(decided) {
        let refused_skip = status.status == StepStatus::Skipped && !step.skippable;
        if !(refused_skip || matches!(status.status, StepStatus::Pending | StepStatus::Reopened)) {
            continue;
        }
        if decided_by.is_some() {
            status.status = StepStatus::NotNeeded;
            status.event = None;
            status.decided_by = decided_by;
        } else if refused_skip && step.not_needed_when.is_some() {
            status.status = StepStatus::Pending;
            status.event = None;
        }
    }
}

/// The progress of one change through `effective`, coverage applied: [`progress`] on `effective`'s own track, then a
/// step that track has not touched ([`touched`]) and that is not satisfied takes the settled status of the nearest
/// workflow with events in `events` that resolves, holds `effective` in its chain and inherits the step unchanged: `done`
/// with its verifications passed, `skipped` when the step is skippable in `effective`, or `not needed` unless this track
/// has already taken the path it would leave out. A step any workflow hands to is never covered. `level` selects the
/// steps of a covering workflow, `selection` those of `effective`.
pub fn covered(
    repo: &Path,
    defs: &Definitions,
    effective: &Effective,
    events: &[WorkflowEvent],
    level: Option<&ScaleLevel>,
    selection: &BTreeSet<String>,
) -> WorkflowProgress {
    let mut own = progress(repo, effective, events, selection);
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
        .map(|c| (c, progress(repo, c, events, &selected(c, level))))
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
                            || (s.status == StepStatus::NotNeeded
                                && step.not_needed_when.as_ref().is_none_or(|when| {
                                    first_replaced(effective, events, &when.step).is_none()
                                }))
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
    tracks: &mut BTreeMap<&str, Track<'_>>,
    from: &str,
    after: u32,
) {
    for id in effective.reachable_from(from) {
        if id == from {
            continue;
        }
        if let Some(track) = tracks.get_mut(id.as_str())
            && let Some(event) = track.settled.filter(|event| event.seq > after)
        {
            track.unsettle(Some(event));
        }
    }
}
