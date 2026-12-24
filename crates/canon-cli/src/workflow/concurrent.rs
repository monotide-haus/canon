//! What writers who did not see each other recorded, where it matters (0.63.1): records of one `seq` of which one
//! replaces the other or may rest on it, and verifications that read a `done` that does not count, each with the call
//! that settles it. `canon workflows status` lists them and `canon gate check` says them as an advisory; neither fails.

use std::collections::BTreeSet;

use canon_model::files::workflow::VerifyMode;
use canon_model::{ChangeId, WorkflowEvent, WorkflowEventKind};

use super::define::Effective;
use super::progress;
use super::record::Context;
use crate::shell::quote;

/// Whether `events`, one change's, can hold anything [`notes`] says: a repeated `seq`, or a verification that names
/// its `done`. What a command asks before it reads the definitions.
pub fn possible<'e>(events: impl IntoIterator<Item = &'e WorkflowEvent>) -> bool {
    let mut seen = BTreeSet::new();
    events
        .into_iter()
        .any(|e| e.verifies.is_some() || !seen.insert((&e.change_id, e.seq)))
}

/// The notes on `change`, whose events `events` are.
pub fn notes(ctx: &Context<'_>, change: &ChangeId, events: &[WorkflowEvent]) -> Vec<String> {
    if !possible(events) {
        return Vec::new();
    }
    let mut out: Vec<String> = judgements(ctx, change, events).into_iter().collect();
    let workflows: BTreeSet<&str> = events
        .iter()
        .filter_map(|e| e.workflow.as_deref())
        .collect();
    for effective in workflows
        .into_iter()
        .filter_map(|workflow| ctx.defs.effective.get(workflow))
    {
        let note = Note {
            ctx,
            change,
            effective,
            events,
        };
        out.extend(
            progress::replaced(effective, events)
                .into_iter()
                .map(|(counted, other)| note.replaced(counted, other)),
        );
        out.extend(
            progress::redone_beside(effective, events)
                .into_iter()
                .map(|(earlier, later)| note.beside(earlier, later)),
        );
        out.extend(
            progress::set_aside(&ctx.repo, effective, events)
                .into_iter()
                .map(|(verify, done)| note.set_aside(verify, done)),
        );
    }
    out
}

/// Two judgements of one `seq`, one of which is the change's latest.
fn judgements(ctx: &Context<'_>, change: &ChangeId, events: &[WorkflowEvent]) -> Option<String> {
    let scale = ctx.defs.scale.as_ref().and_then(|s| s.def.as_ref());
    let counted = progress::latest_judge(events, scale)?;
    let other = events.iter().find(|e| {
        e.event == WorkflowEventKind::Judge
            && e.seq == counted.seq
            && e.event_id != counted.event_id
    })?;
    let answers: String = other
        .answers
        .iter()
        .map(|(criterion, answer)| format!(" --answer {}", quote(&format!("{criterion}={answer}"))))
        .collect();
    Some(format!(
        "two judgements of change `{}` carry seq {}: level `{}` of {} (event {}) counts, level `{}` of {} (event {}) does not; to have the other count, judge again: `canon workflows judge {}{answers} --actor <actor id> --session <session id>`",
        change.as_str(),
        counted.seq,
        counted.level.as_deref().unwrap_or_default(),
        counted.envelope.actor.agent_id,
        counted.event_id,
        other.level.as_deref().unwrap_or_default(),
        other.envelope.actor.agent_id,
        other.event_id,
        change.as_str(),
    ))
}

struct Note<'a, 'c> {
    ctx: &'a Context<'c>,
    change: &'a ChangeId,
    effective: &'a Effective,
    events: &'a [WorkflowEvent],
}

impl Note<'_, '_> {
    /// The call that records `event` again.
    fn again(&self, event: &WorkflowEvent) -> String {
        let from = event
            .from
            .as_ref()
            .and_then(|from| super::roles::current_handing(self.ctx, self.events, from));
        super::roles::command(
            &self.effective.rules,
            event,
            event.workflow_role.as_deref().unwrap_or_default(),
            from.as_deref(),
        )
    }

    fn replaced(&self, counted: &WorkflowEvent, other: &WorkflowEvent) -> String {
        format!(
            "step `{}` of `{}` in change `{}` was recorded twice as seq {}: the {} of {} (event {}) counts, the {} of {} (event {}) does not; to have the other count, record it again: `{}`",
            counted.step.as_deref().unwrap_or_default(),
            self.effective.workflow,
            self.change.as_str(),
            counted.seq,
            counted.event.as_str(),
            counted.envelope.actor.agent_id,
            counted.event_id,
            other.event.as_str(),
            other.envelope.actor.agent_id,
            other.event_id,
            self.again(other),
        )
    }

    fn beside(&self, earlier: &WorkflowEvent, later: &WorkflowEvent) -> String {
        let (first, second) = (
            earlier.step.as_deref().unwrap_or_default(),
            later.step.as_deref().unwrap_or_default(),
        );
        format!(
            "steps `{first}` and `{second}` of `{}` in change `{}` were both recorded anew as seq {} (events {} and {}) by writers who did not see each other, and the time written decides which was read first; if `{second}` was done without the new `{first}`, record it again: `{}`",
            self.effective.workflow,
            self.change.as_str(),
            later.seq,
            earlier.event_id,
            later.event_id,
            self.again(later),
        )
    }

    fn set_aside(&self, verify: &WorkflowEvent, done: &WorkflowEvent) -> String {
        let step = done.step.as_deref().unwrap_or_default();
        let spec = self.effective.step(step);
        let mut call = format!(
            "canon workflows verify {} --workflow {} --step {} --result <pass|fail>",
            self.change.as_str(),
            quote(&self.effective.workflow),
            quote(step),
        );
        if spec.is_some_and(|step| {
            step.verify
                .as_ref()
                .and_then(|verify| verify.evidence.as_ref())
                .is_some_and(|evidence| evidence.required)
        }) {
            call.push_str(" --evidence <evidence>");
        }
        // under `verify.mode: all` the same role verifies again; else the role the verification named
        let role = verify.workflow_role.as_deref().filter(|role| {
            spec.is_some_and(|step| {
                step.verify_mode() == VerifyMode::All
                    || step.verify_roles().iter().any(|listed| listed == role)
            })
        });
        if let Some(role) = role {
            call.push_str(&format!(" --workflow-role {}", quote(role)));
        }
        format!(
            "the verification of {} (event {}) read another `done` of step `{step}` of `{}` than the one that counts (event {} by {}), which waits for its own: `{call} --actor <actor id> --session <session id>`",
            verify.envelope.actor.agent_id,
            verify.event_id,
            self.effective.workflow,
            done.event_id,
            done.envelope.actor.agent_id,
        )
    }
}
