//! `canon workflows close` (0.83): close an open workflow on changes whose governing subjects are already
//! `shipped` or `adopted`, without marking unfinished steps `done` or deleting ledger records.
//!
//! The bare run lists each change with the open steps of the closed version and a digest; `--commit`
//! records one `close` event per change, all or none. A person decides ([`crate::decision`]) unless the owner
//! delegated `workflow-retire`. Closing is refused whenever a change has no adopting subject or any adopting
//! subject is not `shipped` or `adopted`.

use std::collections::BTreeSet;
use std::path::Path;

use canon_gate::GateContext;
use canon_gate::spec_coverage::{latest_subjects, subject_change_ids};
use canon_model::{
    ChangeId, Envelope, RecordKind, SessionId, SubjectStatus, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind,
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

const COMMAND: &str = "canon workflows close";

/// What `canon workflows close` was called with.
#[derive(Debug, Clone)]
pub struct CloseCall<'a> {
    pub changes: &'a [ChangeId],
    /// The workflow version to close, `<id>@<version>`.
    pub workflow: &'a str,
    pub rationale: Option<&'a str>,
    /// Permit closing on changes whose governing subjects are not yet `shipped` or `adopted` (human `--approver` only; never `--delegated`).
    pub allow_unshipped: bool,
    pub decider: decision::Request<'a>,
    pub mode: Mode,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes the field by reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One change of the list.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClosingChange {
    pub change: String,
    /// The open steps of the closed version the gate stops asking for.
    pub open_steps: Vec<String>,
    /// Governing subjects not yet `shipped` or `adopted`, populated when `--allow-unshipped` is set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unshipped_subjects: Vec<String>,
    /// `true` when no subject currently adopts the change (only set under `--allow-unshipped`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_adopting_subject: bool,
}

/// `canon workflows close`: the list, and what a commit recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowCloseReport {
    pub workflow: String,
    pub changes: Vec<ClosingChange>,
    /// The `close` events a commit wrote; absent in a preview.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<WorkflowEvent>,
    #[serde(flatten)]
    pub plan: Preview,
}

impl crate::reports::Report for WorkflowCloseReport {}

/// Run the leaf: exit 0 previewed or recorded, 2 refused with nothing written.
pub fn run(repo: &Path, call: &CloseCall<'_>, json: bool) -> u8 {
    match close(&resolve_repo_root(repo), call, json) {
        Ok(()) => 0,
        Err(error) => error.emit(COMMAND, json),
    }
}

fn conflict(reason: &'static str, message: String, hint: String) -> CliError {
    super::define::refusal("WORKFLOW_CLOSE_CONFLICT", reason, message).hint(atip::Hint::text(hint))
}

/// The rationale of a commit: one line that says why.
fn rationale_of<'a>(call: &CloseCall<'a>) -> Result<&'a str, CliError> {
    call.rationale
        .map(str::trim)
        .filter(|why| !why.is_empty())
        .ok_or_else(|| {
            crate::cli_error::refused(
                "INPUT_INVALID",
                "`canon workflows close --commit` records why: pass --rationale, not blank",
            )
            .reason("VALIDATOR")
            .field("/rationale")
            .hint(atip::Hint::text(
                "pass --rationale \"<why the workflow is closed on this already-shipped change>\"",
            ))
        })
}

/// Who asks to decide the commit of `given`, and why.
fn asked<'a>(
    repo: &Path,
    call: &CloseCall<'a>,
    given: &str,
    changes: &[&ChangeId],
) -> Result<(&'a str, Asked), CliError> {
    let rationale = rationale_of(call)?;
    let ids = changes
        .iter()
        .map(|change| change.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let unshipped_flag = if call.allow_unshipped {
        " --allow-unshipped"
    } else {
        ""
    };
    let base = format!(
        "{COMMAND} {ids} --workflow {}{unshipped_flag} --commit --plan-digest {given} --rationale \"<why>\"",
        call.workflow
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

/// Verify that every subject adopting `change` is already `shipped` or `adopted`, unless
/// `allow_unshipped` is set (in which case unshipped subjects and absence of an adopting subject
/// are reported transparently in the preview for human review).
fn check_change_shipped_or_adopted(
    gate: &GateContext,
    change: &ChangeId,
    allow_unshipped: bool,
) -> Result<(Vec<String>, bool), CliError> {
    let subjects = latest_subjects(gate);
    let mut adopting = Vec::new();
    let mut unshipped = Vec::new();
    for subject in subjects {
        if subject_change_ids(gate, subject).contains(change) {
            adopting.push(subject);
            if !matches!(
                subject.status,
                SubjectStatus::Shipped | SubjectStatus::Adopted
            ) {
                unshipped.push(format!(
                    "`{}` ({})",
                    subject.subject_id.as_str(),
                    canon_gate::policy::subject_status_name(subject.status)
                ));
            }
        }
    }
    if adopting.is_empty() {
        if allow_unshipped {
            return Ok((Vec::new(), true));
        }
        return Err(conflict(
            "CHANGE_NOT_SHIPPED",
            format!(
                "change `{}` is not adopted by any subject; `canon workflows close` is only permitted on changes whose governing subjects are already `shipped` or `adopted`",
                change.as_str()
            ),
            "finish the workflow steps (`canon workflows done`), retire it to a newer version (`canon workflows retire`), ship/adopt the subject first, or pass `--allow-unshipped` with a person's `--approver` for a deadlocked historical change".to_string(),
        )
        .field("/changes"));
    }
    if !unshipped.is_empty() {
        if allow_unshipped {
            return Ok((unshipped, false));
        }
        return Err(conflict(
            "CHANGE_NOT_SHIPPED",
            format!(
                "change `{}` has governing subject(s) not yet `shipped` or `adopted`: {}",
                change.as_str(),
                unshipped.join(", ")
            ),
            "finish the workflow steps (`canon workflows done`), move the governing subject(s) to `shipped` or `adopted`, or pass `--allow-unshipped` with a person's `--approver` for a deadlocked historical change".to_string(),
        )
        .field("/changes"));
    }
    Ok((Vec::new(), false))
}

/// One change that may close `wf`, or why it may not.
fn closing(
    repo: &Path,
    gate: &GateContext,
    ctx: &Context<'_>,
    change: &ChangeId,
    wf: &str,
    allow_unshipped: bool,
) -> Result<ClosingChange, CliError> {
    super::write::change_exists(repo, change)?;
    let (unshipped_subjects, no_adopting_subject) =
        check_change_shipped_or_adopted(gate, change, allow_unshipped)?;
    let id = change.as_str();
    let events = ctx.change_events(change);
    let retirements = progress::retirements(&events);
    let closures = progress::closures(&events);
    let status = format!("`canon workflows status {id}` lists what the change follows");
    if closures.contains_key(wf) {
        return Err(conflict(
            "WORKFLOW_CLOSE_NOT_FOLLOWED",
            format!("change `{id}` has closed `{wf}` already; a closure is final"),
            status,
        )
        .field("/changes"));
    }
    if let Some(event) = retirements.get(wf) {
        return Err(conflict(
            "WORKFLOW_CLOSE_NOT_FOLLOWED",
            format!(
                "change `{id}` has retired `{wf}` already, for `{}`",
                event.successor.as_deref().unwrap_or_default()
            ),
            status,
        )
        .field("/changes"));
    }
    let level = ctx.level(change)?;
    let waived = super::waivers::valid_waived_triggers(&ctx.defs, &events);
    let mut forced: BTreeSet<String> = BTreeSet::new();
    if !ctx.defs.config.triggers.is_empty()
        && let Ok((touched, _)) = super::commands::brief_touched_paths(repo, ctx, change)
    {
        for (trigger, _) in super::define::matching_triggers(&ctx.defs.config.triggers, &touched) {
            if !waived.contains(&trigger.id) {
                for req in &trigger.require_workflows {
                    forced.insert(req.0.clone());
                }
            }
        }
    }
    let brief_wf = super::commands::brief_workflow_tag(repo, change);
    let followed = super::commands::followed_workflows(
        ctx,
        change,
        &events,
        level.as_ref(),
        &forced,
        brief_wf,
    );
    if !followed.iter().any(|w| w == wf) {
        return Err(conflict(
            "WORKFLOW_CLOSE_NOT_FOLLOWED",
            format!("change `{id}` does not follow `{wf}`"),
            status,
        )
        .field("/changes"));
    }
    let open_steps = match ctx.defs.effective.get(wf) {
        Some(effective) => ctx
            .progress(change, effective)?
            .steps
            .into_iter()
            .filter(|step| !step.status.satisfies())
            .map(|step| step.step)
            .collect(),
        None => Vec::new(),
    };
    Ok(ClosingChange {
        change: id.to_string(),
        open_steps,
        unshipped_subjects,
        no_adopting_subject,
    })
}

/// The decision of a delegate: its `workflow-retire` entry, every change inside its scope, an approved policy,
/// and no work of its own under the closed version.
fn delegated(
    repo: &Path,
    gate: &GateContext,
    ctx: &Context<'_>,
    delegate: Delegate,
    changes: &[&ChangeId],
    wf: &str,
) -> Result<Decision, CliError> {
    let ids: Vec<&str> = changes.iter().map(|change| change.as_str()).collect();
    crate::round_cap::whole_history(gate, &ids)?;
    let standing = delegation::Standing::read(repo);
    let grant = delegation::act_grant(&standing, delegate.role, Act::WorkflowRetire)?;
    if !grant.scope.is_empty() {
        for change in changes {
            let brief = match crate::brief::canon_brief(repo, change) {
                Some(path) => {
                    let text = canon_store::eio::read_to_string(&path).map_err(|e| {
                        crate::read_cause::brief_read_error(
                            &e,
                            format!("cannot read `{}`: {e}", path.display()),
                        )
                    })?;
                    Some(delegation::BriefFacts::read(gate, change, &text)?)
                }
                None => None,
            };
            if let Some(unmet) = delegation::out_of_scope(gate, grant, change, brief.as_ref()) {
                return Err(delegation::act_refusal(
                    unmet.reason,
                    None,
                    format!("`{}`: {}", change.as_str(), unmet.message),
                    format!(
                        "a person closes it (--approver <name>), or the owner edits the entry's scope{} and approves the policy again (`canon policy approve`)",
                        crate::served::within(canon_model::paths::POLICY_FILE)
                    ),
                ));
            }
        }
    }
    let policy_digest = delegation::approved_digest(&standing)?;
    let session = delegate.session.id.as_str();
    let by_caller = |actor: &str, written: Option<&str>| {
        actor == delegate.actor.as_str() || written == Some(session)
    };
    let tagged = ctx.tagged_versions()?;
    for change in changes {
        let recorded = ctx.change_events(change).iter().any(|e| {
            !matches!(
                e.event,
                WorkflowEventKind::Retire | WorkflowEventKind::Close
            ) && e.workflow.as_deref() == Some(wf)
                && by_caller(
                    &e.envelope.actor.agent_id,
                    e.envelope.actor.session_id.as_ref().map(SessionId::as_str),
                )
        }) || tagged.iter().any(|tagged| {
            tagged.workflow == wf
                && tagged.id_in(change).is_some()
                && by_caller(&tagged.actor, tagged.session.as_deref())
        });
        if recorded {
            return Err(delegation::act_refusal(
                "SELF_APPROVAL",
                Some("/actor"),
                format!(
                    "`{}`: this actor or session recorded a step or a tagged record of `{wf}`; who did the work does not release it",
                    change.as_str()
                ),
                "another session holding the delegated role, with its own actor, closes it, or a person does (--approver <name>)".to_string(),
            ));
        }
    }
    Ok(delegate.decide(grant, policy_digest))
}

fn close(repo: &Path, call: &CloseCall<'_>, json: bool) -> Result<(), CliError> {
    let mut changes: Vec<&ChangeId> = Vec::with_capacity(call.changes.len());
    for change in call.changes {
        if !changes.contains(&change) {
            changes.push(change);
        }
    }
    crate::safety::refuse_unshown("workflows close", &call.mode)?;
    let commit = match &call.mode {
        Mode::Commit(given) => Some(asked(
            repo,
            call,
            &crate::safety::digest_named(given),
            &changes,
        )?),
        Mode::Preview => None,
    };
    let wf = call.workflow;
    let gate = delegation::load_context(repo)?;
    let records = Snapshot::new(&repo.join(canon_store::storage::LEDGER_ROOT));
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::load(repo, &records, &flows)?;
    let list = changes
        .iter()
        .map(|change| closing(repo, &gate, &ctx, change, wf, call.allow_unshipped))
        .collect::<Result<Vec<_>, _>>()?;
    let effects = list
        .iter()
        .map(|item| {
            let mut detail = json!({ "close": wf, "openSteps": item.open_steps });
            if call.allow_unshipped {
                detail["allowUnshipped"] = json!(true);
                if !item.unshipped_subjects.is_empty() {
                    detail["unshippedSubjects"] = json!(item.unshipped_subjects);
                }
                if item.no_adopting_subject {
                    detail["noAdoptingSubject"] = json!(true);
                }
            }
            Effect::record(
                "append",
                format!("workflow_event of change {}", item.change),
            )
            .detail(detail)
        })
        .collect();
    let plan = Plan::new("workflows close", effects, Reads::new())?;
    let mut report = WorkflowCloseReport {
        workflow: wf.to_string(),
        changes: list,
        events: Vec::new(),
        plan: plan.preview(),
    };
    let Some((rationale, asked)) = commit else {
        plan.finish_decision_preview("workflows close", "--rationale", json, &report);
        return Ok(());
    };
    let decision = match asked {
        Asked::Person(decision) => *decision,
        Asked::Delegate(delegate) => delegated(repo, &gate, &ctx, delegate, &changes, wf)?,
    };
    plan.gate(&call.mode)?;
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
                WorkflowEventKind::Close,
            );
            event.workflow = Some(wf.to_string());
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
        let message = format!("failed to record the workflow closure: {e}");
        crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message).hint(
            atip::Hint::text(crate::served::operators(
                "check that the ledger directory is writable, then run the command again",
            )),
        )
    })?;
    for event in &events {
        crate::say!(
            json,
            "closed {wf} in change {} (event {}, #{})",
            event.change_id.as_str(),
            event.event_id,
            event.seq
        );
    }
    report.events = events;
    report.plan = plan.committed();
    if json {
        crate::json_out::data("workflows close", &report);
    }
    Ok(())
}
