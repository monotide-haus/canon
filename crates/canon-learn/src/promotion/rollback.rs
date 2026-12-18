use std::fs;
use std::path::Path;

use canon_model::approval::{
    decode_ed25519_signature, sha256_digest, ApprovalKey, DsseEnvelope, SignatureDecodeError,
    StrategyRollbackStatement, ED25519_ALGORITHM, STRATEGY_ROLLBACK_PAYLOAD_TYPE,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{LearnError, PromotionEvidenceError};
use crate::ids::{StrategyId, TrajectoryId};
use crate::store::StrategyStore;
use crate::strategy::{DemotionEvidence, StrategyLifecycle};

use super::git_tier_path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RollbackRecord {
    pub strategy_id: StrategyId,
    pub actor: String,
    pub reason: String,
    pub rolled_back_at: DateTime<Utc>,
    pub evaluation_digest: Option<String>,
    pub approval_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    pub contradicting_trajectory_id: Option<TrajectoryId>,
    pub outcome_provenance: String,
}
/// Legacy callers cannot bypass authenticated rollback. Use
/// [`rollback_strategy_authenticated`] with an Ed25519 DSSE signature.
pub fn rollback_strategy(
    _strategy_store: &dyn StrategyStore,
    _strategy_id: StrategyId,
    _reason: &str,
    _actor: &str,
    _contradicting_trajectory_id: Option<TrajectoryId>,
    _git_tier_root: &Path,
) -> Result<RollbackRecord, LearnError> {
    Err(PromotionEvidenceError::RollbackUnauthenticated.into())
}

/// Inputs of a signed rollback (0.58b F5 Ed25519 DSSE).
#[derive(Clone, Copy)]
pub struct AuthenticatedRollback<'a> {
    pub strategy_store: &'a dyn StrategyStore,
    pub strategy_id: StrategyId,
    pub reason: &'a str,
    pub actor: &'a str,
    pub contradicting_trajectory_id: Option<TrajectoryId>,
    pub git_tier_root: &'a Path,
    /// Optional explicit repository root for resolving `approval.allowed_signers`.
    pub repo_root: Option<&'a Path>,
    /// Raw 64-byte Ed25519 signature or standard base64 decoding to 64 bytes.
    pub signature: &'a [u8],
    /// Signing meaning (`"approval"` authorizes; any other value refuses with `MEANING_NOT_AUTHORIZING`).
    pub meaning: &'a str,
    /// Optional SPKI DER fingerprint (`sha256:<hex>`); inferred from `allowed_signers` when omitted.
    pub key_fingerprint: Option<&'a str>,
    pub approved_at: DateTime<Utc>,
}
impl std::fmt::Debug for AuthenticatedRollback<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthenticatedRollback")
            .field("strategy_id", &self.strategy_id)
            .field("actor", &self.actor)
            .field("approved_at", &self.approved_at)
            .finish_non_exhaustive()
    }
}

/// Pre-verified rollback plan returned by [`plan_rollback_authenticated`] without mutating
/// parquet or markdown files on disk, so callers running the 0.58b `op_journal` stage all
/// targets BEFORE writing durable outputs.
#[derive(Debug, Clone)]
pub struct PlannedRollback {
    pub record: RollbackRecord,
    pub already_rolled_back: bool,
    pub before_lifecycle: StrategyLifecycle,
    pub demotion_evidence: Option<DemotionEvidence>,
    pub markdown_update: Option<(std::path::PathBuf, Vec<u8>)>,
}

/// Verifies the Ed25519 DSSE rollback signature and plans the parquet/markdown updates WITHOUT
/// mutating any durable state on disk.
pub fn plan_rollback_authenticated(
    rollback: AuthenticatedRollback<'_>,
) -> Result<PlannedRollback, LearnError> {
    let AuthenticatedRollback {
        strategy_store,
        strategy_id,
        reason,
        actor,
        contradicting_trajectory_id,
        git_tier_root,
        repo_root,
        signature,
        meaning,
        key_fingerprint,
        approved_at,
    } = rollback;
    if reason.trim().is_empty() || actor.trim().is_empty() {
        return Err(PromotionEvidenceError::RollbackReasonAndActor.into());
    }
    let repo_root = repo_root.unwrap_or_else(|| {
        git_tier_root
            .parent()
            .and_then(Path::parent)
            .unwrap_or(git_tier_root)
    });
    let allowed_signers = canon_gate::policy::allowed_signers_path(repo_root)
        .map_err(PromotionEvidenceError::AllowedSigners)?
        .ok_or(PromotionEvidenceError::NoVerifierConfigured)?;
    let signers = canon_gate::load_allowed_signers(&allowed_signers)
        .map_err(PromotionEvidenceError::Signature)?;
    if meaning != "approval" {
        return Err(PromotionEvidenceError::Signature(
            canon_gate::ApprovalError::MeaningNotAuthorizing {
                meaning: meaning.to_string(),
            },
        )
        .into());
    }
    let _ = decode_ed25519_signature(signature).map_err(|err| match err {
        SignatureDecodeError::Empty => PromotionEvidenceError::RollbackSignatureRequired,
        SignatureDecodeError::SshSignatureRetired => {
            PromotionEvidenceError::Signature(canon_gate::ApprovalError::SshSignatureRetired)
        }
        SignatureDecodeError::Malformed => {
            PromotionEvidenceError::Signature(canon_gate::ApprovalError::SignatureMalformed)
        }
    })?;
    let fingerprint = match key_fingerprint {
        Some(fp) => {
            canon_gate::find_authorized_signer(&signers, actor, fp)
                .map_err(PromotionEvidenceError::Signature)?;
            fp.to_string()
        }
        None => canon_gate::find_signer_by_principal(&signers, actor)
            .map(|entry| entry.fingerprint.clone())
            .ok_or(PromotionEvidenceError::RollbackActorNotListed)?,
    };
    let reason_digest = sha256_digest(reason.as_bytes());
    let stmt = StrategyRollbackStatement {
        signer: actor.to_string(),
        signed_at: approved_at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        meaning: meaning.to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: fingerprint.clone(),
        },
        strategy: strategy_id.to_string(),
        reason_digest,
    };
    let payload_bytes = stmt.jcs_bytes().map_err(|e| {
        PromotionEvidenceError::Signature(canon_gate::ApprovalError::EnvelopeMalformed {
            detail: e.to_string(),
        })
    })?;
    let envelope = canon_gate::verify_and_wrap_signature(
        &signers,
        actor,
        &fingerprint,
        meaning,
        STRATEGY_ROLLBACK_PAYLOAD_TYPE,
        &payload_bytes,
        signature,
    )
    .map_err(PromotionEvidenceError::Signature)?;
    let Some(item) = strategy_store.find_by_id(&strategy_id)? else {
        return Err(LearnError::UnknownStrategyId(strategy_id.to_string()));
    };
    let before_lifecycle = item.lifecycle.unwrap_or(StrategyLifecycle::Active);
    if item.lifecycle == Some(StrategyLifecycle::RolledBack) {
        return Ok(PlannedRollback {
            record: RollbackRecord {
                strategy_id,
                actor: actor.to_string(),
                reason: reason.to_string(),
                rolled_back_at: item
                    .demotion
                    .as_ref()
                    .map_or_else(Utc::now, DemotionEvidence::demoted_at),
                evaluation_digest: None,
                approval_digest: None,
                envelope: Some(envelope),
                contradicting_trajectory_id,
                outcome_provenance: "already rolled back; no additional write".to_string(),
            },
            already_rolled_back: true,
            before_lifecycle,
            demotion_evidence: None,
            markdown_update: None,
        });
    }
    let now = Utc::now();
    let envelope_json = serde_json::to_vec(&envelope).unwrap_or_default();
    let approval_digest = Some(format!("{:x}", Sha256::digest(&envelope_json)));
    let record = RollbackRecord {
        strategy_id,
        actor: actor.to_string(),
        reason: reason.to_string(),
        rolled_back_at: now,
        evaluation_digest: None,
        approval_digest,
        envelope: Some(envelope),
        contradicting_trajectory_id,
        outcome_provenance: format!("authenticated rollback actor {actor} approved at {approved_at} and applied at {now} for regime {}", item.regime_key.as_str()),
    };
    let demotion_evidence = contradicting_trajectory_id.map(|tid| DemotionEvidence {
        envelope: canon_model::envelope::Envelope::new(
            1,
            canon_model::envelope::RecordKind::Evidence,
            now,
            canon_model::envelope::Actor::new_unattributed(actor),
        ),
        contradicting_trajectory_id: tid,
        reason: reason.to_string(),
        evaluation_digest: record.evaluation_digest.clone(),
        approval_digest: record.approval_digest.clone(),
        outcome_provenance: Some(record.outcome_provenance.clone()),
    });
    let path = git_tier_path(git_tier_root, item.role.as_str(), strategy_id);
    let markdown_update = if path.exists() {
        let mut content = fs::read_to_string(&path)?;
        content.starts_with("---\n").then(|| {
            content = content.replacen("status: active", "status: rolled_back", 1);
            content = content.replacen(
                "---\n",
                &format!("---\nrollback_reason: {reason:?}\nrollback_actor: {actor:?}\n"),
                1,
            );
            (path, content.into_bytes())
        })
    } else {
        None
    };
    Ok(PlannedRollback {
        record,
        already_rolled_back: false,
        before_lifecycle,
        demotion_evidence,
        markdown_update,
    })
}

pub fn rollback_strategy_authenticated(
    rollback: AuthenticatedRollback<'_>,
) -> Result<RollbackRecord, LearnError> {
    let strategy_store = rollback.strategy_store;
    let strategy_id = rollback.strategy_id;
    let planned = plan_rollback_authenticated(rollback)?;
    if planned.already_rolled_back {
        return Ok(planned.record);
    }
    if let Some(evidence) = planned.demotion_evidence {
        strategy_store.mark_demoted(&strategy_id, evidence)?;
    }
    strategy_store.set_lifecycle(&strategy_id, StrategyLifecycle::RolledBack)?;
    if let Some((path, bytes)) = planned.markdown_update {
        fs::write(path, bytes)?;
    }
    Ok(planned.record)
}
