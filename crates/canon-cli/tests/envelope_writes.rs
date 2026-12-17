//! The write commands that printed their own JSON shape answer `{ data, meta }`
//! like every other (0.21): `export`, `learn approve` and `learn rollback`
//! (`purge`, `dispatch`, `ingest` are covered where their other behavior is).
//! A write names what follows in `meta.next` (absent when nothing follows).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/step.rs"]
mod step;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Output;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_ingest::verdict::{Becomes, Polarity, VerdictRow};
use canon_learn::{
    promote_strategy_approved, rebuild_namespace, ParquetStrategyStore, ParquetTrajectoryStore,
    PromotionApproval, PromotionEvaluation, PromotionEvaluationFields, StrategyItem, Trajectory,
    TrajectoryId, TrajectoryStore,
};
use canon_model::approval::{
    dsse_pae, ed25519_spki_der, ed25519_spki_fingerprint, sha256_digest, ApprovalKey,
    StrategyPromotionStatement, StrategyRollbackStatement, ED25519_ALGORITHM,
    STRATEGY_PROMOTION_PAYLOAD_TYPE, STRATEGY_ROLLBACK_PAYLOAD_TYPE,
};
use canon_model::ids::{regime_key, RegimeKey, RoleId};
use chrono::{DateTime, SecondsFormat, Utc};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ACTOR", "envelope-writes")
        .output()
        .expect("spawn canon binary")
}

fn body(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not one JSON document ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

#[test]
fn export_json_is_the_manifest_as_data_with_its_page_in_meta_and_a_next_step() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    for args in [
        &["init", "--no-harness"][..],
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ][..],
    ] {
        assert!(canon(repo, args).status.success());
    }
    let out = canon(repo, &["export", "--kind", "evidence", "--json"]);
    let shown = body(&out);
    assert_eq!(shown["meta"]["operation"], "export", "{shown}");
    for step in shown["meta"].get("next").map_or(&Vec::new(), |next| {
        next.as_array()
            .unwrap_or_else(|| panic!("meta.next is a list when present: {shown}"))
    }) {
        assert!(
            step["operation"].is_string()
                && step["arguments"].is_object()
                && step["reason"].is_string(),
            "a next step is {{operation, arguments, reason}}: {shown}"
        );
    }
    assert_eq!(shown["data"]["schema"], "canon.retention.export", "{shown}");
    assert!(shown["data"]["records"].is_array(), "{shown}");
    assert!(
        shown["data"].get("meta").is_none(),
        "the page state moved to meta: {shown}"
    );
    assert!(
        shown["meta"]["page"]["total"].is_number() && shown["meta"]["page"]["returned"].is_number(),
        "{shown}"
    );
    assert!(
        shown["meta"].get("total").is_none()
            && shown["meta"].get("returned").is_none()
            && shown["meta"].get("hasMore").is_none(),
        "the page state is meta.page: {shown}"
    );
    assert!(
        shown.get("records").is_none(),
        "the old top-level keys are gone: {shown}"
    );

    // With --out the manifest is the file; stdout names it.
    let file = repo.join("manifest.json");
    let written = body(&canon(
        repo,
        &[
            "export",
            "--kind",
            "evidence",
            "--output",
            file.to_str().unwrap(),
            "--json",
        ],
    ));
    assert_eq!(
        written["data"]["output"],
        file.display().to_string(),
        "{written}"
    );
    let manifest: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        manifest["schema"], "canon.retention.export",
        "the file is the manifest itself"
    );
    assert_eq!(
        written["data"]["recordCount"], manifest["recordCount"],
        "{written}"
    );
}

struct Signing {
    repo: tempfile::TempDir,
    keypair: Ed25519KeyPair,
    fingerprint: String,
}

impl Signing {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        let canon_dir = repo.path().join(".canon");
        fs::create_dir_all(&canon_dir).unwrap();
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("Ed25519 keygen");
        let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("Ed25519 decode");
        let raw: [u8; 32] = keypair.public_key().as_ref().try_into().unwrap();
        let spki_der = ed25519_spki_der(&raw);
        let fingerprint = ed25519_spki_fingerprint(&spki_der).expect("fingerprint");
        let signers_json = serde_json::json!([{
            "principal": "alice",
            "algorithm": ED25519_ALGORITHM,
            "public_key": BASE64_STANDARD.encode(spki_der),
        }]);
        fs::write(
            canon_dir.join("allowed-signers.json"),
            serde_json::to_vec_pretty(&signers_json).unwrap(),
        )
        .unwrap();
        fs::write(
            canon_dir.join("policy.yaml"),
            "approval:\n  allowed_signers: .canon/allowed-signers.json\n",
        )
        .unwrap();
        Self {
            repo,
            keypair,
            fingerprint,
        }
    }

    fn sign_dsse(&self, payload_type: &str, payload: &[u8]) -> String {
        let pae = dsse_pae(payload_type, payload);
        let sig = self.keypair.sign(&pae);
        BASE64_STANDARD.encode(sig.as_ref())
    }
}

fn regime() -> RegimeKey {
    RegimeKey::parse(regime_key("dev", "repo", "envelope-writes", "deadbeef")).unwrap()
}

/// A quarantined candidate strategy distilled from one trajectory, and the evaluation that passes it.
fn candidate_and_evaluation(repo: &Path) -> (StrategyItem, PromotionEvaluation) {
    let trajectories = ParquetTrajectoryStore::open(repo.join(".canon/learn/trajectories"));
    let strategies = ParquetStrategyStore::open(repo.join(".canon/learn/strategies"));
    let trajectory = Trajectory::new(
        TrajectoryId::new(),
        regime(),
        "batch writes",
        "buffer the paired writes before flushing",
        vec![VerdictRow {
            role: RoleId::parse("dev").unwrap(),
            polarity: Polarity::Success,
            becomes: Becomes::StrategyCandidate,
        }],
        Utc::now(),
        vec!["fixture".to_string()],
    )
    .unwrap();
    trajectories.append(&trajectory).unwrap();
    let candidate = rebuild_namespace(&trajectories, &strategies, &regime())
        .unwrap()
        .into_iter()
        .next()
        .expect("one candidate");
    let digest = |variant: &str, panel: usize, score: f64| {
        format!(
            "{:x}",
            Sha256::digest(format!("{variant}|panel={panel}|score={score:.3}").as_bytes())
        )
    };
    let evaluation = PromotionEvaluation::new(
        &candidate,
        PromotionEvaluationFields {
            candidate_version: "candidate-v2".into(),
            baseline_result_digests: vec![digest("baseline", 0, 0.50), digest("baseline", 1, 0.54)],
            candidate_result_digests: vec![
                digest("candidate", 0, 0.91),
                digest("candidate", 1, 0.88),
            ],
            corpus_version: "corpus-v1".into(),
            eval_version: "paired-eval-v1".into(),
            context_digest: "context-digest-v1".into(),
            policy_digest: "policy-digest-v1".into(),
            model_digest: "model-digest-v1".into(),
            tool_digest: "tool-digest-v1".into(),
            paired_metrics: BTreeMap::from([
                ("pairs".to_string(), 2.0),
                ("uplift".to_string(), 0.75),
                ("regressions".to_string(), 0.0),
            ])
            .into_iter()
            .collect(),
            passed: true,
            decision: "promote".into(),
        },
    );
    (candidate, evaluation)
}

#[test]
fn strategy_approval_payload_json_is_the_payload_as_data_and_the_signing_is_a_human_step() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let (candidate, evaluation) = candidate_and_evaluation(repo);
    fs::write(
        repo.join("evaluation.json"),
        serde_json::to_vec(&evaluation).unwrap(),
    )
    .unwrap();

    let out = canon(
        repo,
        &[
            "strategies",
            "approval-payload",
            &candidate.id.to_string(),
            "--evaluation",
            "evaluation.json",
            "--approver",
            "alice",
            "--approval-at",
            "2026-01-01T00:00:00Z",
            "--repo",
            ".",
            "--json",
        ],
    );
    let shown = body(&out);
    assert_eq!(
        shown["meta"]["operation"], "strategies.approval-payload",
        "{shown}"
    );
    assert_eq!(
        shown["data"]["subject"],
        format!("strategy:{}", candidate.id),
        "{shown}"
    );
    assert!(
        shown["data"]["payloadHex"]
            .as_str()
            .is_some_and(|hex| !hex.is_empty()),
        "{shown}"
    );
    let step = &shown["meta"]["next"][0];
    assert_eq!(
        step["x-canon"]["actor"], "human",
        "signing is the human's: {shown}"
    );
    assert_eq!(step["operation"], "strategies.promote", "{shown}");
    assert_eq!(step::argv(step)[0], "strategies", "{shown}");
    assert!(
        shown.get("payloadHex").is_none(),
        "the old top-level keys are gone: {shown}"
    );

    // The human form stays the bare payload a signer reads.
    let human = canon(
        repo,
        &[
            "strategies",
            "approval-payload",
            &candidate.id.to_string(),
            "--evaluation",
            "evaluation.json",
            "--approver",
            "alice",
            "--approval-at",
            "2026-01-01T00:00:00Z",
            "--repo",
            ".",
        ],
    );
    assert!(human.status.success());
    let hex: String = human
        .stdout
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        shown["data"]["payloadHex"],
        hex.as_str(),
        "the bare stdout is the payload bytes themselves"
    );
}

#[test]
fn strategy_rollback_json_is_the_record_as_data_with_a_next_step() {
    let signing = Signing::new();
    let repo = signing.repo.path();
    let (candidate, evaluation) = candidate_and_evaluation(repo);
    let strategies = ParquetStrategyStore::open(repo.join(".canon/learn/strategies"));
    let approved_at = Utc::now();
    let mut approval = PromotionApproval::new(
        candidate.id,
        evaluation.digest(),
        "alice",
        "human",
        true,
        approved_at,
    );
    let promo_stmt = StrategyPromotionStatement {
        signer: "alice".to_string(),
        signed_at: approved_at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: signing.fingerprint.clone(),
        },
        strategy: candidate.id.to_string(),
        evaluation_digest: evaluation.digest(),
        approver_role: "human".to_string(),
    };
    let promo_payload = promo_stmt.jcs_bytes().unwrap();
    approval.signature = Some(signing.sign_dsse(STRATEGY_PROMOTION_PAYLOAD_TYPE, &promo_payload));
    approval.signer_key = Some("alice".to_string());
    approval.key_fingerprint = Some(signing.fingerprint.clone());
    approval.integrity_digest = approval.recomputed_integrity_digest();
    promote_strategy_approved(
        &strategies,
        &candidate.id,
        &repo.join(".canon/strategies"),
        &evaluation,
        &approval,
    )
    .unwrap();

    let reason = "paired fixture contradiction";
    let at: DateTime<Utc> = Utc::now();
    let rollback_stmt = StrategyRollbackStatement {
        signer: "alice".to_string(),
        signed_at: at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: signing.fingerprint.clone(),
        },
        strategy: candidate.id.to_string(),
        reason_digest: sha256_digest(reason.as_bytes()),
    };
    let rollback_payload = rollback_stmt.jcs_bytes().unwrap();
    fs::write(
        repo.join("rollback.sig"),
        signing.sign_dsse(STRATEGY_ROLLBACK_PAYLOAD_TYPE, &rollback_payload),
    )
    .unwrap();

    let out = canon(
        repo,
        &[
            "strategies",
            "rollback",
            &candidate.id.to_string(),
            "--reason",
            reason,
            "--actor",
            "alice",
            "--signature-file",
            "rollback.sig",
            "--approval-at",
            &at.to_rfc3339_opts(SecondsFormat::Nanos, true),
            "--repo",
            ".",
            "--json",
        ],
    );
    let shown = body(&out);
    assert_eq!(shown["meta"]["operation"], "strategies.rollback", "{shown}");
    assert!(
        shown["meta"]["next"].is_array(),
        "a write carries meta.next: {shown}"
    );
    assert!(
        shown["data"].is_object() && shown["data"].get("meta").is_none(),
        "the rollback record is data: {shown}"
    );
    assert!(
        shown.get("strategy_id").is_none() && shown.get("reason").is_none(),
        "the old top-level keys are gone: {shown}"
    );
}
