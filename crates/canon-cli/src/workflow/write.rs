//! The writing leaves of `canon workflows` (0.58 `canon-0-58-workflow-step`): `lock`, and `done`, `skip`, `judge`,
//! `verify`, `waive` and `unwaive`.
//!
//! - `lock` appends the digest of every well-formed version not yet locked to `.canon/workflows.lock`, never rewriting
//!   a line.
//! - `done`, `skip`, `judge` and `verify` write one `workflow_event` each, after the checks of [`super::record`] and
//!   their own (evidence kind, skippable, roles, independence, handoffs, scale answers, and last the version's rules on
//!   who may write its roles, [`super::roles`]). A refusal writes nothing.
//! - `waive` writes one the same way; `unwaive` writes one that withdraws the standing waivers of a trigger (0.70).
//!
//! They live apart from the reading leaves ([`super::commands`]) so that the codes only a write can raise (a lock or
//! ledger that cannot be written) are the writing leaves' alone.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::lint::{At, RuleId};
use canon_model::files::canon_yaml::WorkflowTrigger;
use canon_model::files::workflow::{AnswerType, EvidenceSpec, ScaleFile, VerifyMode};
use canon_model::{
    Actor, Change, ChangeId, Envelope, RecordKind, ReviewId, RoleId, ScenarioId, SessionId,
    SessionOrigin, Subject, SubjectId, SubjectStatus, VerifyVerdict, WorkflowEvent,
    WorkflowEventId, WorkflowEventKind,
};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use super::commands::{VersionState, check_report, version_states};
use super::define::{Definitions, Effective, LOCK_FILE, Step};
use super::progress::{BUILD_STEP, StepProgress, StepStatus, WorkflowProgress, build_early};
use super::record::{Context, step_subject};
use super::roles::{Judged, RoleConflict};
use crate::advisory::Tolerance;
use crate::brief_check::FlowChangesIndex;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use canon_store::snapshot::Snapshot;

// ------------------------------------------------------------------------------------------------ lock

/// `canon workflows lock`: the versions it locked.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowLockReport {
    /// The lock file, relative to the repository.
    pub lock: String,
    /// The versions this run added, `<id>@<version>` (or `scale:<version>`).
    pub locked: Vec<String>,
    /// Every version and its lock state after the run.
    pub versions: Vec<VersionState>,
}

impl crate::reports::Report for WorkflowLockReport {}

/// `canon workflows lock` (module doc). Refused (nothing written) while a definition has a problem or a locked file
/// changed.
pub fn run_lock(repo: &Path, json: bool) -> u8 {
    const CMD: &str = "canon workflows lock";
    let repo = resolve_repo_root(repo);
    let defs = match Definitions::load(&repo) {
        Ok(defs) => defs,
        Err(error) => return error.emit(CMD, json),
    };
    if !defs.configured {
        return super::define::refusal("WORKFLOW_NOT_FOUND", "WORKFLOW_UNKNOWN", "workflows are not configured: canon.yaml names no `workflows.root`, so there is nothing to lock").hint(atip::Hint::text(format!("add `workflows: {{ root: <dir> }}` to {} and write the definitions there", crate::served::place("canon.yaml", "canon.yaml")))).emit(CMD, json);
    }
    if !defs.problems.is_empty() {
        for problem in &defs.problems {
            crate::say_err!(json, "{}", problem.line());
        }
        return crate::cli_error::failed("WORKFLOW_CHECK_FAILED", format!("{} problem(s) in the workflow definitions; a version is locked only once it is well formed", defs.problems.len()))
            .hint(atip::Hint::text("fix each problem `canon workflows check` names, then run `canon workflows lock` again"))
            .emit_with_data(CMD, json, &check_report(&defs));
    }
    let report = check_report(&defs);
    if let Some(changed) = report.versions.iter().find(|v| v.lock == "changed") {
        return super::define::refusal("WORKFLOW_LOCK_CONFLICT", "WORKFLOW_CHANGED", format!("{} (`{}`) has digest {}, but {LOCK_FILE} locked it at {}: a lock line is never rewritten", changed.file, changed.workflow, changed.digest, changed.locked_digest.as_deref().unwrap_or_default()))
            .hint(atip::Hint::text(format!("restore {} and put the change in a new version file (a new rule in a new schema file it names)", super::define::restore(&changed.file))))
            .emit(CMD, json);
    }
    let locked = match defs.lock_appended() {
        None => Vec::new(),
        Some((text, keys)) => {
            let path = repo.join(LOCK_FILE);
            if let Some(parent) = path.parent()
                && let Err(e) = std::fs::create_dir_all(parent)
            {
                return crate::cli_error::failed(
                    "WRITE_FAILED",
                    format!("{LOCK_FILE} could not be written: {e}; nothing was written"),
                )
                .hint(atip::Hint::text(crate::served::operators(
                    "check that .canon/ is writable, then run `canon workflows lock` again",
                )))
                .emit(CMD, json);
            }
            if let Err(e) = canon_store::atomic::write_atomic(&path, text.as_bytes()) {
                return crate::cli_error::failed(
                    "WRITE_FAILED",
                    format!("{LOCK_FILE} could not be written: {e}; nothing was written"),
                )
                .hint(atip::Hint::text(crate::served::operators(
                    "check that .canon/ is writable, then run `canon workflows lock` again",
                )))
                .emit(CMD, json);
            }
            keys
        }
    };
    let after = match Definitions::load(&repo) {
        Ok(defs) => version_states(&defs),
        Err(error) => return error.emit(CMD, json),
    };
    if locked.is_empty() {
        crate::say!(
            json,
            "canon workflows lock: every version is locked already"
        );
        crate::json_out::mark_unchanged();
    } else {
        for key in &locked {
            crate::say!(json, "locked {key}");
        }
        if !crate::served::served() {
            crate::say!(json, "commit {LOCK_FILE} with the definitions");
        }
    }
    if json {
        crate::json_out::data(
            "workflows lock",
            &WorkflowLockReport {
                lock: LOCK_FILE.to_string(),
                locked,
                versions: after,
            },
        );
    }
    0
}

// ------------------------------------------------------------------------------------------------ events

/// Who writes an event: the actor and the session, both required.
#[derive(Debug, Clone)]
pub struct Writer {
    pub actor: String,
    pub session: SessionId,
    /// How the session was known.
    pub origin: Option<SessionOrigin>,
}

/// The actor and session of an event writer: `--actor` (or `CANON_ACTOR`), one word, and the session resolved as
/// `canon reviews brief` resolves it.
pub fn writer(actor: Option<&str>, session: Option<&SessionId>) -> Result<Writer, CliError> {
    let actor = actor.unwrap_or_default().trim();
    if actor.is_empty() || !crate::relay::is_token(actor) {
        return Err(crate::cli_error::refused("INPUT_INVALID", "--actor (or CANON_ACTOR) must name the writer in one word: a verification is compared with it").reason("VALIDATOR").field("/actor").hint(atip::Hint::text("pass --actor <your actor id>, without spaces, parentheses or quotes")));
    }
    let session =
        crate::authors::resolve_session(session, crate::authors::SessionUse::WorkflowEvent)?;
    Ok(Writer {
        actor: actor.to_string(),
        session: session.id,
        origin: session.origin,
    })
}

/// `canon workflows done|skip|judge|verify`: the event written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEventReport {
    pub event: WorkflowEvent,
    /// Where the step stands after the event (absent for a `judge`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<StepProgress>,
    /// The steps a `done` reopened, in a change with an event under a version that has `roles` or `separate`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reopened: Vec<String>,
    /// The change's older records in which one actor or session holds two roles a version keeps apart.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<RoleConflict>,
}

impl crate::reports::Report for WorkflowEventReport {
    /// 1.1 (0.62): the optional `reopened` and `conflicts`. 1.2 (0.69): `session_origin` on the event's actor. 1.3
    /// (0.70): the optional `waive_reason` and `withdraws` on the event. 1.4 (0.85): optional `retroactive` and
    /// `approval_ref` on the event.
    const SCHEMA_VERSION: &'static str = "1.4";
}

/// What `canon workflows done` was called with.
#[derive(Debug, Clone)]
pub struct DoneCall<'a> {
    pub change: &'a ChangeId,
    pub workflow: &'a str,
    pub step: &'a str,
    pub evidence: Option<&'a str>,
    pub workflow_role: Option<&'a str>,
    pub from: Option<&'a str>,
    pub retroactive: bool,
    pub rationale: Option<&'a str>,
}

/// What `canon workflows skip` was called with.
#[derive(Debug, Clone)]
pub struct SkipCall<'a> {
    pub change: &'a ChangeId,
    pub workflow: &'a str,
    pub step: &'a str,
    pub rationale: &'a str,
}

/// What `canon workflows verify` was called with.
#[derive(Debug, Clone)]
pub struct VerifyCall<'a> {
    pub change: &'a ChangeId,
    pub workflow: &'a str,
    pub step: &'a str,
    pub verdict: VerifyVerdict,
    pub workflow_role: Option<&'a str>,
    pub evidence: Option<&'a str>,
}

/// What `canon workflows waive` was called with (0.59 F1).
#[derive(Debug, Clone)]
pub struct WaiveCall<'a> {
    pub change: &'a ChangeId,
    pub trigger: &'a str,
    pub workflow_role: &'a str,
    pub rationale: &'a str,
    pub approval_ref: Option<&'a str>,
    pub one_pr: bool,
    pub pull_request: Option<&'a crate::links::PullRequestRef>,
    pub waive_reason: Option<&'a str>,
}

/// What `canon workflows unwaive` was called with (0.70).
#[derive(Debug, Clone, Copy)]
pub struct UnwaiveCall<'a> {
    pub change: &'a ChangeId,
    pub trigger: &'a str,
    pub rationale: &'a str,
}

/// `canon workflows unwaive`: what it withdrew.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowUnwaiveReport {
    /// The event written; absent when no waiver of the trigger stood.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<WorkflowEvent>,
    /// The waiver events withdrawn.
    pub withdrawn: Vec<WorkflowEventId>,
}

impl crate::reports::Report for WorkflowUnwaiveReport {}

/// What `canon workflows judge` was called with.
#[derive(Debug, Clone)]
pub struct JudgeCall<'a> {
    pub change: &'a ChangeId,
    pub level: &'a str,
    pub answers: &'a [String],
}

/// Which event leaf runs.
#[derive(Debug, Clone)]
pub enum EventCall<'a> {
    Done(DoneCall<'a>),
    Skip(SkipCall<'a>),
    Judge(JudgeCall<'a>),
    Verify(VerifyCall<'a>),
    Waive(WaiveCall<'a>),
}

impl EventCall<'_> {
    fn command(&self) -> &'static str {
        match self {
            EventCall::Done(_) => "canon workflows done",
            EventCall::Skip(_) => "canon workflows skip",
            EventCall::Judge(_) => "canon workflows judge",
            EventCall::Verify(_) => "canon workflows verify",
            EventCall::Waive(_) => "canon workflows waive",
        }
    }

    fn id(&self) -> &'static str {
        match self {
            EventCall::Done(_) => "workflows done",
            EventCall::Skip(_) => "workflows skip",
            EventCall::Judge(_) => "workflows judge",
            EventCall::Verify(_) => "workflows verify",
            EventCall::Waive(_) => "workflows waive",
        }
    }

    fn change(&self) -> &ChangeId {
        match self {
            EventCall::Done(c) => c.change,
            EventCall::Skip(c) => c.change,
            EventCall::Judge(c) => c.change,
            EventCall::Verify(c) => c.change,
            EventCall::Waive(c) => c.change,
        }
    }
}

/// Run one event leaf: the checks, then one `workflow_event` written. Exit 0 written, 2 refused with nothing written.
pub fn run_event(
    repo: &Path,
    call: &EventCall<'_>,
    actor: Option<&str>,
    session: Option<&SessionId>,
    dry_run: bool,
    json: bool,
) -> u8 {
    let command = call.command();
    let repo = resolve_repo_root(repo);
    match write_event(&repo, call, actor, session, dry_run) {
        Ok(report) => {
            say_event(json, &report);
            if json {
                crate::json_out::data(call.id(), &report);
            }
            0
        }
        Err(error) => error.emit(command, json),
    }
}

/// `canon workflows unwaive <CHANGE_ID> --trigger <ID>`: one event that withdraws every standing waiver of the trigger on
/// the change, their records left as written. Exit 0 also when none stands, with nothing written.
pub fn run_unwaive(
    repo: &Path,
    call: &UnwaiveCall<'_>,
    actor: Option<&str>,
    session: Option<&SessionId>,
    dry_run: bool,
    json: bool,
) -> u8 {
    const CMD: &str = "canon workflows unwaive";
    let repo = resolve_repo_root(repo);
    let report = match write_unwaive(&repo, call, actor, session, dry_run) {
        Ok(report) => report,
        Err(error) => return error.emit(CMD, json),
    };
    if let Some(event) = &report.event {
        crate::say!(
            json,
            "withdrew {} waiver(s) of trigger {} in change {} (event {}, #{})",
            report.withdrawn.len(),
            call.trigger,
            event.change_id.as_str(),
            event.event_id,
            event.seq
        );
    } else {
        crate::say!(
            json,
            "no waiver of trigger {} stands in change {}: nothing was written",
            call.trigger,
            call.change.as_str()
        );
        crate::json_out::mark_unchanged();
    }
    if json {
        crate::json_out::data("workflows unwaive", &report);
    }
    0
}

fn write_unwaive(
    repo: &Path,
    call: &UnwaiveCall<'_>,
    actor: Option<&str>,
    session: Option<&SessionId>,
    dry_run: bool,
) -> Result<WorkflowUnwaiveReport, CliError> {
    let writer = writer(actor, session)?;
    change_exists(repo, call.change)?;
    let records = Snapshot::new(&repo.join(canon_store::storage::LEDGER_ROOT));
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::load(repo, &records, &flows)?;
    let events = ctx.change_events(call.change);
    let triggers = &ctx.defs.config.triggers;
    // A renamed or removed trigger is withdrawn by the name its records hold.
    if !triggers.iter().any(|t| t.id == call.trigger)
        && !events
            .iter()
            .any(|e| super::waivers::waived_trigger(e) == Some(call.trigger))
    {
        return Err(unknown_trigger(triggers, call.trigger));
    }
    let withdrawn = super::waivers::standing_waivers(&events, call.trigger);
    if withdrawn.is_empty() {
        return Ok(WorkflowUnwaiveReport {
            event: None,
            withdrawn,
        });
    }
    let mut event = new_event(repo, &ctx, call.change, &writer);
    event.event = WorkflowEventKind::Skip;
    event.rationale = Some(call.rationale.trim().to_string());
    event.withdraws.clone_from(&withdrawn);
    persist(repo, &event, dry_run)?;
    Ok(WorkflowUnwaiveReport {
        event: Some(event),
        withdrawn,
    })
}

/// An event of `writer` on `change`, the next in its order; the caller fills the fields of its kind.
fn new_event(repo: &Path, ctx: &Context<'_>, change: &ChangeId, writer: &Writer) -> WorkflowEvent {
    let declared = crate::role::Role::current(None);
    let actor = match declared.and_then(|role| RoleId::parse(role.as_str()).ok()) {
        Some(role) => Actor::new(&writer.actor, role),
        None => Actor::new_unattributed(&writer.actor),
    }
    .with_session(writer.session.clone())
    .with_session_origin(writer.origin);
    WorkflowEvent::new(
        Envelope::current(RecordKind::WorkflowEvent, Utc::now(), actor)
            .with_authority(crate::authority::for_policy(repo)),
        WorkflowEventId::new(),
        change.clone(),
        ctx.next_seq(change),
        WorkflowEventKind::Done,
    )
}

/// Write `event`, or under `--dry-run` only ask whether it could be written.
fn persist(repo: &Path, event: &WorkflowEvent, dry_run: bool) -> Result<(), CliError> {
    let store = crate::stores::open_store(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    crate::write_mode::check_kinds_writable(
        &repo.join("canon.yaml"),
        &[RecordKind::WorkflowEvent],
    )?;
    let persisted = if dry_run {
        store.check_persist::<WorkflowEvent>()
    } else {
        store.persist(event).map(drop)
    };
    persisted.map_err(|e| {
        let message = format!("failed to record the event: {e}; nothing was written");
        crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message).hint(
            atip::Hint::text(crate::served::operators(
                "check that the ledger directory is writable, then run the command again",
            )),
        )
    })
}

fn unknown_trigger(triggers: &[WorkflowTrigger], named: &str) -> CliError {
    let trigger_ids: Vec<String> = triggers.iter().map(|t| t.id.clone()).collect();
    let listed = if trigger_ids.is_empty() {
        "none is declared in canon.yaml `workflows.triggers`".to_string()
    } else {
        format!("declared: {}", trigger_ids.join(", "))
    };
    super::define::refusal(
        "WORKFLOW_NOT_FOUND",
        "WORKFLOW_TRIGGER_UNKNOWN",
        format!("trigger `{named}` is not declared; {listed}"),
    )
    .field("/trigger")
    .expected(trigger_ids)
    .hint(atip::Hint::text(format!(
        "pass --trigger with a trigger id declared in canon.yaml ({listed})"
    )))
}

/// The reason a waiver of `trigger` records: one of its `waive_reasons`, which a trigger that declares them asks for and
/// no other takes (0.70).
fn check_reason(
    trigger: &WorkflowTrigger,
    given: Option<&str>,
) -> Result<Option<String>, CliError> {
    let reasons = &trigger.waive_reasons;
    let listed = reasons.join(", ");
    let id = &trigger.id;
    let (reason, message) = match given {
        None if reasons.is_empty() => return Ok(None),
        Some(given) if reasons.iter().any(|reason| reason == given) => {
            return Ok(Some(given.to_string()));
        }
        None => (
            "MISSING_ARGUMENT",
            format!(
                "trigger `{id}` names the reasons a waiver stands on: pass --waive-reason with one of {listed}"
            ),
        ),
        Some(_) if reasons.is_empty() => (
            "INVALID_VALUE",
            format!("trigger `{id}` declares no `waive_reasons`"),
        ),
        Some(given) => (
            "INVALID_VALUE",
            format!(
                "`--waive-reason {given}` is not a reason of trigger `{id}`: pass one of {listed}"
            ),
        ),
    };
    let hint = if reasons.is_empty() {
        "drop --waive-reason".to_string()
    } else {
        format!("pass --waive-reason with one of: {listed}")
    };
    Err(crate::cli_error::refused("INPUT_INVALID", message)
        .reason(reason)
        .field("/waiveReason")
        .expected(reasons.iter().cloned())
        .hint(atip::Hint::text(hint)))
}

fn say_event(json: bool, report: &WorkflowEventReport) {
    let event = &report.event;
    let waived = event.waived_trigger.as_ref().or(event.waived_once.as_ref());
    let what = match (&event.workflow, &event.step, waived) {
        (Some(workflow), Some(step), _) => format!("{workflow} {step}"),
        (_, _, Some(trigger)) if event.waived_once.is_some() => match &event.waived_pr {
            Some(pr) => format!("trigger {trigger} for pull request {pr}"),
            None => format!("trigger {trigger} for one pull request"),
        },
        (_, _, Some(trigger)) => format!("trigger {trigger}"),
        _ => format!("scale level {}", event.level.as_deref().unwrap_or_default()),
    };
    crate::say!(
        json,
        "{} {} in change {} (event {}, #{})",
        event.event.as_str(),
        what,
        event.change_id.as_str(),
        event.event_id,
        event.seq
    );
    if let Some(step) = &report.step {
        crate::say!(json, "  {} is now {}", step.step, step.status.as_str());
    }
    if !report.reopened.is_empty() {
        crate::say!(json, "  reopened: {}", report.reopened.join(", "));
    }
    for conflict in &report.conflicts {
        crate::say!(json, "  conflict: {}", conflict.message);
    }
}

pub fn change_exists(repo: &Path, change: &ChangeId) -> Result<(), CliError> {
    let canon_yaml = repo.join("canon.yaml");
    let store = crate::stores::open_store_for_read(&canon_yaml)
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    let found = crate::subject::latest_records(&store, RecordKind::Change)
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?
        .iter()
        .any(|raw| {
            raw.0.get("change_id").and_then(serde_json::Value::as_str) == Some(change.as_str())
        });
    if found
        || repo
            .join(".canon/changes")
            .join(change.as_str())
            .join("brief.md")
            .is_file()
    {
        return Ok(());
    }
    Err(crate::cli_error::refused(
        "CHANGE_NOT_FOUND",
        format!(
            "change `{}` does not exist: it has no change record and no brief",
            change.as_str()
        ),
    )
    .field("change")
    .hint(atip::Hint::text(
        "pass the id of a change `canon status` lists",
    )))
}

fn write_event(
    repo: &Path,
    call: &EventCall<'_>,
    actor: Option<&str>,
    session: Option<&SessionId>,
    dry_run: bool,
) -> Result<WorkflowEventReport, CliError> {
    let writer = writer(actor, session)?;
    let change = call.change();
    change_exists(repo, change)?;
    let records = Snapshot::new(&repo.join(canon_store::storage::LEDGER_ROOT));
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::load(repo, &records, &flows)?;
    let mut event = new_event(repo, &ctx, change, &writer);
    let mut effective_of: Option<&Effective> = None;
    let mut tolerance = Tolerance::of(repo);
    let mut retroactive_notice: Option<(&'static str, String)> = None;
    match call {
        EventCall::Done(done) => {
            let (effective, step) =
                resolve_step(&ctx, change, done.workflow, done.step, &mut tolerance)?;
            ctx.check_order(change, effective, step, &mut tolerance)?;
            let detection =
                super::retroactive::detect(&ctx, change, effective, step, done.retroactive)?;
            retroactive_notice = super::retroactive::enforce_policy(
                change,
                effective,
                step,
                done.retroactive,
                done.rationale,
                &detection,
            )?;
            let digest = check_evidence(
                repo,
                &ctx,
                &step.evidence,
                step,
                done.evidence,
                true,
                &mut |refusal| {
                    tolerance.judge(
                        RuleId::WORKFLOW_STEP,
                        At::Now,
                        refusal,
                        &step_subject(change, effective, step),
                    )
                },
            )?;
            check_role(&step.role, done.workflow_role, step, "role")?;
            check_handoff(
                repo,
                &ctx,
                change,
                effective,
                step,
                done.from,
                &mut tolerance,
            )?;
            event.event = WorkflowEventKind::Done;
            fill_step(&mut event, effective, step);
            event.evidence = done.evidence.map(str::to_string);
            event.evidence_digest = digest;
            event.workflow_role = done.workflow_role.map(str::to_string);
            event.from = done.from.and_then(|f| WorkflowEventId::parse(f).ok());
            event.retroactive = detection.retroactive;
            if done.retroactive {
                event.rationale = done.rationale.map(|r| r.trim().to_string());
            }
            effective_of = Some(effective);
        }
        EventCall::Skip(skip) => {
            let (effective, step) =
                resolve_step(&ctx, change, skip.workflow, skip.step, &mut tolerance)?;
            ctx.check_order(change, effective, step, &mut tolerance)?;
            let progress = ctx.progress(change, effective)?;
            let left_out = progress
                .status(&step.id)
                .is_some_and(|s| s.status == StepStatus::NotNeeded);
            if !step.skippable && !left_out && ctx.is_selected(change, effective, &step.id)? {
                let needed = why_needed(repo, &ctx, change, effective, step, &progress);
                let refusal = super::define::refusal("WORKFLOW_STEP_CONFLICT", "WORKFLOW_STEP_NOT_SKIPPABLE", format!("step `{}` of `{}` is not skippable (its definition says `skippable: false`) and the change's scale level selects it{needed}", step.id, effective.workflow)).field("/step").hint(atip::Hint::text(format!("do the step and record it: `canon workflows done {} --workflow {} --step {}`", change.as_str(), effective.workflow, step.id)));
                tolerance.judge(
                    RuleId::WORKFLOW_STEP,
                    At::Now,
                    refusal,
                    &step_subject(change, effective, step),
                )?;
            }
            event.event = WorkflowEventKind::Skip;
            fill_step(&mut event, effective, step);
            event.rationale = Some(skip.rationale.trim().to_string());
            effective_of = Some(effective);
        }
        EventCall::Verify(verify) => {
            let (effective, step) =
                resolve_step(&ctx, change, verify.workflow, verify.step, &mut tolerance)?;
            let progress = ctx.own_progress(change, effective)?;
            let current = progress.status(&step.id);
            let done = current
                .filter(|s| {
                    matches!(
                        s.status,
                        StepStatus::Done | StepStatus::AwaitingVerification
                    )
                })
                .and_then(|s| s.event.clone())
                .and_then(|id| ctx.events.iter().find(|e| e.event_id.to_string() == id));
            let Some(done) = done else {
                // Parallel verifiers of one round: the first fail ended it, so the others have nothing left to do (#365).
                let failed = current
                    .filter(|s| s.status == StepStatus::Reopened)
                    .and_then(|s| s.event.as_deref())
                    .is_some_and(|done| super::progress::round_failed(&ctx.events, done));
                if failed {
                    return Err(super::define::refusal(
                        "WORKFLOW_STEP_CONFLICT",
                        "WORKFLOW_STEP_OUT_OF_ORDER",
                        format!(
                            "the round of step `{}` of `{}` in change `{}` already ended in a fail: nothing more is needed, and this verdict is not recorded",
                            step.id,
                            effective.workflow,
                            change.as_str()
                        ),
                    )
                    .field("/step")
                    .hint(atip::Hint::text("do not retry: the step waits for whoever does it, and a new round opens when they record it done again")));
                }
                return Err(super::define::refusal(
                    "WORKFLOW_STEP_CONFLICT",
                    "WORKFLOW_STEP_OUT_OF_ORDER",
                    format!(
                        "step `{}` of `{}` has no `done` to verify in change `{}` (it is {})",
                        step.id,
                        effective.workflow,
                        change.as_str(),
                        current.map_or("pending", |s| s.status.as_str())
                    ),
                )
                .field("/step")
                .hint(atip::Hint::text(format!(
                    "record the step done first: `canon workflows done {} --workflow {} --step {}`",
                    change.as_str(),
                    effective.workflow,
                    step.id
                ))));
            };
            check_role(
                &step.verify_roles(),
                verify.workflow_role,
                step,
                "verify.role",
            )?;
            let independent = step.verify.as_ref().is_none_or(|v| v.independent);
            if independent {
                let doer = &done.envelope.actor;
                let same_session = doer.session_id.as_ref() == Some(&writer.session);
                let distinct_sessions = doer
                    .session_id
                    .as_ref()
                    .is_some_and(|s| s != &writer.session);
                let same_actor = doer.agent_id == writer.actor;
                if same_session || (!distinct_sessions && same_actor) {
                    let who = match (same_session, same_actor) {
                        (true, true) => {
                            format!("session `{}` and actor `{}`", writer.session, writer.actor)
                        }
                        (true, false) => format!("session `{}`", writer.session),
                        _ => format!("actor `{}`", writer.actor),
                    };
                    return Err(super::define::refusal("WORKFLOW_ROLE_DENIED", "WORKFLOW_SELF_VERIFY", format!("step `{}` was recorded done by {who} (event {}); its verification must come from another session", step.id, done.event_id)).field("/actor").hint(atip::Hint::text("have another session with the verifier role run `canon workflows verify`")));
                }
                if step.verify_mode() == VerifyMode::All && verify.verdict == VerifyVerdict::Pass {
                    let existing = super::progress::current_verified_roles(
                        effective,
                        &ctx.change_events(change),
                        &step.id,
                    );
                    for (other_role, (other_event_id, other_session)) in existing {
                        if verify.workflow_role.is_some_and(|r| r != other_role)
                            && other_session.as_deref() == Some(writer.session.as_str())
                        {
                            return Err(super::define::refusal(
                                "WORKFLOW_ROLE_DENIED",
                                "WORKFLOW_VERIFY_SESSION_COLLISION",
                                format!(
                                    "step `{}` was already verified for role `{other_role}` by session `{}` (event {other_event_id}); under `verify.mode: all` each role must verify from a distinct session",
                                    step.id, writer.session
                                ),
                            )
                            .field("/session")
                            .hint(atip::Hint::text(
                                "run `canon workflows verify` for this role from a separate session",
                            )));
                        }
                    }
                }
            }
            let verify_digest =
                if let Some(verify_ev) = step.verify.as_ref().and_then(|v| v.evidence.as_ref()) {
                    let enforce_required = verify.verdict == VerifyVerdict::Pass;
                    check_evidence(
                        repo,
                        &ctx,
                        verify_ev,
                        step,
                        verify.evidence,
                        enforce_required,
                        &mut |refusal| {
                            tolerance.judge(
                                RuleId::WORKFLOW_STEP,
                                At::Now,
                                refusal,
                                &step_subject(change, effective, step),
                            )
                        },
                    )?
                } else {
                    None
                };
            event.event = WorkflowEventKind::Verify;
            fill_step(&mut event, effective, step);
            event.verdict = Some(verify.verdict);
            event.verifies = Some(done.event_id);
            event.workflow_role = verify.workflow_role.map(str::to_string);
            event.evidence = verify.evidence.map(str::to_string);
            event.evidence_digest = verify_digest;
            effective_of = Some(effective);
        }
        EventCall::Judge(judge) => {
            let (scale_version, level, answers) = check_judgement(&ctx, judge)?;
            event.event = WorkflowEventKind::Judge;
            event.level = Some(level);
            event.scale = Some(scale_version);
            event.answers = answers;
        }
        EventCall::Waive(waive) => {
            let triggers = &ctx.defs.config.triggers;
            let Some(trigger) = triggers.iter().find(|t| t.id == waive.trigger) else {
                return Err(unknown_trigger(triggers, waive.trigger));
            };
            if trigger.waive_roles.is_empty() {
                return Err(super::define::refusal(
                    "WORKFLOW_ROLE_DENIED",
                    "WORKFLOW_TRIGGER_UNWAIVABLE",
                    format!(
                        "trigger `{}` has empty `waive_roles` and cannot be waived",
                        trigger.id
                    ),
                )
                .field("/trigger")
                .hint(atip::Hint::text(
                    format!("complete every workflow listed in the trigger's `require_workflows`, or configure `waive_roles` in {}", crate::served::place("canon.yaml", "canon.yaml")),
                )));
            }
            if !trigger
                .waive_roles
                .iter()
                .any(|role| role == waive.workflow_role)
            {
                return Err(super::define::refusal(
                    "WORKFLOW_ROLE_DENIED",
                    "WORKFLOW_ROLE_MISMATCH",
                    format!(
                        "--workflow-role `{}` is not permitted to waive trigger `{}` (allowed: {})",
                        waive.workflow_role,
                        trigger.id,
                        trigger.waive_roles.join(", ")
                    ),
                )
                .field("/workflowRole")
                .expected(trigger.waive_roles.iter().cloned())
                .hint(atip::Hint::text(format!(
                    "pass --workflow-role with one of: {}",
                    trigger.waive_roles.join(", ")
                ))));
            }
            event.waive_reason = check_reason(trigger, waive.waive_reason)?;
            event.approval_ref = super::approval_verifier::check_waiver_approval(
                repo,
                &ctx.defs.config,
                trigger,
                waive.approval_ref,
            )?;
            if waive.one_pr && waive.pull_request.is_none() && crate::served::served() {
                return Err(crate::cli_error::refused(
                    "INPUT_INVALID",
                    "in server mode, `--one-pr` requires `--pull-request <PR>` because the server cannot infer which pull request added the waiver",
                )
                .reason("MISSING_ARGUMENT")
                .field("/pullRequest")
                .hint(atip::Hint::text(
                    "pass `--one-pr --pull-request <owner>/<name>#<number>` (or a PR URL / bare number)",
                )));
            }
            let rationale = waive.rationale.trim();
            event.event = WorkflowEventKind::Skip;
            if waive.one_pr {
                event.waived_once = Some(trigger.id.clone());
                event.waived_pr = waive.pull_request.map(ToString::to_string);
            } else {
                event.waived_trigger = Some(trigger.id.clone());
            }
            event.workflow_role = Some(waive.workflow_role.to_string());
            event.rationale = Some(rationale.to_string());
        }
    }
    event.envelope.advisory = tolerance.mark();
    let mut events = ctx.change_events(change);
    // What the writer is told the record will not do, asked before the record is written so that a failure writes nothing.
    let mut warnings = notices(repo, &ctx, &events, call)?;
    if let Some(notice) = retroactive_notice {
        warnings.push(notice);
    }
    events.push(event.clone());
    let released = super::commands::released_of(&ctx, change, &events);
    let judged = Judged::of(&ctx.defs, &events, &released);
    if let (Some(judged), Some(effective)) = (&judged, effective_of) {
        judged.check_write(effective, &event)?;
    }
    // where the change stands once the record is written
    let progress = match effective_of {
        Some(effective) => {
            let level = ctx.level(change)?;
            let selection = super::progress::selected(effective, level.as_ref());
            let progress = super::progress::covered(
                repo,
                &ctx.defs,
                effective,
                &events,
                level.as_ref(),
                &selection,
            );
            if event.event == WorkflowEventKind::Done
                && event.step.as_deref() == Some(BUILD_STEP)
                && let Some(message) = build_early(change, effective, &progress)
            {
                warnings.push(("WORKFLOW_BUILD_EARLY", format!("warning: {message}")));
            }
            Some(progress)
        }
        None => None,
    };
    persist(repo, &event, dry_run)?;
    tolerance.say(call.command());
    for (code, message) in warnings {
        crate::json_out::warn(code, message);
    }
    let step = progress
        .as_ref()
        .zip(event.step.as_deref())
        .and_then(|(progress, step)| progress.status(step).cloned());
    let reopened = match (&judged, effective_of, &event.step) {
        (Some(_), Some(effective), Some(step)) if event.event == WorkflowEventKind::Done => {
            let before = events
                .iter()
                .position(|earlier| earlier.event_id == event.event_id)
                .unwrap_or(events.len());
            super::progress::reopened_by_done(effective, &events[..before], step)
        }
        _ => Vec::new(),
    };
    let conflicts = judged.map_or_default(|judged| judged.role_conflicts(&ctx));
    Ok(WorkflowEventReport {
        event,
        step,
        reopened,
        conflicts,
    })
}

fn fill_step(event: &mut WorkflowEvent, effective: &Effective, step: &Step) {
    event.workflow = Some(effective.workflow.clone());
    event.step = Some(step.id.clone());
}

/// The version and step an event names, after required mode's scale judgement.
fn resolve_step<'a>(
    ctx: &'a Context<'_>,
    change: &ChangeId,
    workflow: &str,
    step: &str,
    tolerance: &mut Tolerance<'_>,
) -> Result<(&'a Effective, &'a Step), CliError> {
    let effective = ctx.defs.resolve(workflow)?;
    let step = Definitions::step(effective, step)?;
    ctx.check_not_retired(change, workflow)?;
    ctx.check_judged(change, tolerance)?;
    Ok((effective, step))
}

/// `WORKFLOW_ROLE_MISMATCH` when `roles` is not empty and `given` is not one of them.
fn check_role(
    roles: &[String],
    given: Option<&str>,
    step: &Step,
    field: &str,
) -> Result<(), CliError> {
    if roles.is_empty() {
        return Ok(());
    }
    match given {
        Some(role) if roles.iter().any(|r| r == role) => Ok(()),
        Some(role) => Err(super::define::refusal(
            "WORKFLOW_ROLE_DENIED",
            "WORKFLOW_ROLE_MISMATCH",
            format!(
                "--workflow-role `{role}` is not in the step's `{field}` list ({}) of step `{}`",
                roles.join(", "),
                step.id
            ),
        )
        .field("/workflowRole")
        .expected(roles.iter().cloned())
        .hint(atip::Hint::text(format!(
            "pass --workflow-role with one of: {}",
            roles.join(", ")
        )))),
        None => Err(super::define::refusal(
            "WORKFLOW_ROLE_DENIED",
            "WORKFLOW_ROLE_MISMATCH",
            format!(
                "step `{}` names its `{field}` ({}): pass --workflow-role",
                step.id,
                roles.join(", ")
            ),
        )
        .field("/workflowRole")
        .expected(roles.iter().cloned())
        .hint(atip::Hint::text(format!(
            "pass --workflow-role with one of: {}",
            roles.join(", ")
        )))),
    }
}

/// `WORKFLOW_EVIDENCE_INVALID` when the step needs evidence and has none, or the value does not fit its kind.
/// Returns `Some(sha256:...)` for `kind == "artifact"`, `None` otherwise. `allow` is asked about evidence that is missing;
/// evidence that is given and wrong is always refused.
fn check_evidence(
    repo: &Path,
    ctx: &Context<'_>,
    spec: &EvidenceSpec,
    step: &Step,
    evidence: Option<&str>,
    enforce_required: bool,
    allow: &mut dyn FnMut(CliError) -> Result<(), CliError>,
) -> Result<Option<String>, CliError> {
    let kind = spec.kind.as_str();
    let step_id = step.id.as_str();
    let Some(value) = evidence else {
        if enforce_required && spec.required {
            allow(
                super::define::refusal(
                    "WORKFLOW_EVIDENCE_INVALID",
                    "WORKFLOW_EVIDENCE_PATTERN",
                    format!(
                        "step `{step_id}` needs --evidence of kind `{kind}`{}",
                        spec.description
                            .as_deref()
                            .map_or_default(|d| format!(" ({d})"))
                    ),
                )
                .field("/evidence")
                .hint(atip::Hint::text(format!("pass --evidence <{kind}>"))),
            )?;
        }
        return Ok(None);
    };
    if kind == "artifact" {
        let verified = super::artifact::verify_at_write(
            repo,
            step_id,
            value,
            &spec.required_keys,
            ctx.defs.evidence_schema(spec),
        )?;
        return Ok(Some(verified.digest));
    }
    let fits = match kind {
        "path" => super::artifact::fits_path(value),
        "command" => !value.trim().is_empty() && !value.contains(['\n', '\r']),
        "review" => ReviewId::parse(value).is_ok(),
        "record" => {
            ScenarioId::parse(value).is_ok()
                || crate::finding::parse_finding_key(value).is_ok()
                || WorkflowEventId::parse(value).is_ok()
        }
        other => ctx
            .defs
            .config
            .patterns
            .get(other)
            .and_then(|pattern| regex::Regex::new(pattern).ok())
            .is_some_and(|regex| regex.is_match(value)),
    };
    if fits {
        return Ok(None);
    }
    let form = match kind {
        "path" => "a relative path without `..`".to_string(),
        "command" => "a non-empty command line".to_string(),
        "review" => "a review id (26-character ULID)".to_string(),
        "record" => "a scenario id, a finding id (`<change>_<round>_<seq>`) or a workflow event id"
            .to_string(),
        other => format!(
            "a match of `workflows.patterns.{other}` (`{}`)",
            ctx.defs
                .config
                .patterns
                .get(other)
                .map_or_default(String::as_str)
        ),
    };
    Err(super::define::refusal("WORKFLOW_EVIDENCE_INVALID", "WORKFLOW_EVIDENCE_PATTERN", format!("--evidence `{value}` does not fit evidence kind `{kind}` of step `{step_id}`: it must be {form}")).field("/evidence").hint(atip::Hint::text(format!("pass --evidence as {form}"))))
}

/// Why the `notNeededWhen` of `step` does not leave it out, to end the refusal of its skip; empty for a step without
/// one.
fn why_needed(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
    effective: &Effective,
    step: &Step,
    progress: &WorkflowProgress,
) -> String {
    let Some(when) = &step.not_needed_when else {
        return String::new();
    };
    let named = &when.step;
    let Some(done) = progress
        .status(named)
        .filter(|s| s.status == StepStatus::Done)
    else {
        return format!("; it is needed until `{named}` is done");
    };
    let events = ctx.change_events(change);
    let (Some(key), Some(equals)) = (&when.key, &when.equals) else {
        return super::progress::first_replaced(effective, &events, named).map_or_default(
            |event| {
                format!(
                    "; `{named}` replaces nothing, since `{}` was recorded done (event {})",
                    event.step.as_deref().unwrap_or_default(),
                    event.event_id
                )
            },
        );
    };
    match super::progress::unmet(repo, &events, done, key, equals) {
        Some(super::progress::Unmet::NoReceipt) => {
            format!("; it is needed since `{named}` recorded no artifact")
        }
        Some(super::progress::Unmet::Receipt(event)) => format!(
            "; it is needed since the receipt of event {} (`{}`) does not hold `{equals}` under `{key}`",
            event.event_id,
            event.evidence.as_deref().unwrap_or_default()
        ),
        None => String::new(),
    }
}

/// The warning of a `done` that leaves both paths of a `notNeededWhen` recorded. `events` are the change's, before it.
fn both_paths(
    repo: &Path,
    ctx: &Context<'_>,
    events: &[WorkflowEvent],
    done: &DoneCall<'_>,
) -> Option<String> {
    let effective = ctx.defs.resolve(done.workflow).ok()?;
    let step = effective.step(done.step)?;
    if let Some(taken) = super::progress::first_replaced(effective, events, &step.id) {
        return Some(format!(
            "warning: `{}` was already recorded done, so `{}` replaces nothing: every step that names it in `notNeededWhen` is still asked",
            taken.step.as_deref().unwrap_or_default(),
            step.id
        ));
    }
    let named = &step
        .not_needed_when
        .as_ref()
        .filter(|when| when.key.is_none())?
        .step;
    if super::progress::first_replaced(effective, events, named).is_some() {
        return None;
    }
    let every = super::progress::selected(effective, None);
    super::progress::progress(repo, effective, events, &every)
        .status(named)
        .filter(|s| s.status == StepStatus::Done)?;
    Some(format!(
        "warning: `{named}` was done in place of `{}`, so this brings the whole path back: every step that names `{named}` in `notNeededWhen` is asked now",
        step.id
    ))
}

/// What a `waive` or a `judge` will not do (0.62.3 F5), and what a `done` does to the other path, as warnings. `events`
/// are the change's, before this one.
fn notices(
    repo: &Path,
    ctx: &Context<'_>,
    events: &[WorkflowEvent],
    call: &EventCall<'_>,
) -> Result<Vec<(&'static str, String)>, CliError> {
    let (change, waived) = match call {
        EventCall::Waive(waive) => (waive.change, Some(waive)),
        EventCall::Judge(judge) => (judge.change, None),
        EventCall::Done(done) => {
            let mut warnings = Vec::new();
            if let Some(message) = both_paths(repo, ctx, events, done) {
                warnings.push(("WORKFLOW_BOTH_PATHS", message));
            }
            return Ok(warnings);
        }
        EventCall::Skip(_) | EventCall::Verify(_) => return Ok(Vec::new()),
    };
    let mut warnings = Vec::new();
    for subject in shipped_subjects(repo, change)? {
        warnings.push((
            "WORKFLOW_SUBJECT_SHIPPED",
            format!(
                "warning: change `{}` belongs to the shipped subject `{subject}`: `gate check --diff` counts this record only in the pull request that adds the change — open a new change under the subject (`canon changes create`), or reopen it (`canon subjects move {subject} --to verifying --reason <why>`)",
                change.as_str()
            ),
        ));
    }
    let Some(waive) = waived else {
        return Ok(warnings);
    };
    let waived = waive.trigger;
    let only = if waive.one_pr {
        "; a later pull request that changes those files asks again"
    } else {
        ""
    };
    warnings.push((
        "WORKFLOW_WAIVER_COVERS_PULL_REQUEST",
        format!("note: this waiver answers trigger `{waived}` for the whole pull request that records it, every change in it included, except one whose brief lists a file the trigger covers{only}"),
    ));
    if waive.one_pr && super::waivers::valid_waived_for_good(&ctx.defs, events).contains(waived) {
        warnings.push((
            "WORKFLOW_WAIVER_LASTING_APPLIES",
            format!(
                "warning: change `{}` already has a waiver of `{waived}` without `--one-pr`, which still covers it in every pull request",
                change.as_str()
            ),
        ));
    }
    let started: Vec<&str> = ctx
        .defs
        .config
        .triggers
        .iter()
        .filter(|trigger| trigger.id == waived)
        .flat_map(|trigger| trigger.require_workflows.iter().map(|w| w.0.as_str()))
        .filter(|workflow| {
            events
                .iter()
                .any(|e| e.step.is_some() && e.workflow.as_deref() == Some(*workflow))
        })
        .collect();
    if !started.is_empty() {
        warnings.push((
            "WORKFLOW_WAIVER_KEEPS_STEPS",
            format!(
                "warning: change `{}` already has recorded steps of `{}`: the waiver discards no record, so these workflows stay asked in full",
                change.as_str(),
                started.join("`, `")
            ),
        ));
    }
    Ok(warnings)
}

/// The shipped subjects `change` belongs to, by the subject's list or the change's own record.
fn shipped_subjects(repo: &Path, change: &ChangeId) -> Result<Vec<String>, CliError> {
    let store = crate::stores::open_store_for_read(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    let latest = |kind: RecordKind| {
        crate::subject::latest_records(&store, kind)
            .map_err(|e| crate::read_cause::repo_error(e.to_string()))
    };
    let named: Vec<SubjectId> = latest(RecordKind::Change)?
        .into_iter()
        .filter_map(|raw| serde_json::from_value::<Change>(raw.0).ok())
        .filter(|record| record.change_id == *change)
        .flat_map(|record| record.subject_ids)
        .collect();
    let mut shipped: Vec<String> = latest(RecordKind::Subject)?
        .into_iter()
        .filter_map(|raw| serde_json::from_value::<Subject>(raw.0).ok())
        .filter(|subject| {
            subject.status == SubjectStatus::Shipped
                && (subject.change_ids.contains(change) || named.contains(&subject.subject_id))
        })
        .map(|subject| subject.subject_id.as_str().to_string())
        .collect();
    shipped.sort();
    Ok(shipped)
}

/// The handoff checks of a `done` (F10).
fn check_handoff(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
    effective: &Effective,
    step: &Step,
    from: Option<&str>,
    tolerance: &mut Tolerance<'_>,
) -> Result<(), CliError> {
    let senders = ctx.defs.handoff_senders(&effective.workflow, &step.id);
    let names = |senders: Vec<&(String, String)>| {
        senders
            .iter()
            .map(|(w, s)| format!("{w}:{s}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let listed = names(senders.iter().collect());
    if senders.is_empty() {
        if let Some(from) = from {
            return Err(super::define::refusal("WORKFLOW_HANDOFF_INVALID", "WORKFLOW_HANDOFF_WRONG_SOURCE", format!("--from `{from}`: step `{}` of `{}` receives no handoff (no step names it in `handsTo`)", step.id, effective.workflow)).field("/from").hint(atip::Hint::text("drop --from")));
        }
        return Ok(());
    }
    let first_done = !ctx.events.iter().any(|e| {
        e.change_id == *change
            && e.event == WorkflowEventKind::Done
            && e.workflow.as_deref() == Some(effective.workflow.as_str())
            && e.step.as_deref() == Some(step.id.as_str())
    });
    let Some(from) = from else {
        if first_done {
            // Asked of a change that follows a handing workflow, and never once a waiver released one (0.62.3 F6, F7).
            let (followed, released) = super::commands::handover_workflows(repo, ctx, change)?;
            let asked: Vec<&(String, String)> = senders
                .iter()
                .filter(|(w, _)| followed.contains(w))
                .collect();
            if !asked.is_empty() && !senders.iter().any(|(w, _)| released.contains(w)) {
                let listed = names(asked);
                let refusal = super::define::refusal("WORKFLOW_HANDOFF_REQUIRED", "WORKFLOW_HANDOFF_MISSING", format!("step `{}` of `{}` receives a handoff from {listed}; its first `done` in change `{}` must name the handing `done` event with --from", step.id, effective.workflow, change.as_str())).field("/from").hint(atip::Hint::text("pass --from <event-id>: the handing step's current `done` (`canon workflows status <handing change>` prints it)"));
                tolerance.judge(
                    RuleId::WORKFLOW_STEP,
                    At::Now,
                    refusal,
                    &step_subject(change, effective, step),
                )?;
            }
        }
        return Ok(());
    };
    let source = WorkflowEventId::parse(from)
        .ok()
        .and_then(|id| ctx.events.iter().find(|e| e.event_id == id));
    let Some(source) = source.filter(|e| {
        e.event == WorkflowEventKind::Done
            && e.workflow
                .as_ref()
                .zip(e.step.as_ref())
                .is_some_and(|(w, s)| senders.contains(&(w.clone(), s.clone())))
    }) else {
        return Err(super::define::refusal(
            "WORKFLOW_HANDOFF_INVALID",
            "WORKFLOW_HANDOFF_WRONG_SOURCE",
            format!(
                "--from `{from}` names no `done` event of a step that hands to `{}` ({listed})",
                step.id
            ),
        )
        .field("/from")
        .hint(atip::Hint::text(format!(
            "pass the `done` event of one of: {listed}"
        ))));
    };
    let (Some(workflow), Some(handing)) = (&source.workflow, &source.step) else {
        return Ok(());
    };
    let current = match ctx.defs.effective.get(workflow) {
        Some(handing_workflow) => ctx
            .progress(&source.change_id, handing_workflow)?
            .status(handing)
            .cloned(),
        None => None,
    };
    let is_current = current.as_ref().is_some_and(|s| {
        matches!(
            s.status,
            StepStatus::Done | StepStatus::AwaitingVerification
        ) && s.event.as_deref() == Some(from)
    });
    if !is_current {
        let why = match current.as_ref().map(|s| s.status) {
            Some(StepStatus::Done | StepStatus::AwaitingVerification) => {
                "a later `done` of the step superseded it".to_string()
            }
            Some(StepStatus::Reopened) => {
                "the step was reopened (a revise loop or a failed verification)".to_string()
            }
            Some(status) => format!("the step is {} now", status.as_str()),
            None => "the handing workflow no longer passes check".to_string(),
        };
        return Err(crate::cli_error::refused("WORKFLOW_HANDOFF_STALE", format!("--from `{from}` ({workflow}:{handing} in change `{}`) no longer settles the handing step: {why}", source.change_id.as_str())).field("/from").hint(atip::Hint::text(format!("pass the current `done` of {workflow}:{handing}{}", current.and_then(|s| s.event).map_or_default(|e| format!(" ({e})"))))));
    }
    Ok(())
}

/// The checks of a judgement (F8): the scale file, the level, an answer of the right type for every criterion, and a
/// level no lighter than the heaviest its answers force. The scale version, the level and the answers to record.
fn check_judgement(
    ctx: &Context<'_>,
    judge: &JudgeCall<'_>,
) -> Result<(String, String, BTreeMap<String, String>), CliError> {
    let Some((_, scale)) = ctx.defs.resolve_scale()? else {
        return Err(super::define::refusal(
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_UNKNOWN",
            "the repository has no scale file: canon.yaml names no `workflows.scale`",
        )
        .field("/level")
        .hint(atip::Hint::text(format!(
            "add `workflows.scale: <file>` (format scale/1) to {}, lock it, then judge",
            crate::served::place("canon.yaml", "canon.yaml")
        ))));
    };
    let levels: Vec<&str> = scale.levels.iter().map(|l| l.id.as_str()).collect();
    let Some(index) = levels.iter().position(|l| *l == judge.level) else {
        return Err(super::define::refusal(
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_UNKNOWN",
            format!(
                "the scale has no level `{}`; its levels: {}",
                judge.level,
                levels.join(", ")
            ),
        )
        .field("/level")
        .expected(levels.iter().map(|l| (*l).to_string()))
        .hint(atip::Hint::text(format!(
            "pass --level with one of: {}",
            levels.join(", ")
        ))));
    };
    let types = criterion_types(scale);
    let mut answers: BTreeMap<String, String> = BTreeMap::new();
    for answer in judge.answers {
        let Some((id, value)) = answer.split_once('=') else {
            return Err(too_low(format!(
                "--answer `{answer}` is not `<criterion>=<value>`"
            )));
        };
        let (id, value) = (id.trim(), value.trim().to_lowercase());
        let Some(kind) = types.get(id) else {
            return Err(too_low(format!(
                "--answer `{answer}` names no criterion of the scale; its criteria: {}",
                types.keys().cloned().collect::<Vec<_>>().join(", ")
            )));
        };
        let typed = match kind {
            AnswerType::YesNo => matches!(value.as_str(), "yes" | "no"),
            AnswerType::Number => value.parse::<f64>().is_ok(),
        };
        if !typed {
            return Err(too_low(format!(
                "--answer `{answer}`: criterion `{id}` takes {}",
                if *kind == AnswerType::YesNo {
                    "yes or no"
                } else {
                    "a number"
                }
            )));
        }
        answers.insert(id.to_string(), value);
    }
    let missing: Vec<&str> = types
        .keys()
        .map(String::as_str)
        .filter(|id| !answers.contains_key(*id))
        .collect();
    if !missing.is_empty() {
        return Err(too_low(format!(
            "the answers miss criteria: {} (one answer per criterion id)",
            missing.join(", ")
        )));
    }
    let mut forced: Option<(usize, Vec<String>)> = None;
    for (i, level) in scale.levels.iter().enumerate() {
        let met: Vec<String> = level
            .criteria
            .iter()
            .filter(|c| answers.get(&c.id).is_some_and(|a| c.is_met_by(a)))
            .map(|c| c.id.clone())
            .collect();
        if !met.is_empty() {
            forced = Some((i, met));
        }
    }
    if let Some((heaviest, by)) = forced
        && heaviest > index
    {
        return Err(too_low(format!(
            "level `{}` is below `{}`, which the answers force ({})",
            judge.level,
            scale.levels[heaviest].id,
            by.join(", ")
        )));
    }
    for workflow in &scale.levels[index].always {
        ctx.defs.resolve(&workflow.0)?;
    }
    Ok((scale.version.clone(), judge.level.to_string(), answers))
}

fn too_low(message: String) -> CliError {
    super::define::refusal("WORKFLOW_SCALE_INVALID", "WORKFLOW_SCALE_TOO_LOW", message)
        .field("/answer")
        .hint(atip::Hint::text("answer every criterion (`--answer <criterion>=yes|no|<number>`, once per criterion) and judge at least the level the answers force"))
}

fn criterion_types(scale: &ScaleFile) -> BTreeMap<String, AnswerType> {
    scale
        .levels
        .iter()
        .flat_map(|l| l.criteria.iter())
        .filter_map(|c| c.answer_type().map(|t| (c.id.clone(), t)))
        .collect()
}
