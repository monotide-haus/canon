//! Integration tests for `canon-0-60-roadmap-gates` (F1-F4, 8 scenarios).
//!
//! Test names carry the scenario IDs (`roadmap.check.01..15`, `roadmap.status-freshness.01..04`,
//! `roadmap.coverage-hygiene.01..02`, `roadmap.dogfood.01..02`) for JUnit attestation.
//! `roadmap.check.03..10` are of `canon-0-66-roadmap-stages`, `roadmap.check.13..15` of `canon-0-68-roadmap-design`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;

fn canon_bin() -> &'static str {
    env!("CARGO_BIN_EXE_canon")
}

fn run_canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .current_dir(repo)
        .args(args)
        .output()
        .expect("spawn canon binary")
}

fn run_git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Test User")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test User")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn run_git_at(repo: &Path, args: &[&str], commit_date: &str) -> String {
    let out = Command::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Test User")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test User")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .env("GIT_AUTHOR_DATE", commit_date)
        .env("GIT_COMMITTER_DATE", commit_date)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn parse_json(out: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "invalid json ({e}):\nstdout: {stdout}\nstderr: {}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn init_repo_with_subject() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();
    run_git(root, &["init", "-b", "main"]);
    let init = run_canon(root, &["init", "--json"]);
    assert!(
        init.status.success(),
        "canon init failed: {}",
        String::from_utf8_lossy(&init.stdout)
    );
    let subj = run_canon(
        root,
        &[
            "--as",
            "planner",
            "subjects",
            "create",
            "--id",
            "billing",
            "--domain",
            "dev",
            "--title",
            "Billing",
            "--actor",
            "planner-1",
            "--session",
            "sess-p1",
            "--json",
        ],
    );
    assert!(
        subj.status.success(),
        "subjects create failed: {}",
        String::from_utf8_lossy(&subj.stdout)
    );
    let ch = run_canon(
        root,
        &[
            "--as",
            "planner",
            "changes",
            "create",
            "--id",
            "billing-v1",
            "--subject",
            "billing",
            "--title",
            "Billing v1",
            "--actor",
            "planner-1",
            "--session",
            "sess-p1",
            "--json",
        ],
    );
    assert!(
        ch.status.success(),
        "changes create failed: {}",
        String::from_utf8_lossy(&ch.stdout)
    );
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: spec/roadmap.json\n  status_path: spec/status.json\n  max_status_age_hours: 48\n  require_present: true\n",
    )
    .expect("write canon.yaml");
    std::fs::create_dir_all(root.join("spec")).expect("mkdir spec");
    dir
}

fn valid_roadmap_json() -> String {
    serde_json::to_string_pretty(&json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m1-foundation",
                "title": "Foundation",
                "order": 1,
                "owner": "platform-owner",
                "priority": "P0",
                "target": "2026-12-31",
                "links": {
                    "canon": ["billing"],
                    "changes": ["billing-v1"],
                    "release": {"tagPrefix": "v", "version": "1.0.0"},
                    "directives": ["item-100"],
                    "chains": ["work-100"]
                }
            },
            {
                "id": "m2-followup",
                "title": "Follow-up",
                "order": 2,
                "dependsOn": ["m1-foundation"],
                "links": {
                    "specs": ["CORE-0001"],
                    "until": "candidate",
                    "statements": ["S1-A", "S2-*"]
                }
            }
        ]
    }))
    .expect("serialize roadmap")
}

fn valid_status_json(
    commit: &str,
    generated_at: &str,
    scenarios: u64,
    open_blockers: u64,
) -> String {
    serde_json::to_string_pretty(&json!({
        "$schema": "https://example.invalid/status.schema.json",
        "schemaVersion": 3,
        "generatedAt": generated_at,
        "commit": commit,
        "generatedBy": {"name": "test-collector", "version": "1.0.0"},
        "changedSince": [],
        "readingGuide": ["generated for test"],
        "x-custom": true,
        "canon": {
            "subjects": [
                {
                    "id": "billing",
                    "status": "proposed",
                    "scenarios": scenarios,
                    "evidenced": 0,
                    "reviewed": 0,
                    "divergent": 0,
                    "openBlockers": open_blockers,
                    "changes": []
                }
            ]
        },
        "repository": {
            "layers": [],
            "open": []
        }
    }))
    .expect("serialize status")
}

fn codes_of(doc: &Value) -> Vec<String> {
    doc["data"]["violations"]
        .as_array()
        .expect("violations array")
        .iter()
        .filter_map(|v| v["code"].as_str().map(str::to_string))
        .collect()
}

// ── F1: roadmap.check.01 (happy) & roadmap.check.02 (failure) ──

#[test]
fn roadmap_check_01_valid_v2_passes_with_ok_health() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: spec/roadmap.json\n  status_path: null\n  require_present: true\n",
    )
    .expect("write canon.yaml");
    std::fs::write(root.join("spec/roadmap.json"), valid_roadmap_json()).expect("write roadmap");

    let out = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(
        out.status.success(),
        "expected exit 0, got: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc = parse_json(&out);
    assert_eq!(doc["data"]["ok"], true);
    assert_eq!(doc["data"]["roadmapHealth"], "ok");
    assert_eq!(doc["data"]["statusHealth"], "disabled");
    assert_eq!(doc["data"]["milestones"], 2);
}

#[test]
fn roadmap_check_02_invalid_and_missing_fail_closed() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: spec/roadmap.json\n  status_path: null\n  require_present: true\n",
    )
    .expect("write canon.yaml");

    // 1) Missing required roadmap fails with ROADMAP_MISSING.
    let missing = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!missing.status.success());
    let missing_doc = parse_json(&missing);
    assert_eq!(missing_doc["data"]["roadmapHealth"], "missing");
    assert!(codes_of(&missing_doc).contains(&"ROADMAP_MISSING".to_string()));

    // 2) Manual status + cycle + duplicate order + unknown canon/change + specs:all without until.
    let bad = serde_json::to_string_pretty(&json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "a",
                "title": "A",
                "order": 1,
                "status": "done",
                "dependsOn": ["b"],
                "links": {
                    "canon": ["no-such-subject"],
                    "changes": ["no-such-change"],
                    "specs": "all"
                }
            },
            {
                "id": "b",
                "title": "B",
                "order": 1,
                "dependsOn": ["a", "missing-dep"],
                "links": {"directives": ["d1"]}
            }
        ]
    }))
    .expect("serialize bad");
    std::fs::write(root.join("spec/roadmap.json"), bad).expect("write bad roadmap");

    let out = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!out.status.success());
    let doc = parse_json(&out);
    assert_eq!(doc["data"]["roadmapHealth"], "invalid");
    let codes = codes_of(&doc);
    for expected in [
        "ROADMAP_MANUAL_STATUS_FORBIDDEN",
        "ROADMAP_DUPLICATE_ORDER",
        "ROADMAP_UNKNOWN_DEPENDENCY",
        "ROADMAP_DEPENDENCY_CYCLE",
        "ROADMAP_UNKNOWN_SUBJECT",
        "ROADMAP_UNKNOWN_CHANGE",
        "ROADMAP_INVALID_SCHEMA",
    ] {
        assert!(
            codes.iter().any(|c| c == expected),
            "expected {expected} in {codes:?}"
        );
    }
}

// ── F2: roadmap.status-freshness.01 (happy) & roadmap.status-freshness.02 (failure) ──

#[test]
fn roadmap_status_freshness_01_three_conditions_and_gate_status_integration() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(root.join("spec/roadmap.json"), valid_roadmap_json()).expect("write roadmap");
    std::fs::write(root.join("README.md"), "hello\n").expect("write readme");
    run_git_at(root, &["add", "-A"], "2026-12-19T10:00:00Z");
    run_git_at(root, &["commit", "-m", "base"], "2026-12-19T10:00:00Z");
    let base_sha = run_git(root, &["rev-parse", "HEAD"]);

    // Condition 1: exact match status.commit == HEAD (in working tree before extra commits).
    std::fs::write(
        root.join("spec/status.json"),
        valid_status_json(&base_sha, "2026-12-19T10:00:00Z", 0, 0),
    )
    .expect("write status");
    let c1 = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(
        c1.status.success(),
        "c1 failed: {}",
        String::from_utf8_lossy(&c1.stdout)
    );
    assert_eq!(parse_json(&c1)["data"]["statusHealth"], "fresh");

    // Condition 2: ancestor commit with only STATUS_SELF_FILES changed.
    std::fs::write(root.join("spec/STATUS.md"), "# Status\n").expect("write STATUS.md");
    std::fs::write(root.join("spec/INDEX.md"), "# Index\n").expect("write INDEX.md");
    run_git_at(root, &["add", "spec/"], "2026-12-19T10:05:00Z");
    run_git_at(
        root,
        &["commit", "-m", "status only"],
        "2026-12-19T10:05:00Z",
    );
    let c2 = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(
        c2.status.success(),
        "c2 failed: {}",
        String::from_utf8_lossy(&c2.stdout)
    );
    assert_eq!(parse_json(&c2)["data"]["statusHealth"], "fresh");

    // Condition 3 (Option A squash-merge): unreachable pre-squash SHA in status.commit,
    // while HEAD itself modifies spec/status.json within [headCommittedAt - 48h, +5m].
    let fake_pre_squash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    std::fs::write(root.join("README.md"), "feature change\n").expect("write readme");
    std::fs::write(
        root.join("spec/status.json"),
        valid_status_json(fake_pre_squash, "2026-12-19T11:00:00Z", 0, 0),
    )
    .expect("write squash status");
    run_git_at(root, &["add", "-A"], "2026-12-19T12:00:00Z");
    run_git_at(
        root,
        &["commit", "-m", "squash feature PR"],
        "2026-12-19T12:00:00Z",
    );

    let c3 = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(
        c3.status.success(),
        "c3 failed: {}",
        String::from_utf8_lossy(&c3.stdout)
    );
    assert_eq!(parse_json(&c3)["data"]["statusHealth"], "fresh");

    // Also verify 2-parent merge commit touching spec/status.json stays fresh (`-m --first-parent`).
    run_git(root, &["checkout", "-b", "topic"]);
    std::fs::write(root.join("README.md"), "topic branch\n").expect("write readme");
    std::fs::write(
        root.join("spec/status.json"),
        valid_status_json(fake_pre_squash, "2026-12-19T12:30:00Z", 0, 0),
    )
    .expect("write merge status");
    run_git_at(root, &["add", "-A"], "2026-12-19T12:30:00Z");
    run_git_at(
        root,
        &["commit", "-m", "topic commit"],
        "2026-12-19T12:30:00Z",
    );
    run_git(root, &["checkout", "main"]);
    run_git_at(
        root,
        &["merge", "--no-ff", "topic", "-m", "merge topic"],
        "2026-12-19T12:35:00Z",
    );
    let c3_merge = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(
        c3_merge.status.success(),
        "2-parent merge fresh failed: {}",
        String::from_utf8_lossy(&c3_merge.stdout)
    );
    assert_eq!(parse_json(&c3_merge)["data"]["statusHealth"], "fresh");

    // Verify `canon gate check` and `canon status` both integrate cleanly.
    let gate = run_canon(root, &["gate", "check", "--json"]);
    assert!(
        gate.status.success(),
        "gate failed: {}",
        String::from_utf8_lossy(&gate.stdout)
    );
    assert_eq!(parse_json(&gate)["data"]["clean"], true);

    let st = run_canon(root, &["status", "--json"]);
    assert!(
        st.status.success(),
        "status failed: {}",
        String::from_utf8_lossy(&st.stdout)
    );
    let st_doc = parse_json(&st);
    assert_eq!(st_doc["data"]["roadmap"]["roadmapHealth"], "ok");
    assert_eq!(st_doc["data"]["roadmap"]["statusHealth"], "fresh");
    assert_eq!(st_doc["data"]["roadmap"]["milestones"], 2);
}

#[test]
fn roadmap_status_freshness_02_stale_broken_drifted_and_bad_config_fail_closed() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(root.join("spec/roadmap.json"), valid_roadmap_json()).expect("write roadmap");
    run_git_at(root, &["add", "-A"], "2026-12-19T10:00:00Z");
    run_git_at(root, &["commit", "-m", "init"], "2026-12-19T10:00:00Z");
    let sha1 = run_git(root, &["rev-parse", "HEAD"]);

    // 1) Non-status code commit after status.commit makes it STALE.
    std::fs::write(
        root.join("spec/status.json"),
        valid_status_json(&sha1, "2026-12-19T10:00:00Z", 0, 0),
    )
    .expect("write status");
    run_git_at(root, &["add", "spec/status.json"], "2026-12-19T10:01:00Z");
    run_git_at(
        root,
        &["commit", "-m", "record status"],
        "2026-12-19T10:01:00Z",
    );
    std::fs::write(root.join("README.md"), "untracked code update\n").expect("write code");
    run_git_at(root, &["add", "README.md"], "2026-12-19T10:02:00Z");
    run_git_at(
        root,
        &["commit", "-m", "code without status"],
        "2026-12-19T10:02:00Z",
    );

    let stale = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!stale.status.success());
    let stale_doc = parse_json(&stale);
    assert_eq!(stale_doc["data"]["statusHealth"], "stale");
    assert!(codes_of(&stale_doc).contains(&"ROADMAP_STATUS_STALE".to_string()));
    let gate_says = |code: &str| {
        let gate = run_canon(root, &["gate", "check", "--json"]);
        let text = String::from_utf8_lossy(&gate.stdout);
        assert!(!gate.status.success(), "{text}");
        assert!(text.contains(code), "{code}: {text}");
    };
    gate_says("ROADMAP_STATUS_STALE");

    // 2) Squash commit with generatedAt > +5m future skew is STALE.
    let fake_sha = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    std::fs::write(
        root.join("spec/status.json"),
        valid_status_json(fake_sha, "2026-12-19T11:10:00Z", 0, 0),
    )
    .expect("write future status");
    run_git_at(root, &["add", "spec/status.json"], "2026-12-19T11:00:00Z");
    run_git_at(
        root,
        &["commit", "-m", "future skew"],
        "2026-12-19T11:00:00Z",
    );
    let skew = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!skew.status.success());
    assert!(codes_of(&parse_json(&skew)).contains(&"ROADMAP_STATUS_STALE".to_string()));

    // 3) Ledger drift (snapshot reports scenarios=5 / openBlockers=1 vs live 0/0) -> ROADMAP_STATUS_DRIFT.
    let head = run_git(root, &["rev-parse", "HEAD"]);
    std::fs::write(
        root.join("spec/status.json"),
        valid_status_json(&head, "2026-12-19T11:00:00Z", 5, 1),
    )
    .expect("write drifted status");
    let drift = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!drift.status.success());
    let drift_doc = parse_json(&drift);
    assert_eq!(drift_doc["data"]["statusHealth"], "stale");
    assert!(codes_of(&drift_doc).contains(&"ROADMAP_STATUS_DRIFT".to_string()));
    gate_says("ROADMAP_STATUS_DRIFT");

    // 4) Broken schema (wrong schemaVersion + unknown non-x- key) -> ROADMAP_STATUS_INVALID / broken.
    std::fs::write(
        root.join("spec/status.json"),
        r#"{"schemaVersion":2,"unknownTop":1,"generatedAt":"bad","commit":"short"}"#,
    )
    .expect("write broken status");
    let broken = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!broken.status.success());
    let broken_doc = parse_json(&broken);
    assert_eq!(broken_doc["data"]["statusHealth"], "broken");
    assert!(codes_of(&broken_doc).contains(&"ROADMAP_STATUS_INVALID".to_string()));
    gate_says("ROADMAP_STATUS_INVALID");

    // 5) Misconfigured canon.yaml `roadmap:` fails closed in `canon gate check` (never silent disable).
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: ../escape.json\n",
    )
    .expect("write bad canon.yaml");
    let bad_gate = run_canon(root, &["gate", "check", "--json"]);
    assert!(!bad_gate.status.success());
    let bad_gate_doc = parse_json(&bad_gate);
    assert_eq!(bad_gate_doc["data"]["clean"], false);
}

// ── F3: roadmap.coverage-hygiene.01 (happy) & roadmap.coverage-hygiene.02 (failure) ──

#[test]
fn roadmap_coverage_hygiene_01_clean_repo_passes_both_policy_gates() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .expect("write canon.yaml");
    policy::put(
        root,
        "lint:\n  rules:\n    evidence-steps: { level: error, options: { scope: [building, verifying] } }\n    scenario-unowned: error\n    reference-dangling: error\n",
    );
    let feat_dir = root.join(".canon/specs/kind=feature/area=billing");
    std::fs::create_dir_all(&feat_dir).expect("mkdir feature");
    std::fs::write(
        feat_dir.join("charge.feature"),
        "Feature: charge\n  # canon: {\"schema\":1,\"at\":\"2026-12-19T12:00:00Z\",\"actor\":{\"agent_id\":\"test\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-12-19T12:00:00Z\",\"actor\":{\"agent_id\":\"test\"}}\n  @subject:billing\n  @billing.charge.01\n  Scenario: Owned scenario\n    Given a step\n",
    )
    .expect("write feature");
    let sync = run_canon(
        root,
        &["--as", "implementer", "inventory", "sync", "--json"],
    );
    assert!(
        sync.status.success(),
        "sync failed: {}",
        String::from_utf8_lossy(&sync.stdout)
    );

    let gate = run_canon(root, &["gate", "check", "--json"]);
    assert!(
        gate.status.success(),
        "gate failed: {}",
        String::from_utf8_lossy(&gate.stdout)
    );
    assert_eq!(parse_json(&gate)["data"]["clean"], true);
}

#[test]
fn roadmap_coverage_hygiene_02_unowned_and_dangling_fail_when_enabled() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .expect("write canon.yaml");
    let feat_dir = root.join(".canon/specs/kind=feature/area=billing");
    std::fs::create_dir_all(&feat_dir).expect("mkdir feature");
    std::fs::write(
        feat_dir.join("orphan.feature"),
        "Feature: orphan\n  # canon: {\"schema\":1,\"at\":\"2026-12-19T12:00:00Z\",\"actor\":{\"agent_id\":\"test\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-12-19T12:00:00Z\",\"actor\":{\"agent_id\":\"test\"}}\n  @billing.orphan.01\n  Scenario: Unowned scenario\n    Given a step\n",
    )
    .expect("write feature");
    let sync = run_canon(
        root,
        &["--as", "implementer", "inventory", "sync", "--json"],
    );
    assert!(sync.status.success());
    run_git(root, &["add", "-A"]);
    run_git(root, &["commit", "-m", "seed"]);

    // Create a finding referencing `billing-v1`, then remove `.canon/changes/billing-v1` to create a dangling `finding.change_id`.
    let finding = run_canon(
        root,
        &[
            "--as",
            "reviewer",
            "findings",
            "create",
            "--change",
            "billing-v1",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "should-fix",
            "--disposition",
            "open",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--session",
            "sess-r1",
            "--summary",
            "finding whose change directory will be removed",
            "--promote",
            "--json",
        ],
    );
    assert!(
        finding.status.success(),
        "finding create failed: {}",
        String::from_utf8_lossy(&finding.stdout)
    );
    std::fs::remove_dir_all(root.join(".canon/changes/billing-v1")).expect("remove change dir");
    let kind_change = root.join(".canon/ledger/kind=change");
    if kind_change.is_dir() {
        let _ = std::fs::remove_dir_all(&kind_change);
    }
    run_git(root, &["add", "-A"]);
    run_git(root, &["commit", "-m", "drop change dir"]);

    // Baseline (both flags off): passes under scope [building, verifying].
    policy::put(
        root,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: [building, verifying] } }\n    evidence-divergent: { level: error, options: { scope: [building, verifying] } }\n    evidence-steps: { level: error, options: { scope: [building, verifying] } }\n",
    );
    let baseline = run_canon(root, &["gate", "check", "--json"]);
    assert!(
        baseline.status.success(),
        "baseline should pass: {}",
        String::from_utf8_lossy(&baseline.stdout)
    );

    // Set `scenario-unowned` and `reference-dangling` to `error`.
    policy::put(
        root,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: [building, verifying] } }\n    evidence-divergent: { level: error, options: { scope: [building, verifying] } }\n    evidence-steps: { level: error, options: { scope: [building, verifying] } }\n    scenario-unowned: error\n    reference-dangling: error\n",
    );
    let strict = run_canon(root, &["gate", "check", "--json"]);
    assert!(!strict.status.success(), "expected gate failure");
    let doc = parse_json(&strict);
    let violations = doc["data"]["violations"].as_array().expect("violations");
    assert!(
        violations
            .iter()
            .any(|v| v["class"] == "uncovered-cell" && v["subject"] == "billing.orphan.01"),
        "expected unowned violation in {violations:?}"
    );
    assert!(
        violations.iter().any(|v| v["class"] == "malformed-evidence"
            && v["subject"]
                .as_str()
                .is_some_and(|s| s.contains("finding.change_id"))),
        "expected dangling finding.change_id violation in {violations:?}"
    );
}

// ── F4: roadmap.dogfood.01 (happy) & roadmap.dogfood.02 (failure) ──

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn roadmap_dogfood_01_repo_roadmap_passes_and_no_status_file_is_judged() {
    let repo = workspace_root();
    let out = run_canon(
        &repo,
        &[
            "roadmap",
            "check",
            "--repo",
            &repo.to_string_lossy(),
            "--json",
        ],
    );
    assert!(
        out.status.success(),
        "repo roadmap check failed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc = parse_json(&out);
    assert_eq!(doc["data"]["ok"], true);
    assert_eq!(doc["data"]["roadmapHealth"], "ok");
    assert_eq!(doc["data"]["statusHealth"], "disabled");
}

/// roadmap.status-freshness.03: a repository that names no `status_path` is not judged on `spec/status.json`, whatever it holds.
#[test]
fn roadmap_status_freshness_03_no_status_path_judges_no_status_file() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(root.join("spec/roadmap.json"), valid_roadmap_json()).expect("write roadmap");
    std::fs::write(root.join("spec/status.json"), "not a status file\n").expect("write status");
    for config in [
        "storage:\n  mode: local\n  attachments: git\n",
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  require_present: true\n",
    ] {
        std::fs::write(root.join("canon.yaml"), config).expect("write canon.yaml");
        let out = run_canon(root, &["roadmap", "check", "--json"]);
        let doc = parse_json(&out);
        assert!(out.status.success(), "{config}: {doc}");
        assert_eq!(doc["data"]["roadmapHealth"], "ok", "{config}");
        assert_eq!(doc["data"]["statusHealth"], "disabled", "{config}");
    }
}

/// roadmap.status-freshness.04 (failure path): with no `status_path` the roadmap itself is still judged.
#[test]
fn roadmap_status_freshness_04_no_status_path_still_fails_a_broken_roadmap() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    let config = "storage:\n  mode: local\n  attachments: git\nroadmap:\n  require_present: true\n";
    std::fs::write(root.join("canon.yaml"), config).expect("write canon.yaml");
    let mut roadmap: Value = serde_json::from_str(&valid_roadmap_json()).expect("parse roadmap");
    roadmap["milestones"][0]["links"]["canon"] = json!(["no-such-subject"]);
    std::fs::write(root.join("spec/roadmap.json"), roadmap.to_string()).expect("write roadmap");

    let out = run_canon(root, &["roadmap", "check", "--json"]);
    let doc = parse_json(&out);
    assert!(!out.status.success(), "{doc}");
    assert_eq!(doc["data"]["statusHealth"], "disabled");
    assert_eq!(codes_of(&doc), ["ROADMAP_UNKNOWN_SUBJECT"]);
    let gate = run_canon(root, &["gate", "check", "--json"]);
    assert!(!gate.status.success());
    let text = String::from_utf8_lossy(&gate.stdout);
    assert!(text.contains("no-such-subject"), "{text}");
}

#[test]
fn roadmap_dogfood_02_perturbed_status_and_manual_status_fail() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    let repo = workspace_root();
    std::fs::write(root.join("spec/roadmap.json"), valid_roadmap_json()).expect("write roadmap");
    run_git_at(root, &["add", "-A"], "2026-12-19T12:00:00Z");
    run_git_at(root, &["commit", "-m", "seed"], "2026-12-19T12:00:00Z");

    // Generate deterministic status.json via scripts/gen_status.py.
    let generated = hermetic::scrub(&mut Command::new("python3"))
        .arg(repo.join("scripts/gen_status.py"))
        .args(["--repo", &root.to_string_lossy(), "--canon", canon_bin()])
        .output()
        .expect("run gen_status.py");
    assert!(
        generated.status.success(),
        "gen_status.py failed: {}",
        String::from_utf8_lossy(&generated.stderr)
    );

    // Perturb spec/status.json -> --check exits non-zero.
    let mut s = std::fs::read_to_string(root.join("spec/status.json")).expect("read status");
    s.push('\n');
    std::fs::write(root.join("spec/status.json"), s).expect("perturb status");
    let check_fail = hermetic::scrub(&mut Command::new("python3"))
        .arg(repo.join("scripts/gen_status.py"))
        .args([
            "--repo",
            &root.to_string_lossy(),
            "--canon",
            canon_bin(),
            "--check",
        ])
        .output()
        .expect("run gen_status.py --check");
    assert!(!check_fail.status.success());

    // Inject manual status into spec/roadmap.json -> canon roadmap check fails.
    let mut r: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("spec/roadmap.json")).expect("read"),
    )
    .expect("parse");
    r["milestones"][0]["status"] = json!("done");
    std::fs::write(
        root.join("spec/roadmap.json"),
        serde_json::to_string_pretty(&r).expect("ser"),
    )
    .expect("write");
    let rm_fail = run_canon(root, &["roadmap", "check", "--json"]);
    assert!(!rm_fail.status.success());
    assert!(
        codes_of(&parse_json(&rm_fail)).contains(&"ROADMAP_MANUAL_STATUS_FORBIDDEN".to_string())
    );
}

// ── canon-0-66-roadmap-stages: roadmap.check.03..04 (happy) & 05..10 (failure) ──

/// A repository whose roadmap is checked alone, without a status snapshot.
fn init_stages_repo() -> TempDir {
    let dir = init_repo_with_subject();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: spec/roadmap.json\n  require_present: true\n",
    )
    .expect("write canon.yaml");
    dir
}

/// Two stages, the first held, and two milestones, the first in it and lacking something.
fn staged_roadmap() -> Value {
    json!({
        "schemaVersion": 2,
        "stages": [
            {"id": "s1", "title": "Come in and talk", "held": {"basis": "waiting for a decision"}},
            {"id": "s2", "title": "Stay"}
        ],
        "milestones": [
            {"id": "m1", "title": "M1", "order": 1, "stage": "s1", "lacks": "a way back in",
             "links": {"canon": ["billing"]}},
            {"id": "m2", "title": "M2", "order": 2, "links": {"changes": ["billing-v1"]}}
        ]
    })
}

/// [`staged_roadmap`] without the three members.
fn unstaged_roadmap() -> Value {
    let mut roadmap = staged_roadmap();
    roadmap.as_object_mut().expect("object").remove("stages");
    let first = roadmap["milestones"][0].as_object_mut().expect("object");
    first.remove("stage");
    first.remove("lacks");
    roadmap
}

/// What `roadmap check` says of `roadmap`: the code and place of each violation.
fn violations_of(root: &Path, roadmap: &Value) -> Vec<(String, String)> {
    std::fs::write(root.join("spec/roadmap.json"), roadmap.to_string()).expect("write roadmap");
    let out = run_canon(root, &["roadmap", "check", "--json"]);
    let doc = parse_json(&out);
    let health = doc["data"]["roadmapHealth"].as_str().expect("health");
    let violations: Vec<(String, String)> = doc["data"]["violations"]
        .as_array()
        .expect("violations array")
        .iter()
        .map(|v| {
            (
                v["code"].as_str().expect("code").to_string(),
                v["path"].as_str().expect("path").to_string(),
            )
        })
        .collect();
    assert_eq!(out.status.success(), violations.is_empty(), "{doc}");
    assert_eq!(health == "ok", violations.is_empty(), "{doc}");
    violations
}

fn invalid_at(place: &str) -> (String, String) {
    (
        "ROADMAP_INVALID_SCHEMA".to_string(),
        format!("spec/roadmap.json#/{place}"),
    )
}

#[test]
fn roadmap_check_03_stages_stage_lacks_and_held_pass_and_milestones_answer_the_same() {
    let dir = init_stages_repo();
    let root = dir.path();
    let answers = || {
        [
            &["milestones", "list", "--json"][..],
            &["milestones", "get", "m1", "--json"],
        ]
        .map(|args| {
            let out = run_canon(root, args);
            assert!(out.status.success(), "{}", parse_json(&out));
            String::from_utf8(out.stdout).expect("utf-8")
        })
    };

    assert_eq!(violations_of(root, &unstaged_roadmap()), []);
    let without = answers();
    assert_eq!(violations_of(root, &staged_roadmap()), []);
    assert_eq!(answers(), without);
}

#[test]
fn roadmap_check_04_none_of_the_three_and_an_empty_list_of_stages_pass() {
    let dir = init_stages_repo();
    let root = dir.path();
    let mut empty = unstaged_roadmap();
    empty["stages"] = json!([]);

    assert_eq!(violations_of(root, &unstaged_roadmap()), []);
    assert_eq!(violations_of(root, &empty), []);
}

#[test]
fn roadmap_check_05_a_further_new_key_is_still_refused() {
    let dir = init_stages_repo();
    let mut roadmap = staged_roadmap();
    roadmap["blockedBy"] = json!("s1");
    roadmap["milestones"][0]["blockedBy"] = json!("m2");

    assert_eq!(
        violations_of(dir.path(), &roadmap),
        [
            invalid_at("blockedBy"),
            invalid_at("milestones/0/blockedBy")
        ]
    );
}

#[test]
fn roadmap_check_06_a_stage_no_stage_has_is_refused() {
    let dir = init_stages_repo();
    let root = dir.path();
    let mut unknown = staged_roadmap();
    unknown["milestones"][0]["stage"] = json!("s9");
    let mut without_stages = staged_roadmap();
    without_stages
        .as_object_mut()
        .expect("object")
        .remove("stages");

    let unknown_stage = [(
        "ROADMAP_UNKNOWN_STAGE".to_string(),
        "spec/roadmap.json#/milestones/0/stage".to_string(),
    )];
    assert_eq!(violations_of(root, &unknown), unknown_stage);
    assert_eq!(violations_of(root, &without_stages), unknown_stage);
}

#[test]
fn roadmap_check_07_two_stages_with_one_id_are_refused() {
    let dir = init_stages_repo();
    let mut roadmap = staged_roadmap();
    roadmap["stages"][1]["id"] = json!("s1");

    assert_eq!(
        violations_of(dir.path(), &roadmap),
        [(
            "ROADMAP_DUPLICATE_ID".to_string(),
            "spec/roadmap.json#/stages/1/id".to_string()
        )]
    );
}

#[test]
fn roadmap_check_08_an_empty_lacks_and_a_lacks_of_two_lines_are_refused() {
    let dir = init_stages_repo();
    for lacks in [
        json!(""),
        json!("  "),
        json!("one\ntwo"),
        json!("one\r"),
        json!(["one"]),
    ] {
        let mut roadmap = staged_roadmap();
        roadmap["milestones"][0]["lacks"] = lacks.clone();
        assert_eq!(
            violations_of(dir.path(), &roadmap),
            [invalid_at("milestones/0/lacks")],
            "lacks {lacks}"
        );
    }
}

#[test]
fn roadmap_check_09_a_held_other_than_a_basis_alone_is_refused() {
    let dir = init_stages_repo();
    for (held, place) in [
        (json!("why"), "stages/0/held"),
        (json!({}), "stages/0/held/basis"),
        (json!({"basis": " "}), "stages/0/held/basis"),
        (json!({"basis": true}), "stages/0/held/basis"),
        (
            json!({"basis": "why", "until": "spring"}),
            "stages/0/held/until",
        ),
    ] {
        let mut roadmap = staged_roadmap();
        roadmap["stages"][0]["held"] = held.clone();
        assert_eq!(
            violations_of(dir.path(), &roadmap),
            [invalid_at(place)],
            "held {held}"
        );
    }
}

#[test]
fn roadmap_check_10_a_stage_or_member_of_the_wrong_shape_is_refused_at_its_place() {
    let dir = init_stages_repo();
    for (stages, place) in [
        (json!({}), "stages"),
        (json!(["s1"]), "stages/0"),
        (json!([{"title": "T"}]), "stages/0/id"),
        (json!([{"id": "Not A Slug", "title": "T"}]), "stages/0/id"),
        (json!([{"id": "s1"}]), "stages/0/title"),
        (json!([{"id": "s1", "title": " "}]), "stages/0/title"),
        (
            json!([{"id": "s1", "title": "T", "order": 1}]),
            "stages/0/order",
        ),
    ] {
        let mut roadmap = unstaged_roadmap();
        roadmap["stages"] = stages.clone();
        assert_eq!(
            violations_of(dir.path(), &roadmap),
            [invalid_at(place)],
            "stages {stages}"
        );
    }
    let mut roadmap = staged_roadmap();
    roadmap["milestones"][0]["stage"] = json!(1);
    assert_eq!(
        violations_of(dir.path(), &roadmap),
        [invalid_at("milestones/0/stage")]
    );
}

// ── canon-0-63-atip-check-018 F3: roadmap.check.11 (happy) & roadmap.check.12 (failure) ──

/// roadmap.check.11 (F3): a configured roadmap with no file fails `roadmap check`; `gate check` passes it and names it.
#[test]
fn roadmap_check_11_a_missing_file_fails_the_check_and_not_the_gate() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: spec/roadmap.json\n",
    )
    .expect("write canon.yaml");

    let check = run_canon(root, &["roadmap", "check", "--json"]);
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(codes_of(&parse_json(&check)), ["ROADMAP_MISSING"]);

    let gate = parse_json(&run_canon(root, &["gate", "check", "--json"]));
    let violations = gate["data"]["violations"].to_string();
    assert!(!violations.contains("ROADMAP"), "{violations}");
    let advisory = gate["data"]["advisories"]
        .as_array()
        .expect("advisories")
        .iter()
        .find(|a| a["kind"] == "roadmap_missing")
        .unwrap_or_else(|| panic!("no roadmap_missing advisory: {gate}"));
    assert_eq!(advisory["items"], json!(["spec/roadmap.json"]));
}

/// roadmap.check.12 (F3, failure path): without `roadmap:` there is no roadmap to miss, and `roadmap check` answers ok.
#[test]
fn roadmap_check_12_without_a_roadmap_section_the_check_passes() {
    let dir = init_repo_with_subject();
    let root = dir.path();
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .expect("write canon.yaml");
    let check = run_canon(root, &["roadmap", "check", "--json"]);
    assert_eq!(check.status.code(), Some(0));
    assert_eq!(parse_json(&check)["data"]["ok"], true);
}

// ── canon-0-68-roadmap-design: roadmap.check.14 (happy) & 13, 15 (failure) ──

/// [`unstaged_roadmap`] with `design` on its first milestone, and the document it may name.
fn designed_roadmap(root: &Path, design: Value) -> Value {
    std::fs::create_dir_all(root.join("docs/design")).expect("mkdir docs");
    std::fs::write(
        root.join("docs/design/talk.md"),
        "# Talk\n\n## Come in\n\n## 돌아오는 길\n\n## Stay {#stay}\n",
    )
    .expect("write design");
    let mut roadmap = unstaged_roadmap();
    roadmap["milestones"][0]["design"] = design;
    roadmap
}

/// The `data` of a command that succeeds.
fn data_of(root: &Path, args: &[&str]) -> Value {
    let out = run_canon(root, args);
    let doc = parse_json(&out);
    assert!(out.status.success(), "{args:?}: {doc}");
    doc["data"].clone()
}

#[test]
fn roadmap_check_14_design_entries_pass_and_are_shown_without_being_counted() {
    let dir = init_stages_repo();
    let root = dir.path();
    let entries = json!([
        "docs/design/talk.md",
        "docs/design/talk.md#come-in",
        "docs/design/talk.md#돌아오는-길",
        "docs/design/talk.md#%EB%8F%8C%EC%95%84%EC%98%A4%EB%8A%94-%EA%B8%B8",
        "docs/design/talk.md#stay"
    ]);
    let list: &[&str] = &["milestones", "list", "--json"];
    let get: &[&str] = &["milestones", "get", "m1", "--json"];

    let mut roadmap = designed_roadmap(root, entries.clone());
    assert_eq!(violations_of(root, &roadmap), []);
    let check = data_of(root, &["roadmap", "check", "--json"]);
    assert_eq!(check.get("advisories"), None, "{check}");
    let listed = data_of(root, list);
    let mut shown = data_of(root, get);
    assert_eq!(
        shown.as_object_mut().expect("object").remove("design"),
        Some(entries)
    );

    roadmap["milestones"][0]
        .as_object_mut()
        .expect("object")
        .remove("design");
    assert_eq!(violations_of(root, &roadmap), []);
    assert_eq!(data_of(root, list), listed);
    assert_eq!(data_of(root, get), shown);
}

/// Entries of `design`, each with whether the pattern the board and canon agreed on takes it.
const DESIGN_EXAMPLES: &[(&str, bool)] = &[
    ("a.md", true),
    ("docs/a.md", true),
    ("docs/a.md#한글-절", true),
    (".github/a.md", true),
    ("docs/v1.2/a.md", true),
    ("", false),
    ("/a.md", false),
    ("../a.md", false),
    ("docs/../a.md", false),
    ("./a.md", false),
    ("docs//a.md", false),
    ("https://x.y/a.md", false),
    ("a.md#", false),
    ("a.txt", false),
    ("a b.md", false),
];

#[test]
fn roadmap_check_15_a_design_of_the_wrong_form_is_refused_at_its_place() {
    let dir = init_stages_repo();
    let root = dir.path();

    // canon refuses what the pattern of the schema refuses
    let schema = data_of(root, &["schema", "milestones.get", "--schemas", "--json"]);
    let pattern = find_member(&schema, "design")
        .and_then(|design| design["items"]["pattern"].as_str())
        .unwrap_or_else(|| panic!("no pattern of `design` in {schema}"));
    let takes = jsonschema::validator_for(&json!({"type": "string", "pattern": pattern}))
        .expect("the pattern compiles");
    for (entry, taken) in DESIGN_EXAMPLES {
        assert_eq!(
            takes.is_valid(&json!(entry)),
            *taken,
            "the pattern, {entry:?}"
        );
    }
    let mut roadmap = designed_roadmap(root, json!([]));
    roadmap["milestones"] = DESIGN_EXAMPLES
        .iter()
        .enumerate()
        .map(|(n, (entry, _))| {
            json!({"id": format!("m{n}"), "title": "T", "order": n + 1, "design": [entry],
                   "links": {"canon": ["billing"]}})
        })
        .collect();
    let refused: Vec<(String, String)> = DESIGN_EXAMPLES
        .iter()
        .enumerate()
        .filter(|(_, (_, taken))| !taken)
        .map(|(n, _)| invalid_at(&format!("milestones/{n}/design/0")))
        .collect();
    assert_eq!(violations_of(root, &roadmap), refused);

    // no list, an empty one, no string and an entry twice
    for (design, place) in [
        (json!("a.md"), "milestones/0/design"),
        (json!([]), "milestones/0/design"),
        (json!([1]), "milestones/0/design/0"),
        (
            json!(["docs/design/talk.md", "docs/design/talk.md"]),
            "milestones/0/design/1",
        ),
    ] {
        assert_eq!(
            violations_of(root, &designed_roadmap(root, design.clone())),
            [invalid_at(place)],
            "design {design}"
        );
    }

    // an explanation keeps no state from being told, and only well-formed entries are shown
    for (design, shown) in [
        (json!("a.md"), None),
        (json!(["../a.md", 1, "a.md"]), Some(json!(["a.md"]))),
    ] {
        let roadmap = designed_roadmap(root, design);
        std::fs::write(root.join("spec/roadmap.json"), roadmap.to_string()).expect("write roadmap");
        let answer = data_of(root, &["milestones", "get", "m1", "--json"]);
        assert_eq!(answer.get("design"), shown.as_ref(), "{answer}");
    }
}

/// The first member `name` of an object anywhere in `value`.
fn find_member<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    match value {
        Value::Object(members) => members.get(name).or_else(|| {
            members
                .values()
                .find_map(|member| find_member(member, name))
        }),
        Value::Array(items) => items.iter().find_map(|item| find_member(item, name)),
        _ => None,
    }
}

/// The code and place of each advisory of a check that passes, for the named commit when there is one.
fn advisories_of(root: &Path, commit: Option<&str>) -> Vec<(String, String)> {
    let mut command = hermetic::canon();
    command
        .current_dir(root)
        .args(["roadmap", "check", "--json"]);
    if let Some(commit) = commit {
        command.env("CANON_CODE_COMMIT", commit);
    }
    let out = command.output().expect("spawn canon binary");
    let doc = parse_json(&out);
    assert!(out.status.success(), "{doc}");
    assert_eq!(doc["data"]["roadmapHealth"], "ok", "{doc}");
    let Some(advisories) = doc["data"]["advisories"].as_array() else {
        return Vec::new();
    };
    advisories
        .iter()
        .map(|a| {
            (
                a["code"].as_str().expect("code").to_string(),
                a["path"].as_str().expect("path").to_string(),
            )
        })
        .collect()
}

#[test]
fn roadmap_check_13_a_missing_document_or_section_is_an_advisory() {
    let dir = init_stages_repo();
    let root = dir.path();
    let entries = json!([
        "docs/design/talk.md#come-in",
        "docs/design/gone.md",
        "docs/design/talk.md#gone"
    ]);
    let roadmap = designed_roadmap(root, entries);
    std::fs::write(root.join("spec/roadmap.json"), roadmap.to_string()).expect("write roadmap");
    let not_found = |place: &str| {
        (
            "ROADMAP_DESIGN_NOT_FOUND".to_string(),
            format!("spec/roadmap.json#/milestones/0/{place}"),
        )
    };
    let two = [not_found("design"), not_found("design")];

    assert_eq!(advisories_of(root, None), two);

    run_git(root, &["add", "-A"]);
    run_git(root, &["commit", "-qm", "seed"]);
    let commit = run_git(root, &["rev-parse", "HEAD"]);
    // the section leaves the working tree and stays in the commit
    std::fs::write(root.join("docs/design/talk.md"), "# Talk\n").expect("write design");
    assert_eq!(advisories_of(root, Some(&commit)), two);
    assert_eq!(
        advisories_of(root, None),
        [
            not_found("design"),
            not_found("design"),
            not_found("design")
        ]
    );
}
