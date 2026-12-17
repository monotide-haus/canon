//! The reading leaves of `canon workflows` (0.58 `canon-0-58-workflow-step`): `check`, `show` and `status`, the
//! workflow summary `canon status` and `canon subjects get` print, the tag checks of the tagged writers and the gate's
//! workflow violations. The writing leaves are [`super::write`].
//!
//! - `check` reads only: it validates every definition and the scale file, printing one line per problem with its file
//!   and JSON Pointer (`WORKFLOW_CHECK_FAILED`, exit 1), then reports each version's lock state; a well-formed
//!   definition that is not locked is `WORKFLOW_UNLOCKED`, one whose bytes changed `WORKFLOW_CHANGED` (exit 2).
//! - `show` prints a version as written, or with `--effective` its steps after composition.
//! - `status` prints where a change stands: its scale judgement, each followed workflow's steps, its events and tags.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::{
    ChangeId, RecordKind, SubjectStatus, VerifyVerdict, WorkflowEvent, WorkflowEventKind,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Definitions, LockState, Problem, Step, LOCK_FILE};
use super::progress::{StepStatus, WorkflowProgress};
use super::record::{Context, Tag};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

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

/// `canon workflows check`: the problems, and each version's lock state.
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
            .hint(atip::Hint::text(format!("restore {} (`git checkout -- {}`) and put the change in a new version file, then run `canon workflows lock`", changed.file, changed.file)))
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
    /// Without `--effective`, the file's step entries as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<canon_model::files::workflow::StepEntry>>,
}

impl crate::reports::Report for WorkflowShowReport {}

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
    let lock = defs.lock_state(&version.key, &version.digest);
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
    let report = WorkflowShowReport {
        workflow: workflow.to_string(),
        file: version.file.clone(),
        lock: lock.as_str().to_string(),
        effective,
        extends: version.def.as_ref().and_then(|d| d.extends.clone()),
        chain: resolved.map_or_else(|| vec![workflow.to_string()], |e| e.chain.clone()),
        steps,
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

/// `canon workflows status`: where a change stands.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStatusReport {
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub judgement: Option<JudgementView>,
    /// Each workflow the change follows: the level's `always` ones and those its events and tags name.
    pub workflows: Vec<WorkflowProgress>,
    /// The change's events, in `seq` order.
    pub events: Vec<WorkflowEvent>,
    pub tags: Vec<TagView>,
}

impl crate::reports::Report for WorkflowStatusReport {}

/// The tagged records of `change`: its findings and change reviews, the evidence of its tasks, and the evidence and
/// reviews of the scenarios whose `@flow:` tags name it.
pub fn change_tags(repo: &Path, change: &ChangeId) -> Vec<TagView> {
    let canon_yaml = repo.join("canon.yaml");
    let Ok(store) = crate::stores::open_store_for_read(&canon_yaml) else {
        return Vec::new();
    };
    let flows = crate::brief_check::FlowChangesIndex::lazy();
    let of_flow = |body: &serde_json::Value| {
        let text = |key: &str| body.get(key).and_then(serde_json::Value::as_str);
        let (Some(project), Some(scenario)) = (
            text("project_id").and_then(|p| canon_model::ProjectId::parse(p).ok()),
            text("scenario_id").and_then(|s| canon_model::ScenarioId::parse(s).ok()),
        ) else {
            return None;
        };
        flows
            .changes_of(repo, &project, &scenario)
            .contains(change)
            .then(|| scenario.as_str().to_string())
    };
    let mut tags = Vec::new();
    for kind in [
        RecordKind::Evidence,
        RecordKind::Review,
        RecordKind::Finding,
    ] {
        let Ok(result) = store.query(&canon_store::tier::TierQuery::kind(kind)) else {
            continue;
        };
        for raw in result.records {
            let body = &raw.0;
            let text = |key: &str| body.get(key).and_then(serde_json::Value::as_str);
            let (Some(workflow), Some(step)) = (text("workflow"), text("step")) else {
                continue;
            };
            let record = match kind {
                RecordKind::Finding if text("change_id") == Some(change.as_str()) => {
                    format!(
                        "{}_{}_{}",
                        change.as_str(),
                        body.get("round")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        body.get("seq")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0)
                    )
                }
                RecordKind::Review if text("change_id") == Some(change.as_str()) => {
                    text("review_id").unwrap_or_default().to_string()
                }
                RecordKind::Evidence
                    if text("task_id")
                        .is_some_and(|t| t.split('#').next() == Some(change.as_str())) =>
                {
                    text("task_id").unwrap_or_default().to_string()
                }
                RecordKind::Evidence | RecordKind::Review => match of_flow(body) {
                    Some(scenario) => scenario,
                    None => continue,
                },
                _ => continue,
            };
            tags.push(TagView {
                kind: kind.as_str().to_string(),
                record,
                workflow: workflow.to_string(),
                step: step.to_string(),
            });
        }
    }
    tags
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
pub fn summary(repo: &Path, change: &ChangeId) -> Option<WorkflowSummary> {
    super::define::config(repo).ok()?.root.as_ref()?;
    let ctx = Context::load(repo).ok()?;
    let report = status_of(&ctx, change).ok()?;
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
pub fn status_of(ctx: &Context, change: &ChangeId) -> Result<WorkflowStatusReport, CliError> {
    let events = ctx.change_events(change);
    let tags = change_tags(&ctx.repo, change);
    let judge = super::progress::latest_judge(&events);
    let level = ctx.level(change)?;
    let brief_wf = brief_workflow_tag(&ctx.repo, change);
    let mut followed: Vec<String> = Vec::new();
    for workflow in level
        .iter()
        .flat_map(|l| l.always.iter().map(|w| w.0.clone()))
        .chain(events.iter().filter_map(|e| e.workflow.clone()))
        .chain(tags.iter().map(|t| t.workflow.clone()))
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
    Ok(WorkflowStatusReport {
        change: change.as_str().to_string(),
        judgement: judge.map(|j| JudgementView {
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
        }),
        workflows,
        events,
        tags,
    })
}

/// `canon workflows status <CHANGE>`.
pub fn run_status(repo: &Path, change: &ChangeId, json: bool) -> u8 {
    const CMD: &str = "canon workflows status";
    let repo = resolve_repo_root(repo);
    let ctx = match Context::load(&repo) {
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
                "    {:<24} {}{}",
                step.step,
                step.status.as_str(),
                step.event.as_ref().map_or_default(|e| format!("  ({e})"))
            );
        }
    }
    for tag in &report.tags {
        println!(
            "  tag: {} {} — {} {}",
            tag.kind, tag.record, tag.workflow, tag.step
        );
    }
    0
}

// ------------------------------------------------------------------------------------------------ the gate

/// The `workflow:` frontmatter key of `change`'s brief, when present.
fn brief_workflow_tag(repo: &Path, change: &ChangeId) -> Option<String> {
    let path = crate::brief::canon_brief(repo, change)?;
    let text = canon_store::eio::read_to_string(&path).ok()?;
    canon_ingest::brief::parse(&text)
        .frontmatter
        .and_then(|frontmatter| frontmatter.tag)
        .and_then(|tag| tag.workflow)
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

/// Ledger integrity checks on `workflow_event` records: duplicate `(change_id, seq)`, unapproved `skip` of a
/// `skippable: false` step, self-verification (`verify` from the same actor or session as `done`), and missing
/// required evidence on `done`.
fn event_integrity_violations(
    defs: Option<&Definitions>,
    events: &[WorkflowEvent],
    prefix: &str,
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
        for event in change_events {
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
            match event.event {
                WorkflowEventKind::Done => {
                    if step.evidence.required
                        && event
                            .evidence
                            .as_deref()
                            .map(str::trim)
                            .is_none_or(str::is_empty)
                    {
                        out.push(canon_gate::Violation::new(
                            class,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            format!("{prefix}workflow_event {} marks `{step_id}` of `{workflow}` done without required evidence (WORKFLOW_EVIDENCE_INVALID)", event.event_id),
                        ));
                    }
                    last_done.insert(
                        (workflow.to_string(), step_id.to_string()),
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
                }
                WorkflowEventKind::Skip => {
                    if !step.skippable && selection.contains(step_id) {
                        out.push(canon_gate::Violation::new(
                            class,
                            format!("workflow {change}:{workflow}:{step_id}"),
                            format!("{prefix}workflow_event {} skips non-skippable step `{step_id}` of `{workflow}` (WORKFLOW_STEP_NOT_SKIPPABLE)", event.event_id),
                        ));
                    }
                }
                WorkflowEventKind::Verify if event.verdict == Some(VerifyVerdict::Pass) => {
                    if let Some((done_actor, done_session)) =
                        last_done.get(&(workflow.to_string(), step_id.to_string()))
                    {
                        let verify_actor = &event.envelope.actor.agent_id;
                        let verify_session = event
                            .envelope
                            .actor
                            .session_id
                            .as_ref()
                            .map(ToString::to_string);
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
                }
                WorkflowEventKind::Verify | WorkflowEventKind::Judge => {}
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
    ctx: &Context,
    change: &ChangeId,
    prefix: &str,
    require_unconditional: bool,
) -> Vec<canon_gate::Violation> {
    if !ctx.defs.configured {
        return Vec::new();
    }
    let events = ctx.change_events(change);
    let tags = change_tags(repo, change);
    let brief_wf = brief_workflow_tag(repo, change);
    let has_activity = !events.is_empty() || !tags.is_empty() || brief_wf.is_some();
    if !require_unconditional && !has_activity {
        return Vec::new();
    }
    let mut out = Vec::new();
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
        ));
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
    let mut followed: Vec<String> = Vec::new();
    for workflow in level
        .iter()
        .flat_map(|l| l.always.iter().map(|w| w.0.clone()))
        .chain(events.iter().filter_map(|e| e.workflow.clone()))
        .chain(tags.iter().map(|t| t.workflow.clone()))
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
        ));
    }
    for workflow in followed {
        let Some(effective) = ctx.defs.effective.get(&workflow) else {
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
        let progress = match ctx.progress(change, effective) {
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
        };
        for step in progress.steps {
            if step.status.satisfies() {
                continue;
            }
            let detail = match step.status {
                StepStatus::AwaitingVerification => format!(
                    "{prefix}change `{}` has unverified workflow step `{}` in `{workflow}` (awaiting verification) — verify it from another session with `canon workflows verify {} --workflow {workflow} --step {} --result pass`",
                    change.as_str(),
                    step.step,
                    change.as_str(),
                    step.step
                ),
                StepStatus::Reopened => format!(
                    "{prefix}change `{}` has reopened workflow step `{}` in `{workflow}` (reopened) — settle it again with `canon workflows done {} --workflow {workflow} --step {}`",
                    change.as_str(),
                    step.step,
                    change.as_str(),
                    step.step
                ),
                _ => format!(
                    "{prefix}change `{}` has incomplete workflow step `{}` in `{workflow}` ({}) — complete it with `canon workflows done {} --workflow {workflow} --step {}`",
                    change.as_str(),
                    step.step,
                    step.status.as_str(),
                    change.as_str(),
                    step.step
                ),
            };
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::UncoveredCell,
                format!("workflow {}:{workflow}:{}", change.as_str(), step.step),
                detail,
            ));
        }
    }
    out
}

/// Workflow guard for `verifying → shipped` (`require_unconditional = true`, unwaivable) and for `canon status`
/// red flags on already-shipped subjects (`require_unconditional = false`).
pub fn ship_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    judged: &[ChangeId],
    prefix: &str,
    require_unconditional: bool,
) -> Vec<canon_gate::Violation> {
    let config = match super::define::config(repo) {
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
    let wf_ctx = match Context::load(repo) {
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
    out.extend(event_integrity_violations(
        Some(&wf_ctx.defs),
        &judged_events,
        prefix,
    ));
    for change in judged {
        if gate_ctx.set_aside.is_closed(change) {
            continue;
        }
        out.extend(change_completion_violations(
            repo,
            &wf_ctx,
            change,
            prefix,
            require_unconditional,
        ));
    }
    out
}

/// What `canon gate check` enforces for workflows: definition and `.canon/workflows.lock` integrity (whenever
/// `workflows.root` is configured or any record names a workflow), ledger event integrity (duplicate `seq`,
/// unapproved `skip` of non-skippable steps, self-`verify`, missing required evidence), and full step completion for
/// every active change of a `shipped` subject that follows a workflow.
pub fn gate_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
) -> Vec<canon_gate::Violation> {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let events = match super::record::read_events(repo) {
        Ok(events) => events,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                class,
                "workflow_event",
                format!("the workflow events cannot be read: {}", error.message()),
            )]
        }
    };
    let mut tags: Vec<String> = Vec::new();
    if let Ok(store) = crate::stores::open_store_for_read(&repo.join("canon.yaml")) {
        for kind in [
            RecordKind::Evidence,
            RecordKind::Review,
            RecordKind::Finding,
        ] {
            if let Ok(result) = store.query(&canon_store::tier::TierQuery::kind(kind)) {
                tags.extend(result.records.into_iter().filter_map(|raw| {
                    raw.0
                        .get("workflow")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string)
                }));
            }
        }
    }
    let named: BTreeSet<String> = super::record::named_versions(&events, tags)
        .into_iter()
        .collect();
    let scales: BTreeSet<String> = super::record::judged_scales(&events).into_iter().collect();
    let config = match super::define::config(repo) {
        Ok(config) => config,
        Err(error) => {
            let mut out = event_integrity_violations(None, &events, "");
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
    if config.root.is_none() && named.is_empty() && scales.is_empty() {
        return event_integrity_violations(None, &events, "");
    }
    let defs = match Definitions::load(repo) {
        Ok(defs) => defs,
        Err(error) => {
            let mut out = event_integrity_violations(None, &events, "");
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
    out.extend(event_integrity_violations(Some(&defs), &events, ""));
    if defs.configured {
        let wf_ctx = Context {
            repo: repo.to_path_buf(),
            defs,
            events,
        };
        let flows = crate::brief_check::FlowChangesIndex::lazy();
        for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
            if subject.status != SubjectStatus::Shipped {
                continue;
            }
            let changes = canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject);
            let governing = crate::brief::governing(repo, gate_ctx, &flows, subject, &changes);
            for change in governing.judged() {
                if gate_ctx.set_aside.is_closed(&change) {
                    continue;
                }
                out.extend(change_completion_violations(
                    repo, &wf_ctx, &change, "", false,
                ));
            }
        }
    }
    out
}

/// The check of a tag given to a tagged command (module doc of [`super::record`]).
pub fn check_tag(
    repo: &Path,
    workflow: Option<&str>,
    step: Option<&str>,
    changes: &[ChangeId],
) -> Result<Option<(String, String)>, CliError> {
    super::record::check_tag(
        repo,
        &Tag {
            workflow: workflow.map(str::to_string),
            step: step.map(str::to_string),
        },
        changes,
    )
}

/// The `workflow:` and `step:` frontmatter keys of `change`'s brief (F3), for `canon briefs check` and every reader
/// that judges a brief through it. A brief still awaiting its answer is checked like a tag (required mode, version,
/// step, judgement, order); an approved one only for a workflow and step that still resolve, since the change's
/// progress after the approval (a revise loop) says nothing about where the brief was written.
pub fn check_brief_tag(
    repo: &Path,
    change: &ChangeId,
    text: &str,
    approved: bool,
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
    let in_brief = |error: CliError| {
        let message = format!(
            "the brief's frontmatter: {}",
            error
                .message()
                .replace("--workflow", "`workflow:`")
                .replace("--step", "`step:`")
        );
        let mut renewed = crate::cli_error::refused(error.code(), message)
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
        return super::record::check_tag(repo, &tag, std::slice::from_ref(change))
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
