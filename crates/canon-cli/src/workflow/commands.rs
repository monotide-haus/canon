//! The reading leaves of `canon workflows` (0.58 `canon-0-58-workflow-step`): `check`, `show` and `status`, the
//! workflow summary `canon status` and `canon subjects get` print, the tag checks of the tagged writers and the gate's
//! workflow violations. The writing leaves are [`super::write`].
//!
//! - `check` reads only: it validates every definition and the scale file, printing one line per problem with its file
//!   and JSON Pointer (`WORKFLOW_CHECK_FAILED`, exit 1), then reports each version's lock state; a well-formed
//!   definition that is not locked is `WORKFLOW_UNLOCKED`, one whose bytes changed `WORKFLOW_CHANGED` (exit 2). What a
//!   locked version is only warned about goes to `data.warnings` and `meta.warnings` and changes no exit status.
//! - `show` prints a version as written, or with `--effective` its steps after composition and the rules on who may
//!   write its roles.
//! - `status` prints where a change stands: its scale judgement, each followed workflow's steps, its events and tags.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::files::brief::TouchEntry;
use canon_model::files::workflow::VerifyMode;
use canon_model::{
    ChangeId, RecordKind, SubjectStatus, VerifyVerdict, WorkflowEvent, WorkflowEventKind,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::artifact::ArtifactGateError;
use super::define::{Definitions, LockState, Problem, Step, LOCK_FILE};
use super::progress::{StepStatus, WorkflowProgress};
use super::record::{Context, Tag, Workflows, TAGGED_KINDS};
use super::roles::{RoleRule, SeparateGroup};
use crate::advisory::Tolerance;
use crate::brief_check::FlowChangesIndex;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use canon_store::snapshot::Snapshot;
use canon_store::storage::LEDGER_ROOT;

// ------------------------------------------------------------------------------------------------ check

/// One version's lock state.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionState {
    /// `<id>@<version>`, or `scale:<version>` for the scale file.
    pub workflow: String,
    pub file: String,
    pub digest: String,
    /// `locked`, `unlocked` or `changed`.
    pub lock: String,
    /// The digest the lock holds, when it holds another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked_digest: Option<String>,
}

/// `canon workflows check`: the problems, the warnings, and each version's lock state.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowCheckReport {
    /// Whether canon.yaml names a `workflows.root`.
    pub configured: bool,
    /// How many workflow versions are defined.
    pub workflows: usize,
    /// How many steps their effective definitions have together.
    pub steps: usize,
    pub versions: Vec<VersionState>,
    /// Every problem, with its file and JSON Pointer.
    pub problems: Vec<Problem>,
    /// What a version locked as it stands is reported for, with its file and JSON Pointer: nothing is refused.
    pub warnings: Vec<Problem>,
}

impl crate::reports::Report for WorkflowCheckReport {}

/// Every version and its lock state, in the order `canon workflows check` prints them.
pub fn version_states(defs: &Definitions) -> Vec<VersionState> {
    defs.lock_states()
        .into_iter()
        .map(|(workflow, file, digest, state)| VersionState {
            workflow,
            file,
            digest,
            lock: state.as_str().to_string(),
            locked_digest: match state {
                LockState::Changed { locked } => Some(locked),
                _ => None,
            },
        })
        .collect()
}

/// The report of `canon workflows check` (and of a refused `canon workflows lock`).
pub fn check_report(defs: &Definitions) -> WorkflowCheckReport {
    WorkflowCheckReport {
        configured: defs.configured,
        workflows: defs.versions.len(),
        steps: defs.effective.values().map(|e| e.steps.len()).sum(),
        versions: version_states(defs),
        problems: defs.problems.clone(),
        warnings: defs.warnings.clone(),
    }
}

/// `canon workflows check` (module doc). Exit 0 clean (or not configured), 1 problems, 2 a version not locked as it
/// stands.
pub fn run_check(repo: &Path, json: bool) -> u8 {
    const CMD: &str = "canon workflows check";
    let repo = resolve_repo_root(repo);
    let defs = match Definitions::load(&repo) {
        Ok(defs) => defs,
        Err(error) => return error.emit(CMD, json),
    };
    let report = check_report(&defs);
    if !defs.configured {
        crate::say!(
            json,
            "canon workflows check: workflows are not configured (canon.yaml names no `workflows.root`)"
        );
        if json {
            crate::json_out::data("workflows check", &report);
        }
        return 0;
    }
    for problem in &report.problems {
        crate::say!(json, "{}", problem.line());
    }
    for warning in &report.warnings {
        crate::json_out::warn(
            "WORKFLOW_BRANCHES_REQUIRED",
            format!("canon workflows check: warning: {}", warning.line()),
        );
    }
    for version in &report.versions {
        if version.lock != "locked" {
            crate::say!(
                json,
                "{} {} ({})",
                version.lock,
                version.workflow,
                version.file
            );
        }
    }
    if !report.problems.is_empty() {
        return crate::cli_error::failed("WORKFLOW_CHECK_FAILED", format!("{} problem(s) in the workflow definitions", report.problems.len()))
            .hint(atip::Hint::text("fix each problem data.problems names (file and JSON Pointer), then run `canon workflows check` again"))
            .emit_with_data(CMD, json, &report);
    }
    if let Some(changed) = report.versions.iter().find(|v| v.lock == "changed") {
        return super::define::refusal("WORKFLOW_LOCK_CONFLICT", "WORKFLOW_CHANGED", format!("{} (`{}`) has digest {}, but {LOCK_FILE} locked it at {}: a published version never changes", changed.file, changed.workflow, changed.digest, changed.locked_digest.as_deref().unwrap_or_default()))
            .hint(atip::Hint::text(format!("restore {} (`git checkout -- {}`) and put the change in a new version file (a new rule in a new schema file it names), then run `canon workflows lock`", changed.file, changed.file)))
            .emit(CMD, json);
    }
    let unlocked: Vec<&str> = report
        .versions
        .iter()
        .filter(|v| v.lock == "unlocked")
        .map(|v| v.workflow.as_str())
        .collect();
    if !unlocked.is_empty() {
        return super::define::refusal(
            "WORKFLOW_LOCK_REQUIRED",
            "WORKFLOW_UNLOCKED",
            format!(
                "{} well-formed version(s) have no line in {LOCK_FILE}: {}",
                unlocked.len(),
                unlocked.join(", ")
            ),
        )
        .hint(atip::Hint::text(
            "run `canon workflows lock` and commit .canon/workflows.lock with the definitions",
        ))
        .emit(CMD, json);
    }
    crate::say!(
        json,
        "canon workflows check: {} workflow(s), {} step(s): well formed and locked",
        report.workflows,
        report.steps
    );
    if json {
        crate::json_out::data("workflows check", &report);
    }
    0
}

// ------------------------------------------------------------------------------------------------ show

/// `canon workflows show`: a version as written, or its effective steps.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowShowReport {
    pub workflow: String,
    pub file: String,
    /// `locked`, `unlocked` or `changed`.
    pub lock: String,
    /// Whether `steps` are the effective steps (`--effective`) rather than the file's own entries.
    pub effective: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    /// The versions the effective definition is composed of, the root ancestor first.
    pub chain: Vec<String>,
    /// With `--effective`, the effective steps, every default and composition applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<Step>>,
    /// With `--effective`, who may write the workflow roles: the rules of every version of `chain`, each with the version
    /// it comes from.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<RoleRule>,
    /// With `--effective`, the groups of workflow roles no actor or session may hold two of in one change, likewise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub separate: Vec<SeparateGroup>,
    /// Without `--effective`, the file's step entries as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<canon_model::files::workflow::StepEntry>>,
}

impl crate::reports::Report for WorkflowShowReport {
    /// 1.1 (0.62): the optional `roles` and `separate`, and `schema` in a step's evidence.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon workflows show <ID> [--effective]`.
pub fn run_show(repo: &Path, workflow: &str, effective: bool, json: bool) -> u8 {
    const CMD: &str = "canon workflows show";
    let repo = resolve_repo_root(repo);
    let defs = match Definitions::load(&repo) {
        Ok(defs) => defs,
        Err(error) => return error.emit(CMD, json),
    };
    let Some(version) = defs.versions.get(workflow) else {
        return match defs.resolve(workflow) {
            Err(error) => error.field("id").emit(CMD, json),
            Ok(_) => 0,
        };
    };
    let lock = defs.standing(version).state;
    let resolved = defs.effective.get(workflow);
    if effective && resolved.is_none() {
        return match defs.resolve(workflow) {
            Err(error) => error.field("id").emit(CMD, json),
            Ok(_) => 0,
        };
    }
    let (steps, entries) = if effective {
        (resolved.map(|e| e.steps.clone()), None)
    } else {
        (None, version.def.as_ref().map(|d| d.steps.clone()))
    };
    let (roles, separate) = resolved
        .filter(|_| effective)
        .map_or_default(|e| (e.rules.roles.clone(), e.rules.separate.clone()));
    let report = WorkflowShowReport {
        workflow: workflow.to_string(),
        file: version.file.clone(),
        lock: lock.as_str().to_string(),
        effective,
        extends: version.def.as_ref().and_then(|d| d.extends.clone()),
        chain: resolved.map_or_else(|| vec![workflow.to_string()], |e| e.chain.clone()),
        steps,
        roles,
        separate,
        entries,
    };
    if json {
        crate::json_out::data("workflows show", &report);
        return 0;
    }
    println!(
        "{workflow} — {} ({}, {})",
        version.def.as_ref().map_or_default(|d| d.title.as_str()),
        version.file,
        report.lock
    );
    if report.chain.len() > 1 {
        println!("  composed of: {}", report.chain.join(" → "));
    }
    if effective {
        for step in resolved.map_or_default(|e| e.steps.as_slice()) {
            print_step(step);
        }
        for rule in &report.roles {
            println!(
                "  roles.{}: {}  (from {})",
                rule.role,
                rule.asks(),
                rule.defined_in
            );
        }
        for group in &report.separate {
            println!(
                "  separate: {}  (from {})",
                group.roles.join(", "),
                group.defined_in
            );
        }
    } else if let Some(def) = &version.def {
        for entry in &def.steps {
            let what = if entry.remove == Some(true) {
                " (remove)"
            } else if entry.override_ == Some(true) {
                " (override)"
            } else {
                ""
            };
            println!(
                "  {}{what}: {}",
                entry.id,
                entry.title.as_deref().unwrap_or_default()
            );
        }
    }
    0
}

fn print_step(step: &Step) {
    println!(
        "  {} — {}  [evidence: {}{}{}]",
        step.id,
        step.title,
        step.evidence.kind,
        if step.evidence.required {
            ", required"
        } else {
            ""
        },
        if step.skippable { "; skippable" } else { "" }
    );
    println!(
        "      requires: {}  next: {}{}",
        if step.requires.is_empty() {
            "-".to_string()
        } else {
            step.requires.join(", ")
        },
        if step.next.is_empty() {
            "(terminal)".to_string()
        } else {
            step.next.join(", ")
        },
        if step.defined_in.is_empty() {
            String::new()
        } else {
            format!("  (from {})", step.defined_in)
        }
    );
    if !step.role.is_empty() {
        println!("      role: {}", step.role.join(", "));
    }
    if step.verify.is_some() {
        println!("      verify: {}", step.verify_roles().join(", "));
    }
    for hand in &step.hands_to {
        println!(
            "      hands {} to {}:{}",
            hand.output, hand.workflow, hand.step
        );
    }
}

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
    pub at: String,
    pub event: String,
    /// Set when an agent recorded the person's relayed answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<canon_model::ApprovalRelay>,
    /// Set when a role decided under a delegation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<canon_model::ActDelegation>,
    /// A scale level, a trigger or the brief asks for the retired version, so its steps are asked again.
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
}

impl crate::reports::Report for WorkflowStatusReport {
    /// 1.1 (0.62): the optional `retired`.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// The tagged records of `change`: its findings and change reviews, the evidence of its tasks, and the evidence and
/// reviews of the scenarios whose `@flow:` tags name it.
fn change_tags(ctx: &Context<'_>, change: &ChangeId) -> Vec<TagView> {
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
    let judge = super::progress::latest_judge(&events);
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
                .filter(|workflow| !released.contains(workflow.as_str())),
        )
        .chain(brief_wf)
    {
        if !followed.contains(&workflow) {
            followed.push(workflow);
        }
    }
    let mut workflows = Vec::new();
    for workflow in followed {
        if let Some(effective) = ctx.defs.effective.get(&workflow) {
            workflows.push(ctx.progress(change, effective)?);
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
        at: j.envelope.at.to_rfc3339(),
        event: j.event_id.to_string(),
    });
    Ok(WorkflowStatusReport {
        change: change.as_str().to_string(),
        judgement,
        workflows,
        events,
        tags,
        retired,
    })
}

/// `canon workflows status <CHANGE>`.
pub fn run_status(repo: &Path, change: &ChangeId, json: bool) -> u8 {
    const CMD: &str = "canon workflows status";
    let repo = resolve_repo_root(repo);
    let records = Snapshot::new(&repo.join(LEDGER_ROOT));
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
                "    {:<24} {}{}{}",
                step.step,
                step.status.as_str(),
                step.event.as_ref().map_or_default(|e| format!("  ({e})")),
                step.covered_by
                    .as_ref()
                    .map_or_default(|c| format!("  via {c}"))
            );
        }
    }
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
    0
}

// ------------------------------------------------------------------------------------------------ the gate

/// The `workflow:` frontmatter key of `change`'s brief, when present.
pub(super) fn brief_workflow_tag(repo: &Path, change: &ChangeId) -> Option<String> {
    let path = crate::brief::canon_brief(repo, change)?;
    let text = canon_store::eio::read_to_string(&path).ok()?;
    canon_ingest::brief::parse(&text)
        .frontmatter
        .and_then(|frontmatter| frontmatter.tag)
        .and_then(|tag| tag.workflow)
}

/// The `workflow:` tag of `change`'s brief as its approval read it.
pub(super) fn approved_workflow_tag(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Result<crate::delegation::ApprovedWorkflow, CliError> {
    let text = crate::brief::canon_brief(repo, change)
        .and_then(|path| canon_store::eio::read_to_string(&path).ok())
        .unwrap_or_default();
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    let (states, _) = ctx.held_records()?;
    Ok(crate::delegation::approved_workflow(
        states, &judge, change, &text,
    ))
}

/// The paths `change`'s brief is held to by the workflow triggers (0.59), and of them the ones it no longer lists: its
/// frontmatter `touches:` names them, or, so that a later edit releases no trigger, what was read of it did (0.62).
pub(super) fn brief_touched_paths(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Result<(Vec<String>, Vec<String>), CliError> {
    let Some(path) = crate::brief::canon_brief(repo, change) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let Ok(text) = canon_store::eio::read_to_string(&path) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut touched = canon_ingest::brief::parse(&text)
        .frontmatter
        .map_or_default(|fm| fm.touched_paths);
    let judge = crate::brief_bind::Judge::new(repo, change)?;
    let (states, reviews) = ctx.held_records()?;
    let crate::delegation::Held::Read(Some(held)) =
        crate::delegation::held_touches(states, reviews, &judge, change, &text)
    else {
        return Ok((touched, Vec::new()));
    };
    let released: Vec<String> = held
        .into_iter()
        .filter_map(|entry| match entry {
            TouchEntry::Path(path) if !touched.contains(&path) => Some(path),
            _ => None,
        })
        .collect();
    touched.extend(released.iter().cloned());
    Ok((touched, released))
}

/// Trigger ids validly waived by committed `workflow_event` records in `events` (0.59 F1).
pub(super) fn valid_waived_triggers(
    defs: &Definitions,
    events: &[WorkflowEvent],
) -> BTreeSet<String> {
    let mut waived = BTreeSet::new();
    for event in events {
        let Some(trigger_id) = event.waived_trigger.as_deref() else {
            continue;
        };
        if event.event != WorkflowEventKind::Skip
            || event.workflow.is_some()
            || event.step.is_some()
        {
            continue;
        }
        let Some(trigger) = defs.config.triggers.iter().find(|t| t.id == trigger_id) else {
            continue;
        };
        if trigger.waive_roles.is_empty() {
            continue;
        }
        let role_ok = event
            .workflow_role
            .as_deref()
            .is_some_and(|r| trigger.waive_roles.iter().any(|allowed| allowed == r));
        let rationale_ok = event
            .rationale
            .as_deref()
            .map(str::trim)
            .is_some_and(|r| !r.is_empty());
        if role_ok && rationale_ok {
            waived.insert(trigger.id.clone());
        }
    }
    waived
}

/// Candidate changes appearing in `diff_paths` via `.canon/changes/<slug>/...` or
/// `.canon/ledger/kind=workflow_event/...`.
fn change_id_from_ledger_path(repo: &Path, path: &str) -> Option<ChangeId> {
    if let Ok(text) = canon_store::eio::read_to_string(repo.join(path)) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(slug) = val.get("change_id").and_then(serde_json::Value::as_str) {
                if let Ok(cid) = ChangeId::parse(slug) {
                    return Some(cid);
                }
            }
        }
    }
    let file_name = path.rsplit('/').next()?;
    let (slug, _) = file_name.split_once('_')?;
    ChangeId::parse(slug).ok()
}

fn candidate_changes_from_diff(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    diff_paths: &[String],
) -> Vec<ChangeId> {
    let mut shipped_changes: BTreeSet<String> = BTreeSet::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
        if subject.status == SubjectStatus::Shipped {
            for cid in canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject) {
                shipped_changes.insert(cid.as_str().to_string());
            }
        }
    }
    let mut new_changes_in_diff: BTreeSet<String> = BTreeSet::new();
    for path in diff_paths {
        if path.starts_with(".canon/ledger/kind=change/") && path.ends_with(".json") {
            if let Some(cid) = change_id_from_ledger_path(repo, path) {
                new_changes_in_diff.insert(cid.as_str().to_string());
            }
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for path in diff_paths {
        let candidate = if let Some(rest) = path.strip_prefix(".canon/changes/") {
            match rest.split_once('/') {
                Some((slug, "brief.md")) => ChangeId::parse(slug).ok(),
                _ => None,
            }
        } else if path.starts_with(".canon/ledger/kind=workflow_event/") && path.ends_with(".json")
        {
            change_id_from_ledger_path(repo, path)
        } else {
            None
        };
        if let Some(cid) = candidate {
            if gate_ctx.set_aside.is_closed(&cid) {
                continue;
            }
            if shipped_changes.contains(cid.as_str()) && !new_changes_in_diff.contains(cid.as_str())
            {
                continue;
            }
            if seen.insert(cid.as_str().to_string()) {
                out.push(cid);
            }
        }
    }
    out
}

fn change_exists_in_repo(repo: &Path, records: &Snapshot, change: &ChangeId) -> bool {
    if repo
        .join(".canon/changes")
        .join(change.as_str())
        .join("brief.md")
        .is_file()
    {
        return true;
    }
    if crate::stores::read_storage(&repo.join("canon.yaml")).is_err() {
        return false;
    }
    records.ledger(RecordKind::Change).is_ok_and(|read| {
        read.records.iter().any(|raw| {
            raw.0.get("change_id").and_then(serde_json::Value::as_str) == Some(change.as_str())
        })
    })
}

/// Definition and `.canon/workflows.lock` integrity violations: broken definitions, unlocked or mutated version files,
/// and versions named in records that are missing from the tree or lock.
fn definition_and_lock_violations(
    defs: &Definitions,
    named: &BTreeSet<String>,
    scales: &BTreeSet<String>,
    prefix: &str,
) -> Vec<canon_gate::Violation> {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let mut out = Vec::new();
    for problem in &defs.problems {
        out.push(canon_gate::Violation::new(
            class,
            format!("workflow {}", problem.file),
            format!("{prefix}{} (WORKFLOW_CHECK_FAILED)", problem.line()),
        ));
    }
    let mut checked: BTreeSet<String> = BTreeSet::new();
    for (key, file, digest, state) in defs.lock_states() {
        checked.insert(key.clone());
        match state {
            LockState::Locked => {}
            LockState::Unlocked => out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!("{prefix}`{key}` ({file}) is missing from {LOCK_FILE} (WORKFLOW_UNLOCKED)"),
            )),
            LockState::Changed { locked } => out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!("{prefix}{file} changed after it was locked: digest {digest}, locked {locked} (WORKFLOW_CHANGED)"),
            )),
        }
    }
    for key in named {
        if checked.contains(key) {
            continue;
        }
        if !defs.versions.contains_key(key) {
            out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!(
                    "{prefix}a record names `{key}`, which is missing from the tree (no {}/{} file)",
                    defs.config.root.as_deref().unwrap_or("<workflows.root>"),
                    key.replacen('@', "/", 1) + ".yaml"
                ),
            ));
        }
    }
    for version in scales {
        let key = format!("{}{version}", super::define::SCALE_KEY_PREFIX);
        if checked.contains(&key) {
            continue;
        }
        if !defs.lock.entries.contains_key(&key) {
            out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!("{prefix}a judgement names scale version {version}, which is missing from {LOCK_FILE} and from the tree"),
            ));
        }
    }
    out
}

/// The reason a `skip` against its definition, and a missing evidence, are let past with.
const NOT_SKIPPABLE: &str = "WORKFLOW_STEP_NOT_SKIPPABLE";
const NO_EVIDENCE: &str = "WORKFLOW_EVIDENCE_PATTERN";

/// Whether advisory mode (0.62) let `event` past the refusal with this `reason`. A mark for another refusal excuses nothing.
fn let_through(event: &WorkflowEvent, reason: &str) -> bool {
    event.envelope.advisory.as_ref().is_some_and(|mark| {
        mark.passed
            .iter()
            .any(|passed| passed.reason.as_deref() == Some(reason))
    })
}

fn lacks_evidence(event: &WorkflowEvent) -> bool {
    event
        .evidence
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
}

/// The detail of an event that settles `step` with no evidence where its definition requires one.
fn without_evidence(
    prefix: &str,
    event: &WorkflowEvent,
    workflow: &str,
    step: &str,
    does: &str,
    as_what: &str,
) -> String {
    format!(
        "{prefix}workflow_event {} {does} `{step}` of `{workflow}` {as_what}without required evidence (WORKFLOW_EVIDENCE_INVALID)",
        event.event_id
    )
}

/// Ledger integrity checks on `workflow_event` records: duplicate `(change_id, seq)`, trigger waiver integrity
/// (`waived_trigger`), unapproved `skip` of a `skippable: false` step, self-verification (`verify` from the same
/// actor or session as `done`), cross-role session reuse or missing session under `verify.mode: all`
/// (`WORKFLOW_VERIFY_SESSION_COLLISION`), missing required evidence on `done`, a `retire` event that retires nothing, and
/// artifact digest/`requiredKeys`/`schema` re-verification for active settling `done` and `verify` events, except those of
/// a version in `released` (by change, [`released_versions`]). An event advisory mode let through is judged as a process
/// problem, and only while it is the step's latest record.
fn event_integrity_violations(
    repo: &Path,
    defs: Option<&Definitions>,
    events: &[WorkflowEvent],
    prefix: &str,
    released: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<canon_gate::Violation> {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let mut out = Vec::new();
    let mut seen: BTreeMap<(String, u32), String> = BTreeMap::new();
    for event in events {
        let key = (event.change_id.as_str().to_string(), event.seq);
        let id = event.event_id.to_string();
        match seen.get(&key) {
            Some(other) if *other != id => out.push(canon_gate::Violation::new(
                class,
                format!("workflow_event {}#{}", key.0, key.1),
                format!("{prefix}two events of change `{}` carry seq {} ({other} and {id}): two checkouts wrote them; keep one and record the other again", key.0, key.1),
            )),
            Some(_) => {}
            None => {
                seen.insert(key, id);
            }
        }
    }
    let Some(defs) = defs else {
        return out;
    };
    let mut by_change: BTreeMap<String, Vec<&WorkflowEvent>> = BTreeMap::new();
    for event in events {
        by_change
            .entry(event.change_id.as_str().to_string())
            .or_default()
            .push(event);
    }
    for (change, mut change_events) in by_change {
        change_events.sort_by_key(|e| e.seq);
        let owned_events: Vec<WorkflowEvent> = change_events.iter().map(|e| (*e).clone()).collect();
        let level = defs
            .scale
            .as_ref()
            .and_then(|s| s.def.as_ref())
            .and_then(|scale| super::progress::judged_level(&owned_events, scale));
        let mut last_done: BTreeMap<(String, String), (String, Option<String>)> = BTreeMap::new();
        let mut pass_verifiers: BTreeMap<(String, String), BTreeMap<String, (String, String)>> =
            BTreeMap::new();
        let mut active_done_events: BTreeMap<(String, String), &WorkflowEvent> = BTreeMap::new();
        // The passing verifies that settle each step now, as `workflow::progress` counts them: the latest pass
        // per workflow role under `verify.mode: all` (an absent role is the empty one), the latest pass otherwise.
        let mut active_verify_events: BTreeMap<(String, String), BTreeMap<&str, &WorkflowEvent>> =
            BTreeMap::new();
        // A skip advisory mode let through (0.62) is judged only while it is the step's latest record.
        let mut let_through_skips: BTreeMap<(String, String), canon_gate::Violation> =
            BTreeMap::new();
        for event in change_events {
            if event.event == WorkflowEventKind::Retire
                && !super::progress::well_formed_retirement(event)
            {
                out.push(canon_gate::Violation::new(
                    class,
                    format!("workflow {change}"),
                    format!(
                        "{prefix}workflow_event {} retires `{}` for `{}` without a newer version of the same workflow and a rationale; it retires nothing",
                        event.event_id,
                        event.workflow.as_deref().unwrap_or_default(),
                        event.successor.as_deref().unwrap_or_default()
                    ),
                ));
                continue;
            }
            if let Some(trigger_id) = event.waived_trigger.as_deref() {
                if event.event != WorkflowEventKind::Skip
                    || event.workflow.is_some()
                    || event.step.is_some()
                {
                    out.push(canon_gate::Violation::new(
                        class,
                        format!("workflow {change}:trigger:{trigger_id}"),
                        format!(
                            "{prefix}workflow_event {} sets `waived_trigger` `{trigger_id}` with invalid event kind or non-empty workflow/step (WORKFLOW_TRIGGER_WAIVE_INVALID)",
                            event.event_id
                        ),
                    ));
                    continue;
                }
                let Some(trigger) = defs.config.triggers.iter().find(|t| t.id == trigger_id) else {
                    out.push(canon_gate::Violation::new(
                        class,
                        format!("workflow {change}:trigger:{trigger_id}"),
                        format!(
                            "{prefix}workflow_event {} waives unknown trigger `{trigger_id}` (WORKFLOW_TRIGGER_UNKNOWN)",
                            event.event_id
                        ),
                    ));
                    continue;
                };
                if trigger.waive_roles.is_empty() {
                    out.push(canon_gate::Violation::new(
                        class,
                        format!("workflow {change}:trigger:{trigger_id}"),
                        format!(
                            "{prefix}workflow_event {} waives unwaivable trigger `{trigger_id}` (`waive_roles` is empty) (WORKFLOW_TRIGGER_UNWAIVABLE)",
                            event.event_id
                        ),
                    ));
                    continue;
                }
                let role_ok = event
                    .workflow_role
                    .as_deref()
                    .is_some_and(|r| trigger.waive_roles.iter().any(|allowed| allowed == r));
                if !role_ok {
                    out.push(canon_gate::Violation::new(
                        class,
                        format!("workflow {change}:trigger:{trigger_id}"),
                        format!(
                            "{prefix}workflow_event {} waives trigger `{trigger_id}` with unauthorized role `{}` (allowed: {}) (WORKFLOW_ROLE_MISMATCH)",
                            event.event_id,
                            event.workflow_role.as_deref().unwrap_or("<none>"),
                            trigger.waive_roles.join(", ")
                        ),
                    ));
                    continue;
                }
                if event
                    .rationale
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
                {
                    out.push(canon_gate::Violation::new(
                        class,
                        format!("workflow {change}:trigger:{trigger_id}"),
                        format!(
                            "{prefix}workflow_event {} waives trigger `{trigger_id}` with a blank rationale",
                            event.event_id
                        ),
                    ));
                }
                continue;
            }
            let (Some(workflow), Some(step_id)) =
                (event.workflow.as_deref(), event.step.as_deref())
            else {
                continue;
            };
            let Some(effective) = defs.effective.get(workflow) else {
                continue;
            };
            let Some(step) = effective.steps.iter().find(|s| s.id == step_id) else {
                continue;
            };
            let selection = super::progress::selected(effective, level);
            let step_key = (workflow.to_string(), step_id.to_string());
            match event.event {
                WorkflowEventKind::Done => {
                    if step.evidence.required
                        && lacks_evidence(event)
                        && !let_through(event, NO_EVIDENCE)
                    {
                        out.push(canon_gate::Violation::new(
                            class,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            without_evidence(prefix, event, workflow, step_id, "marks", "done "),
                        ));
                    }
                    let_through_skips.remove(&step_key);
                    last_done.insert(
                        step_key.clone(),
                        (
                            event.envelope.actor.agent_id.clone(),
                            event
                                .envelope
                                .actor
                                .session_id
                                .as_ref()
                                .map(ToString::to_string),
                        ),
                    );
                    pass_verifiers.remove(&step_key);
                    active_done_events.insert(step_key.clone(), event);
                    active_verify_events.remove(&step_key);
                }
                WorkflowEventKind::Skip => {
                    let_through_skips.remove(&step_key);
                    if !step.skippable && selection.contains(step_id) {
                        let violation = canon_gate::Violation::new(
                            class,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            format!("{prefix}workflow_event {} skips non-skippable step `{step_id}` of `{workflow}` (WORKFLOW_STEP_NOT_SKIPPABLE)", event.event_id),
                        );
                        if let_through(event, NOT_SKIPPABLE) {
                            let_through_skips.insert(step_key.clone(), violation.process());
                        } else {
                            out.push(violation);
                        }
                    }
                    last_done.remove(&step_key);
                    pass_verifiers.remove(&step_key);
                    active_done_events.remove(&step_key);
                    active_verify_events.remove(&step_key);
                }
                WorkflowEventKind::Verify if event.verdict == Some(VerifyVerdict::Pass) => {
                    let independent = step.verify.as_ref().is_none_or(|v| v.independent);
                    let verify_session = event
                        .envelope
                        .actor
                        .session_id
                        .as_ref()
                        .map(ToString::to_string);
                    if independent {
                        if let Some((done_actor, done_session)) = last_done.get(&step_key) {
                            let verify_actor = &event.envelope.actor.agent_id;
                            let same_actor = verify_actor == done_actor;
                            let same_session =
                                verify_session.is_some() && verify_session == *done_session;
                            if same_actor || same_session {
                                out.push(canon_gate::Violation::new(
                                    class,
                                    format!("workflow {change}:{workflow}:{step_id}"),
                                    format!("{prefix}workflow_event {} verifies `{step_id}` of `{workflow}` from the same actor or session that marked it done (WORKFLOW_SELF_VERIFY)", event.event_id),
                                ));
                            }
                        }
                        if step.verify_mode() == VerifyMode::All {
                            match &verify_session {
                                None => {
                                    out.push(canon_gate::Violation::new(
                                        class,
                                        format!("workflow {change}:{workflow}:{step_id}"),
                                        format!("{prefix}workflow_event {} verifies `{step_id}` of `{workflow}` under `verify.mode: all` without an actor `session_id` (WORKFLOW_VERIFY_SESSION_COLLISION)", event.event_id),
                                    ));
                                }
                                Some(sess) => {
                                    let role = event
                                        .workflow_role
                                        .as_deref()
                                        .unwrap_or_default()
                                        .to_string();
                                    let entry = pass_verifiers.entry(step_key.clone()).or_default();
                                    for (other_role, (other_ev, other_sess)) in entry.iter() {
                                        if *other_role != role && other_sess == sess {
                                            out.push(canon_gate::Violation::new(
                                                class,
                                                format!("workflow {change}:{workflow}:{step_id}"),
                                                format!("{prefix}workflow_event {} verifies `{step_id}` of `{workflow}` for role `{role}` using the same session `{sess}` as role `{other_role}` ({other_ev}) (WORKFLOW_VERIFY_SESSION_COLLISION)", event.event_id),
                                            ));
                                        }
                                    }
                                    entry.insert(role, (event.event_id.to_string(), sess.clone()));
                                }
                            }
                        }
                    }
                    let seat = if step.verify_mode() == VerifyMode::All {
                        event.workflow_role.as_deref().unwrap_or_default()
                    } else {
                        ""
                    };
                    active_verify_events
                        .entry(step_key)
                        .or_default()
                        .insert(seat, event);
                }
                WorkflowEventKind::Verify => {
                    last_done.remove(&step_key);
                    pass_verifiers.remove(&step_key);
                    active_done_events.remove(&step_key);
                    active_verify_events.remove(&step_key);
                }
                WorkflowEventKind::Judge | WorkflowEventKind::Retire => {}
            }
        }
        // A version the change released asks for nothing, and takes no record that could answer.
        let released = released.get(&change);
        let is_released =
            |workflow: &str| released.is_some_and(|versions| versions.contains(workflow));
        out.extend(
            let_through_skips
                .into_iter()
                .filter(|((workflow, _), _)| !is_released(workflow))
                .map(|(_, violation)| violation),
        );
        // Re-verify active settling artifact evidence on disk (0.59 F3).
        for ((workflow, step_id), done_event) in active_done_events {
            let Some(step) = defs.effective.get(&workflow).and_then(|e| e.step(&step_id)) else {
                continue;
            };
            // As the skips above: a `done` let through without its evidence has no artifact to verify.
            if step.evidence.required
                && lacks_evidence(done_event)
                && let_through(done_event, NO_EVIDENCE)
            {
                if !is_released(&workflow) {
                    out.push(
                        canon_gate::Violation::new(
                            class,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            without_evidence(
                                prefix, done_event, &workflow, &step_id, "marks", "done ",
                            ),
                        )
                        .process(),
                    );
                }
                continue;
            }
            if step.evidence.kind == "artifact"
                && (step.evidence.required || done_event.evidence.is_some())
                && !is_released(&workflow)
            {
                if let Err(err) = super::artifact::verify_at_gate(
                    repo,
                    done_event.evidence.as_deref(),
                    done_event.evidence_digest.as_deref(),
                    &step.evidence.required_keys,
                    defs.evidence_schema(&step.evidence),
                ) {
                    let (vc, msg) = match err {
                        ArtifactGateError::Stale(m) => (canon_gate::FailureClass::StaleEvidence, m),
                        ArtifactGateError::Malformed(m) => {
                            (canon_gate::FailureClass::MalformedEvidence, m)
                        }
                    };
                    out.push(canon_gate::Violation::new(
                        vc,
                        format!("workflow {change}:{workflow}:{step_id}"),
                        format!("{prefix}workflow_event {}: {msg}", done_event.event_id),
                    ));
                }
            }
        }
        for ((workflow, step_id), verify_events) in active_verify_events {
            let Some(verify_ev) = defs
                .effective
                .get(&workflow)
                .and_then(|e| e.step(&step_id))
                .and_then(|s| s.verify.as_ref())
                .and_then(|v| v.evidence.as_ref())
            else {
                continue;
            };
            if is_released(&workflow) {
                continue;
            }
            for ve in verify_events.into_values() {
                if verify_ev.required && lacks_evidence(ve) && let_through(ve, NO_EVIDENCE) {
                    out.push(
                        canon_gate::Violation::new(
                            class,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            without_evidence(prefix, ve, &workflow, &step_id, "verifies", ""),
                        )
                        .process(),
                    );
                    continue;
                }
                if verify_ev.kind != "artifact" {
                    continue;
                }
                if verify_ev.required || ve.evidence.is_some() {
                    if let Err(err) = super::artifact::verify_at_gate(
                        repo,
                        ve.evidence.as_deref(),
                        ve.evidence_digest.as_deref(),
                        &verify_ev.required_keys,
                        defs.evidence_schema(verify_ev),
                    ) {
                        let (vc, msg) = match err {
                            ArtifactGateError::Stale(m) => {
                                (canon_gate::FailureClass::StaleEvidence, m)
                            }
                            ArtifactGateError::Malformed(m) => {
                                (canon_gate::FailureClass::MalformedEvidence, m)
                            }
                        };
                        out.push(canon_gate::Violation::new(
                            vc,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            format!("{prefix}workflow_event {}: {msg}", ve.event_id),
                        ));
                    }
                }
            }
        }
    }
    out
}

/// Completion checks for one active `change`: when `require_unconditional` is true (a `verifying → shipped` move),
/// `workflows.required: true` enforces scale judgement and at least one completed workflow even when the change has
/// zero workflow events or tags; when false (retrospective `canon gate check` / `canon status` on already-shipped
/// subjects), historical changes that carry no workflow event, tag or brief frontmatter stay valid while every change
/// that entered a workflow must have every selected step settled.
fn change_completion_violations(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
    prefix: &str,
    require_unconditional: bool,
    extra_forced_all: &BTreeSet<String>,
) -> Vec<canon_gate::Violation> {
    if !ctx.defs.configured {
        return Vec::new();
    }
    let events = ctx.change_events(change);
    let tags = change_tags(ctx, change);
    let brief_wf = brief_workflow_tag(repo, change);
    let mut out = Vec::new();
    let mut forced_all: BTreeSet<String> = extra_forced_all.clone();
    // Why a workflow is still required by a path the brief no longer lists, by workflow.
    let mut released_notes: BTreeMap<String, String> = BTreeMap::new();
    if !ctx.defs.config.triggers.is_empty() {
        let (touched, released) = brief_touched_paths(repo, ctx, change).unwrap_or_else(|error| {
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}the `touches` of change `{}`'s brief cannot be read: {}",
                    change.as_str(),
                    error.message()
                ),
            ));
            (Vec::new(), Vec::new())
        });
        if !touched.is_empty() {
            let waived = valid_waived_triggers(&ctx.defs, &events);
            for (trigger, hits) in
                super::define::matching_triggers(&ctx.defs.config.triggers, &touched)
            {
                if waived.contains(&trigger.id) {
                    continue;
                }
                let only_released = hits.iter().all(|hit| released.contains(hit));
                for wf in &trigger.require_workflows {
                    forced_all.insert(wf.0.clone());
                    if only_released {
                        released_notes.entry(wf.0.clone()).or_insert_with(|| {
                            format!(
                                "; trigger `{}` still requires it for `{}`, which the brief's approval or approving review read and `touches` no longer lists: only a new approval accepts a changed list",
                                trigger.id,
                                hits.join("`, `")
                            )
                        });
                    }
                }
            }
        }
    }
    let has_activity =
        !events.is_empty() || !tags.is_empty() || brief_wf.is_some() || !forced_all.is_empty();
    if !require_unconditional && !has_activity {
        return out;
    }
    let judge = super::progress::latest_judge(&events);
    let missing_scale =
        ctx.defs.config.required && ctx.defs.config.scale.is_some() && judge.is_none();
    if missing_scale {
        out.push(canon_gate::Violation::new(
            canon_gate::FailureClass::UncoveredCell,
            format!("workflow {}", change.as_str()),
            format!(
                "{prefix}change `{}` has no scale judgement (WORKFLOW_SCALE_REQUIRED) — run `canon workflows judge {} --level <id> --answer <criterion>=<value>`",
                change.as_str(),
                change.as_str()
            ),
        ).process());
    }
    let level = match ctx.level(change) {
        Ok(level) => level,
        Err(error) => {
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}scale judgement for change `{}` cannot be resolved: {}",
                    change.as_str(),
                    error.message()
                ),
            ));
            None
        }
    };
    // A retired version is asked for only by a scale level, a trigger or the brief; its events and tags ask for nothing.
    let retirements = super::progress::retirements(&events);
    // What cannot be read releases nothing.
    let asked = (!retirements.is_empty())
        .then(|| ctx.asked_for(change).ok())
        .flatten();
    let released: BTreeSet<&str> = retirements
        .keys()
        .copied()
        .filter(|old| {
            !forced_all.contains(*old) && asked.as_ref().is_some_and(|asked| !asked.asks(old))
        })
        .collect();
    let mut followed: Vec<String> = Vec::new();
    for workflow in level
        .iter()
        .flat_map(|l| l.always.iter().map(|w| w.0.clone()))
        .chain(forced_all.iter().cloned())
        .chain(
            events
                .iter()
                .filter_map(|e| e.workflow.clone())
                .chain(tags.iter().map(|t| t.workflow.clone()))
                .chain(retirements.values().filter_map(|e| e.successor.clone()))
                .filter(|workflow| !released.contains(workflow.as_str())),
        )
        .chain(brief_wf)
    {
        if !followed.contains(&workflow) {
            followed.push(workflow);
        }
    }
    if ctx.defs.config.required && followed.is_empty() && !missing_scale {
        out.push(canon_gate::Violation::new(
            canon_gate::FailureClass::UncoveredCell,
            format!("workflow {}", change.as_str()),
            format!(
                "{prefix}change `{}` has no workflow progress while `workflows.required: true` (WORKFLOW_REQUIRED) — run `canon workflows done {} --workflow <id>@<version> --step <step-id>`",
                change.as_str(),
                change.as_str()
            ),
        ).process());
    }
    for workflow in &followed {
        let Some(effective) = ctx.defs.effective.get(workflow) else {
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!("workflow {workflow}"),
                format!(
                    "{prefix}change `{}` follows `{workflow}`, which has no valid effective definition",
                    change.as_str()
                ),
            ));
            continue;
        };
        let forced = forced_all.contains(workflow);
        let progress = if forced {
            let all_steps = super::progress::selected(effective, None);
            super::progress::covered(&ctx.defs, effective, &events, level.as_ref(), &all_steps)
        } else {
            match ctx.progress(change, effective) {
                Ok(progress) => progress,
                Err(error) => {
                    out.push(canon_gate::Violation::new(
                        canon_gate::FailureClass::MalformedEvidence,
                        format!("workflow {}:{workflow}", change.as_str()),
                        format!(
                            "{prefix}workflow progress for `{}` in `{workflow}` cannot be computed: {}",
                            change.as_str(),
                            error.message()
                        ),
                    ));
                    continue;
                }
            }
        };
        for step in progress.steps {
            if forced && step.status == StepStatus::Skipped {
                if let Some(def_step) = effective.step(&step.step) {
                    if !def_step.skippable {
                        let violation = canon_gate::Violation::new(
                            canon_gate::FailureClass::MalformedEvidence,
                            format!("workflow {}:{workflow}:{}", change.as_str(), step.step),
                            format!(
                                "{prefix}change `{}` skipped non-skippable step `{}` in triggered workflow `{workflow}` (WORKFLOW_STEP_NOT_SKIPPABLE)",
                                change.as_str(),
                                step.step
                            ),
                        );
                        let passed = events.iter().any(|e| {
                            let_through(e, NOT_SKIPPABLE)
                                && step.event.as_deref() == Some(&*e.event_id.to_string())
                        });
                        out.push(if passed {
                            violation.process()
                        } else {
                            violation
                        });
                        continue;
                    }
                }
            }
            if step.status.satisfies() {
                continue;
            }
            let or_cover = if super::progress::touched(&events, workflow, &step.step) {
                None
            } else {
                super::progress::could_cover(
                    &ctx.defs,
                    effective,
                    &step.step,
                    followed.iter().map(String::as_str),
                )
            }
            .map_or_default(|c| format!("; or record it under {c}"));
            let detail = match step.status {
                StepStatus::AwaitingVerification => {
                    let pending_note = if step.pending_roles.is_empty() {
                        String::new()
                    } else {
                        format!("; pending roles: {}", step.pending_roles.join(", "))
                    };
                    format!(
                        "{prefix}change `{}` has unverified workflow step `{}` in `{workflow}` (awaiting verification{pending_note}) — verify it from another session with `canon workflows verify {} --workflow {workflow} --step {} --result pass`{or_cover}",
                        change.as_str(),
                        step.step,
                        change.as_str(),
                        step.step
                    )
                }
                StepStatus::Reopened => format!(
                    "{prefix}change `{}` has reopened workflow step `{}` in `{workflow}` (reopened) — settle it again with `canon workflows done {} --workflow {workflow} --step {}`{or_cover}",
                    change.as_str(),
                    step.step,
                    change.as_str(),
                    step.step
                ),
                _ => format!(
                    "{prefix}change `{}` has incomplete workflow step `{}` in `{workflow}` ({}) — complete it with `canon workflows done {} --workflow {workflow} --step {}`{or_cover}",
                    change.as_str(),
                    step.step,
                    step.status.as_str(),
                    change.as_str(),
                    step.step
                ),
            };
            out.push(
                canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}:{workflow}:{}", change.as_str(), step.step),
                    format!(
                        "{detail}{}",
                        released_notes.get(workflow).map_or("", String::as_str)
                    ),
                )
                .process(),
            );
        }
    }
    out
}

/// Workflow guard for `verifying → shipped` (`require_unconditional = true`, unwaivable) and for `canon status`
/// red flags on already-shipped subjects (`require_unconditional = false`).
pub fn ship_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    workflows: &Workflows<'_>,
    judged: &[ChangeId],
    prefix: &str,
    require_unconditional: bool,
) -> Vec<canon_gate::Violation> {
    let config = match workflows.config() {
        Ok(config) => config,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                "workflows",
                format!(
                    "{prefix}the workflow configuration cannot be read: {}",
                    error.message()
                ),
            )]
        }
    };
    if config.root.is_none() {
        return Vec::new();
    }
    let wf_ctx = match workflows.context() {
        Ok(ctx) => ctx,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                "workflows",
                format!(
                    "{prefix}the workflow definitions or events cannot be read: {}",
                    error.message()
                ),
            )]
        }
    };
    let mut out =
        definition_and_lock_violations(&wf_ctx.defs, &BTreeSet::new(), &BTreeSet::new(), prefix);
    let judged_events: Vec<WorkflowEvent> = wf_ctx
        .events
        .iter()
        .filter(|e| judged.contains(&e.change_id) && !gate_ctx.set_aside.is_closed(&e.change_id))
        .cloned()
        .collect();
    let released = released_versions(wf_ctx, &BTreeMap::new());
    out.extend(event_integrity_violations(
        repo,
        Some(&wf_ctx.defs),
        &judged_events,
        prefix,
        &released,
    ));
    out.extend(super::roles::violations(
        wf_ctx,
        |change| judged.contains(change) && !gate_ctx.set_aside.is_closed(change),
        prefix,
        &released,
    ));
    let empty_forced = BTreeSet::new();
    for change in judged {
        if gate_ctx.set_aside.is_closed(change) {
            continue;
        }
        out.extend(change_completion_violations(
            repo,
            wf_ctx,
            change,
            prefix,
            require_unconditional,
            &empty_forced,
        ));
    }
    out
}

/// What `canon gate check` enforces for workflows: definition and `.canon/workflows.lock` integrity (whenever
/// `workflows.root` is configured or any record names a workflow), ledger event integrity (duplicate `seq`,
/// trigger waiver authorization, unapproved `skip` of non-skippable steps, self-`verify`, cross-role session
/// collision, missing required evidence, artifact digest/`requiredKeys`), the `roles` and `separate` rules of the
/// versions each open change has events under ([`super::roles::violations`]), and full step completion for every
/// active change of a `shipped` subject that follows a workflow.
pub fn gate_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
) -> Vec<canon_gate::Violation> {
    gate_violations_with_scope(repo, gate_ctx, None, None)
}

/// [`gate_violations`] extended with PR-level `--diff` paths and/or `--change <CHANGE_ID>` scoping (0.59 F4).
pub fn gate_violations_with_scope(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    diff_paths: Option<&[String]>,
    explicit_change: Option<&ChangeId>,
) -> Vec<canon_gate::Violation> {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let records = gate_ctx.records();
    let events = match super::record::read_events(repo, records) {
        Ok(events) => events,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                class,
                "workflow_event",
                format!("the workflow events cannot be read: {}", error.message()),
            )]
        }
    };
    let tags = TAGGED_KINDS
        .into_iter()
        .filter_map(|kind| records.ledger(kind).ok())
        .flat_map(|read| &read.records)
        .filter_map(|raw| raw.0.get("workflow")?.as_str().map(str::to_string));
    let named: BTreeSet<String> = super::record::named_versions(&events, tags)
        .into_iter()
        .collect();
    let scales: BTreeSet<String> = super::record::judged_scales(&events).into_iter().collect();
    let config = match super::define::config(repo) {
        Ok(config) => config,
        Err(error) => {
            let mut out = event_integrity_violations(repo, None, &events, "", &BTreeMap::new());
            out.push(canon_gate::Violation::new(
                class,
                "workflows",
                format!(
                    "the workflow configuration cannot be read: {}",
                    error.message()
                ),
            ));
            return out;
        }
    };
    if config.root.is_none() && config.triggers.is_empty() && named.is_empty() && scales.is_empty()
    {
        let mut out = event_integrity_violations(repo, None, &events, "", &BTreeMap::new());
        if let Some(change) = explicit_change {
            if !change_exists_in_repo(repo, records, change) {
                out.push(canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}", change.as_str()),
                    format!(
                        "change `{}` does not exist in this repository",
                        change.as_str()
                    ),
                ));
            }
        }
        return out;
    }
    let defs = match Definitions::load(repo) {
        Ok(defs) => defs,
        Err(error) => {
            let mut out = event_integrity_violations(repo, None, &events, "", &BTreeMap::new());
            out.push(canon_gate::Violation::new(
                class,
                "workflows",
                format!(
                    "the workflow definitions cannot be read: {}",
                    error.message()
                ),
            ));
            return out;
        }
    };
    let mut out = definition_and_lock_violations(&defs, &named, &scales, "");
    if defs.configured {
        let flows = FlowChangesIndex::lazy();
        let wf_ctx = Context::new(repo, defs, events, records, &flows);
        // Collect per-change requirements: (require_unconditional, forced_all_workflows). What the diff forces is known
        // before the events are judged, since a retired version it asks for is read again.
        let mut scoped: BTreeMap<ChangeId, (bool, BTreeSet<String>)> = BTreeMap::new();
        let mut scope_violations: Vec<canon_gate::Violation> = Vec::new();
        let mut explicit_valid = false;
        if let Some(change) = explicit_change {
            if !change_exists_in_repo(repo, records, change) {
                scope_violations.push(canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}", change.as_str()),
                    format!(
                        "change `{}` does not exist in this repository",
                        change.as_str()
                    ),
                ));
            } else if gate_ctx.set_aside.is_closed(change) {
                scope_violations.push(canon_gate::Violation::new(
                    class,
                    format!("workflow {}", change.as_str()),
                    format!(
                        "change `{}` is closed (`set_aside`) and cannot satisfy a scoped gate check",
                        change.as_str()
                    ),
                ));
            } else {
                explicit_valid = true;
                scoped
                    .entry(change.clone())
                    .or_insert_with(|| (true, BTreeSet::new()))
                    .0 = true;
            }
        }
        if let Some(paths) = diff_paths {
            let fired = super::define::matching_triggers(&wf_ctx.defs.config.triggers, paths);
            if !fired.is_empty() {
                let candidates: Vec<ChangeId> = if let Some(change) = explicit_change {
                    if explicit_valid {
                        vec![change.clone()]
                    } else {
                        Vec::new()
                    }
                } else {
                    candidate_changes_from_diff(repo, gate_ctx, paths)
                };
                for (trigger, hits) in fired {
                    let req_list: Vec<&str> = trigger
                        .require_workflows
                        .iter()
                        .map(|w| w.0.as_str())
                        .collect();
                    if candidates.is_empty() {
                        if explicit_change.is_none() {
                            let sample: Vec<&str> =
                                hits.iter().take(3).map(String::as_str).collect();
                            scope_violations.push(canon_gate::Violation::new(
                                canon_gate::FailureClass::UncoveredCell,
                                format!("workflow trigger:{}", trigger.id),
                                format!(
                                    "diff matched workflow trigger `{}` (files: {}) requiring [{}], but no change was named or found in the diff — pass `--change <slug>` or include the change's workflow events",
                                    trigger.id,
                                    sample.join(", "),
                                    req_list.join(", ")
                                ),
                            ).process());
                        }
                        continue;
                    }
                    for change in &candidates {
                        let ch_events = wf_ctx.change_events(change);
                        let waived = valid_waived_triggers(&wf_ctx.defs, &ch_events);
                        if waived.contains(&trigger.id) {
                            continue;
                        }
                        let entry = scoped
                            .entry(change.clone())
                            .or_insert_with(|| (true, BTreeSet::new()));
                        entry.0 = true;
                        for wf in &trigger.require_workflows {
                            entry.1.insert(wf.0.clone());
                        }
                    }
                }
            }
        }
        for change in shipped_judged(repo, gate_ctx, &flows) {
            scoped
                .entry(change)
                .or_insert_with(|| (false, BTreeSet::new()));
        }
        let released = released_versions(&wf_ctx, &scoped);
        out.extend(event_integrity_violations(
            repo,
            Some(&wf_ctx.defs),
            &wf_ctx.events,
            "",
            &released,
        ));
        out.extend(super::roles::violations(
            &wf_ctx,
            |change| !gate_ctx.set_aside.is_closed(change),
            "",
            &released,
        ));
        out.append(&mut scope_violations);
        for (change, (require_unconditional, forced_all)) in scoped {
            out.extend(change_completion_violations(
                repo,
                &wf_ctx,
                &change,
                "",
                require_unconditional,
                &forced_all,
            ));
        }
    } else {
        out.extend(event_integrity_violations(
            repo,
            Some(&defs),
            &events,
            "",
            &BTreeMap::new(),
        ));
    }
    out
}

/// The versions `change` released, `events` being its events: retired, and no scale level, trigger or brief asks for them. A
/// level or a brief that cannot be read releases nothing: the records are judged again, and completion says why.
pub fn released_of(
    ctx: &Context<'_>,
    change: &ChangeId,
    events: &[WorkflowEvent],
) -> BTreeSet<String> {
    let retired = super::progress::retirements(events);
    if retired.is_empty() {
        return BTreeSet::new();
    }
    let Ok(asked) = ctx.asked_for(change) else {
        return BTreeSet::new();
    };
    retired
        .into_keys()
        .filter(|old| !asked.asks(old))
        .map(str::to_string)
        .collect()
}

/// The versions each change released ([`released_of`]): the gate judges no record of them again. A version the diff's
/// `forced` triggers ask for is not released.
fn released_versions(
    ctx: &Context<'_>,
    forced: &BTreeMap<ChangeId, (bool, BTreeSet<String>)>,
) -> BTreeMap<String, BTreeSet<String>> {
    let retiring: BTreeSet<&ChangeId> = ctx
        .events
        .iter()
        .filter(|event| event.event == WorkflowEventKind::Retire)
        .map(|event| &event.change_id)
        .collect();
    retiring
        .into_iter()
        .map(|change| {
            let mut released = released_of(ctx, change, &ctx.change_events(change));
            if let Some((_, asked)) = forced.get(change) {
                released.retain(|old| !asked.contains(old));
            }
            (change.as_str().to_string(), released)
        })
        .collect()
}

/// The changes every `canon gate check` judges: those that govern a shipped subject, closed ones left out.
fn shipped_judged(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    flows: &FlowChangesIndex,
) -> BTreeSet<ChangeId> {
    let mut judged = BTreeSet::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
        if subject.status != SubjectStatus::Shipped {
            continue;
        }
        let changes = canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject);
        let governing = crate::brief::governing(repo, gate_ctx, flows, subject, &changes);
        judged.extend(
            governing
                .judged()
                .into_iter()
                .filter(|change| !gate_ctx.set_aside.is_closed(change)),
        );
    }
    judged
}

/// The changes a plain `canon gate check` did not judge and `--change` would fail: not closed, not governing a shipped
/// subject, with a workflow event of their own and an unsettled step (#380). Empty when the workflows cannot be read: the
/// check has already failed on that.
pub fn unjudged_unsettled(repo: &Path, gate_ctx: &canon_gate::GateContext) -> Vec<ChangeId> {
    let records = gate_ctx.records();
    let (Ok(events), Ok(defs)) = (
        super::record::read_events(repo, records),
        Definitions::load(repo),
    ) else {
        return Vec::new();
    };
    if !defs.configured {
        return Vec::new();
    }
    let with_events: BTreeSet<ChangeId> = events.iter().map(|e| e.change_id.clone()).collect();
    if with_events.is_empty() {
        return Vec::new();
    }
    let flows = FlowChangesIndex::lazy();
    let judged = shipped_judged(repo, gate_ctx, &flows);
    let wf_ctx = Context::new(repo, defs, events, records, &flows);
    with_events
        .into_iter()
        .filter(|change| !judged.contains(change) && !gate_ctx.set_aside.is_closed(change))
        .filter(|change| {
            !change_completion_violations(repo, &wf_ctx, change, "", true, &BTreeSet::new())
                .is_empty()
        })
        .collect()
}

/// The check of a tag given to a tagged command (module doc of [`super::record`]). `tolerance` is the command's: what
/// advisory mode may let its record past.
pub fn check_tag(
    repo: &Path,
    workflow: Option<&str>,
    step: Option<&str>,
    changes: &[ChangeId],
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<(String, String)>, CliError> {
    super::record::check_tag(
        repo,
        &Tag {
            workflow: workflow.map(str::to_string),
            step: step.map(str::to_string),
        },
        changes,
        tolerance,
    )
}

/// The `workflow:` and `step:` frontmatter keys of `change`'s brief (F3), for `canon briefs check` and every reader
/// that judges a brief through it. A brief still awaiting its answer is checked like a tag (required mode, version,
/// step, judgement, order); an approved one only for a workflow and step that still resolve, since the change's
/// progress after the approval (a revise loop) says nothing about where the brief was written. `tolerance` is that of the
/// write the brief is read for (`canon reviews brief`); checking or approving a brief lets nothing through.
pub fn check_brief_tag(
    repo: &Path,
    change: &ChangeId,
    text: &str,
    approved: bool,
    tolerance: &mut Tolerance<'_>,
) -> Result<(), CliError> {
    let tag = canon_ingest::brief::parse(text)
        .frontmatter
        .and_then(|frontmatter| frontmatter.tag)
        .map_or_else(Tag::default, |tag| Tag {
            workflow: tag.workflow,
            step: tag.step,
        });
    // The refusal names the frontmatter keys, not the flags of a tagged command; `briefs check` has no such argument,
    // so the refusal carries no field.
    let spell = |message: &str| {
        format!(
            "the brief's frontmatter: {}",
            message
                .replace("--workflow", "`workflow:`")
                .replace("--step", "`step:`")
        )
    };
    let in_brief = |error: CliError| {
        let mut renewed = crate::cli_error::refused(error.code(), spell(error.message()))
            .expected(error.expected_values().iter().cloned());
        if let Some(reason) = error.reason_name() {
            renewed = renewed.reason(reason);
        }
        renewed.hint(atip::Hint::text(format!(
            "set `workflow: <id>@<version>` and `step: <step-id>` in the frontmatter of the brief of `{}` to a defined workflow and step (`canon workflows show <id>@<version>` lists its steps), then run the command again",
            change.as_str()
        )))
    };
    if !approved {
        return tolerance
            .spelled(spell, |tolerance| {
                super::record::check_tag(repo, &tag, std::slice::from_ref(change), tolerance)
            })
            .map(drop)
            .map_err(in_brief);
    }
    match (&tag.workflow, &tag.step) {
        (Some(workflow), Some(step)) => {
            let defs = Definitions::load(repo)?;
            let effective = defs.resolve(workflow).map_err(in_brief)?;
            Definitions::step(effective, step)
                .map(drop)
                .map_err(in_brief)
        }
        _ => Ok(()),
    }
}
