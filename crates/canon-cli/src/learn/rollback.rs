//! `canon strategies rollback`: withdrawing a promoted strategy, and its refusals.

use super::{policy_fix, read_signature, POLICY_UNREADABLE};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use canon_gate::ApprovalError;
use canon_learn::StrategyStore;
use canon_learn::TrajectoryStore;
use canon_learn::{
    plan_rollback_authenticated, AuthenticatedRollback, LearnConfig, ParquetStrategyStore,
    ParquetTrajectoryStore, PlannedRollback, StrategyId, StrategyLifecycle,
};
use canon_model::{
    Actor, Envelope, PreservationEvent, PreservationEventType, PreservationObject,
    PreservationOutcome, RecordKind, RoleId, StrategyItem as LedgerStrategyItem,
    StrategyRollbackApproval,
};
use canon_store::storage::LEDGER_ROOT;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;
use std::process::ExitCode;

/// `canon strategies rollback`: the rollback record.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategyRollbackReport {
    pub strategy_id: String,
    pub actor: String,
    pub reason: String,
    pub rolled_back_at: chrono::DateTime<Utc>,
    pub evaluation_digest: Option<String>,
    pub approval_digest: Option<String>,
    pub contradicting_trajectory_id: Option<String>,
    pub outcome_provenance: String,
}

impl crate::reports::Report for StrategyRollbackReport {}

impl From<&canon_learn::RollbackRecord> for StrategyRollbackReport {
    fn from(record: &canon_learn::RollbackRecord) -> Self {
        Self {
            strategy_id: record.strategy_id.to_string(),
            actor: record.actor.clone(),
            reason: record.reason.clone(),
            rolled_back_at: record.rolled_back_at,
            evaluation_digest: record.evaluation_digest.clone(),
            approval_digest: record.approval_digest.clone(),
            contradicting_trajectory_id: record
                .contradicting_trajectory_id
                .as_ref()
                .map(ToString::to_string),
            outcome_provenance: record.outcome_provenance.clone(),
        }
    }
}

/// The `strategies rollback` flag set, passed from `run/strategy.rs`.
#[derive(Debug)]
pub struct RollbackRequest<'a> {
    pub repo: &'a Path,
    pub strategy_id: &'a StrategyId,
    pub reason: &'a str,
    pub actor: &'a str,
    pub contradicting: Option<&'a str>,
    pub signature_path: &'a Path,
    pub approved_at: &'a str,
    pub meaning: &'a str,
    pub fingerprint: Option<&'a str>,
    pub idempotency_key: Option<&'a str>,
    pub json: bool,
}

pub fn run_rollback(request: &RollbackRequest<'_>) -> ExitCode {
    let RollbackRequest {
        repo,
        strategy_id,
        reason,
        actor,
        contradicting,
        signature_path,
        approved_at,
        meaning,
        fingerprint,
        idempotency_key,
        json,
    } = *request;
    let repo = resolve_repo_root(repo);
    if let Err(err) = crate::op_journal::reconcile_ops(&repo) {
        return ExitCode::from(err.into_cli_error().emit("canon strategies rollback", json));
    }
    if let Some(key) = idempotency_key {
        if let Some(existing) = crate::op_journal::find_by_idempotency_key(&repo, key) {
            crate::json_out::mark_unchanged();
            crate::say!(
                json,
                "unchanged: idempotency key `{key}` already recorded; nothing written"
            );
            if json {
                let data = StrategyRollbackReport {
                    strategy_id: strategy_id.to_string(),
                    actor: actor.to_string(),
                    reason: reason.to_string(),
                    rolled_back_at: existing.envelope.at,
                    evaluation_digest: None,
                    approval_digest: None,
                    contradicting_trajectory_id: contradicting.map(str::to_string),
                    outcome_provenance: "idempotent".to_string(),
                };
                crate::next::finish(
                    &repo,
                    "strategies rollback",
                    &crate::next::Scope::Repo,
                    false,
                    true,
                    &data,
                );
            }
            return ExitCode::SUCCESS;
        }
    }
    let config = match LearnConfig::from_manifest(
        &std::fs::read_to_string(repo.join("canon.yaml")).unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::config_error(error.to_string())
                    .emit("canon strategies rollback", json),
            );
        }
    };
    let store = ParquetStrategyStore::open(repo.join(&config.root).join("strategies"));
    // The id is looked up before anything else is read or checked: an unknown strategy is refused as `strategies approval-payload` refuses it.
    match store.find_by_id(strategy_id) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return ExitCode::from(
                crate::cli_error::refused(
                    "STRATEGY_NOT_FOUND",
                    format!("unknown strategy {strategy_id}"),
                )
                .hint(atip::Hint::text(
                    "check the StrategyId (a ULID) against the strategies this repository holds",
                ))
                .emit("canon strategies rollback", json),
            );
        }
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::repo_error(error.to_string())
                    .emit("canon strategies rollback", json),
            );
        }
    }
    let contradicting = match contradicting
        .map(canon_learn::TrajectoryId::parse)
        .transpose()
    {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_ARGUMENT_INVALID", format!("invalid contradicting trajectory id: {error}")).hint(atip::Hint::text("`canon schema strategies.rollback` lists the accepted arguments and their forms")).emit("canon strategies rollback", json));
        }
    };
    let trajectory_store =
        ParquetTrajectoryStore::open(repo.join(&config.root).join("trajectories"));
    if let Some(id) = contradicting.as_ref() {
        match trajectory_store.find_by_id(id) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return ExitCode::from(crate::cli_error::refused("TRAJECTORY_NOT_FOUND", "contradicting trajectory does not exist").hint(atip::Hint::text("check --contradicting-trajectory against the recorded trajectories, or omit it")).emit("canon strategies rollback", json));
            }
            Err(error) => {
                return ExitCode::from(
                    crate::read_cause::repo_error(format!(
                        "cannot verify contradicting trajectory: {error}"
                    ))
                    .emit("canon strategies rollback", json),
                );
            }
        }
    }
    let signature = match read_signature(&repo, signature_path) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::cli_error::refused(
                    crate::read_cause::signature_code(&error),
                    format!("cannot read detached signature: {error}"),
                )
                .hint(atip::Hint::text(
                    "pass --signature-file <file> pointing at a readable 64-byte raw or base64 Ed25519 signature",
                ))
                .emit("canon strategies rollback", json),
            );
        }
    };
    let approved_at = match canon_model::timestamp::parse_date_time(approved_at) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_ARGUMENT_INVALID", format!("invalid --approval-at timestamp: {error}")).hint(atip::Hint::text("`canon schema strategies.rollback` lists the accepted arguments and their forms")).emit("canon strategies rollback", json));
        }
    };
    let was_rolled_back = matches!(store.find_by_id(strategy_id), Ok(Some(item)) if item.lifecycle == Some(StrategyLifecycle::RolledBack));
    // A rollback that is not already recorded writes the strategy store and the strategy files: refused before the first write.
    if !was_rolled_back {
        let (strategy_dir, files_dir) = (
            repo.join(&config.root).join("strategies"),
            repo.join(&config.strategies_root),
        );
        if let Some(code) = crate::write_mode::refuse_unwritable(
            &[strategy_dir.as_path(), files_dir.as_path()],
            "canon strategies rollback",
            json,
        ) {
            return ExitCode::from(code);
        }
    }
    // F6 Steps 0–3: verify DSSE signature & plan markdown/lifecycle WITHOUT mutating disk first!
    match plan_rollback_authenticated(AuthenticatedRollback {
        strategy_store: &store,
        strategy_id: *strategy_id,
        reason,
        actor,
        contradicting_trajectory_id: contradicting,
        git_tier_root: &repo.join(&config.strategies_root),
        repo_root: Some(&repo),
        signature: &signature,
        meaning,
        key_fingerprint: fingerprint,
        approved_at,
    }) {
        Ok(PlannedRollback {
            record,
            already_rolled_back,
            before_lifecycle,
            demotion_evidence,
            markdown_update,
        }) => {
            if !was_rolled_back && !already_rolled_back {
                let Some(dsse_env) = record.envelope.as_ref() else {
                    return ExitCode::from(
                        crate::cli_error::failed(
                            "WRITE_FAILED",
                            "rollback succeeded without producing a durable DSSE envelope",
                        )
                        .emit("canon strategies rollback", json),
                    );
                };
                let item = match store.find_by_id(strategy_id) {
                    Ok(Some(item)) => item,
                    Ok(None) => {
                        return ExitCode::from(
                            crate::cli_error::failed(
                                "WRITE_FAILED",
                                format!(
                                    "strategy `{strategy_id}` disappeared before journal staging"
                                ),
                            )
                            .emit("canon strategies rollback", json),
                        );
                    }
                    Err(err) => {
                        return ExitCode::from(
                            crate::read_cause::repo_error(err.to_string())
                                .emit("canon strategies rollback", json),
                        );
                    }
                };
                let op_id = crate::op_journal::new_operation_id();
                let mut ledger_item = LedgerStrategyItem::new(
                    Envelope::current(
                        RecordKind::StrategyItem,
                        Utc::now(),
                        Actor::new(actor, RoleId::parse("human").expect("human role")),
                    ),
                    item.regime_key.clone(),
                    item.role.clone(),
                    item.content,
                    None,
                );
                ledger_item.envelope.authority = Some(crate::authority::for_decision(None));
                ledger_item.strategy_id = Some(strategy_id.to_string());
                ledger_item.rollback = Some(StrategyRollbackApproval {
                    actor: actor.to_string(),
                    at: approved_at,
                    reason: reason.to_string(),
                    envelope: Some(dsse_env.clone()),
                    retired: None,
                    operation_id: Some(op_id.clone()),
                });
                let mut item_body = match serde_json::to_value(&ledger_item) {
                    Ok(v) => v,
                    Err(err) => {
                        return ExitCode::from(
                            crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                .emit("canon strategies rollback", json),
                        );
                    }
                };
                if let Err(err) = canon_store::seal_record(RecordKind::StrategyItem, &mut item_body)
                {
                    return ExitCode::from(
                        crate::cli_error::failed("WRITE_FAILED", err.to_string())
                            .emit("canon strategies rollback", json),
                    );
                }
                let item_digest = item_body["digest"].as_str().unwrap_or_default().to_string();
                let name = match canon_store::partition::resolve_name(
                    RecordKind::StrategyItem,
                    &item_body,
                ) {
                    Ok(n) => n,
                    Err(err) => {
                        return ExitCode::from(
                            crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                .emit("canon strategies rollback", json),
                        );
                    }
                };
                let ledger_rel = format!(
                    "{LEDGER_ROOT}/kind={}/{}_{}.json",
                    RecordKind::StrategyItem.as_str(),
                    name.key,
                    name.digest
                );
                let mut item_bytes = match serde_json::to_vec_pretty(&item_body) {
                    Ok(b) => b,
                    Err(err) => {
                        return ExitCode::from(
                            crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                .emit("canon strategies rollback", json),
                        );
                    }
                };
                item_bytes.push(b'\n');
                let strategies_root_rel = repo
                    .join(&config.root)
                    .join("strategies")
                    .strip_prefix(&repo)
                    .unwrap_or(Path::new(".canon/learn/strategies"))
                    .to_string_lossy()
                    .replace('\\', "/");
                let mut ev_env = Envelope::current(
                    RecordKind::PreservationEvent,
                    Utc::now(),
                    Actor::new(actor, RoleId::parse("human").expect("human role")),
                );
                ev_env.authority = Some(crate::authority::for_decision(None));
                let mut pres = PreservationEvent::new(
                    ev_env,
                    PreservationEventType::DigitalSignatureValidation,
                    PreservationOutcome::Success,
                    format!(
                        "validated Ed25519 DSSE strategy rollback by `{actor}` for `{strategy_id}`"
                    ),
                    vec![PreservationObject {
                        r#ref: ledger_rel.clone(),
                        digest: item_digest,
                    }],
                    op_id.clone(),
                );
                pres.idempotency_key = idempotency_key.map(str::to_string);
                let mut targets = Vec::new();
                match crate::op_journal::OpTarget::file(&repo, ledger_rel, &item_bytes) {
                    Ok(t) => targets.push(t),
                    Err(err) => {
                        return ExitCode::from(
                            crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                .emit("canon strategies rollback", json),
                        );
                    }
                }
                if let Some((md_path, md_bytes)) = markdown_update {
                    let md_rel = md_path
                        .strip_prefix(&repo)
                        .unwrap_or(&md_path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    match crate::op_journal::OpTarget::file(&repo, md_rel, &md_bytes) {
                        Ok(t) => targets.push(t),
                        Err(err) => {
                            return ExitCode::from(
                                crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                    .emit("canon strategies rollback", json),
                            );
                        }
                    }
                }
                targets.push(
                    crate::op_journal::OpTarget::strategy_lifecycle_with_demotion(
                        strategies_root_rel,
                        strategy_id,
                        before_lifecycle,
                        StrategyLifecycle::RolledBack,
                        demotion_evidence,
                    ),
                );
                let journal = match crate::op_journal::OpJournal::new(
                    op_id,
                    "strategies rollback",
                    idempotency_key.map(str::to_string),
                    targets,
                    Some(&pres),
                ) {
                    Ok(j) => j,
                    Err(err) => {
                        return ExitCode::from(
                            err.into_cli_error().emit("canon strategies rollback", json),
                        );
                    }
                };
                if let Err(err) = crate::op_journal::execute_op(&repo, &journal) {
                    return ExitCode::from(
                        err.into_cli_error().emit("canon strategies rollback", json),
                    );
                }
            }
            if was_rolled_back {
                crate::json_out::mark_unchanged();
            }
            if json {
                let data = StrategyRollbackReport::from(&record);
                crate::next::finish(
                    &repo,
                    "strategies rollback",
                    &crate::next::Scope::Repo,
                    false,
                    true,
                    &data,
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string(&record).expect("rollback record serializes")
                );
            }
            ExitCode::SUCCESS
        }
        Err(canon_learn::LearnError::InvalidPromotionEvidence(evidence)) => ExitCode::from(
            rollback_refusal(&evidence, reason, actor).emit("canon strategies rollback", json),
        ),
        Err(error) => ExitCode::from(
            crate::cli_error::failed("STRATEGY_ROLLBACK_FAILED", error.to_string())
                .hint(atip::Hint::text(
                    "the message names the cause; fix it and run `canon strategies rollback` again",
                ))
                .emit("canon strategies rollback", json),
        ),
    }
}

fn rollback_refusal(
    evidence: &canon_learn::PromotionEvidenceError,
    reason: &str,
    actor: &str,
) -> CliError {
    use canon_learn::PromotionEvidenceError as Evidence;
    let message = evidence.to_string();
    match evidence {
        Evidence::RollbackReasonAndActor => {
            let field = if reason.trim().is_empty() {
                "--reason"
            } else if actor.trim().is_empty() {
                "--actor"
            } else {
                "--reason"
            };
            crate::cli_error::refused("STRATEGY_ARGUMENT_INVALID", message)
                .field(field)
                .hint(atip::Hint::text("pass a non-blank --reason and --actor, then run `canon strategies rollback` again; nothing was recorded"))
        }
        Evidence::NoVerifierConfigured | Evidence::RollbackUnauthenticated => {
            crate::cli_error::refused("STRATEGY_VERIFIER_REQUIRED", message).hint(atip::Hint::text(
                format!("set `approval: {{ allowed_signers: <path> }}` in {} and have the human approve it with `canon policy approve`, then run `canon strategies rollback` again; nothing was recorded", crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)),
            ))
        }
        Evidence::AllowedSigners(canon_gate::AllowedSignersError::Read { .. })
        | Evidence::AllowedSignersUnreadable(_)
        | Evidence::Signature(ApprovalError::AllowedSignersUnreadable(_)) => {
            let error = crate::read_cause::config_error(message);
            let hint = if error.code() == "CONFIG_INVALID" {
                policy_fix()
            } else {
                crate::served::operators(POLICY_UNREADABLE).into_owned()
            };
            let error = if error.code() == "CONFIG_INVALID" {
                error.reason("POLICY")
            } else {
                error
            };
            error.hint(atip::Hint::text(hint))
        }
        Evidence::AllowedSigners(_)
        | Evidence::Signature(ApprovalError::AllowedSignersInvalid(_)) => {
            crate::cli_error::refused("CONFIG_INVALID", message)
                .reason("POLICY")
                .hint(atip::Hint::text(policy_fix()))
        }
        Evidence::RollbackActorNotListed
        | Evidence::Signature(ApprovalError::SignerDenied { .. }) => {
            crate::cli_error::refused("STRATEGY_SIGNER_DENIED", message).hint(atip::Hint::text(
                "pass an --actor the policy's allowed_signers JSON file lists, or have the human add the actor's Ed25519 key to it and approve the policy, then run `canon strategies rollback` again; nothing was recorded",
            ))
        }
        Evidence::RollbackSignatureRequired
        | Evidence::Signature(ApprovalError::SignatureRequired) => {
            crate::cli_error::refused("STRATEGY_SIGNATURE_REQUIRED", message).hint(atip::Hint::text(
                "the --signature-file is empty: sign the rollback DSSE PAE bytes with the actor's Ed25519 key and pass the signature, then run `canon strategies rollback` again; nothing was recorded",
            ))
        }
        Evidence::Signature(ApprovalError::SshSignatureRetired) => {
            crate::cli_error::refused("STRATEGY_SIGNATURE_INVALID", message)
                .reason("SSH_SIGNATURE_RETIRED")
        }
        Evidence::Signature(ApprovalError::SignatureMalformed) => {
            crate::cli_error::refused("STRATEGY_SIGNATURE_INVALID", message)
                .reason("SIGNATURE_MALFORMED")
        }
        Evidence::Signature(ApprovalError::MeaningNotAuthorizing { .. }) => {
            crate::cli_error::refused("STRATEGY_SIGNATURE_INVALID", message)
                .reason("MEANING_NOT_AUTHORIZING")
        }
        _ => crate::cli_error::refused("STRATEGY_SIGNATURE_INVALID", message).hint(atip::Hint::text(
            "sign the rollback DSSE PAE bytes with an Ed25519 key the policy's allowed_signers lists for the actor, then run `canon strategies rollback` again; nothing was recorded",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// atip.codesplit.06: each condition the signature check of a rollback fails on is the code of its own condition (the real calls are the test of
    /// `spec030_reads.rs`); an operating-system error that a repeat can pass, which no real call can provoke, is `CONFIG_UNAVAILABLE` (retryable).
    #[test]
    fn atip_codesplit_06_each_condition_of_a_refused_rollback_has_its_own_code() {
        use canon_learn::PromotionEvidenceError as Evidence;
        let code = |evidence: Evidence| {
            let error = rollback_refusal(&evidence, "regressed", "alice");
            (error.code(), error.exit(), error.retryable())
        };
        let eio = || std::io::Error::from_raw_os_error(5);
        assert_eq!(
            code(Evidence::RollbackActorNotListed),
            ("STRATEGY_SIGNER_DENIED", 2, false)
        );
        assert_eq!(
            code(Evidence::RollbackSignatureRequired),
            ("STRATEGY_SIGNATURE_REQUIRED", 2, false)
        );
        assert_eq!(
            code(Evidence::NoVerifierConfigured),
            ("STRATEGY_VERIFIER_REQUIRED", 2, false)
        );
        assert_eq!(
            code(Evidence::RollbackReasonAndActor),
            ("STRATEGY_ARGUMENT_INVALID", 2, false)
        );
        assert_eq!(
            code(Evidence::AllowedSignersUnreadable(eio())),
            ("CONFIG_UNAVAILABLE", 2, true)
        );
        assert_eq!(
            code(Evidence::AllowedSignersUnreadable(
                std::io::Error::from_raw_os_error(13)
            )),
            ("CONFIG_DENIED", 2, false)
        );
        assert_eq!(
            code(Evidence::AllowedSignersUnreadable(
                std::io::Error::from_raw_os_error(2)
            )),
            ("CONFIG_INVALID", 2, false)
        );
        assert_eq!(
            code(Evidence::AllowedSigners(
                canon_gate::AllowedSignersError::Read {
                    path: "policy.yaml".into(),
                    source: eio()
                }
            )),
            ("CONFIG_UNAVAILABLE", 2, true)
        );
        assert_eq!(
            code(Evidence::AllowedSigners(
                canon_gate::AllowedSignersError::Empty
            )),
            ("CONFIG_INVALID", 2, false)
        );
        let blank = |reason: &str, actor: &str| {
            rollback_refusal(&Evidence::RollbackReasonAndActor, reason, actor)
        };
        assert_eq!(
            (
                blank(" ", "alice").field_pointer(),
                blank("r", " ").field_pointer()
            ),
            (Some("--reason"), Some("--actor"))
        );
    }
}
