//! `canon workflows retire` (0.62 `canon-0-62-workflow-retire`): a change that moved to a newer version of a workflow
//! stops being asked for the older one.
//!
//! The bare run lists each change with the open steps of the retired version and a digest; `--commit --plan-digest`
//! records one `retire` event per change, all or none. A person decides ([`crate::decision`]) unless the owner delegated
//! `workflow-retire`. A retirement releases only what the change's events and tagged records ask for
//! ([`super::record::AskedFor`] keeps the rest), and deletes nothing.

use std::path::Path;

use canon_model::{
    ChangeId, Envelope, RecordKind, SessionId, WorkflowEvent, WorkflowEventId, WorkflowEventKind,
};
use canon_store::snapshot::Snapshot;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;

use super::progress;
use super::record::Context;
use crate::brief_check::FlowChangesIndex;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::decision::{self, Asked, Decision, Delegate};
use crate::delegation::{self, Act};
use crate::safety::{Effect, Mode, Plan, Preview, Reads};

const COMMAND: &str = "canon workflows retire";

/// What `canon workflows retire` was called with.
#[derive(Debug, Clone)]
pub struct RetireCall<'a> {
    pub changes: &'a [ChangeId],
    /// The version to retire, `<id>@<version>`.
    pub workflow: &'a str,
    /// The newer version that replaces it.
    pub successor: &'a str,
    pub rationale: Option<&'a str>,
    pub decider: decision::Request<'a>,
    pub mode: Mode,
}

/// One change of the list.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetiringChange {
    pub change: String,
    /// The open steps of the retired version the gate stops asking for.
    pub open_steps: Vec<String>,
}

/// `canon workflows retire`: the list, and what a commit recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRetireReport {
    pub workflow: String,
    pub successor: String,
    pub changes: Vec<RetiringChange>,
    /// The `retire` events a commit wrote; absent in a preview.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<WorkflowEvent>,
    #[serde(flatten)]
    pub plan: Preview,
}

impl crate::reports::Report for WorkflowRetireReport {}

/// Run the leaf: exit 0 previewed or recorded, 2 refused with nothing written.
pub fn run(repo: &Path, call: &RetireCall<'_>, json: bool) -> u8 {
    match retire(&resolve_repo_root(repo), call, json) {
        Ok(()) => 0,
        Err(error) => error.emit(COMMAND, json),
    }
}

fn conflict(reason: &'static str, message: String, hint: String) -> CliError {
    super::define::refusal("WORKFLOW_RETIRE_CONFLICT", reason, message).hint(atip::Hint::text(hint))
}

/// The rationale of a commit: one line that says why.
fn rationale_of<'a>(call: &RetireCall<'a>) -> Result<&'a str, CliError> {
    call.rationale
        .map(str::trim)
        .filter(|why| !why.is_empty())
        .ok_or_else(|| {
            crate::cli_error::refused(
                "INPUT_INVALID",
                "`canon workflows retire --commit` records why: pass --rationale, not blank",
            )
            .reason("VALIDATOR")
            .field("/rationale")
            .hint(atip::Hint::text(
                "pass --rationale \"<why the change follows the newer version>\"",
            ))
        })
}

/// Who asks to decide the commit of `given`, and why.
fn asked<'a>(
    repo: &Path,
    call: &RetireCall<'a>,
    given: &str,
    changes: &[&ChangeId],
) -> Result<(&'a str, Asked), CliError> {
    let rationale = rationale_of(call)?;
    let ids = changes
        .iter()
        .map(|change| change.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let base = format!(
        "{COMMAND} {ids} --workflow {} --successor {} --commit --plan-digest {given} --rationale \"<why>\"",
        call.workflow, call.successor
    );
    let person_call = format!("{base} --approver <their name>");
    let relay_call = format!(
        "{person_call} --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
    );
    let asked = decision::ask(
        repo,
        COMMAND,
        rationale,
        &person_call,
        &relay_call,
        call.decider,
    )?;
    Ok((rationale, asked))
}

/// One change that may retire `old`, or why it may not.
fn retiring(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
    old: &str,
) -> Result<RetiringChange, CliError> {
    super::write::change_exists(repo, change)?;
    let id = change.as_str();
    let events = ctx.change_events(change);
    let retirements = progress::retirements(&events);
    let status = format!("`canon workflows status {id}` lists what the change follows");
    if let Some(event) = retirements.get(old) {
        return Err(conflict(
            "WORKFLOW_RETIRE_NOT_FOLLOWED",
            format!(
                "change `{id}` has retired `{old}` already, for `{}`; a retirement is final",
                event.successor.as_deref().unwrap_or_default()
            ),
            status,
        )
        .field("/changes"));
    }
    let asked = ctx.asked_for(change)?;
    let why = asked.why(old).or_else(|| {
        asked.unrecoverable.then(|| {
            "the text its brief's approval read cannot be recovered, so the `workflow` it named is unknown: fetch the history or approve the brief again".to_string()
        })
    });
    if let Some(why) = why {
        return Err(conflict(
            "WORKFLOW_RETIRE_STILL_REQUIRED",
            format!("change `{id}` is still asked for `{old}`: {why}"),
            "a retirement releases only what events and tagged records ask for: do the steps (`canon workflows done`); the brief's `workflow` tag changes only with a new brief approval".to_string(),
        )
        .field("/workflow"));
    }
    let followed = events
        .iter()
        .any(|e| e.event != WorkflowEventKind::Retire && e.workflow.as_deref() == Some(old))
        || retirements
            .values()
            .any(|e| e.successor.as_deref() == Some(old))
        || ctx
            .tagged()
            .iter()
            .any(|tagged| tagged.workflow == old && tagged.id_in(change).is_some());
    if !followed {
        return Err(conflict(
            "WORKFLOW_RETIRE_NOT_FOLLOWED",
            format!("change `{id}` does not follow `{old}`"),
            status,
        )
        .field("/changes"));
    }
    let open_steps = match ctx.defs.effective.get(old) {
        Some(effective) => ctx
            .progress(change, effective)?
            .steps
            .into_iter()
            .filter(|step| !step.status.satisfies())
            .map(|step| step.step)
            .collect(),
        None => Vec::new(),
    };
    Ok(RetiringChange {
        change: id.to_string(),
        open_steps,
    })
}

/// The decision of a delegate: its entry, every change inside its scope, an approved policy, and no work of its own
/// under the retired version.
fn delegated(
    repo: &Path,
    ctx: &Context<'_>,
    delegate: Delegate,
    changes: &[&ChangeId],
    old: &str,
) -> Result<Decision, CliError> {
    let ids: Vec<&str> = changes.iter().map(|change| change.as_str()).collect();
    crate::round_cap::whole_history(repo, &ids)?;
    let standing = delegation::Standing::read(repo);
    let grant = delegation::act_grant(&standing, delegate.role, Act::WorkflowRetire)?;
    if !grant.scope.is_empty() {
        let gate = delegation::load_context(repo)?;
        for change in changes {
            let brief = match crate::brief::canon_brief(repo, change) {
                Some(path) => {
                    let text = canon_store::eio::read_to_string(&path).map_err(|e| {
                        crate::read_cause::brief_read_error(
                            &e,
                            format!("cannot read `{}`: {e}", path.display()),
                        )
                    })?;
                    Some(delegation::BriefFacts::read(&gate, change, &text)?)
                }
                None => None,
            };
            if let Some(unmet) = delegation::out_of_scope(&gate, grant, change, brief.as_ref()) {
                return Err(delegation::act_refusal(
                    unmet.reason,
                    None,
                    format!("`{}`: {}", change.as_str(), unmet.message),
                    format!("a person retires it (--approver <name>), or the owner edits the entry's scope{} and approves the policy again (`canon policy approve`)", crate::served::within(canon_model::paths::POLICY_FILE)),
                ));
            }
        }
    }
    let policy_digest = delegation::approved_digest(&standing)?;
    let session = delegate.session.as_str();
    let by_caller = |actor: &str, written: Option<&str>| {
        actor == delegate.actor.as_str() || written == Some(session)
    };
    let tagged = ctx.tagged_versions()?;
    for change in changes {
        let recorded = ctx.change_events(change).iter().any(|e| {
            e.event != WorkflowEventKind::Retire
                && e.workflow.as_deref() == Some(old)
                && by_caller(
                    &e.envelope.actor.agent_id,
                    e.envelope.actor.session_id.as_ref().map(SessionId::as_str),
                )
        }) || tagged.iter().any(|tagged| {
            tagged.workflow == old
                && tagged.id_in(change).is_some()
                && by_caller(&tagged.actor, tagged.session.as_deref())
        });
        if recorded {
            return Err(delegation::act_refusal(
                "SELF_APPROVAL",
                Some("/actor"),
                format!(
                    "`{}`: this actor or session recorded a step or a tagged record of `{old}`; who did the work does not release it",
                    change.as_str()
                ),
                "another session holding the delegated role, with its own actor, retires it, or a person does (--approver <name>)".to_string(),
            ));
        }
    }
    Ok(delegate.decide(grant, policy_digest))
}

fn retire(repo: &Path, call: &RetireCall<'_>, json: bool) -> Result<(), CliError> {
    let mut changes: Vec<&ChangeId> = Vec::with_capacity(call.changes.len());
    for change in call.changes {
        if !changes.contains(&change) {
            changes.push(change);
        }
    }
    let commit = match &call.mode {
        Mode::Commit(given) => Some((given.as_str(), asked(repo, call, given, &changes)?)),
        Mode::Preview => None,
    };
    let (old, new) = (call.workflow, call.successor);
    if !progress::is_newer(old, new) {
        return Err(conflict(
            "WORKFLOW_RETIRE_NOT_NEWER",
            format!("`{new}` is not a higher version of the workflow of `{old}`"),
            "pass --successor <id>@<version>, the same id as --workflow with a higher version; leaving a workflow for another one is not a retirement".to_string(),
        )
        .field("/successor"));
    }
    let records = Snapshot::new(&repo.join(canon_store::storage::LEDGER_ROOT));
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::load(repo, &records, &flows)?;
    ctx.defs.resolve(new)?;
    let list = changes
        .iter()
        .map(|change| retiring(repo, &ctx, change, old))
        .collect::<Result<Vec<_>, _>>()?;
    let effects = list
        .iter()
        .map(|item| {
            Effect::record(
                "append",
                format!("workflow_event of change {}", item.change),
            )
            .detail(json!({ "retire": old, "for": new, "openSteps": item.open_steps }))
        })
        .collect();
    let plan = Plan::new("workflows retire", effects, Reads::new())?;
    let mut report = WorkflowRetireReport {
        workflow: old.to_string(),
        successor: new.to_string(),
        changes: list,
        events: Vec::new(),
        plan: plan.preview(),
    };
    let Some((given, (rationale, asked))) = commit else {
        plan.finish_decision_preview("workflows retire", "--rationale", json, &report);
        return Ok(());
    };
    let decision = match asked {
        Asked::Person(decision) => *decision,
        Asked::Delegate(delegate) => delegated(repo, &ctx, delegate, &changes, old)?,
    };
    if given != plan.digest() {
        return Err(conflict(
            "PLAN_STALE",
            "the list differs from the previewed digest; nothing was written".to_string(),
            "run the call again without --commit and --plan-digest, read the list, then commit the digest it prints".to_string(),
        )
        .field("/planDigest"));
    }
    let events: Vec<WorkflowEvent> = changes
        .iter()
        .map(|change| {
            let mut event = WorkflowEvent::new(
                Envelope::current(
                    RecordKind::WorkflowEvent,
                    Utc::now(),
                    decision.actor.clone(),
                )
                .with_authority(decision.authority.clone()),
                WorkflowEventId::new(),
                (*change).clone(),
                ctx.next_seq(change),
                WorkflowEventKind::Retire,
            );
            event.workflow = Some(old.to_string());
            event.successor = Some(new.to_string());
            event.rationale = Some(rationale.to_string());
            event.approver = Some(decision.approver.clone());
            event.relay.clone_from(&decision.relay);
            event.quoted_from.clone_from(&decision.quoted_from);
            event.delegation.clone_from(&decision.delegation);
            event
        })
        .collect();
    let store = crate::stores::open_store(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    crate::write_mode::check_kinds_writable(
        &repo.join("canon.yaml"),
        &[RecordKind::WorkflowEvent],
    )?;
    store.persist_many(&events).map_err(|e| {
        let message = format!("failed to record the retirement: {e}");
        crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message).hint(
            atip::Hint::text(crate::served::operators(
                "check that the ledger directory is writable, then run the command again",
            )),
        )
    })?;
    for event in &events {
        crate::say!(
            json,
            "retired {old} for {new} in change {} (event {}, #{})",
            event.change_id.as_str(),
            event.event_id,
            event.seq
        );
    }
    report.events = events;
    report.plan = plan.committed();
    if json {
        crate::json_out::data("workflows retire", &report);
    }
    Ok(())
}
