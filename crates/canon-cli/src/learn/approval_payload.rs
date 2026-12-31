//! `canon strategies approval-payload`: the bytes a promotion or rollback approval signs.

use super::read_json;
use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use canon_gate::{find_signer_by_principal, load_allowed_signers};
use canon_learn::StrategyStore;
use canon_learn::{LearnConfig, ParquetStrategyStore, PromotionEvaluation, StrategyId};
use canon_model::approval::{
    ApprovalKey, ED25519_ALGORITHM, STRATEGY_PROMOTION_PAYLOAD_TYPE,
    STRATEGY_ROLLBACK_PAYLOAD_TYPE, StrategyPromotionStatement, StrategyRollbackStatement,
    dsse_pae, sha256_digest,
};
use chrono::Utc;
use std::path::Path;
use std::process::ExitCode;

/// Typed DSSE statement embedded in `canon strategies approval-payload --json`.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum StrategyApprovalStatement {
    Promotion(StrategyPromotionStatement),
    Rollback(StrategyRollbackStatement),
}

/// `canon strategies approval-payload --json`: the DSSE 1.0.2 statement and PAE bytes an external signer signs.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategyApprovalPayloadReport {
    pub payload_type: String,
    pub statement: StrategyApprovalStatement,
    pub pae_base64: String,
    /// The exact DSSE PAE bytes to sign, hex-encoded.
    pub payload_hex: String,
    pub signing_command: String,
    pub approver: String,
    /// The approval time signed into the payload (RFC3339, UTC).
    pub approval_at: String,
    /// The signed subject, `strategy:<id>`.
    pub subject: String,
    pub instructions: String,
}

impl crate::json_out::Report for StrategyApprovalPayloadReport {}

/// Arguments for `canon strategies approval-payload` (promotion or `--rollback --reason`).
#[derive(Debug)]
pub struct StrategyApprovalPayloadRequest<'a> {
    pub repo: &'a Path,
    pub strategy_id: &'a StrategyId,
    pub evaluation_path: Option<&'a Path>,
    pub rollback: bool,
    pub reason: Option<&'a str>,
    pub approver: &'a str,
    pub approval_at: chrono::DateTime<Utc>,
    pub meaning: &'a str,
    pub fingerprint: Option<&'a str>,
    pub json: bool,
}

pub fn run_approval_payload(
    repo: &Path,
    strategy_id: &StrategyId,
    evaluation_path: &Path,
    approver: &str,
    approval_at: chrono::DateTime<Utc>,
    json: bool,
) -> ExitCode {
    run_approval_payload_with_options(&StrategyApprovalPayloadRequest {
        repo,
        strategy_id,
        evaluation_path: Some(evaluation_path),
        rollback: false,
        reason: None,
        approver,
        approval_at,
        meaning: "approval",
        fingerprint: None,
        json,
    })
}

/// Emit the exact DSSE 1.0.2 PAE bytes an external Ed25519 signer must sign.
pub fn run_approval_payload_with_options(req: &StrategyApprovalPayloadRequest<'_>) -> ExitCode {
    let repo = resolve_repo_root(req.repo);
    let config = match LearnConfig::from_manifest(
        &std::fs::read_to_string(repo.join("canon.yaml")).unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::config_error(error.to_string())
                    .emit("canon strategies approval-payload", req.json),
            );
        }
    };
    let store = ParquetStrategyStore::open(repo.join(&config.root).join("strategies"));
    let Some(candidate) = (match store.find_by_id(req.strategy_id) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::repo_error(error.to_string())
                    .emit("canon strategies approval-payload", req.json),
            );
        }
    }) else {
        return ExitCode::from(
            crate::cli_error::refused(
                "STRATEGY_NOT_FOUND",
                format!("unknown strategy {}", req.strategy_id),
            )
            .hint(atip::Hint::text(
                "check the StrategyId (a ULID) against the strategies this repository holds",
            ))
            .emit("canon strategies approval-payload", req.json),
        );
    };
    let resolved_fp = req.fingerprint.map_or_else(
        || {
            canon_gate::policy::allowed_signers_path(&repo)
                .ok()
                .flatten()
                .and_then(|path| load_allowed_signers(&path).ok())
                .and_then(|signers| {
                    find_signer_by_principal(&signers, req.approver)
                        .map(|entry| entry.fingerprint.clone())
                })
                .unwrap_or_else(|| "sha256:<signer-spki-der-sha256>".to_string())
        },
        str::to_string,
    );
    let signed_at = req
        .approval_at
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    let (payload_type, statement_val, jcs_bytes, next_cmd) = if req.rollback {
        let Some(reason) = req.reason.filter(|r| !r.trim().is_empty()) else {
            return ExitCode::from(
                crate::cli_error::refused(
                    "STRATEGY_ARGUMENT_INVALID",
                    "--rollback requires non-blank --reason <text>",
                )
                .field("--reason")
                .emit("canon strategies approval-payload", req.json),
            );
        };
        let stmt = StrategyRollbackStatement {
            signer: req.approver.to_string(),
            signed_at: signed_at.clone(),
            meaning: req.meaning.to_string(),
            key: ApprovalKey {
                algorithm: ED25519_ALGORITHM.to_string(),
                fingerprint: resolved_fp,
            },
            strategy: req.strategy_id.to_string(),
            reason_digest: sha256_digest(reason.as_bytes()),
        };
        let jcs = match stmt.jcs_bytes() {
            Ok(bytes) => bytes,
            Err(err) => {
                return ExitCode::from(
                    crate::cli_error::failed("SERIALIZE_FAILED", err.to_string())
                        .emit("canon strategies approval-payload", req.json),
                );
            }
        };
        let next = format!(
            "canon strategies rollback {} --reason \"{reason}\" --actor {} --approval-at {signed_at} --signature-file sig.bin",
            req.strategy_id, req.approver
        );
        (
            STRATEGY_ROLLBACK_PAYLOAD_TYPE,
            StrategyApprovalStatement::Rollback(stmt),
            jcs,
            next,
        )
    } else {
        let Some(evaluation_path) = req.evaluation_path else {
            return ExitCode::from(
                crate::cli_error::refused(
                    "STRATEGY_ARGUMENT_INVALID",
                    "--evaluation <file> is required unless --rollback is passed",
                )
                .field("--evaluation")
                .emit("canon strategies approval-payload", req.json),
            );
        };
        let evaluation: PromotionEvaluation = match read_json(&repo, evaluation_path) {
            Ok(value) => value,
            Err(error) => {
                return ExitCode::from(crate::cli_error::failed("STRATEGY_FILE_INVALID", format!("invalid evaluation: {error}")).hint(atip::Hint::text("fix the JSON file the message names (`canon schema strategies.promote` documents the inputs), then run the command again")).emit("canon strategies approval-payload", req.json));
            }
        };
        if let Err(error) = evaluation.validate_for(&candidate) {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_EVALUATION_INVALID", format!("evaluation rejected: {error}")).hint(atip::Hint::text("re-run the paired evaluation so it meets the promotion bar, then run `canon strategies approval-payload` again")).emit("canon strategies approval-payload", req.json));
        }
        let stmt = StrategyPromotionStatement {
            signer: req.approver.to_string(),
            signed_at: signed_at.clone(),
            meaning: req.meaning.to_string(),
            key: ApprovalKey {
                algorithm: ED25519_ALGORITHM.to_string(),
                fingerprint: resolved_fp,
            },
            strategy: req.strategy_id.to_string(),
            evaluation_digest: evaluation.digest(),
            approver_role: "human".to_string(),
        };
        let jcs = match stmt.jcs_bytes() {
            Ok(bytes) => bytes,
            Err(err) => {
                return ExitCode::from(
                    crate::cli_error::failed("SERIALIZE_FAILED", err.to_string())
                        .emit("canon strategies approval-payload", req.json),
                );
            }
        };
        let next = format!(
            "canon strategies promote {} --evaluation {} --approval approval.json",
            req.strategy_id,
            evaluation_path.display()
        );
        (
            STRATEGY_PROMOTION_PAYLOAD_TYPE,
            StrategyApprovalStatement::Promotion(stmt),
            jcs,
            next,
        )
    };
    let pae = dsse_pae(payload_type, &jcs_bytes);
    let subject = format!("strategy:{}", req.strategy_id);
    if req.json {
        let report = StrategyApprovalPayloadReport {
            payload_type: payload_type.to_string(),
            statement: statement_val,
            pae_base64: BASE64_STANDARD.encode(&pae),
            payload_hex: pae.iter().map(|byte| format!("{byte:02x}")).collect(),
            signing_command: "openssl pkeyutl -sign -rawin -inkey <key> -in <file>".to_string(),
            approver: req.approver.to_string(),
            approval_at: signed_at,
            subject,
            instructions: "Sign the DSSE PAE bytes externally (`openssl pkeyutl -sign -rawin -inkey <key> -in <file>`) with an Ed25519 key listed in `approval.allowed_signers`.".to_string(),
        };
        let step = crate::status::NextStep {
            command: next_cmd,
            why: "approval-payload only prints the DSSE PAE bytes to sign; Canon never reads private keys".into(),
            actor: crate::status::StepActor::Human,
            role: None,
        };
        crate::json_out::data_with_next(
            "strategies approval-payload",
            &report,
            &crate::next::After::fixed(vec![step]),
        );
    } else {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        if out.write_all(&pae).and_then(|()| out.flush()).is_err() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
