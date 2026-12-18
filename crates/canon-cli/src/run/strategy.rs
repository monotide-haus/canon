//! `canon strategies` — the handlers of the group.

use crate::cli::strategy::{
    StrategyApprovalPayloadArgs, StrategyCommand, StrategyPromoteArgs, StrategyRollbackArgs,
};
use std::process::ExitCode;

pub fn run(cmd: StrategyCommand) -> ExitCode {
    match cmd {
        StrategyCommand::Promote(StrategyPromoteArgs {
            strategy_id,
            repo,
            evaluation,
            approval,
            signature_file,
            idempotency_key,
            dry_run,
            json,
            ..
        }) => crate::learn::run_promote_with_options(
            &repo,
            &strategy_id,
            dry_run.dry_run,
            evaluation.as_deref(),
            approval.as_deref(),
            signature_file.as_deref(),
            idempotency_key.as_deref(),
            json,
        ),
        StrategyCommand::ApprovalPayload(StrategyApprovalPayloadArgs {
            strategy_id,
            evaluation,
            rollback,
            reason,
            approver,
            approval_at,
            meaning,
            fingerprint,
            repo,
            json,
        }) => crate::learn::run_approval_payload_with_options(
            &crate::learn::StrategyApprovalPayloadRequest {
                repo: &repo,
                strategy_id: &strategy_id,
                evaluation_path: evaluation.as_deref(),
                rollback,
                reason: reason.as_deref(),
                approver: &approver,
                approval_at,
                meaning: &meaning,
                fingerprint: fingerprint.as_deref(),
                json,
            },
        ),
        StrategyCommand::Rollback(StrategyRollbackArgs {
            strategy_id,
            reason,
            actor_id,
            signature_file,
            approval_at,
            meaning,
            fingerprint,
            idempotency_key,
            contradicting_trajectory_id,
            repo,
            json,
            ..
        }) => crate::learn::run_rollback(&crate::learn::RollbackRequest {
            repo: &repo,
            strategy_id: &strategy_id,
            reason: &reason,
            actor: &actor_id,
            contradicting: contradicting_trajectory_id.as_deref(),
            signature_path: &signature_file,
            approved_at: &approval_at,
            meaning: &meaning,
            fingerprint: fingerprint.as_deref(),
            idempotency_key: idempotency_key.as_deref(),
            json,
        }),
    }
}
