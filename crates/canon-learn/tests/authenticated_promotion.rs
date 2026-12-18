use std::fs;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_ingest::verdict::{Becomes, Polarity, VerdictRow};
use canon_learn::{
    promote_strategy_approved, rebuild_namespace, retrieve, rollback_strategy_authenticated,
    AuthenticatedRollback, ParquetStrategyStore, ParquetTrajectoryStore, PromotionApproval,
    PromotionEvaluation, PromotionEvaluationFields, StrategyLifecycle, StrategyStore, Trajectory,
    TrajectoryId, TrajectoryStore,
};
use canon_model::approval::{
    dsse_pae, ed25519_spki_der, ed25519_spki_fingerprint, sha256_digest, ApprovalKey,
    StrategyPromotionStatement, StrategyRollbackStatement, ED25519_ALGORITHM,
    STRATEGY_PROMOTION_PAYLOAD_TYPE, STRATEGY_ROLLBACK_PAYLOAD_TYPE,
};
use canon_model::ids::{regime_key, RegimeKey, RoleId};
use chrono::{DateTime, Utc};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use sha2::{Digest, Sha256};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

struct SigningFixture {
    repo: tempfile::TempDir,
    keypair: Ed25519KeyPair,
    fingerprint: String,
    principal: &'static str,
}

impl SigningFixture {
    fn new() -> TestResult<Self> {
        let repo = tempfile::tempdir()?;
        let canon_dir = repo.path().join(".canon");
        fs::create_dir_all(&canon_dir)?;
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|err| format!("Ed25519 key generation failed: {err}"))?;
        let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
            .map_err(|err| format!("Ed25519 key decode failed: {err}"))?;
        let raw: [u8; 32] = keypair.public_key().as_ref().try_into()?;
        let spki_der = ed25519_spki_der(&raw);
        let fingerprint = ed25519_spki_fingerprint(&spki_der)?;
        let signers_json = serde_json::json!([{
            "principal": "alice",
            "algorithm": ED25519_ALGORITHM,
            "public_key": BASE64_STANDARD.encode(spki_der),
        }]);
        fs::write(
            canon_dir.join("allowed-signers.json"),
            serde_json::to_vec_pretty(&signers_json)?,
        )?;
        fs::write(
            canon_dir.join("policy.yaml"),
            "approval:\n  allowed_signers: .canon/allowed-signers.json\n",
        )?;
        Ok(Self {
            repo,
            keypair,
            fingerprint,
            principal: "alice",
        })
    }

    fn sign_dsse_base64(&self, payload_type: &str, payload: &[u8]) -> String {
        let pae = dsse_pae(payload_type, payload);
        let sig = self.keypair.sign(&pae);
        BASE64_STANDARD.encode(sig.as_ref())
    }
}
fn regime() -> RegimeKey {
    RegimeKey::parse(regime_key(
        "dev",
        "repo",
        "authenticated-promotion",
        "deadbeef",
    ))
    .unwrap()
}

fn trajectory(at: DateTime<Utc>) -> Trajectory {
    Trajectory::new(
        TrajectoryId::new(),
        regime(),
        "batch authenticated writes",
        "buffer the paired writes before flushing",
        vec![VerdictRow {
            role: RoleId::parse("dev").unwrap(),
            polarity: Polarity::Success,
            becomes: Becomes::StrategyCandidate,
        }],
        at,
        vec!["paired-fixture".to_string()],
    )
    .unwrap()
}

fn result_digest(variant: &str, panel: usize, score: f64) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("{variant}|panel={panel}|score={score:.3}").as_bytes())
    )
}

fn paired_result_digests() -> (Vec<String>, Vec<String>) {
    let baseline = [(0, 0.50), (1, 0.54)];
    let candidate = [(0, 0.91), (1, 0.88)];
    (
        baseline
            .into_iter()
            .map(|(panel, score)| result_digest("baseline", panel, score))
            .collect(),
        candidate
            .into_iter()
            .map(|(panel, score)| result_digest("candidate", panel, score))
            .collect(),
    )
}
fn approved_bundle(
    candidate: &canon_learn::StrategyItem,
    signing: &SigningFixture,
) -> TestResult<(PromotionEvaluation, PromotionApproval)> {
    let (baseline_results, candidate_results) = paired_result_digests();
    let evaluation = PromotionEvaluation::new(
        candidate,
        PromotionEvaluationFields {
            candidate_version: "candidate-v2".into(),
            baseline_result_digests: baseline_results,
            candidate_result_digests: candidate_results,
            corpus_version: "corpus-v1".into(),
            eval_version: "paired-eval-v1".into(),
            context_digest: "context-digest-v1".into(),
            policy_digest: "policy-digest-v1".into(),
            model_digest: "model-digest-v1".into(),
            tool_digest: "tool-digest-v1".into(),
            paired_metrics: [
                ("pairs".to_string(), 2.0),
                ("uplift".to_string(), 0.75),
                ("regressions".to_string(), 0.0),
            ]
            .into_iter()
            .collect(),
            passed: true,
            decision: "promote".into(),
        },
    );
    let approved_at = Utc::now();
    let mut approval = PromotionApproval::new(
        candidate.id,
        evaluation.digest(),
        signing.principal,
        "human",
        true,
        approved_at,
    );
    let stmt = StrategyPromotionStatement {
        signer: signing.principal.to_string(),
        signed_at: approved_at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: signing.fingerprint.clone(),
        },
        strategy: candidate.id.to_string(),
        evaluation_digest: evaluation.digest(),
        approver_role: "human".to_string(),
    };
    let payload = stmt.jcs_bytes()?;
    approval.signature = Some(signing.sign_dsse_base64(STRATEGY_PROMOTION_PAYLOAD_TYPE, &payload));
    approval.signer_key = Some(signing.principal.to_string());
    approval.key_fingerprint = Some(signing.fingerprint.clone());
    approval.integrity_digest = approval.recomputed_integrity_digest();
    Ok((evaluation, approval))
}

fn rollback_signature(
    signing: &SigningFixture,
    strategy_id: canon_learn::StrategyId,
    reason: &str,
    at: &DateTime<Utc>,
) -> TestResult<String> {
    let stmt = StrategyRollbackStatement {
        signer: signing.principal.to_string(),
        signed_at: at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: signing.fingerprint.clone(),
        },
        strategy: strategy_id.to_string(),
        reason_digest: sha256_digest(reason.as_bytes()),
    };
    let payload = stmt.jcs_bytes()?;
    Ok(signing.sign_dsse_base64(STRATEGY_ROLLBACK_PAYLOAD_TYPE, &payload))
}
fn active_ids(items: &[canon_learn::StrategyItem]) -> Vec<canon_learn::StrategyId> {
    items
        .iter()
        .filter(|item| item.lifecycle == Some(StrategyLifecycle::Active))
        .map(|item| item.id)
        .collect()
}

#[test]
fn authenticated_activation_retrieval_rebuild_and_rollback_are_end_to_end() -> TestResult<()> {
    let signing = SigningFixture::new()?;
    let trajectories =
        ParquetTrajectoryStore::open(signing.repo.path().join(".canon/learn/trajectories"));
    let strategies =
        ParquetStrategyStore::open(signing.repo.path().join(".canon/learn/strategies"));
    let git_tier = signing.repo.path().join(".canon/strategies");
    let now = Utc::now();
    let source = trajectory(now);
    trajectories.append(&source)?;

    let initial = rebuild_namespace(&trajectories, &strategies, &regime())?;
    assert!(
        retrieve(&strategies, &regime(), None)?.is_empty(),
        "quarantined candidates must be excluded"
    );
    let candidate = initial
        .into_iter()
        .next()
        .expect("fixture distills one candidate");
    assert_eq!(candidate.lifecycle, Some(StrategyLifecycle::Quarantined));
    let (evaluation, approval) = approved_bundle(&candidate, &signing)?;
    let promotion = promote_strategy_approved(
        &strategies,
        &candidate.id,
        &git_tier,
        &evaluation,
        &approval,
    )?;
    let promoted_bytes = fs::read(&promotion.path)?;
    assert_eq!(
        active_ids(&strategies.query_by_regime_key(&regime())?),
        vec![candidate.id]
    );
    assert_eq!(
        retrieve(&strategies, &regime(), None)?
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        vec![candidate.id]
    );
    assert!(fs::read_to_string(&promotion.path)?
        .contains(&format!("evaluation_digest: {}", evaluation.digest())));
    assert!(fs::read_to_string(&promotion.path)?
        .contains(&format!("approval_digest: {}", approval.integrity_digest)));

    rebuild_namespace(&trajectories, &strategies, &regime())?;
    let rebuilt = strategies
        .find_by_id(&candidate.id)?
        .expect("active candidate survives rebuild");
    assert_eq!(rebuilt.lifecycle, Some(StrategyLifecycle::Active));
    assert_eq!(
        rebuilt.source_trajectory_ids,
        candidate.source_trajectory_ids
    );
    assert_eq!(
        fs::read(&promotion.path)?,
        promoted_bytes,
        "rebuild preserves active promotion provenance"
    );
    assert_eq!(retrieve(&strategies, &regime(), None)?.len(), 1);

    let rollback_reason = "paired fixture contradiction";
    let rollback_at = Utc::now();
    let rollback_sig = rollback_signature(&signing, candidate.id, rollback_reason, &rollback_at)?;
    let rb = rollback_strategy_authenticated(AuthenticatedRollback {
        strategy_store: &strategies,
        strategy_id: candidate.id,
        reason: rollback_reason,
        actor: signing.principal,
        contradicting_trajectory_id: Some(source.id),
        git_tier_root: &git_tier,
        repo_root: Some(signing.repo.path()),
        signature: rollback_sig.as_bytes(),
        meaning: "approval",
        key_fingerprint: Some(&signing.fingerprint),
        approved_at: rollback_at,
    })?;
    assert!(
        rb.envelope.is_some(),
        "rollback returns durable DSSE envelope"
    );
    assert!(
        retrieve(&strategies, &regime(), None)?.is_empty(),
        "rolled-back candidates must be excluded"
    );
    let rolled_back_bytes = fs::read(&promotion.path)?;
    assert!(String::from_utf8_lossy(&rolled_back_bytes).contains("status: rolled_back"));

    rollback_strategy_authenticated(AuthenticatedRollback {
        strategy_store: &strategies,
        strategy_id: candidate.id,
        reason: rollback_reason,
        actor: signing.principal,
        contradicting_trajectory_id: Some(source.id),
        git_tier_root: &git_tier,
        repo_root: Some(signing.repo.path()),
        signature: rollback_sig.as_bytes(),
        meaning: "approval",
        key_fingerprint: Some(&signing.fingerprint),
        approved_at: rollback_at,
    })?;
    assert_eq!(
        fs::read(&promotion.path)?,
        rolled_back_bytes,
        "repeated rollback is idempotent"
    );
    assert_eq!(
        strategies.find_by_id(&candidate.id)?.unwrap().lifecycle,
        Some(StrategyLifecycle::RolledBack)
    );
    Ok(())
}

#[test]
fn tampered_candidate_evaluation_and_signature_leave_zero_active_writes() -> TestResult<()> {
    let signing = SigningFixture::new()?;
    let trajectories =
        ParquetTrajectoryStore::open(signing.repo.path().join(".canon/learn/trajectories"));
    let strategies =
        ParquetStrategyStore::open(signing.repo.path().join(".canon/learn/strategies"));
    let git_tier = signing.repo.path().join(".canon/strategies");
    let source = trajectory(Utc::now());
    trajectories.append(&source)?;
    rebuild_namespace(&trajectories, &strategies, &regime())?;
    let candidate = strategies
        .query_by_regime_key(&regime())?
        .into_iter()
        .next()
        .unwrap();
    let (evaluation, approval) = approved_bundle(&candidate, &signing)?;
    let target = git_tier.join("dev").join(format!("{}.md", candidate.id));

    let mut tampered_candidate = candidate.clone();
    tampered_candidate.content.push_str(" tampered");
    strategies.append(&tampered_candidate)?;
    promote_strategy_approved(
        &strategies,
        &candidate.id,
        &git_tier,
        &evaluation,
        &approval,
    )
    .unwrap_err();
    assert_eq!(
        strategies.find_by_id(&candidate.id)?.unwrap().lifecycle,
        Some(StrategyLifecycle::Quarantined)
    );
    assert!(!target.exists());

    strategies.append(&candidate)?;
    let mut tampered_evaluation = evaluation.clone();
    tampered_evaluation.candidate_digest = "tampered-candidate-digest".to_string();
    promote_strategy_approved(
        &strategies,
        &candidate.id,
        &git_tier,
        &tampered_evaluation,
        &approval,
    )
    .unwrap_err();
    assert_eq!(
        strategies.find_by_id(&candidate.id)?.unwrap().lifecycle,
        Some(StrategyLifecycle::Quarantined)
    );
    assert!(!target.exists());

    let mut tampered_approval = approval;
    tampered_approval.signature =
        Some("-----BEGIN SSH SIGNATURE-----\ntampered\n-----END SSH SIGNATURE-----\n".to_string());
    promote_strategy_approved(
        &strategies,
        &candidate.id,
        &git_tier,
        &evaluation,
        &tampered_approval,
    )
    .unwrap_err();
    assert_eq!(
        strategies.find_by_id(&candidate.id)?.unwrap().lifecycle,
        Some(StrategyLifecycle::Quarantined)
    );
    assert!(!target.exists());
    Ok(())
}
