//! `canon findings` — the handlers of the group.

use crate::cli::finding::{
    FindingAddArgs, FindingCloseArgs, FindingCommand, FindingListArgs, FindingSettleArgs,
};
use std::process::ExitCode;

pub fn run(cmd: FindingCommand) -> ExitCode {
    // What a write asks of the records before it is asked again by the promotion and the next steps (#374).
    let _one_command = matches!(cmd, FindingCommand::Add(_) | FindingCommand::Close(_))
        .then(crate::record_scope::hold);
    match cmd {
        FindingCommand::Add(args) => {
            let FindingAddArgs {
                change_id,
                round,
                seq,
                severity,
                disposition,
                summary,
                rev,
                resolution_rev,
                introduced_rev,
                introduced_unknown,
                review_id,
                escalation,
                file_ref,
                pointer,
                repro_cmd,
                observed,
                expected_outcome,
                scenario_ids,
                actor_id,
                role,
                session_id,
                workflow_tag,
                promote,
                repo,
                json,
                ..
            } = *args;
            if let Some(role) = &role {
                crate::role::warn_if_unknown(role, &crate::context::resolve_repo_root(&repo));
            }
            ExitCode::from(crate::finding::run_add(
                &repo,
                &crate::finding::FindingArgs {
                    change_id,
                    rev: rev.rev,
                    round,
                    seq,
                    severity,
                    disposition,
                    reviewer: actor_id.clone(),
                    summary,
                    resolution_rev,
                    introduced_rev,
                    introduced_unknown,
                    review_id,
                    escalation,
                    file_ref,
                    pointer,
                    repro_cmd,
                    observed,
                    expected_outcome,
                    scenario_ids,
                    actor_id,
                    role,
                    session_id,
                    workflow: workflow_tag.workflow,
                    step: workflow_tag.step,
                    promote: promote.flag(),
                    json,
                },
            ))
        }
        FindingCommand::Close(FindingCloseArgs {
            key:
                crate::finding::FindingKey {
                    change_id,
                    round,
                    seq,
                },
            disposition,
            resolution_rev,
            reason,
            actor_id,
            role,
            session_id,
            workflow_tag,
            promote,
            repo,
            json,
            ..
        }) => {
            if let Some(role) = &role {
                crate::role::warn_if_unknown(role, &crate::context::resolve_repo_root(&repo));
            }
            ExitCode::from(crate::finding::run_close(
                &repo,
                &crate::finding::FindingCloseArgs {
                    change_id,
                    round,
                    seq,
                    disposition,
                    resolution_rev,
                    reason,
                    actor_id,
                    role,
                    session_id,
                    workflow: workflow_tag.workflow,
                    step: workflow_tag.step,
                    promote: promote.flag(),
                    json,
                },
            ))
        }
        FindingCommand::List(FindingListArgs {
            change_id,
            open,
            json,
            repo,
            page,
            fields,
        }) => {
            let fields = crate::cli::fields_text(&fields);
            ExitCode::from(crate::finding::run_list(
                &repo,
                &crate::finding::FindingListArgs {
                    change_id,
                    open,
                    json,
                    page: page.page(),
                    fields,
                },
            ))
        }
        FindingCommand::Settle(FindingSettleArgs {
            change_ids,
            review_ids,
            reason,
            decision,
            safety,
            repo,
            json,
        }) => ExitCode::from(crate::finding_settle::run(
            &repo,
            &crate::finding_settle::SettleCall {
                changes: &change_ids,
                reviews: &review_ids,
                reason: reason.as_deref(),
                decider: decision.request(),
                mode: safety.mode(),
            },
            json,
        )),
    }
}
