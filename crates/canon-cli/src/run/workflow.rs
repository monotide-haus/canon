//! `canon workflows` — the handlers of the group (0.58).

use crate::cli::workflow::{
    WorkflowCheckArgs, WorkflowCommand, WorkflowDoneArgs, WorkflowGetArgs, WorkflowJudgeArgs,
    WorkflowLockArgs, WorkflowRetireArgs, WorkflowSkipArgs, WorkflowStatusArgs, WorkflowVerifyArgs,
    WorkflowWaiveArgs,
};
use crate::workflow::commands::{run_check, run_get, run_status};
use crate::workflow::retire::RetireCall;
use crate::workflow::write::{
    run_event, run_lock, DoneCall, EventCall, JudgeCall, SkipCall, VerifyCall, WaiveCall,
};
use std::process::ExitCode;

pub fn run(cmd: WorkflowCommand) -> ExitCode {
    ExitCode::from(match cmd {
        WorkflowCommand::Check(WorkflowCheckArgs { repo, json }) => run_check(&repo, json),
        WorkflowCommand::Lock(WorkflowLockArgs { repo, json }) => run_lock(&repo, json),
        WorkflowCommand::Get(WorkflowGetArgs {
            workflow,
            effective,
            repo,
            json,
        }) => run_get(&repo, &workflow, effective, json),
        WorkflowCommand::Status(WorkflowStatusArgs {
            change_id,
            repo,
            json,
        }) => run_status(&repo, &change_id, json),
        WorkflowCommand::Done(WorkflowDoneArgs {
            change_id,
            workflow,
            step,
            evidence,
            workflow_role,
            from,
            writer,
            repo,
            dry_run,
            json,
        }) => run_event(
            &repo,
            &EventCall::Done(DoneCall {
                change: &change_id,
                workflow: &workflow,
                step: &step,
                evidence: evidence.as_deref(),
                workflow_role: workflow_role.as_deref(),
                from: from.as_deref(),
            }),
            writer.actor.as_deref(),
            writer.session_id.as_ref(),
            dry_run.dry_run,
            json,
        ),
        WorkflowCommand::Skip(WorkflowSkipArgs {
            change_id,
            workflow,
            step,
            rationale,
            writer,
            repo,
            dry_run,
            json,
        }) => run_event(
            &repo,
            &EventCall::Skip(SkipCall {
                change: &change_id,
                workflow: &workflow,
                step: &step,
                rationale: &rationale,
            }),
            writer.actor.as_deref(),
            writer.session_id.as_ref(),
            dry_run.dry_run,
            json,
        ),
        WorkflowCommand::Judge(WorkflowJudgeArgs {
            change_id,
            level,
            answers,
            writer,
            repo,
            dry_run,
            json,
        }) => run_event(
            &repo,
            &EventCall::Judge(JudgeCall {
                change: &change_id,
                level: &level,
                answers: &answers,
            }),
            writer.actor.as_deref(),
            writer.session_id.as_ref(),
            dry_run.dry_run,
            json,
        ),
        WorkflowCommand::Verify(WorkflowVerifyArgs {
            change_id,
            workflow,
            step,
            result,
            workflow_role,
            evidence,
            writer,
            repo,
            dry_run,
            json,
        }) => run_event(
            &repo,
            &EventCall::Verify(VerifyCall {
                change: &change_id,
                workflow: &workflow,
                step: &step,
                verdict: result,
                workflow_role: workflow_role.as_deref(),
                evidence: evidence.as_deref(),
            }),
            writer.actor.as_deref(),
            writer.session_id.as_ref(),
            dry_run.dry_run,
            json,
        ),
        WorkflowCommand::Waive(WorkflowWaiveArgs {
            change_id,
            trigger,
            workflow_role,
            rationale,
            one_pr,
            writer,
            repo,
            dry_run,
            json,
        }) => run_event(
            &repo,
            &EventCall::Waive(WaiveCall {
                change: &change_id,
                trigger: &trigger,
                workflow_role: &workflow_role,
                rationale: &rationale,
                one_pr,
            }),
            writer.actor.as_deref(),
            writer.session_id.as_ref(),
            dry_run.dry_run,
            json,
        ),
        WorkflowCommand::Retire(WorkflowRetireArgs {
            change_ids,
            workflow,
            successor,
            rationale,
            decision,
            safety,
            repo,
            json,
        }) => crate::workflow::retire::run(
            &repo,
            &RetireCall {
                changes: &change_ids,
                workflow: &workflow,
                successor: &successor,
                rationale: rationale.as_deref(),
                decider: decision.request(),
                mode: safety.mode(),
            },
            json,
        ),
    })
}
