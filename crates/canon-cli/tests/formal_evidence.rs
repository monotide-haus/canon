//! End-to-end tests for formal verification evidence (`check`), `@formal` tags,
//! `model_digest` staleness invalidation, and top-level `removed_properties` /
//! `added_assumptions` summaries on `canon gate check`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::path::Path;
use std::process::Command;

use canon_model::SpecDigest;
use serde_json::Value;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

fn canon_json(dir: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", "canon")
        .current_dir(dir)
        .output()
        .expect("spawn canon binary");
    let body = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "canon {args:?}: stdout is not JSON ({e})\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), body)
}

fn canon_text(dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(dir)
        .output()
        .expect("spawn canon binary");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn setup_repo() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "commit.gpgsign", "false"]);

    let (code, init_body) = canon_json(root, &["init", "--repo", ".", "--no-policy"]);
    assert_eq!(code, Some(0), "init failed: {init_body}");
    std::fs::create_dir_all(root.join(".canon/specs/kind=feature/area=lock")).unwrap();
    std::fs::create_dir_all(root.join("specs/models")).unwrap();
    std::fs::write(
        root.join("specs/models/lock.qnt"),
        "module lock {\n  val no_deadlock = true\n}\n",
    )
    .unwrap();
    std::fs::write(
        root.join(".canon/specs/kind=feature/area=lock/lock.feature"),
        "Feature: Lock safety\n  # canon: {\"schema\":1,\"at\":\"2026-06-01T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-06-01T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @lock.safety.01 @formal(specs/models/lock.qnt#no_deadlock)\n  Scenario: No deadlock\n    Given a shared lock\n    Then no deadlock occurs\n",
    )
    .unwrap();

    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "initial"]);

    let (code, body) = canon_json(root, &["inventory", "sync", "--as", "implementer"]);
    assert_eq!(code, Some(0), "inventory sync failed: {body}");
    dir
}

#[test]
fn formal_evidence_round_trip_staleness_and_top_level_drift_summary() {
    let repo = setup_repo();
    let root = repo.path();
    let model_file = root.join("specs/models/lock.qnt");
    let initial_digest = SpecDigest::of(&std::fs::read(&model_file).unwrap())
        .as_str()
        .to_string();

    // 1. Add simulation formal evidence; canon computes model_digest automatically.
    let (code, add_body) = canon_json(
        root,
        &[
            "evidence",
            "add",
            "--scenario",
            "lock.safety.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "quint run specs/models/lock.qnt",
            "--role",
            "implementer",
            "--check-kind",
            "simulation",
            "--check-tool",
            "quint",
            "--model-path",
            "specs/models/lock.qnt",
            "--check-property",
            "no_deadlock",
            "--check-samples",
            "500",
            "--check-max-steps",
            "50",
            "--check-assumption",
            "bounded_queue",
        ],
    );
    assert_eq!(code, Some(0), "evidence add failed: {add_body}");

    // Confirm stored ledger record carries check.model_digest matching sha256 of the model file.
    let ledger_dir = root.join(".canon/ledger/kind=evidence");
    let mut found_digest = None;
    for raw in records::records_below(&ledger_dir) {
        if let Some(d) = raw["check"]["model_digest"].as_str() {
            assert_eq!(raw["check"]["kind"], "simulation");
            assert_eq!(raw["check"]["property"], "no_deadlock");
            assert_eq!(raw["check"]["samples"], 500);
            assert_eq!(raw["check"]["max_steps"], 50);
            found_digest = Some(d.to_string());
        }
    }
    assert_eq!(found_digest.as_deref(), Some(initial_digest.as_str()));

    // 2. Gate check is clean while model file matches digest, and the @formal scenario was indexed.
    let (code, gate_body) = canon_json(root, &["gate", "check"]);
    assert_eq!(code, Some(0), "initial gate check failed: {gate_body}");
    assert_eq!(gate_body["data"]["clean"], true);
    assert!(
        gate_body["meta"]["coverage"]["scenarios"]
            .as_u64()
            .is_some_and(|n| n >= 1),
        "expected lock.safety.01 to be indexed: {gate_body}"
    );
    assert!(gate_body["data"].get("removedProperties").is_none());
    assert!(gate_body["data"].get("addedAssumptions").is_none());

    // 3. Modify the model file -> gate check fails with stale-evidence (reason: model_changed).
    std::fs::write(
        &model_file,
        "module lock {\n  val no_deadlock = false\n  val liveness = true\n}\n",
    )
    .unwrap();
    let (code, stale_body) = canon_json(root, &["gate", "check"]);
    assert_eq!(code, Some(1), "expected stale gate failure: {stale_body}");
    let violations = stale_body["data"]["violations"].as_array().unwrap();
    assert!(
        violations.iter().any(|v| {
            v["class"] == "stale-evidence"
                && v["subject"] == "lock.safety.01"
                && v["reason"] == "model_changed"
        }),
        "expected model_changed stale-evidence violation: {stale_body}"
    );

    // 4. Re-attest with a different property and an added assumption.
    let (code, readd_body) = canon_json(
        root,
        &[
            "evidence",
            "add",
            "--scenario",
            "lock.safety.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "quint run specs/models/lock.qnt --invariant liveness",
            "--role",
            "implementer",
            "--check-kind",
            "simulation",
            "--check-tool",
            "quint",
            "--model-path",
            "specs/models/lock.qnt",
            "--check-property",
            "liveness",
            "--check-assumption",
            "bounded_queue",
            "--check-assumption",
            "fair_scheduler",
        ],
    );
    assert_eq!(code, Some(0), "re-attest failed: {readd_body}");

    // Gate check JSON reports removedProperties and addedAssumptions.
    let (code, after_body) = canon_json(root, &["gate", "check"]);
    assert_eq!(
        code,
        Some(0),
        "gate check after re-attest failed: {after_body}"
    );
    let removed = after_body["data"]["removedProperties"].as_array().unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0]["property"], "no_deadlock");
    let added = after_body["data"]["addedAssumptions"].as_array().unwrap();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0]["assumption"], "fair_scheduler");

    // Human output places removed_properties and added_assumptions at the top before gate status.
    let (code, stdout, stderr) = canon_text(root, &["gate", "check"]);
    assert_eq!(code, Some(0), "text gate check failed: {stderr}");
    let removed_pos = stdout
        .find("removed_properties (1):")
        .unwrap_or_else(|| panic!("missing removed_properties header in:\n{stdout}"));
    let added_pos = stdout
        .find("added_assumptions (1):")
        .unwrap_or_else(|| panic!("missing added_assumptions header in:\n{stdout}"));
    let summary_pos = stdout
        .find("canon gate check: clean")
        .unwrap_or_else(|| panic!("missing clean line in:\n{stdout}"));
    assert!(
        removed_pos < summary_pos && added_pos < summary_pos,
        "expected formal changes above gate summary:\n{stdout}"
    );

    // 5. Deleting the model file triggers stale-evidence with reason model_missing.
    std::fs::remove_file(&model_file).unwrap();
    let (code, missing_body) = canon_json(root, &["gate", "check"]);
    assert_eq!(
        code,
        Some(1),
        "expected missing model failure: {missing_body}"
    );
    let violations = missing_body["data"]["violations"].as_array().unwrap();
    assert!(
        violations.iter().any(|v| {
            v["class"] == "stale-evidence"
                && v["subject"] == "lock.safety.01"
                && v["reason"] == "model_missing"
        }),
        "expected model_missing stale-evidence violation: {missing_body}"
    );

    // 6. Attesting against a nonexistent model file is refused with EVIDENCE_BINDING_NOT_FOUND.
    let (code, missing_add) = canon_json(
        root,
        &[
            "evidence",
            "add",
            "--scenario",
            "lock.safety.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "lake build",
            "--role",
            "implementer",
            "--check-kind",
            "proof",
            "--check-tool",
            "lean4",
            "--model-path",
            "proofs/missing.lean",
            "--check-theorem",
            "Lock.no_deadlock",
        ],
    );
    assert_eq!(
        code,
        Some(2),
        "expected refusal for missing model: {missing_add}"
    );
    assert_eq!(missing_add["error"]["code"], "EVIDENCE_BINDING_NOT_FOUND");
    assert_eq!(missing_add["error"]["field"], "/modelPath");

    // 7. Attesting against a directory at --rev HEAD is refused with EVIDENCE_BINDING_NOT_FOUND
    // (must not hash a git tree listing).
    let (code, dir_add) = canon_json(
        root,
        &[
            "evidence",
            "add",
            "--scenario",
            "lock.safety.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "quint run",
            "--role",
            "implementer",
            "--rev",
            "HEAD",
            "--check-kind",
            "simulation",
            "--check-tool",
            "quint",
            "--model-path",
            "specs/models",
            "--check-property",
            "no_deadlock",
        ],
    );
    assert_eq!(
        code,
        Some(2),
        "expected refusal for directory model path: {dir_add}"
    );
    assert_eq!(dir_add["error"]["code"], "EVIDENCE_BINDING_NOT_FOUND");
    assert_eq!(dir_add["error"]["field"], "/modelPath");
}
