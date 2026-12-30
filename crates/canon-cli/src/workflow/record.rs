//! The checks every command that names a workflow and step runs before it writes anything (0.58, F3-F6, F8):
//! `canon workflows done|skip|judge|verify` for the event it writes, and the tagged commands (`evidence add` and its
//! batch and `add-all`, `reviews brief|scenario|change`, `findings create|close`) for their `--workflow`/`--step` tag.
//!
//! In order: required mode (`WORKFLOW_REQUIRED`), the version and step (`WORKFLOW_UNKNOWN`, `WORKFLOW_UNLOCKED`,
//! `WORKFLOW_CHANGED`, `WORKFLOW_STEP_UNKNOWN`), the scale judgement required mode asks for (`WORKFLOW_SCALE_REQUIRED`),
//! then the order in each change the record belongs to (`WORKFLOW_STEP_OUT_OF_ORDER`). A tag never settles a step: it
//! is checked like an event and stored on its record, and the change's progress is computed from events alone.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use canon_gate::lint::{At, RuleId};
use canon_model::files::canon_yaml::WorkflowTrigger;
use canon_model::files::workflow::ScaleLevel;
use canon_model::{
    ChangeId, ChangeState, ProjectId, RawRecord, RecordKind, Review, ScenarioId, WorkflowEvent,
    WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::snapshot::Snapshot;
use serde::Deserialize as _;

use super::define::{Config, Definitions, Effective, Step};
use super::progress::{self, WorkflowProgress};
use crate::advisory::Tolerance;
use crate::brief_check::FlowChangesIndex;
use crate::cli_error::CliError;
use crate::delegation::ApprovedWorkflow;

/// A workflow and step as a tagged command received them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tag {
    pub workflow: Option<String>,
    pub step: Option<String>,
}

/// A stored evidence, review or finding record that carries a workflow tag, reduced to what a change asks of it.
#[derive(Debug)]
pub struct TaggedRecord {
    pub kind: RecordKind,
    pub workflow: String,
    pub step: String,
    /// The change the record itself names (a finding's or a review's `change_id`, the change of an evidence record's
    /// task) and the record's id under it.
    own: Option<(String, String)>,
    /// For evidence and reviews: the scenario, and the changes its `@flow:` tags name.
    flow: Option<(ScenarioId, Vec<ChangeId>)>,
    /// Who wrote this version of the record.
    pub actor: String,
    pub session: Option<String>,
}

impl TaggedRecord {
    pub fn read(
        kind: RecordKind,
        raw: &RawRecord,
        repo: &Path,
        flows: &FlowChangesIndex,
    ) -> Option<Self> {
        let text = |key: &str| raw.0.get(key).and_then(serde_json::Value::as_str);
        let number = |key: &str| {
            raw.0
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        let (workflow, step) = (text("workflow")?, text("step")?);
        let writer = |key: &str| {
            raw.0
                .get("actor")
                .and_then(|actor| actor.get(key))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        };
        let own = match kind {
            RecordKind::Finding => text("change_id").map(|change| {
                (
                    change.to_string(),
                    format!("{change}_{}_{}", number("round"), number("seq")),
                )
            }),
            RecordKind::Review => text("change_id").map(|change| {
                (
                    change.to_string(),
                    text("review_id").unwrap_or_default().to_string(),
                )
            }),
            _ => text("task_id").map(|task| {
                let change = task.split_once('#').map_or(task, |(change, _)| change);
                (change.to_string(), task.to_string())
            }),
        };
        let flow = (kind != RecordKind::Finding)
            .then(|| {
                let project = ProjectId::parse(text("project_id")?).ok()?;
                let scenario = ScenarioId::parse(text("scenario_id")?).ok()?;
                let changes = flows.changes_of(repo, &project, &scenario).to_vec();
                Some((scenario, changes))
            })
            .flatten();
        Some(Self {
            kind,
            workflow: workflow.to_string(),
            step: step.to_string(),
            own,
            flow,
            actor: writer("agent_id").unwrap_or_default(),
            session: writer("session_id"),
        })
    }

    /// The record's id as a record of `change`: under the change it names, else the scenario whose `@flow:` tags name
    /// it. `None` for a record that does not belong to `change`.
    pub fn id_in(&self, change: &ChangeId) -> Option<&str> {
        match (&self.own, &self.flow) {
            (Some((own, record)), _) if own == change.as_str() => Some(record),
            (_, Some((scenario, changes))) if changes.contains(change) => Some(scenario.as_str()),
            _ => None,
        }
    }
}

/// What asks for a version of a change whatever the change retired (0.62): its scale level, each unwaived trigger that
/// matches the paths its brief touches, and its brief's `workflow` tag.
#[derive(Debug, Default)]
pub struct AskedFor {
    /// The judged level and the versions it always follows.
    level: Option<(String, Vec<String>)>,
    /// `(trigger id, workflow version)`.
    triggers: Vec<(String, String)>,
    tag: Option<String>,
    /// The tag the brief's approval read, which an edit does not change until the brief is approved again.
    approved: Option<String>,
    /// The brief has an approval whose text is gone, so the tag it read is unknown.
    pub unrecoverable: bool,
}

impl AskedFor {
    /// Which of the three ask for `workflow`, in words; `None` when none does.
    pub fn why(&self, workflow: &str) -> Option<String> {
        let mut reasons = Vec::new();
        if let Some((level, always)) = &self.level {
            if always.iter().any(|w| w == workflow) {
                reasons.push(format!(
                    "the change's scale level `{level}` always follows it"
                ));
            }
        }
        for (trigger, _) in self.triggers.iter().filter(|(_, w)| w == workflow) {
            reasons.push(format!(
                "trigger `{trigger}` matches a path the brief touches and requires it"
            ));
        }
        if self.tag.as_deref() == Some(workflow) {
            reasons.push(format!(
                "the brief's frontmatter names it (`workflow: {workflow}`)"
            ));
        } else if self.approved.as_deref() == Some(workflow) {
            reasons.push(format!("the brief as approved names it (`workflow: {workflow}`): an edit of the tag counts once the brief is approved again"));
        }
        (!reasons.is_empty()).then(|| reasons.join("; "))
    }

    pub fn asks(&self, workflow: &str) -> bool {
        self.why(workflow).is_some()
    }

    /// The versions asked for, repeats included.
    pub fn versions(&self) -> impl Iterator<Item = &str> {
        self.level
            .iter()
            .flat_map(|(_, always)| always.iter())
            .chain(self.triggers.iter().map(|(_, workflow)| workflow))
            .chain(self.tag.iter())
            .chain(self.approved.iter())
            .map(String::as_str)
    }
}

/// `WORKFLOW_RETIRED`: a record for a version the change retired. With a `trigger` that requires the version, the
/// message says how to go on where `gate check --diff` asks for it: a record counts only the paths of the brief.
fn retired(
    change: &ChangeId,
    workflow: &str,
    newer: &str,
    trigger: Option<&WorkflowTrigger>,
) -> CliError {
    let change_id = change.as_str();
    let ways = trigger.map_or_else(String::new, |trigger| {
        let reason = if trigger.waive_reasons.is_empty() {
            ""
        } else {
            " --waive-reason <id>"
        };
        let trigger = &trigger.id;
        format!("; where `gate check --diff` asks for it because of a changed file, add the file to the brief's `touches`{} and record again, or waive the trigger (`canon workflows waive {change_id} --trigger {trigger} --workflow-role <role>{reason} --rationale <why>`)", crate::served::in_brief(change_id))
    });
    super::define::refusal(
        "WORKFLOW_RETIRE_CONFLICT",
        "WORKFLOW_RETIRED",
        format!(
            "change `{change_id}` retired `{workflow}` for `{newer}`: nothing is recorded under the retired version{ways}"
        ),
    )
    .field("/workflow")
    .hint(atip::Hint::text(format!(
        "record it under `{newer}` (`canon workflows status {change_id}` lists its open steps)"
    )))
}

/// What the checks read: the definitions and every `workflow_event` of the repository, and the tagged records once one
/// is asked for.
#[derive(Debug)]
pub struct Context<'a> {
    pub repo: PathBuf,
    pub defs: Definitions,
    pub events: Vec<WorkflowEvent>,
    records: &'a Snapshot,
    flows: &'a FlowChangesIndex,
    tagged: OnceCell<Vec<TaggedRecord>>,
    held: OnceCell<(Vec<ChangeState>, Vec<Review>)>,
}

impl<'a> Context<'a> {
    /// The definitions of the repository at `repo` and the events `records` holds. `flows` is the `@flow:` index of the
    /// command, read only when a tagged record is asked for.
    pub fn load(
        repo: &Path,
        records: &'a Snapshot,
        flows: &'a FlowChangesIndex,
    ) -> Result<Self, CliError> {
        let defs = Definitions::load(repo)?;
        let events = read_events(repo, records)?;
        Ok(Self::new(repo, defs, events, records, flows))
    }

    /// A context over definitions and events already read from the same state of the repository.
    pub fn new(
        repo: &Path,
        defs: Definitions,
        events: Vec<WorkflowEvent>,
        records: &'a Snapshot,
        flows: &'a FlowChangesIndex,
    ) -> Self {
        Self {
            repo: repo.to_path_buf(),
            defs,
            events,
            records,
            flows,
            tagged: OnceCell::new(),
            held: OnceCell::new(),
        }
    }

    /// The `change_state` and `review` records of the ledger, parsed once: what a brief's `touches` are held to (0.62).
    /// A kind that cannot be read is refused, since a list is never judged on part of the ledger.
    pub fn held_records(&self) -> Result<&(Vec<ChangeState>, Vec<Review>), CliError> {
        if let Some(held) = self.held.get() {
            return Ok(held);
        }
        let held = (
            self.parsed(RecordKind::ChangeState)?,
            self.parsed(RecordKind::Review)?,
        );
        Ok(self.held.get_or_init(|| held))
    }

    /// The ledger's records of `kind` that read as `T`.
    fn parsed<T: serde::de::DeserializeOwned>(&self, kind: RecordKind) -> Result<Vec<T>, CliError> {
        let read = self.records.ledger(kind).map_err(|e| {
            crate::round_cap::store_unreadable(
                e,
                "the `touches` an approval or plan review read are never judged on part of the ledger",
            )
        })?;
        Ok(read
            .records
            .iter()
            .filter_map(|raw| T::deserialize(&raw.0).ok())
            .collect())
    }

    /// Every evidence, review and finding record that carries a workflow tag, each kind in record order. A kind that
    /// cannot be read has none.
    pub fn tagged(&self) -> &[TaggedRecord] {
        self.tagged.get_or_init(|| {
            TAGGED_KINDS
                .into_iter()
                .flat_map(|kind| {
                    let mut rows: Vec<&RawRecord> =
                        self.records.ledger(kind).map_or_default(|read| {
                            read.records
                                .iter()
                                .map(AsRef::as_ref)
                                .filter(|raw: &&RawRecord| {
                                    raw.0.get("workflow").is_some() && raw.0.get("step").is_some()
                                })
                                .collect()
                        });
                    canon_store::partition::sort_records(kind, &mut rows);
                    rows.into_iter().filter_map(move |raw| {
                        TaggedRecord::read(kind, raw, &self.repo, self.flows)
                    })
                })
                .collect()
        })
    }

    /// Every version of the tagged records, those the archive took included: who wrote a record stays its writer after
    /// someone else wrote the newer version. A kind that cannot be read is refused.
    pub fn tagged_versions(&self) -> Result<Vec<TaggedRecord>, CliError> {
        let tier = GitTier::new(crate::gate::checked_ctx(&self.repo)?.ledger_root);
        let mut out = Vec::new();
        for kind in TAGGED_KINDS {
            let read = tier
                .read_history(kind)
                .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
            out.extend(
                read.records
                    .iter()
                    .filter_map(|raw| TaggedRecord::read(kind, raw, &self.repo, self.flows)),
            );
        }
        Ok(out)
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
            &self.repo,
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
            &self.repo,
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
    /// judgement. `tolerance` answers by the level of `workflow-scale`.
    pub fn check_judged(
        &self,
        change: &ChangeId,
        tolerance: &mut Tolerance<'_>,
    ) -> Result<(), CliError> {
        if !self.defs.config.required || self.defs.config.scale.is_none() {
            return Ok(());
        }
        if progress::latest_judge(&self.change_events(change), None).is_some() {
            return Ok(());
        }
        tolerance.judge(RuleId::WORKFLOW_SCALE, At::Now, crate::cli_error::refused("WORKFLOW_SCALE_REQUIRED", format!("change `{}` has no scale judgement yet, and canon.yaml sets `workflows.required: true` with a scale file", change.as_str())).hint(atip::Hint::text(format!("judge the change first: `canon workflows judge {} --level <id> --answer <criterion>=<value>` once per criterion", change.as_str()))), change.as_str())
    }

    /// `WORKFLOW_STEP_OUT_OF_ORDER` when a step `step` requires is pending in `change`. `tolerance` answers by the level
    /// of `workflow-step`.
    pub fn check_order(
        &self,
        change: &ChangeId,
        effective: &Effective,
        step: &Step,
        tolerance: &mut Tolerance<'_>,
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
            let refusal = super::define::refusal("WORKFLOW_STEP_CONFLICT", "WORKFLOW_STEP_OUT_OF_ORDER", format!("step `{}` of `{}` requires `{first}`, which is {status} in change `{}`{}", step.id, effective.workflow, change.as_str(), if pending.len() > 1 { format!(" (also pending: {})", pending[1..].join(", ")) } else { String::new() })).field("/step").hint(atip::Hint::text(format!("settle `{first}` first: `canon workflows done {} --workflow {} --step {first}` (or `canon workflows skip` for a skippable step)", change.as_str(), effective.workflow)));
            return tolerance.judge(
                RuleId::WORKFLOW_STEP,
                At::Now,
                refusal,
                &step_subject(change, effective, step),
            );
        }
        Ok(())
    }

    /// The checks of a tag (module doc) in each change of `changes`; the tag to store, `None` for none.
    pub fn check_tag(
        &self,
        tag: &Tag,
        changes: &[ChangeId],
        tolerance: &mut Tolerance<'_>,
    ) -> Result<Option<(String, String)>, CliError> {
        let (workflow, step) =
            match (&tag.workflow, &tag.step) {
                (None, None) => {
                    if self.defs.config.required {
                        allow_untagged(changes, tolerance)?;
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
            self.check_not_retired(change, workflow)?;
            self.check_judged(change, tolerance)?;
            self.check_order(change, effective, found, tolerance)?;
        }
        Ok(Some((workflow.clone(), step.clone())))
    }

    /// What asks for a version of `change` whatever it retired.
    pub fn asked_for(&self, change: &ChangeId) -> Result<AskedFor, CliError> {
        let level = self.level(change)?.map(|level| {
            let always = level.always.iter().map(|w| w.0.clone()).collect();
            (level.id, always)
        });
        let mut triggers = Vec::new();
        if !self.defs.config.triggers.is_empty() {
            let (touched, _) = super::commands::brief_touched_paths(&self.repo, self, change)?;
            if !touched.is_empty() {
                let waived =
                    super::waivers::valid_waived_triggers(&self.defs, &self.change_events(change));
                for (trigger, _) in
                    super::define::matching_triggers(&self.defs.config.triggers, &touched)
                {
                    if waived.contains(&trigger.id) {
                        continue;
                    }
                    triggers.extend(
                        trigger
                            .require_workflows
                            .iter()
                            .map(|w| (trigger.id.clone(), w.0.clone())),
                    );
                }
            }
        }
        let (approved, unrecoverable) =
            match super::commands::approved_workflow_tag(&self.repo, self, change)? {
                ApprovedWorkflow::Unapproved => (None, false),
                ApprovedWorkflow::Read(tag) => (tag, false),
                ApprovedWorkflow::Unrecoverable => (None, true),
            };
        Ok(AskedFor {
            level,
            triggers,
            tag: super::commands::brief_workflow_tag(&self.repo, change),
            approved,
            unrecoverable,
        })
    }

    /// `WORKFLOW_RETIRED` when `change` retired `workflow` and nothing asks for it, or when `canon.yaml`
    /// `workflows.min_versions` sets a higher floor for this workflow id and `change` has no prior event under
    /// `workflow` (0.77.1). A scale level or a trigger that asks for a retired version takes records for it again,
    /// since the gate then asks for its steps.
    pub fn check_not_retired(&self, change: &ChangeId, workflow: &str) -> Result<(), CliError> {
        let events = self.change_events(change);
        if let Some(retirement) = progress::retirements(&events).get(workflow).copied() {
            if !self.asked_for(change)?.asks(workflow) {
                let trigger = self
                    .defs
                    .config
                    .triggers
                    .iter()
                    .find(|trigger| trigger.require_workflows.iter().any(|w| w.0 == workflow));
                return Err(retired(
                    change,
                    workflow,
                    retirement.successor.as_deref().unwrap_or_default(),
                    trigger,
                ));
            }
        }
        if let Some((id, _)) = workflow.split_once('@') {
            if let Some(min_ver) = self.defs.config.min_versions.get(id) {
                let floor = format!("{id}@{min_ver}");
                if progress::is_newer(workflow, &floor) {
                    let already_started = events.iter().any(|e| {
                        e.event != WorkflowEventKind::Retire
                            && e.workflow.as_deref() == Some(workflow)
                    });
                    if !already_started {
                        return Err(super::define::refusal(
                            "WORKFLOW_RETIRE_CONFLICT",
                            "WORKFLOW_RETIRED",
                            format!(
                                "change `{}` has not started `{workflow}`, and canon.yaml `workflows.min_versions` requires `{floor}` or newer for new work",
                                change.as_str()
                            ),
                        )
                        .field("/workflow")
                        .hint(atip::Hint::text(format!(
                            "start under `{floor}` or newer: pass `--workflow {floor}`"
                        ))));
                    }
                }
            }
        }
        Ok(())
    }
}

/// `WORKFLOW_REQUIRED`.
pub fn required() -> CliError {
    crate::cli_error::refused("WORKFLOW_REQUIRED", "canon.yaml sets `workflows.required: true`, so the record must name --workflow <id>@<version> and --step <step-id>").field("/workflow").hint(atip::Hint::text("pass --workflow and --step (`canon workflows status <change>` shows the change's steps)"))
}

/// Answers a record of `changes` without a tag by the level of `workflow-step`.
fn allow_untagged(changes: &[ChangeId], tolerance: &mut Tolerance<'_>) -> Result<(), CliError> {
    tolerance.judge(
        RuleId::WORKFLOW_STEP,
        At::Now,
        required(),
        changes.first().map_or("record", ChangeId::as_str),
    )
}

/// `<change>:<workflow>:<step>`, what a refusal about one step is about.
pub fn step_subject(change: &ChangeId, effective: &Effective, step: &Step) -> String {
    format!("{}:{}:{}", change.as_str(), effective.workflow, step.id)
}

/// The checks of a tag for a command that writes a record: run only when the call gives a tag or the repository is in
/// required mode, so a repository without workflows reads nothing more than before. `records` is the repository's ledger,
/// or as much of it as the changes turn on.
pub fn check_tag(
    repo: &Path,
    records: &Snapshot,
    tag: &Tag,
    changes: &[ChangeId],
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<(String, String)>, CliError> {
    if tag.workflow.is_none() && tag.step.is_none() {
        let config = super::define::config(repo)?;
        if !config.required {
            return Ok(None);
        }
        return allow_untagged(changes, tolerance).map(|()| None);
    }
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::load(repo, records, &flows)?;
    ctx.check_tag(tag, changes, tolerance)
}

/// The kinds whose records carry a workflow tag.
pub const TAGGED_KINDS: [RecordKind; 3] = [
    RecordKind::Evidence,
    RecordKind::Review,
    RecordKind::Finding,
];

/// Every `workflow_event` record of the repository at `repo`, in record order. `records` is its ledger; a `canon.yaml`
/// that sets no usable storage refuses, as every reader of the store does.
pub fn read_events(repo: &Path, records: &Snapshot) -> Result<Vec<WorkflowEvent>, CliError> {
    crate::stores::read_storage(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    let read = records
        .ledger(RecordKind::WorkflowEvent)
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    let mut rows: Vec<&RawRecord> = read.records.iter().map(AsRef::as_ref).collect();
    canon_store::partition::sort_records(RecordKind::WorkflowEvent, &mut rows);
    rows.into_iter()
        .map(|raw| {
            WorkflowEvent::deserialize(&raw.0).map_err(|e| {
                crate::read_cause::repo_error(format!(
                    "a stored workflow_event record is malformed: {e}"
                ))
                .hint(atip::Hint::text(
                    crate::served::or("fix or remove the record the message names, then run the command again", "whoever runs the server repairs the record the message names; then run the command again"),
                ))
            })
        })
        .collect()
}

/// The workflows of one command: the configuration and the [`Context`], each read when a rule first asks and then held,
/// however many changes and subjects ask. It shows the state of `records`, so a command that wrote takes another.
#[derive(Debug)]
pub struct Workflows<'a> {
    repo: &'a Path,
    records: &'a Snapshot,
    flows: &'a FlowChangesIndex,
    config: OnceCell<Result<Config, CliError>>,
    context: OnceCell<Result<Context<'a>, CliError>>,
}

impl<'a> Workflows<'a> {
    pub fn lazy(repo: &'a Path, records: &'a Snapshot, flows: &'a FlowChangesIndex) -> Self {
        Self {
            repo,
            records,
            flows,
            config: OnceCell::new(),
            context: OnceCell::new(),
        }
    }

    /// `canon.yaml` `workflows:`.
    pub fn config(&self) -> Result<&Config, &CliError> {
        self.config
            .get_or_init(|| super::define::config(self.repo))
            .as_ref()
    }

    /// The definitions and records. Ask [`Self::config`] first: a repository without `workflows.root` needs none.
    pub fn context(&self) -> Result<&Context<'a>, &CliError> {
        self.context
            .get_or_init(|| Context::load(self.repo, self.records, self.flows))
            .as_ref()
    }
}

/// The workflow versions every `workflow_event` and every tagged record of `events`/`tags` name, for the gate.
pub fn named_versions(
    events: &[WorkflowEvent],
    tags: impl IntoIterator<Item = String>,
) -> BTreeSet<String> {
    events
        .iter()
        .flat_map(|e| e.workflow.iter().chain(&e.successor).cloned())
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
