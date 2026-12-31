//! Integration test for `canon strategy promote <strategy_id>` (S6
//! `role-strategy-memory` task group 4 / task 5.2, gate wiring s37
//! `execution-graph-topology`), run as a real subprocess against the
//! real `canon` binary: seed a distilled `StrategyItem` into the
//! operator-local parquet warm tier, then prove direct promotion is
//! refused without paired evaluation and verified approval, and that
//! promotion with a valid paired evaluation and an SSH-signed human
//! approval writes the git-tier file.
//!
//! # Why every promoting fixture now also seeds trajectories
//! S6 shipped `canon learn promote` before S7's statistical gates
//! existed, so the original version of this file seeded ONLY a
//! `StrategyItem` and asserted exit `0`. That encoded the gap S6's own
//! design named as temporary ("[Mitigation] S7's statistical-promotion
//! gate is the primary enforcement point"): promotion into the
//! git-tracked, PR-reviewed tier was reachable with zero corroborating
//! evidence. The gate is wired now, so a promoting fixture must supply
//! the evidence a promotion claims to rest on — direct activation
//! additionally requires paired evaluation and verified approval, and
//! the blocked cases below are the other half of that contract.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use canon_ingest::verdict::{Becomes, Polarity, VerdictRow};
use canon_learn::{
    ParquetStrategyStore, ParquetTrajectoryStore, PromotionApproval, PromotionEvaluation,
    PromotionEvaluationFields, StrategyId, StrategyItem, StrategyItemFields, StrategyLifecycle,
    StrategyStore, Trajectory, TrajectoryId, TrajectoryStore, TrajectoryVerdict, VerdictOutcome,
};
use canon_model::approval::{
    ApprovalKey, ED25519_ALGORITHM, STRATEGY_PROMOTION_PAYLOAD_TYPE, StrategyPromotionStatement,
    dsse_pae, ed25519_spki_der, ed25519_spki_fingerprint,
};
use canon_model::ids::{RegimeKey, RoleId, regime_key};
use chrono::{Duration, Utc};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};

/// The single regime every fixture in this file shares — the strategy
/// and its corroborating trajectories MUST agree on it, because
/// `PromotionGate::evaluate` ignores samples from any other regime.
fn fixture_regime() -> RegimeKey {
    RegimeKey::parse(regime_key("dev", "canon", "join-spine", "9c93d024b1a2")).unwrap()
}

fn dev_role() -> RoleId {
    RoleId::parse("dev").unwrap()
}

fn seed_strategy(repo: &Path, content: &str) -> StrategyId {
    let store = ParquetStrategyStore::open(repo.join(".canon").join("learn").join("strategies"));
    let id = StrategyId::new();
    let item = StrategyItem::new(StrategyItemFields {
        id,
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: content.into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    });
    store.append(&item).expect("seed strategy");
    id
}

/// Appends `count` trajectories to [`fixture_regime`], each already
/// RESOLVED to `outcome` and spaced one day apart inside the gate's
/// trailing 30-day window. `outcome` is applied via
/// `Trajectory::with_verdict_record`, the documented seam for a fixture
/// that wants a pre-resolved trajectory without a separate
/// `mark_trajectory_verdict` round trip.
fn seed_trajectories(repo: &Path, count: usize, outcome: VerdictOutcome) {
    let store =
        ParquetTrajectoryStore::open(repo.join(".canon").join("learn").join("trajectories"));
    let now = Utc::now();
    for i in 0..count {
        // Chronological, most recent last — the occurrence gate folds
        // samples in time order, so ordering is load-bearing.
        let at = now - Duration::days(i64::try_from(count - i).expect("small count"));
        append_trajectory(&store, at, outcome);
    }
}

fn append_trajectory(
    store: &ParquetTrajectoryStore,
    at: chrono::DateTime<Utc>,
    outcome: VerdictOutcome,
) {
    let row = VerdictRow {
        role: dev_role(),
        polarity: Polarity::Success,
        becomes: Becomes::StrategyCandidate,
    };
    let trajectory = Trajectory::new(
        TrajectoryId::new(),
        fixture_regime(),
        "landed the change",
        "fixture",
        vec![row],
        at,
        vec![],
    )
    .expect("fixture trajectory is well formed");
    let trajectory = if outcome == VerdictOutcome::Pending {
        // `Pending` IS the constructor default; `with_verdict_record`
        // would be a no-op, and `mark_trajectory_verdict` rejects it.
        trajectory
    } else {
        trajectory.with_verdict_record(TrajectoryVerdict::new(outcome, 0.9))
    };
    store.append(&trajectory).expect("seed trajectory");
}

/// Enough corroborating successes to clear the conservative default gate
/// (`n_min: 5`, 30-day window).
fn seed_proven_regime(repo: &Path) {
    seed_trajectories(repo, 5, VerdictOutcome::Success);
}

fn run_promote(repo: &Path, id: &StrategyId, extra: &[&str]) -> std::process::Output {
    hermetic::canon()
        .arg("strategies")
        .arg("promote")
        .arg(id.to_string())
        .arg("--repo")
        .arg(repo)
        .args(extra)
        .output()
        .expect("spawn canon strategy promote")
}

fn error_code(output: &std::process::Output) -> String {
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "one JSON document ({e}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    body["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn git_tier_file(repo: &Path, id: &StrategyId) -> std::path::PathBuf {
    repo.join(".canon")
        .join("strategies")
        .join("dev")
        .join(format!("{id}.md"))
}

/// The id as canon's text shows it.
fn short(id: &StrategyId) -> String {
    canon_cli::short::of_id(&id.to_string())[..8].to_string()
}

struct SignerKey {
    keypair: Ed25519KeyPair,
    fingerprint: String,
}

/// Configures `.canon/policy.yaml` to pin an Ed25519 JSON `allowed-signers.json`
/// file holding a freshly generated key for principal `alice`.
fn pin_approval_signer(repo: &Path) -> SignerKey {
    let canon_dir = repo.join(".canon");
    std::fs::create_dir_all(&canon_dir).unwrap();
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("Ed25519 key generation");
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("Ed25519 key decode");
    let raw: [u8; 32] = keypair.public_key().as_ref().try_into().unwrap();
    let spki_der = ed25519_spki_der(&raw);
    let fingerprint = ed25519_spki_fingerprint(&spki_der).expect("fingerprint");
    let signers_json = serde_json::json!([{
        "principal": "alice",
        "algorithm": ED25519_ALGORITHM,
        "public_key": BASE64_STANDARD.encode(spki_der),
    }]);
    std::fs::write(
        canon_dir.join("allowed-signers.json"),
        serde_json::to_vec_pretty(&signers_json).unwrap(),
    )
    .unwrap();
    std::fs::write(
        canon_dir.join("policy.yaml"),
        "approval:\n  allowed_signers: .canon/allowed-signers.json\n",
    )
    .unwrap();
    SignerKey {
        keypair,
        fingerprint,
    }
}

/// Writes a passing paired evaluation for `candidate` and a human
/// approval of it signed by `alice` with Ed25519 DSSE, returning their file paths.
fn write_approved_bundle(
    repo: &Path,
    candidate: &StrategyItem,
    signer: &SignerKey,
) -> (
    std::path::PathBuf,
    std::path::PathBuf,
    PromotionEvaluation,
    PromotionApproval,
) {
    let evaluation = PromotionEvaluation::new(
        candidate,
        PromotionEvaluationFields {
            candidate_version: "candidate-v2".into(),
            baseline_result_digests: vec![
                "baseline-panel-0".to_string(),
                "baseline-panel-1".to_string(),
            ],
            candidate_result_digests: vec![
                "candidate-panel-0".to_string(),
                "candidate-panel-1".to_string(),
            ],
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
        "alice",
        "human",
        true,
        approved_at,
    );
    let statement = StrategyPromotionStatement {
        signer: "alice".to_string(),
        signed_at: approved_at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: signer.fingerprint.clone(),
        },
        strategy: candidate.id.to_string(),
        evaluation_digest: evaluation.digest(),
        approver_role: "human".to_string(),
    };
    let payload_bytes = statement.jcs_bytes().expect("statement JCS");
    let pae = dsse_pae(STRATEGY_PROMOTION_PAYLOAD_TYPE, &payload_bytes);
    let sig = signer.keypair.sign(&pae);
    approval.signature = Some(BASE64_STANDARD.encode(sig.as_ref()));
    approval.signer_key = Some("alice".to_string());
    approval.key_fingerprint = Some(signer.fingerprint.clone());
    approval.integrity_digest = approval.recomputed_integrity_digest();
    let evaluation_path = repo.join("evaluation.json");
    let approval_path = repo.join("approval.json");
    std::fs::write(
        &evaluation_path,
        serde_json::to_vec_pretty(&evaluation).unwrap(),
    )
    .unwrap();
    std::fs::write(
        &approval_path,
        serde_json::to_vec_pretty(&approval).unwrap(),
    )
    .unwrap();
    (evaluation_path, approval_path, evaluation, approval)
}

/// The scenario's whole contract through the real binary: a quarantined
/// candidate whose regime clears the gate is still refused (exit 1,
/// nothing written) without approval; with a valid paired evaluation and
/// a verified human approval the command succeeds, the git-tier file
/// appears carrying the strategy and both digests, and the warm-tier
/// lifecycle flips to active.
#[test]
fn learn_promotion_01_promote_materializes_a_seeded_strategy_as_a_git_tier_file() {
    let dir = tempfile::tempdir().unwrap();
    let private_key = pin_approval_signer(dir.path());
    let store =
        ParquetStrategyStore::open(dir.path().join(".canon").join("learn").join("strategies"));
    let candidate = StrategyItem::new(StrategyItemFields {
        id: StrategyId::new(),
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "prefer the boring, correct option".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Quarantined);
    store.append(&candidate).expect("seed strategy");
    let id = candidate.id;
    seed_proven_regime(dir.path());
    let written_at = git_tier_file(dir.path(), &id);

    let refused = run_promote(dir.path(), &id, &["--json"]);
    assert_eq!(
        refused.status.code(),
        Some(1),
        "direct promotion without approval must be refused"
    );
    assert!(
        error_code(&refused).starts_with("STRATEGY_PROMOTION"),
        "the refusal carries a promotion error code: {}",
        error_code(&refused)
    );
    assert!(
        !written_at.exists(),
        "refused direct promotion must not write the git-tier file"
    );

    let (evaluation_path, approval_path, evaluation, approval) =
        write_approved_bundle(dir.path(), &candidate, &private_key);
    let output = run_promote(
        dir.path(),
        &id,
        &[
            "--evaluation",
            evaluation_path.to_str().unwrap(),
            "--approval",
            approval_path.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "approved promotion must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("promoted {} -> {}", short(&id), written_at.display())
    );

    let written = std::fs::read_to_string(&written_at)
        .expect("the git-tier file must exist after an approved promotion");
    assert!(
        written.starts_with("---\n"),
        "the file opens with front matter: {written}"
    );
    assert!(written.contains("status: active"), "{written}");
    assert!(
        written.contains("prefer the boring, correct option"),
        "the body carries the strategy's content: {written}"
    );
    assert!(
        written.contains(&format!("evaluation_digest: {}", evaluation.digest())),
        "{written}"
    );
    assert!(
        written.contains(&format!("approval_digest: {}", approval.integrity_digest)),
        "{written}"
    );
    assert_eq!(
        store.find_by_id(&id).unwrap().unwrap().lifecycle,
        Some(StrategyLifecycle::Active),
        "the warm-tier candidate is now active"
    );
}

/// Every file under `root`, relative and sorted, with its length: a before/after listing.
fn listing(root: &Path) -> Vec<(std::path::PathBuf, u64)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(std::path::PathBuf, u64)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                out.push((
                    path.strip_prefix(base).unwrap().to_path_buf(),
                    std::fs::metadata(&path).unwrap().len(),
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn learn_promotion_03_dry_run_previews_without_writing_the_git_tier_file() {
    let dir = tempfile::tempdir().unwrap();
    let private_key = pin_approval_signer(dir.path());
    let store =
        ParquetStrategyStore::open(dir.path().join(".canon").join("learn").join("strategies"));
    let candidate = StrategyItem::new(StrategyItemFields {
        id: StrategyId::new(),
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "no side effects on a dry run".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Quarantined);
    store.append(&candidate).expect("seed strategy");
    let id = candidate.id;
    seed_proven_regime(dir.path());
    let target = git_tier_file(dir.path(), &id);
    let before = listing(dir.path());
    assert!(
        before
            .iter()
            .any(|(path, _)| path.starts_with(".canon/learn")),
        "the seeded warm-tier state is in the listing: {before:?}"
    );

    let output = run_promote(dir.path(), &id, &["--dry-run"]);
    assert!(
        output.status.success(),
        "dry-run must exit 0; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // It shows what it would write: the exact git-tier path.
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    assert_eq!(
        stdout.trim(),
        format!(
            "[dry-run] would promote {} -> {}",
            short(&id),
            target.display()
        ),
        "dry-run names the file it would write"
    );
    // And writes nothing: no git-tier file or directory, and the whole tree is unchanged.
    assert!(
        !target.exists(),
        "--dry-run must NOT write the git-tier file"
    );
    assert!(
        !dir.path().join(".canon").join("strategies").exists(),
        "no git-tracked strategies tier was created"
    );
    assert_eq!(
        listing(dir.path()),
        before,
        "the repo listing is identical before and after the dry run"
    );

    // The Given holds: with its paired evaluation and verified approval (the gate's other half) the same
    // strategy is promoted, and the real run writes exactly the file the preview named.
    let (evaluation_path, approval_path, _, _) =
        write_approved_bundle(dir.path(), &candidate, &private_key);
    let real = run_promote(
        dir.path(),
        &id,
        &[
            "--evaluation",
            evaluation_path.to_str().unwrap(),
            "--approval",
            approval_path.to_str().unwrap(),
        ],
    );
    assert!(
        real.status.success(),
        "the same strategy passes the gate without --dry-run; stderr: {}",
        String::from_utf8_lossy(&real.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&real.stdout).trim(),
        format!("promoted {} -> {}", short(&id), target.display())
    );
    assert!(target.is_file(), "the real run wrote the previewed file");
}

#[test]
fn an_unknown_strategy_id_fails_loud() {
    let dir = tempfile::tempdir().unwrap();
    let output = run_promote(dir.path(), &StrategyId::new(), &[]);
    assert!(
        !output.status.success(),
        "an unknown strategy id must be a nonzero exit, not a silent no-op"
    );
}

#[test]
fn learn_promotion_04_an_unproven_strategy_is_blocked_by_the_promotion_gate() {
    let dir = tempfile::tempdir().unwrap();
    let id = seed_strategy(dir.path(), "unproven insight");
    // No trajectories at all: zero corroborating successes.

    let output = run_promote(dir.path(), &id, &["--json"]);
    assert!(
        !output.status.success(),
        "an unproven strategy must not reach the git-tracked tier"
    );
    assert_eq!(
        error_code(&output),
        "STRATEGY_PROMOTION_INVALID",
        "the gate itself refuses, not a downstream failure"
    );
    assert!(
        !git_tier_file(dir.path(), &id).exists(),
        "a blocked promotion must write nothing"
    );
    assert_eq!(output.status.code(), Some(2));
}

/// The exact state this repo was in before the flywheel was wired:
/// `canon ingest records` created trajectories and never resolved
/// them, so every sample sat at `VerdictOutcome::Pending`. A `Pending`
/// sample neither corroborates nor contradicts, so a wall of them must
/// still be a refusal — not an accidental promotion.
#[test]
fn learn_promotion_05_pending_trajectories_never_corroborate_a_promotion() {
    let dir = tempfile::tempdir().unwrap();
    let id = seed_strategy(dir.path(), "distilled from unresolved trajectories");
    seed_trajectories(dir.path(), 8, VerdictOutcome::Pending);

    let output = run_promote(dir.path(), &id, &["--json"]);
    assert!(
        !output.status.success(),
        "pending samples must never satisfy the gate, however many there are"
    );
    assert_eq!(
        error_code(&output),
        "STRATEGY_PROMOTION_INVALID",
        "the gate itself refuses, not a downstream failure"
    );
    assert!(
        !git_tier_file(dir.path(), &id).exists(),
        "a blocked promotion must write nothing"
    );
}

/// Proves the gate genuinely EVALUATES rather than counting rows: a
/// later contradiction resets the corroboration streak, so five
/// successes followed by one failure is not a promotion.
#[test]
fn learn_promotion_06_a_later_contradiction_resets_the_streak_and_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let id = seed_strategy(dir.path(), "contradicted insight");
    seed_proven_regime(dir.path());
    let store =
        ParquetTrajectoryStore::open(dir.path().join(".canon").join("learn").join("trajectories"));
    append_trajectory(&store, Utc::now(), VerdictOutcome::Failure);

    let output = run_promote(dir.path(), &id, &["--json"]);
    assert!(
        !output.status.success(),
        "a contradiction after the streak must block"
    );
    assert_eq!(
        error_code(&output),
        "STRATEGY_PROMOTION_INVALID",
        "the gate itself refuses, not a downstream failure"
    );
    assert!(
        !git_tier_file(dir.path(), &id).exists(),
        "a blocked promotion must write nothing"
    );
}

/// A blocked `--dry-run` still shows the operator what WOULD be written
/// (that is what a preview is for) but keeps its exit code honest about
/// the refusal, and still writes nothing.
#[test]
fn a_blocked_dry_run_previews_then_reports_the_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let id = seed_strategy(dir.path(), "previewable but unproven");

    let output = run_promote(dir.path(), &id, &["--dry-run"]);
    assert!(
        !output.status.success(),
        "a blocked dry-run must report the refusal in its exit code"
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("[dry-run]"),
        "the preview is still shown"
    );
    assert!(!output.stderr.is_empty(), "and the refusal reason with it");
    assert!(
        !git_tier_file(dir.path(), &id).exists(),
        "--dry-run still writes nothing"
    );
}

/// `canon.yaml`'s `learn.promotion.<role>` block is still parsed and
/// applied to the statistical gate, but it cannot bypass the separate
/// paired-evaluation and verified-approval activation boundary.
#[test]
fn the_per_role_promotion_config_in_canon_yaml_drives_the_gate() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "learn:\n  promotion:\n    dev:\n      mode: occurrence\n      n_min: 1\n",
    )
    .unwrap();
    let id = seed_strategy(dir.path(), "proven by one corroborating success");
    seed_trajectories(dir.path(), 1, VerdictOutcome::Success);

    let output = run_promote(dir.path(), &id, &["--json"]);
    assert!(
        !output.status.success(),
        "direct promotion must still require approval"
    );
    assert!(
        error_code(&output).starts_with("STRATEGY_PROMOTION"),
        "{}",
        error_code(&output)
    );
    assert!(
        !git_tier_file(dir.path(), &id).exists(),
        "configured statistical gate must not bypass activation approval"
    );
}

/// A contradicting trajectory demotes an active, blocked strategy. When the
/// demotion itself fails (here: its git-tier file has no front matter to
/// flag) the refusal says so under its own code, and the strategy is left
/// active.
#[test]
fn a_failed_demotion_has_its_own_error_code() {
    let dir = tempfile::tempdir().unwrap();
    let store =
        ParquetStrategyStore::open(dir.path().join(".canon").join("learn").join("strategies"));
    let id = StrategyId::new();
    let item = StrategyItem::new(StrategyItemFields {
        id,
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "demotable".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Active);
    store.append(&item).expect("seed active strategy");
    seed_proven_regime(dir.path());
    let trajectories =
        ParquetTrajectoryStore::open(dir.path().join(".canon").join("learn").join("trajectories"));
    append_trajectory(&trajectories, Utc::now(), VerdictOutcome::Failure);
    let tier_file = git_tier_file(dir.path(), &id);
    std::fs::create_dir_all(tier_file.parent().unwrap()).unwrap();
    std::fs::write(&tier_file, "no front matter here\n").unwrap();

    let output = run_promote(dir.path(), &id, &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let body: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one JSON document");
    assert_eq!(body["error"]["code"], "STRATEGY_DEMOTION_FAILED", "{body}");
}

/// `strategy approval-payload` is a read: identical arguments print identical
/// bytes (exit 0), and `--json` envelopes the same payload with the fields an
/// external signer needs.
#[test]
fn approval_payload_is_deterministic_and_enveloped_with_json() {
    let dir = tempfile::tempdir().unwrap();
    let private_key = pin_approval_signer(dir.path());
    let store =
        ParquetStrategyStore::open(dir.path().join(".canon").join("learn").join("strategies"));
    let candidate = StrategyItem::new(StrategyItemFields {
        id: StrategyId::new(),
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "sign me".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Quarantined);
    store.append(&candidate).expect("seed strategy");
    let (evaluation_path, _, _, _) = write_approved_bundle(dir.path(), &candidate, &private_key);
    let id = candidate.id.to_string();
    let payload = |extra: &[&str]| {
        hermetic::canon()
            .args(["strategies", "approval-payload", &id, "--evaluation"])
            .arg(&evaluation_path)
            .args([
                "--approver",
                "alice",
                "--approval-at",
                "2030-01-01T00:00:00Z",
                "--repo",
            ])
            .arg(dir.path())
            .args(extra)
            .output()
            .expect("spawn canon strategy approval-payload")
    };

    let first = payload(&[]);
    let second = payload(&[]);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(
        second.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(!first.stdout.is_empty());
    assert_eq!(
        first.stdout, second.stdout,
        "identical arguments must print identical bytes"
    );

    let enveloped = payload(&["--json"]);
    assert_eq!(
        enveloped.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&enveloped.stderr)
    );
    let body: serde_json::Value =
        serde_json::from_slice(&enveloped.stdout).expect("one JSON document");
    let data = &body["data"];
    let hex: String = first
        .stdout
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(data["payloadHex"], hex.as_str(), "{body}");
    assert_eq!(data["approver"], "alice", "{body}");
    assert_eq!(data["approvalAt"], "2030-01-01T00:00:00Z", "{body}");
    assert_eq!(data["subject"], format!("strategy:{id}"), "{body}");
    assert!(
        data["instructions"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{body}"
    );
}

/// atip.incomplete.02: a contradicting trajectory demotes an active strategy and the promotion gate then blocks the promotion: the run did work and
/// stopped, so it is `STRATEGY_INCOMPLETE` (exit 1, not retryable, reason `STRATEGY_PROMOTION_INVALID`), the strategy stays demoted, and `meta.next`
/// leads with the read of what was done (a preview of the same strategy, never the repeat of the promotion). The same block with nothing demoted
/// is the refusal `STRATEGY_PROMOTION_INVALID` (exit 2), and the strategy is as it was.
#[test]
fn atip_incomplete_02_a_blocked_promotion_after_the_demotion_is_strategy_incomplete_and_one_with_no_demotion_is_a_refusal()
 {
    let dir = tempfile::tempdir().unwrap();
    let learn = dir.path().join(".canon").join("learn");
    let store = ParquetStrategyStore::open(learn.join("strategies"));
    let id = StrategyId::new();
    let item = StrategyItem::new(StrategyItemFields {
        id,
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "demotable".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Active);
    store.append(&item).expect("seed active strategy");
    seed_proven_regime(dir.path());
    let trajectories = ParquetTrajectoryStore::open(learn.join("trajectories"));
    append_trajectory(&trajectories, Utc::now(), VerdictOutcome::Failure);
    // The strategy's git-tier file, as a promotion writes it, so the demotion can flag it.
    canon_learn::promote_strategy(&store, &id, &dir.path().join(".canon").join("strategies"))
        .expect("the active strategy's file");
    let file = git_tier_file(dir.path(), &id);
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("status: active")
    );

    let output = run_promote(dir.path(), &id, &["--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let body: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one JSON document");
    let error = &body["error"];
    assert_eq!(
        (
            error["code"].as_str(),
            error["reason"].as_str(),
            error["retryable"].as_bool()
        ),
        (
            Some("STRATEGY_INCOMPLETE"),
            Some("STRATEGY_PROMOTION_INVALID"),
            Some(false)
        ),
        "{body}"
    );
    assert!(
        body["data"].is_null() || body.get("data").is_none(),
        "{body}"
    );
    let first = &body["meta"]["next"][0];
    assert_eq!(first["operation"], "strategies.promote", "{body}");
    assert_eq!(first["arguments"]["dryRun"], true, "{body}");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("status: demoted"),
        "the strategy stays demoted"
    );

    // Nothing to demote (no contradicting trajectory) and the gate still blocks: a refusal that wrote nothing.
    let other = tempfile::tempdir().unwrap();
    let other_store =
        ParquetStrategyStore::open(other.path().join(".canon").join("learn").join("strategies"));
    let other_id = StrategyId::new();
    let other_item = StrategyItem::new(StrategyItemFields {
        id: other_id,
        regime_key: fixture_regime(),
        role: dev_role(),
        title: "review guidance".into(),
        description: "one-liner".into(),
        content: "blocked".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    })
    .with_lifecycle(StrategyLifecycle::Active);
    other_store
        .append(&other_item)
        .expect("seed active strategy");
    let refused = run_promote(other.path(), &other_id, &["--json"]);
    assert_eq!(
        refused.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&refused.stdout)
    );
    let refused_body: serde_json::Value =
        serde_json::from_slice(&refused.stdout).expect("one JSON document");
    assert_eq!(
        refused_body["error"]["code"], "STRATEGY_PROMOTION_INVALID",
        "{refused_body}"
    );
    assert!(refused_body.get("data").is_none(), "{refused_body}");
    assert!(
        !git_tier_file(other.path(), &other_id).exists(),
        "nothing was written"
    );
}
