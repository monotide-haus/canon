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
use canon_model::files::workflow::{EvidenceSpec, ScaleLevel, VerifyMode};
use canon_model::{
    ChangeId, RecordKind, SessionOrigin, SubjectStatus, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::artifact::ArtifactGateError;
use super::define::{Definitions, LockState, Problem, Step, LOCK_FILE};
use super::progress::{Settling, StepProgress, StepStatus, WorkflowProgress};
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
        warnings: defs
            .warnings
            .iter()
            .chain(&defs.condition_warnings)
            .cloned()
            .collect(),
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
    for (code, warnings) in [
        ("WORKFLOW_BRANCHES_REQUIRED", &defs.warnings),
        ("WORKFLOW_CONDITION_UNCHECKED", &defs.condition_warnings),
    ] {
        for warning in warnings {
            crate::json_out::warn(
                code,
                format!(
                    "canon workflows check: warning: {}{}",
                    warning.line(),
                    crate::served::within(&warning.file)
                ),
            );
        }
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
            .hint(atip::Hint::text(format!("restore {} and put the change in a new version file (a new rule in a new schema file it names), then run `canon workflows lock`", super::define::restore(&changed.file))))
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
        .hint(atip::Hint::text(crate::served::or(
            "run `canon workflows lock` and commit .canon/workflows.lock with the definitions",
            "run `canon workflows lock`",
        )))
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

// ------------------------------------------------------------------------------------------------ get

/// `canon workflows get`: a version as written, or its effective steps.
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

/// `canon workflows get <ID> [--effective]`.
pub fn run_get(repo: &Path, workflow: &str, effective: bool, json: bool) -> u8 {
    const CMD: &str = "canon workflows get";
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
        crate::json_out::data("workflows get", &report);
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
    if let Some(when) = &step.not_needed_when {
        match (&when.key, &when.equals) {
            (Some(key), Some(equals)) => println!(
                "      not needed when: every receipt of {} holds {equals} under {key}",
                when.step
            ),
            _ => println!("      not needed when: {} is done", when.step),
        }
    }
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
    /// What writers who did not see each other recorded, where it matters: records of one `seq` of which one replaces the
    /// other or may rest on it, and verifications of a `done` that does not count, each with the call that settles it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub concurrent: Vec<String>,
}

impl crate::reports::Report for WorkflowStatusReport {
    /// 1.1 (0.62): the optional `retired`. 1.2 (0.63.1): the optional `concurrent`. 1.3 (0.69): how a session was
    /// known (`session_origin` on an event's actor, `sessionOrigin` on the judgement and a retirement).
    const SCHEMA_VERSION: &'static str = "1.3";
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
        session_origin: j.envelope.actor.session_origin,
        at: j.envelope.at.to_rfc3339(),
        event: j.event_id.to_string(),
    });
    let concurrent = super::concurrent::notes(ctx, change, &events);
    Ok(WorkflowStatusReport {
        change: change.as_str().to_string(),
        judgement,
        workflows,
        events,
        tags,
        retired,
        concurrent,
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
                step.covered_by
                    .as_ref()
                    .map_or_default(|c| format!("  via {c}")),
                sessions_of(step, &report.events)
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
    for note in &report.concurrent {
        println!("  concurrent: {note}");
    }
    0
}

/// How the sessions of a done step's `done` and of its passing verifications were known, to end its line; empty for any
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

// ------------------------------------------------------------------------------------------------ the gate

/// The `workflow:` frontmatter key of `change`'s brief, when present.
pub fn brief_workflow_tag(repo: &Path, change: &ChangeId) -> Option<String> {
    let path = crate::brief::canon_brief(repo, change)?;
    let text = canon_store::eio::read_to_string(&path).ok()?;
    canon_ingest::brief::parse(&text)
        .frontmatter
        .and_then(|frontmatter| frontmatter.tag)
        .and_then(|tag| tag.workflow)
}

/// The `workflow:` tag of `change`'s brief as its approval read it.
pub(crate) fn approved_workflow_tag(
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
pub fn brief_touched_paths(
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

/// The trigger `event` waives, for good (`waived_trigger`) or for one pull request (`waived_once`).
fn waived_trigger(event: &WorkflowEvent) -> Option<&str> {
    event
        .waived_trigger
        .as_deref()
        .or(event.waived_once.as_deref())
}

/// The `workflow_event` records among `events` that validly waive a trigger (0.59 F1), with the trigger's id.
fn valid_waivers<'a>(
    defs: &'a Definitions,
    events: &'a [WorkflowEvent],
) -> impl Iterator<Item = (&'a str, &'a WorkflowEvent)> {
    events.iter().filter_map(|event| {
        let trigger_id = waived_trigger(event)?;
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
        (role_ok && rationale_ok).then_some((trigger.id.as_str(), event))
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
fn released_by_waiver<'a>(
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

/// The workflows `change` follows, in the order they are reported: the ones its scale level always runs, the `forced`
/// ones, the ones its events, tags and retirements name (a retired version nothing asks for left out), and its brief's.
fn followed_workflows(
    ctx: &Context<'_>,
    change: &ChangeId,
    events: &[WorkflowEvent],
    level: Option<&ScaleLevel>,
    forced: &BTreeSet<String>,
    brief: Option<String>,
) -> Vec<String> {
    let tags = change_tags(ctx, change);
    // A retired version is asked for only by a scale level, a trigger or the brief; its events and tags ask for nothing.
    let retirements = super::progress::retirements(events);
    // What cannot be read releases nothing.
    let asked = (!retirements.is_empty())
        .then(|| ctx.asked_for(change).ok())
        .flatten();
    let released: BTreeSet<&str> = retirements
        .keys()
        .copied()
        .filter(|old| {
            !forced.contains(*old) && asked.as_ref().is_some_and(|asked| !asked.asks(old))
        })
        .collect();
    let mut followed: Vec<String> = Vec::new();
    for workflow in level
        .iter()
        .flat_map(|l| l.always.iter().map(|w| w.0.clone()))
        .chain(forced.iter().cloned())
        .chain(
            events
                .iter()
                .filter_map(|e| e.workflow.clone())
                .chain(tags.iter().map(|t| t.workflow.clone()))
                .chain(retirements.values().filter_map(|e| e.successor.clone()))
                .filter(|workflow| !released.contains(workflow.as_str())),
        )
        .chain(brief)
    {
        if !followed.contains(&workflow) {
            followed.push(workflow);
        }
    }
    followed
}

/// What the handover check of a receiving step asks of `change` (0.62.3 F6, F7): the workflows it follows, and the ones
/// a waiver released from it. A requirement raised only by a pull request's files is not seen: no range is read here.
pub(crate) fn handover_workflows(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
) -> Result<(Vec<String>, BTreeSet<String>), CliError> {
    let events = ctx.change_events(change);
    let level = ctx.level(change)?;
    let brief = brief_workflow_tag(repo, change);
    let waived = valid_waived_triggers(&ctx.defs, &events);
    let (touched, _) = brief_touched_paths(repo, ctx, change)?;
    let forced: BTreeSet<String> =
        super::define::matching_triggers(&ctx.defs.config.triggers, &touched)
            .into_iter()
            .filter(|(trigger, _)| !waived.contains(&trigger.id))
            .flat_map(|(trigger, _)| trigger.require_workflows.iter().map(|w| w.0.clone()))
            .collect();
    let released = released_by_waiver(
        &ctx.defs,
        &waived,
        level.as_ref(),
        brief.as_deref(),
        &forced,
    )
    .into_keys()
    .map(str::to_string)
    .collect();
    let followed = followed_workflows(ctx, change, &events, level.as_ref(), &forced, brief);
    Ok((followed, released))
}

/// One field of the record file at `path`, when the file is there and parses.
fn record_field(repo: &Path, path: &str, field: &str) -> Option<String> {
    let text = canon_store::eio::read_to_string(repo.join(path)).ok()?;
    let value = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    Some(value.get(field)?.as_str()?.to_string())
}

/// Candidate changes appearing in `diff_paths` via `.canon/changes/<slug>/...` or
/// `.canon/ledger/kind=workflow_event/...`.
fn change_id_from_ledger_path(repo: &Path, path: &str) -> Option<ChangeId> {
    if let Some(cid) = record_field(repo, path, "change_id").and_then(|s| ChangeId::parse(&s).ok())
    {
        return Some(cid);
    }
    let file_name = path.rsplit('/').next()?;
    let (slug, _) = file_name.split_once('_')?;
    ChangeId::parse(slug).ok()
}

/// The changes of a diff: those whose brief or workflow records it holds, closed ones left out, and apart from them the
/// ones left out because their subject is shipped, each with that subject.
fn candidate_changes_from_diff(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    diff_paths: &[String],
) -> (Vec<ChangeId>, Vec<(ChangeId, String)>) {
    let mut shipped_changes: BTreeMap<String, String> = BTreeMap::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
        if subject.status == SubjectStatus::Shipped {
            for cid in canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject) {
                shipped_changes
                    .entry(cid.as_str().to_string())
                    .or_insert_with(|| subject.subject_id.as_str().to_string());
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
    let mut left_out = Vec::new();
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
        let Some(cid) = candidate else {
            continue;
        };
        if gate_ctx.set_aside.is_closed(&cid) || !seen.insert(cid.as_str().to_string()) {
            continue;
        }
        match shipped_changes.get(cid.as_str()) {
            Some(subject) if !new_changes_in_diff.contains(cid.as_str()) => {
                left_out.push((cid, subject.clone()));
            }
            _ => out.push(cid),
        }
    }
    (out, left_out)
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

/// What `gate check` says of `workflow_event` records: what is wrong with one record by itself (a trigger waiver, a
/// `retire` event that retires nothing), and what is wrong with the events that settle a step now
/// ([`super::progress::settling`]): a `skip` of a `skippable: false` step, self-verification (`verify` from the same actor
/// or session as `done`), cross-role session reuse or a missing session under `verify.mode: all`
/// (`WORKFLOW_VERIFY_SESSION_COLLISION`), missing required evidence on a `done`, and artifact
/// digest/`requiredKeys`/`schema` re-verification. A version in `released` (by change, [`released_versions`]) has no
/// artifact to verify. An event advisory mode let through is judged as a process problem.
fn event_violations(
    repo: &Path,
    defs: &Definitions,
    events: &[WorkflowEvent],
    prefix: &str,
    released: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<canon_gate::Violation> {
    let mut out = Vec::new();
    let mut by_change: BTreeMap<&str, Vec<WorkflowEvent>> = BTreeMap::new();
    for event in events {
        by_change
            .entry(event.change_id.as_str())
            .or_default()
            .push(event.clone());
    }
    for (change, change_events) in by_change {
        let level = defs
            .scale
            .as_ref()
            .and_then(|s| s.def.as_ref())
            .and_then(|scale| super::progress::judged_level(&change_events, scale));
        for event in &change_events {
            record_violations(defs, change, event, prefix, &mut out);
        }
        let released = released.get(change);
        let workflows: BTreeSet<&str> = change_events
            .iter()
            .filter_map(|e| e.workflow.as_deref())
            .collect();
        for effective in workflows
            .into_iter()
            .filter_map(|workflow| defs.effective.get(workflow))
        {
            let selection = super::progress::selected(effective, level);
            for settled in super::progress::settling(effective, &change_events) {
                let standing = Standing {
                    repo,
                    defs,
                    prefix,
                    released: released
                        .is_some_and(|versions| versions.contains(&effective.workflow)),
                    workflow: &effective.workflow,
                    subject: format!(
                        "workflow {change}:{}:{}",
                        effective.workflow, settled.step.id
                    ),
                };
                if settled.event.event == WorkflowEventKind::Skip {
                    if selection.contains(&settled.step.id) {
                        standing.skip(&settled, &mut out);
                    }
                } else {
                    standing.done(&settled, &mut out);
                    standing.independence(&settled, &mut out);
                    standing.pass_evidence(&settled, &mut out);
                }
            }
        }
    }
    out
}

/// What is wrong with one record whatever the other events say: a `retire` that retires nothing, a trigger waiver that
/// waives nothing it may.
fn record_violations(
    defs: &Definitions,
    change: &str,
    event: &WorkflowEvent,
    prefix: &str,
    out: &mut Vec<canon_gate::Violation>,
) {
    let mut report = |subject: String, detail: String| {
        out.push(canon_gate::Violation::new(
            canon_gate::FailureClass::MalformedEvidence,
            subject,
            format!("{prefix}workflow_event {} {detail}", event.event_id),
        ));
    };
    if event.event == WorkflowEventKind::Retire && !super::progress::well_formed_retirement(event) {
        report(
            format!("workflow {change}"),
            format!(
                "retires `{}` for `{}` without a newer version of the same workflow and a rationale; it retires nothing",
                event.workflow.as_deref().unwrap_or_default(),
                event.successor.as_deref().unwrap_or_default()
            ),
        );
        return;
    }
    let Some(trigger_id) = waived_trigger(event) else {
        return;
    };
    let subject = format!("workflow {change}:trigger:{trigger_id}");
    if event.event != WorkflowEventKind::Skip || event.workflow.is_some() || event.step.is_some() {
        return report(
            subject,
            format!("waives trigger `{trigger_id}` with invalid event kind or non-empty workflow/step (WORKFLOW_TRIGGER_WAIVE_INVALID)"),
        );
    }
    if event.waived_trigger.is_some() && event.waived_once.is_some() {
        return report(
            subject,
            "sets both `waived_trigger` and `waived_once` (WORKFLOW_TRIGGER_WAIVE_INVALID)"
                .to_string(),
        );
    }
    let Some(trigger) = defs.config.triggers.iter().find(|t| t.id == trigger_id) else {
        return report(
            subject,
            format!("waives unknown trigger `{trigger_id}` (WORKFLOW_TRIGGER_UNKNOWN)"),
        );
    };
    if trigger.waive_roles.is_empty() {
        return report(
            subject,
            format!("waives unwaivable trigger `{trigger_id}` (`waive_roles` is empty) (WORKFLOW_TRIGGER_UNWAIVABLE)"),
        );
    }
    let role = event.workflow_role.as_deref();
    if !role.is_some_and(|r| trigger.waive_roles.iter().any(|allowed| allowed == r)) {
        return report(
            subject,
            format!(
                "waives trigger `{trigger_id}` with unauthorized role `{}` (allowed: {}) (WORKFLOW_ROLE_MISMATCH)",
                role.unwrap_or("<none>"),
                trigger.waive_roles.join(", ")
            ),
        );
    }
    if event
        .rationale
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
    {
        report(
            subject,
            format!("waives trigger `{trigger_id}` with a blank rationale"),
        );
    }
}

/// The events that settle one step now, as the gate judges them.
struct Standing<'a> {
    repo: &'a Path,
    defs: &'a Definitions,
    prefix: &'a str,
    /// The change released the version: it asks for nothing, and takes no record that could answer.
    released: bool,
    workflow: &'a str,
    /// `workflow <change>:<workflow>:<step>`.
    subject: String,
}

impl Standing<'_> {
    fn violation(&self, detail: String) -> canon_gate::Violation {
        canon_gate::Violation::new(
            canon_gate::FailureClass::MalformedEvidence,
            self.subject.clone(),
            detail,
        )
    }

    /// A process problem of a released version is not said.
    fn process(&self, detail: String, out: &mut Vec<canon_gate::Violation>) {
        if !self.released {
            out.push(self.violation(detail).process());
        }
    }

    fn skip(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let (step, event) = (settled.step, settled.event);
        // Whether a `skip` of a step with a condition settles it is progress's to say: while needed it is pending.
        if step.skippable || step.not_needed_when.is_some() {
            return;
        }
        let detail = format!("{}workflow_event {} skips non-skippable step `{}` of `{}` (WORKFLOW_STEP_NOT_SKIPPABLE)", self.prefix, event.event_id, step.id, self.workflow);
        if let_through(event, NOT_SKIPPABLE) {
            self.process(detail, out);
        } else {
            out.push(self.violation(detail));
        }
    }

    /// The evidence of the `done`: present where required, and its artifact as it was recorded (0.59 F3).
    fn done(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let (step, event) = (settled.step, settled.event);
        let lacking = step.evidence.required && lacks_evidence(event);
        // a `done` let through without its evidence has no artifact to verify
        let passed = lacking && let_through(event, NO_EVIDENCE);
        if lacking {
            let detail = without_evidence(
                self.prefix,
                event,
                self.workflow,
                &step.id,
                "marks",
                "done ",
            );
            if passed {
                self.process(detail, out);
            } else {
                out.push(self.violation(detail));
            }
        }
        if !passed && (step.evidence.required || event.evidence.is_some()) {
            self.artifact(event, &step.evidence, out);
        }
    }

    /// Each pass of the `done` comes from another writer than the `done` and, under `verify.mode: all`, each role's from
    /// its own session.
    fn independence(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let step = settled.step;
        if !step.verify.as_ref().is_none_or(|v| v.independent) {
            return;
        }
        let (prefix, workflow, id) = (self.prefix, self.workflow, &step.id);
        let doer = &settled.event.envelope.actor;
        let mut sessions: Vec<(&str, &str, WorkflowEventId)> = Vec::new();
        // a superseded pass still says who verified: a later one does not hide a self-verification
        for pass in &settled.every_pass {
            let writer = &pass.envelope.actor;
            let session = writer
                .session_id
                .as_ref()
                .map(canon_model::SessionId::as_str);
            if writer.agent_id == doer.agent_id
                || (session.is_some() && writer.session_id == doer.session_id)
            {
                out.push(self.violation(format!("{prefix}workflow_event {} verifies `{id}` of `{workflow}` from the same actor or session that marked it done (WORKFLOW_SELF_VERIFY)", pass.event_id)));
            }
            if step.verify_mode() != VerifyMode::All {
                continue;
            }
            let Some(session) = session else {
                out.push(self.violation(format!("{prefix}workflow_event {} verifies `{id}` of `{workflow}` under `verify.mode: all` without an actor `session_id` (WORKFLOW_VERIFY_SESSION_COLLISION)", pass.event_id)));
                continue;
            };
            let role = pass.workflow_role.as_deref().unwrap_or_default();
            for (other_role, _, other) in
                sessions.iter().filter(|(other_role, other_session, _)| {
                    *other_role != role && *other_session == session
                })
            {
                out.push(self.violation(format!("{prefix}workflow_event {} verifies `{id}` of `{workflow}` for role `{role}` using the same session `{session}` as role `{other_role}` ({other}) (WORKFLOW_VERIFY_SESSION_COLLISION)", pass.event_id)));
            }
            sessions.retain(|(other_role, _, _)| *other_role != role);
            sessions.push((role, session, pass.event_id));
        }
    }

    /// The evidence of the counted passes.
    fn pass_evidence(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let step = settled.step;
        let Some(spec) = step.verify.as_ref().and_then(|v| v.evidence.as_ref()) else {
            return;
        };
        if self.released {
            return;
        }
        for pass in &settled.passes {
            if spec.required && lacks_evidence(pass) && let_through(pass, NO_EVIDENCE) {
                let detail =
                    without_evidence(self.prefix, pass, self.workflow, &step.id, "verifies", "");
                self.process(detail, out);
            } else if spec.required || pass.evidence.is_some() {
                self.artifact(pass, spec, out);
            }
        }
    }

    fn artifact(
        &self,
        event: &WorkflowEvent,
        spec: &EvidenceSpec,
        out: &mut Vec<canon_gate::Violation>,
    ) {
        if spec.kind != "artifact" || self.released {
            return;
        }
        let Err(err) = super::artifact::verify_at_gate(
            self.repo,
            event.evidence.as_deref(),
            event.evidence_digest.as_deref(),
            &spec.required_keys,
            self.defs.evidence_schema(spec),
        ) else {
            return;
        };
        let (class, message) = match err {
            ArtifactGateError::Stale(m) => (canon_gate::FailureClass::StaleEvidence, m),
            ArtifactGateError::Malformed(m) => (canon_gate::FailureClass::MalformedEvidence, m),
        };
        out.push(canon_gate::Violation::new(
            class,
            self.subject.clone(),
            format!(
                "{}workflow_event {}: {message}",
                self.prefix, event.event_id
            ),
        ));
    }
}

/// What `gate check` says without failing of the records of writers who did not see each other
/// ([`super::concurrent`]), for every change that is not closed.
pub fn concurrent_notes(repo: &Path, gate_ctx: &canon_gate::GateContext) -> Vec<String> {
    let records = gate_ctx.records();
    // events that cannot be read are a violation of the gate's own, said there
    let Ok(events) = super::record::read_events(repo, records) else {
        return Vec::new();
    };
    if !super::concurrent::possible(&events) {
        return Vec::new();
    }
    let Ok(defs) = Definitions::load(repo) else {
        return Vec::new();
    };
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::new(repo, defs, events, records, &flows);
    let changes: BTreeSet<&ChangeId> = ctx.events.iter().map(|e| &e.change_id).collect();
    changes
        .into_iter()
        .filter(|change| !gate_ctx.set_aside.is_closed(change))
        .flat_map(|change| super::concurrent::notes(&ctx, change, &ctx.change_events(change)))
        .collect()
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
    // Why a workflow is still asked although nothing a reader sees asks for it any more, by workflow.
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let waived = valid_waived_triggers(&ctx.defs, &events);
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
                        notes.entry(wf.0.clone()).or_insert_with(|| {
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
    let judge = super::progress::latest_judge(&events, None);
    let missing_scale =
        ctx.defs.config.required && ctx.defs.config.scale.is_some() && judge.is_none();
    if missing_scale {
        let command = format!(
            "canon workflows judge {} --level <id> --answer <criterion>=<value>",
            change.as_str()
        );
        out.push(
            canon_gate::Violation::new(
                canon_gate::FailureClass::UncoveredCell,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}change `{}` has no scale judgement (WORKFLOW_SCALE_REQUIRED) — run `{command}`",
                    change.as_str()
                ),
            )
            .with_command(command)
            .process(),
        );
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
    let released = released_by_waiver(
        &ctx.defs,
        &waived,
        level.as_ref(),
        brief_wf.as_deref(),
        &forced_all,
    );
    let followed = followed_workflows(ctx, change, &events, level.as_ref(), &forced_all, brief_wf);
    for (workflow, trigger) in released {
        notes.entry(workflow.to_string()).or_insert_with(|| {
            format!("; trigger `{trigger}` is waived for this change, and `{workflow}` stays asked because the change has records of it: a waiver discards no record")
        });
    }
    if ctx.defs.config.required && followed.is_empty() && !missing_scale {
        let command = format!(
            "canon workflows done {} --workflow <id>@<version> --step <step-id>",
            change.as_str()
        );
        out.push(
            canon_gate::Violation::new(
                canon_gate::FailureClass::UncoveredCell,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}change `{}` has no workflow progress while `workflows.required: true` (WORKFLOW_REQUIRED) — run `{command}`",
                    change.as_str()
                ),
            )
            .with_command(command)
            .process(),
        );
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
            super::progress::covered(
                repo,
                &ctx.defs,
                effective,
                &events,
                level.as_ref(),
                &all_steps,
            )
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
            let of_step = |verb: &str| {
                format!(
                    "canon workflows {verb} {} --workflow {workflow} --step {}",
                    change.as_str(),
                    step.step
                )
            };
            // The refusal names the step; the next step of `canon status` also names what the definition asks of whoever takes it.
            let asked = |verb: &str, roles: &[String], evidence: Option<&EvidenceSpec>| {
                let mut command = of_step(verb);
                if verb == "verify" {
                    command.push_str(" --result <pass|fail>");
                }
                if let Some(evidence) = evidence.filter(|evidence| evidence.required) {
                    command.push_str(&format!(" --evidence <{}>", evidence.kind.as_str()));
                }
                match roles {
                    [] => {}
                    [role] => command.push_str(&format!(" --workflow-role {role}")),
                    roles => command.push_str(&format!(" --workflow-role <{}>", roles.join("|"))),
                }
                command + " --actor <unit> --session <session>"
            };
            let defined = effective.step(&step.step);
            // A workflow names roles of its own; one that is canon's too says whose step it is.
            let canons = |roles: &[String]| {
                roles
                    .iter()
                    .find(|role| crate::role::Role::parse(role).is_some())
                    .cloned()
            };
            let (detail, command, role) = match step.status {
                StepStatus::AwaitingVerification => {
                    let pending_note = if step.pending_roles.is_empty() {
                        String::new()
                    } else {
                        format!("; pending roles: {}", step.pending_roles.join(", "))
                    };
                    let listed = defined.map_or_else(Vec::new, Step::verify_roles);
                    let roles = if step.pending_roles.is_empty() {
                        &listed
                    } else {
                        &step.pending_roles
                    };
                    let evidence = defined
                        .and_then(|step| step.verify.as_ref())
                        .and_then(|verify| verify.evidence.as_ref());
                    (
                        format!(
                            "{prefix}change `{}` has unverified workflow step `{}` in `{workflow}` (awaiting verification{pending_note}) — verify it from another session with `{} --result pass`{or_cover}",
                            change.as_str(),
                            step.step,
                            of_step("verify")
                        ),
                        asked("verify", roles, evidence),
                        canons(roles),
                    )
                }
                status => {
                    let roles = defined.map_or(&[][..], |step| step.role.as_slice());
                    let (state, verb) = if status == StepStatus::Reopened {
                        ("reopened", "settle it again")
                    } else {
                        ("incomplete", "complete it")
                    };
                    (
                        format!(
                            "{prefix}change `{}` has {state} workflow step `{}` in `{workflow}` ({}) — {verb} with `{}`{or_cover}",
                            change.as_str(),
                            step.step,
                            status.as_str(),
                            of_step("done")
                        ),
                        asked("done", roles, defined.map(|step| &step.evidence)),
                        canons(roles),
                    )
                }
            };
            out.push(
                canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}:{workflow}:{}", change.as_str(), step.step),
                    format!("{detail}{}", notes.get(workflow).map_or("", String::as_str)),
                )
                .with_step(command, role)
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
    out.extend(event_violations(
        repo,
        &wf_ctx.defs,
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

/// A requirement of a pull request that a waiver is among the answers to (0.62.3): a waiver speaks for the other changes
/// of the pull request, so a check that passes on it says whose it is.
#[derive(Debug, Clone)]
pub struct WaivedRequirement {
    pub trigger: String,
    pub change: ChangeId,
    pub role: String,
    pub rationale: String,
}

/// One change of a pull request as its triggers judge it.
struct Candidate {
    change: ChangeId,
    events: Vec<WorkflowEvent>,
    waived: BTreeSet<String>,
    /// Finished before the pull request, which records nothing on it: it is asked nothing.
    finished: bool,
}

/// What the triggers a pull request fires ask of its changes.
#[derive(Default)]
struct DiffDemands {
    /// The workflows of an unmet trigger, on each change that still owes it.
    forced: BTreeMap<ChangeId, BTreeSet<String>>,
    /// The changes asked for what they started or claim, whatever the others answered.
    own: Vec<ChangeId>,
    /// Every workflow a fired trigger names and a change did not waive: a retired version among them is read again.
    asked: BTreeMap<ChangeId, BTreeSet<String>>,
    /// What the report of a forced step ends with, by change and workflow.
    notes: BTreeMap<ChangeId, BTreeMap<String, String>>,
    /// The unmet triggers no change is left to ask.
    violations: Vec<canon_gate::Violation>,
    waived: Vec<WaivedRequirement>,
}

/// The records that settle every step of the `required` workflows as a trigger asks for them (every step selected, a
/// skip only of a step that lets itself be skipped); `None` while one is open.
fn steps_answer(
    ctx: &Context<'_>,
    candidate: &Candidate,
    required: &[&str],
) -> Option<Vec<String>> {
    let level = ctx.level(&candidate.change).ok()?;
    let mut records = Vec::new();
    for workflow in required {
        let effective = ctx.defs.effective.get(*workflow)?;
        let all_steps = super::progress::selected(effective, None);
        let progress = super::progress::covered(
            &ctx.repo,
            &ctx.defs,
            effective,
            &candidate.events,
            level.as_ref(),
            &all_steps,
        );
        for step in progress.steps {
            match step.status {
                StepStatus::Done | StepStatus::NotNeeded => {}
                StepStatus::Skipped if effective.step(&step.step).is_none_or(|s| s.skippable) => {}
                _ => return None,
            }
            records.extend(step.event);
            records.extend(step.decided_by);
            records.extend(step.verified_by);
            records.extend(step.verified_roles.into_values());
        }
    }
    Some(records)
}

/// Whether `candidate` started a workflow or claims a required file: a recorded step or scale judgement, a workflow its
/// brief or records name, or a path its brief lists that fires a trigger it has not waived. A waiver is not a start.
fn started(repo: &Path, ctx: &Context<'_>, candidate: &Candidate) -> bool {
    if candidate.events.iter().any(|e| waived_trigger(e).is_none())
        || brief_workflow_tag(repo, &candidate.change).is_some()
        || !change_tags(ctx, &candidate.change).is_empty()
    {
        return true;
    }
    // What cannot be read is judged, and completion says why.
    let Ok((touched, _)) = brief_touched_paths(repo, ctx, &candidate.change) else {
        return true;
    };
    super::define::matching_triggers(&ctx.defs.config.triggers, &touched)
        .iter()
        .any(|(trigger, _)| !candidate.waived.contains(&trigger.id))
}

/// Judge the triggers `diff` fires (0.62.3): each is asked once of the pull request. `named` is the one change `--change`
/// judges alone (empty when it cannot be judged).
///
/// A trigger is met when one change answers it, with a waiver or every required step, by a record the pull request adds;
/// or when some change answers it and none that still owes it lacks an answer.
fn diff_demands(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    ctx: &Context<'_>,
    diff: &crate::gate_diff::Diff,
    named: Option<Vec<ChangeId>>,
) -> DiffDemands {
    let mut demands = DiffDemands::default();
    let fired = super::define::matching_triggers(&ctx.defs.config.triggers, &diff.paths);
    let alone = named.is_some();
    if fired.is_empty() || named.as_ref().is_some_and(Vec::is_empty) {
        return demands;
    }
    let (changes, left_out) = match named {
        Some(changes) => (changes, Vec::new()),
        None => candidate_changes_from_diff(repo, gate_ctx, &diff.paths),
    };
    // The event ids and the changes this pull request adds.
    let recorded: BTreeSet<String> = diff
        .added
        .iter()
        .filter(|path| path.starts_with(".canon/ledger/kind=workflow_event/"))
        .filter_map(|path| record_field(repo, path, "event_id"))
        .collect();
    let introduced: BTreeSet<ChangeId> = diff
        .added
        .iter()
        .filter_map(|path| {
            if let Some(rest) = path.strip_prefix(".canon/changes/") {
                rest.strip_suffix("/brief.md")
                    .and_then(|slug| ChangeId::parse(slug).ok())
            } else if path.starts_with(".canon/ledger/kind=change/") {
                change_id_from_ledger_path(repo, path)
            } else {
                None
            }
        })
        .collect();
    let is_recorded = |event: &WorkflowEvent| recorded.contains(&event.event_id.to_string());
    let candidates: Vec<Candidate> = changes
        .into_iter()
        .map(|change| {
            let events = ctx.change_events(&change);
            // A waiver for one pull request answers nothing this one's files raise unless this one adds it.
            let waived = valid_waivers(&ctx.defs, &events)
                .filter(|(id, event)| {
                    event.waived_once.is_none()
                        || is_recorded(event)
                        || !fired.iter().any(|(trigger, _)| trigger.id == *id)
                })
                .map(|(id, _)| id.to_string())
                .collect();
            // `--change` judges the change it names, finished or not.
            let finished = !alone
                && !introduced.contains(&change)
                && events.iter().any(|e| e.step.is_some())
                && !events.iter().any(is_recorded)
                && change_completion_violations(repo, ctx, &change, "", true, &BTreeSet::new())
                    .is_empty();
            Candidate {
                change,
                events,
                waived,
                finished,
            }
        })
        .collect();
    let not_counted: String = left_out
        .iter()
        .map(|(change, subject)| {
            format!(
                "; `{}` is not counted because its subject `{subject}` is shipped: open a new change under the subject (`canon changes create`), or reopen it (`canon subjects move {subject} --to verifying --reason <why>`)",
                change.as_str()
            )
        })
        .collect();
    for (trigger, hits) in &fired {
        let required: Vec<&str> = trigger
            .require_workflows
            .iter()
            .map(|w| w.0.as_str())
            .collect();
        // Each change with an answer: what answers, and whether this pull request recorded any of it.
        let mut answers: Vec<(&ChangeId, &str, bool)> = Vec::new();
        let mut owing: Vec<&ChangeId> = Vec::new();
        for candidate in &candidates {
            let waived = candidate.waived.contains(&trigger.id);
            if !waived {
                demands
                    .asked
                    .entry(candidate.change.clone())
                    .or_default()
                    .extend(required.iter().map(|w| (*w).to_string()));
            }
            let answer = if waived {
                let new = valid_waivers(&ctx.defs, &candidate.events)
                    .any(|(id, event)| id == trigger.id && is_recorded(event));
                Some(("the waiver", new))
            } else {
                steps_answer(ctx, candidate, &required).map(|records| {
                    let new = records.iter().any(|id| recorded.contains(id));
                    ("what is done", new)
                })
            };
            match answer {
                Some((what, new)) => answers.push((&candidate.change, what, new)),
                None if !candidate.finished => owing.push(&candidate.change),
                None => {}
            }
        }
        // The waivers for one pull request that an earlier one added.
        let mut lapsed = String::new();
        for candidate in &candidates {
            for (id, event) in valid_waivers(&ctx.defs, &candidate.events) {
                if id == trigger.id && event.waived_once.is_some() && !is_recorded(event) {
                    lapsed.push_str(&format!(
                        "; the waiver of `{id}` on `{}` (event {}) covered only the pull request that added it: record a new one",
                        candidate.change.as_str(),
                        event.event_id
                    ));
                }
            }
        }
        let shared = diff.unshared.is_none() && answers.iter().any(|(_, _, new)| *new);
        if shared || (!answers.is_empty() && owing.is_empty()) {
            for candidate in &candidates {
                let waiver = valid_waivers(&ctx.defs, &candidate.events)
                    .filter(|(id, event)| {
                        *id == trigger.id && (event.waived_once.is_none() || is_recorded(event))
                    })
                    .last();
                if let Some((_, event)) = waiver {
                    demands.waived.push(WaivedRequirement {
                        trigger: trigger.id.clone(),
                        change: candidate.change.clone(),
                        role: event.workflow_role.clone().unwrap_or_default(),
                        rationale: event.rationale.clone().unwrap_or_default(),
                    });
                }
            }
            continue;
        }
        if owing.is_empty() {
            let sample: Vec<&str> = hits.iter().take(3).map(String::as_str).collect();
            let matched = format!(
                "diff matched workflow trigger `{}` (files: {}) requiring [{}]",
                trigger.id,
                sample.join(", "),
                required.join(", ")
            );
            let message = if candidates.is_empty() && left_out.is_empty() {
                format!("{matched}, but no change was named or found in the diff — pass `--change <slug>` or include the change's workflow events")
            } else {
                let finished: Vec<String> = candidates
                    .iter()
                    .filter(|c| c.finished)
                    .map(|c| format!("`{}`", c.change.as_str()))
                    .collect();
                let finished = if finished.is_empty() {
                    String::new()
                } else {
                    format!("; finished before it and not asked again: {} — record the steps or a waiver on one of them, or open a new change", finished.join(", "))
                };
                format!("{matched}, and no change of this pull request answers it{finished}{lapsed}{not_counted}")
            };
            demands.violations.push(
                canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow trigger:{}", trigger.id),
                    message,
                )
                .process(),
            );
            continue;
        }
        // `--change` names one change: its report says what it always said.
        let why = if alone {
            lapsed
        } else if let Some(reason) = diff.unshared {
            format!(
                "; {reason}, so each change of this pull request answers trigger `{}` for itself{lapsed}{not_counted}",
                trigger.id
            )
        } else {
            let older: String = answers
                .iter()
                .map(|(change, what, _)| {
                    let change = change.as_str();
                    format!("; {what} on `{change}` was recorded before this pull request and covers `{change}` alone")
                })
                .collect();
            format!(
                "; one change of this pull request with these steps, or a waiver, answers trigger `{}`{older}{lapsed}{not_counted}",
                trigger.id
            )
        };
        for change in owing {
            demands
                .forced
                .entry(change.clone())
                .or_default()
                .extend(required.iter().map(|w| (*w).to_string()));
            let notes = demands.notes.entry(change.clone()).or_default();
            for workflow in &required {
                notes
                    .entry((*workflow).to_string())
                    .or_default()
                    .push_str(&why);
            }
        }
    }
    for candidate in &candidates {
        let lacks_a_waiver = fired
            .iter()
            .any(|(trigger, _)| !candidate.waived.contains(&trigger.id));
        if !candidate.finished
            && lacks_a_waiver
            && !demands.forced.contains_key(&candidate.change)
            && started(repo, ctx, candidate)
        {
            demands.own.push(candidate.change.clone());
        }
    }
    demands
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
    gate_violations_with_scope(repo, gate_ctx, None, &[]).0
}

/// [`gate_violations`] extended with PR-level `--diff` paths and/or the changes the caller names (0.59 F4: `--change
/// <CHANGE_ID>`; 0.63: the changes linked to a pull request), with the waivers among the answers to the requirements the
/// diff met.
pub fn gate_violations_with_scope(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    diff: Option<&crate::gate_diff::Diff>,
    explicit: &[ChangeId],
) -> (Vec<canon_gate::Violation>, Vec<WaivedRequirement>) {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let records = gate_ctx.records();
    let events = match super::record::read_events(repo, records) {
        Ok(events) => events,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    class,
                    "workflow_event",
                    format!("the workflow events cannot be read: {}", error.message()),
                )],
                Vec::new(),
            )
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
            return (
                vec![canon_gate::Violation::new(
                    class,
                    "workflows",
                    format!(
                        "the workflow configuration cannot be read: {}",
                        error.message()
                    ),
                )],
                Vec::new(),
            );
        }
    };
    if config.root.is_none() && config.triggers.is_empty() && named.is_empty() && scales.is_empty()
    {
        let mut out = Vec::new();
        for change in explicit {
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
        return (out, Vec::new());
    }
    let defs = match Definitions::load(repo) {
        Ok(defs) => defs,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    class,
                    "workflows",
                    format!(
                        "the workflow definitions cannot be read: {}",
                        error.message()
                    ),
                )],
                Vec::new(),
            );
        }
    };
    let mut out = definition_and_lock_violations(&defs, &named, &scales, "");
    let mut waived = Vec::new();
    if defs.configured {
        let flows = FlowChangesIndex::lazy();
        let wf_ctx = Context::new(repo, defs, events, records, &flows);
        // Collect per-change requirements: (require_unconditional, forced_all_workflows). What the diff forces is known
        // before the events are judged, since a retired version it asks for is read again.
        let mut scoped: BTreeMap<ChangeId, (bool, BTreeSet<String>)> = BTreeMap::new();
        let mut scope_violations: Vec<canon_gate::Violation> = Vec::new();
        let mut explicit_valid = Vec::new();
        for change in explicit {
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
                explicit_valid.push(change.clone());
                scoped
                    .entry(change.clone())
                    .or_insert_with(|| (true, BTreeSet::new()))
                    .0 = true;
            }
        }
        let mut demands = diff.map_or_else(DiffDemands::default, |diff| {
            let named = (!explicit.is_empty()).then_some(explicit_valid);
            diff_demands(repo, gate_ctx, &wf_ctx, diff, named)
        });
        waived = std::mem::take(&mut demands.waived);
        scope_violations.append(&mut demands.violations);
        for (change, forced_all) in demands.forced {
            let entry = scoped
                .entry(change)
                .or_insert_with(|| (true, BTreeSet::new()));
            entry.0 = true;
            entry.1.extend(forced_all);
        }
        for change in demands.own {
            scoped
                .entry(change)
                .or_insert_with(|| (true, BTreeSet::new()))
                .0 = true;
        }
        for change in shipped_judged(repo, gate_ctx, &flows) {
            scoped
                .entry(change)
                .or_insert_with(|| (false, BTreeSet::new()));
        }
        let released = released_versions(&wf_ctx, &demands.asked);
        out.extend(event_violations(
            repo,
            &wf_ctx.defs,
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
            let mut found = change_completion_violations(
                repo,
                &wf_ctx,
                &change,
                "",
                require_unconditional,
                &forced_all,
            );
            for (workflow, note) in demands.notes.get(&change).into_iter().flatten() {
                let steps = format!("workflow {}:{workflow}:", change.as_str());
                for violation in found.iter_mut().filter(|v| v.subject.starts_with(&steps)) {
                    violation.detail.push_str(note);
                }
            }
            out.extend(found);
        }
    } else {
        out.extend(event_violations(repo, &defs, &events, "", &BTreeMap::new()));
    }
    (out, waived)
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
    forced: &BTreeMap<ChangeId, BTreeSet<String>>,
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
            if let Some(asked) = forced.get(change) {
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
    let records = Snapshot::new(&repo.join(LEDGER_ROOT));
    check_tag_over(repo, &records, workflow, step, changes, tolerance)
}

/// [`check_tag`] over `records` of the repository's ledger, for who holds those the changes turn on (#374).
pub(crate) fn check_tag_over(
    repo: &Path,
    records: &Snapshot,
    workflow: Option<&str>,
    step: Option<&str>,
    changes: &[ChangeId],
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<(String, String)>, CliError> {
    super::record::check_tag(
        repo,
        records,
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
    records: &Snapshot,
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
            "set `workflow: <id>@<version>` and `step: <step-id>` in the frontmatter of the brief of `{}`{} to a defined workflow and step (`canon workflows get <id>@<version>` lists its steps), then run the command again",
            change.as_str(),
            crate::served::in_brief(change.as_str())
        )))
    };
    if !approved {
        return tolerance
            .spelled(spell, |tolerance| {
                super::record::check_tag(
                    repo,
                    records,
                    &tag,
                    std::slice::from_ref(change),
                    tolerance,
                )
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
