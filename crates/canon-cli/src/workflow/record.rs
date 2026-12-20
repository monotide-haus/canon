//! The checks every command that names a workflow and step runs before it writes anything (0.58, F3-F6, F8):
//! `canon workflows done|skip|judge|verify` for the event it writes, and the tagged commands (`evidence add` and its
//! batch and `add-all`, `reviews brief|scenario|change`, `findings create|close`) for their `--workflow`/`--step` tag.
//!
//! In order: required mode (`WORKFLOW_REQUIRED`), the version and step (`WORKFLOW_UNKNOWN`, `WORKFLOW_UNLOCKED`,
//! `WORKFLOW_CHANGED`, `WORKFLOW_STEP_UNKNOWN`), the scale judgement required mode asks for (`WORKFLOW_SCALE_REQUIRED`),
//! then the order in each change the record belongs to (`WORKFLOW_STEP_OUT_OF_ORDER`). A tag never settles a step: it
//! is checked like an event and stored on its record, and the change's progress is computed from events alone.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use canon_model::files::workflow::ScaleLevel;
use canon_model::{ChangeId, RecordKind, WorkflowEvent, WorkflowEventKind};
use canon_store::tier::TierQuery;

use super::define::{Definitions, Effective, Step};
use super::progress::{self, WorkflowProgress};
use crate::cli_error::CliError;

/// A workflow and step as a tagged command received them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tag {
    pub workflow: Option<String>,
    pub step: Option<String>,
}

/// What the checks read: the definitions and every `workflow_event` of the repository.
#[derive(Debug)]
pub struct Context {
    pub repo: PathBuf,
    pub defs: Definitions,
    pub events: Vec<WorkflowEvent>,
}

impl Context {
    /// The definitions and events of the repository at `repo`.
    pub fn load(repo: &Path) -> Result<Self, CliError> {
        let defs = Definitions::load(repo)?;
        let events = read_events(repo)?;
        Ok(Self {
            repo: repo.to_path_buf(),
            defs,
            events,
        })
    }

    /// The events of `change`, in `seq` order.
    pub fn change_events(&self, change: &ChangeId) -> Vec<WorkflowEvent> {
        let mut events: Vec<WorkflowEvent> = self
            .events
            .iter()
            .filter(|e| e.change_id == *change)
            .cloned()
            .collect();
        events.sort_by_key(|e| e.seq);
        events
    }

    /// The `seq` the next event of `change` takes: one past its highest.
    pub fn next_seq(&self, change: &ChangeId) -> u32 {
        self.events
            .iter()
            .filter(|e| e.change_id == *change)
            .map(|e| e.seq)
            .max()
            .unwrap_or(0)
            + 1
    }

    /// The scale level the change was last judged at, when the repository has a scale file and the change a judgement.
    pub fn level(&self, change: &ChangeId) -> Result<Option<ScaleLevel>, CliError> {
        let Some((_, scale)) = self.defs.resolve_scale()? else {
            return Ok(None);
        };
        let events = self.change_events(change);
        Ok(progress::judged_level(&events, scale).cloned())
    }

    /// `change`'s progress through `effective`, steps a descendant workflow covers included ([`progress::covered`]):
    /// what `canon workflows status`, the gate, the ship guard and the order checks read.
    pub fn progress(
        &self,
        change: &ChangeId,
        effective: &Effective,
    ) -> Result<WorkflowProgress, CliError> {
        let level = self.level(change)?;
        let selection = progress::selected(effective, level.as_ref());
        Ok(progress::covered(
            &self.defs,
            effective,
            &self.change_events(change),
            level.as_ref(),
            &selection,
        ))
    }

    /// `change`'s progress through `effective` on its own track alone, no coverage: what `canon workflows verify`
    /// reads, since a verification answers the workflow's own `done`.
    pub fn own_progress(
        &self,
        change: &ChangeId,
        effective: &Effective,
    ) -> Result<WorkflowProgress, CliError> {
        let level = self.level(change)?;
        let selection = progress::selected(effective, level.as_ref());
        Ok(progress::progress(
            effective,
            &self.change_events(change),
            &selection,
        ))
    }

    /// Whether `step` of `effective` is selected for `change` by its scale level.
    pub fn is_selected(
        &self,
        change: &ChangeId,
        effective: &Effective,
        step: &str,
    ) -> Result<bool, CliError> {
        let level = self.level(change)?;
        Ok(progress::selected(effective, level.as_ref()).contains(step))
    }

    /// `WORKFLOW_SCALE_REQUIRED`: under required mode with a scale file, a change's event or tag before its first
    /// judgement.
    pub fn check_judged(&self, change: &ChangeId) -> Result<(), CliError> {
        if !self.defs.config.required || self.defs.config.scale.is_none() {
            return Ok(());
        }
        if progress::latest_judge(&self.change_events(change)).is_some() {
            return Ok(());
        }
        Err(crate::cli_error::refused("WORKFLOW_SCALE_REQUIRED", format!("change `{}` has no scale judgement yet, and canon.yaml sets `workflows.required: true` with a scale file", change.as_str())).hint(atip::Hint::text(format!("judge the change first: `canon workflows judge {} --level <id> --answer <criterion>=<value>` once per criterion", change.as_str()))))
    }

    /// `WORKFLOW_STEP_OUT_OF_ORDER` when a step `step` requires is pending in `change`.
    pub fn check_order(
        &self,
        change: &ChangeId,
        effective: &Effective,
        step: &Step,
    ) -> Result<(), CliError> {
        let progress = self.progress(change, effective)?;
        let pending: Vec<String> = step
            .requires
            .iter()
            .filter(|id| {
                progress
                    .status(id)
                    .is_none_or(|status| !status.status.satisfies())
            })
            .cloned()
            .collect();
        if let Some(first) = pending.first() {
            let status = progress
                .status(first)
                .map_or("pending", |s| s.status.as_str());
            return Err(super::define::refusal("WORKFLOW_STEP_CONFLICT", "WORKFLOW_STEP_OUT_OF_ORDER", format!("step `{}` of `{}` requires `{first}`, which is {status} in change `{}`{}", step.id, effective.workflow, change.as_str(), if pending.len() > 1 { format!(" (also pending: {})", pending[1..].join(", ")) } else { String::new() })).field("/step").hint(atip::Hint::text(format!("settle `{first}` first: `canon workflows done {} --workflow {} --step {first}` (or `canon workflows skip` for a skippable step)", change.as_str(), effective.workflow))));
        }
        Ok(())
    }

    /// The checks of a tag (module doc) in each change of `changes`; the tag to store, `None` for none.
    pub fn check_tag(
        &self,
        tag: &Tag,
        changes: &[ChangeId],
    ) -> Result<Option<(String, String)>, CliError> {
        let (workflow, step) =
            match (&tag.workflow, &tag.step) {
                (None, None) => {
                    if self.defs.config.required {
                        return Err(required());
                    }
                    return Ok(None);
                }
                (Some(workflow), Some(step)) => (workflow, step),
                (None, Some(_)) => return Err(super::define::refusal(
                    "WORKFLOW_NOT_FOUND",
                    "WORKFLOW_UNKNOWN",
                    "--step names a step of no workflow: give --workflow <id>@<version> with it",
                )
                .field("/workflow")
                .hint(atip::Hint::text("pass --workflow and --step together"))),
                (Some(_), None) => {
                    return Err(super::define::refusal(
                        "WORKFLOW_STEP_NOT_FOUND",
                        "WORKFLOW_STEP_UNKNOWN",
                        "--workflow needs --step: the step of the workflow the record was made in",
                    )
                    .field("/step")
                    .hint(atip::Hint::text("pass --workflow and --step together")))
                }
            };
        let effective = self.defs.resolve(workflow)?;
        let found = Definitions::step(effective, step)?;
        for change in changes {
            self.check_judged(change)?;
            self.check_order(change, effective, found)?;
        }
        Ok(Some((workflow.clone(), step.clone())))
    }
}

/// `WORKFLOW_REQUIRED`.
pub fn required() -> CliError {
    crate::cli_error::refused("WORKFLOW_REQUIRED", "canon.yaml sets `workflows.required: true`, so the record must name --workflow <id>@<version> and --step <step-id>").field("/workflow").hint(atip::Hint::text("pass --workflow and --step (`canon workflows status <change>` shows the change's steps)"))
}

/// The checks of a tag for a command that writes a record: run only when the call gives a tag or the repository is in
/// required mode, so a repository without workflows reads nothing more than before.
pub fn check_tag(
    repo: &Path,
    tag: &Tag,
    changes: &[ChangeId],
) -> Result<Option<(String, String)>, CliError> {
    if tag.workflow.is_none() && tag.step.is_none() {
        let config = super::define::config(repo)?;
        if !config.required {
            return Ok(None);
        }
        return Err(required());
    }
    Context::load(repo)?.check_tag(tag, changes)
}

/// Every `workflow_event` record of the repository.
pub fn read_events(repo: &Path) -> Result<Vec<WorkflowEvent>, CliError> {
    let canon_yaml = repo.join("canon.yaml");
    let store = crate::stores::open_store_for_read(&canon_yaml)
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    let result = store
        .query(&TierQuery::kind(RecordKind::WorkflowEvent))
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    result
        .records
        .into_iter()
        .map(|raw| {
            serde_json::from_value::<WorkflowEvent>(raw.0).map_err(|e| {
                crate::read_cause::repo_error(format!(
                    "a stored workflow_event record is malformed: {e}"
                ))
                .hint(atip::Hint::text(
                    "fix or remove the record the message names, then run the command again",
                ))
            })
        })
        .collect()
}

/// The workflow versions every `workflow_event` and every tagged record of `events`/`tags` name, for the gate.
pub fn named_versions(
    events: &[WorkflowEvent],
    tags: impl IntoIterator<Item = String>,
) -> BTreeSet<String> {
    events
        .iter()
        .filter_map(|e| e.workflow.clone())
        .chain(tags)
        .collect()
}

/// The `judge` events among `events`, for the gate's scale lock check.
pub fn judged_scales(events: &[WorkflowEvent]) -> BTreeSet<String> {
    events
        .iter()
        .filter(|e| e.event == WorkflowEventKind::Judge)
        .filter_map(|e| e.scale.clone())
        .collect()
}
