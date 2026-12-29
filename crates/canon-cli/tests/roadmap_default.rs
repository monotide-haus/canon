//! Integration tests for default `.canon/roadmap.json` fallback and `texts` roadmap support
//! (`canon-0-75-board` F3 & F4).
//!
//! Test names carry the scenario IDs (`roadmap.default.01..06`) for JUnit attestation.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};
use tempfile::TempDir;

#[path = "support/hermetic.rs"]
mod hermetic;

const DEFAULT_ROADMAP_ID: &str = ".canon~roadmap.json";
const DEFAULT_ROADMAP_PATH: &str = ".canon/roadmap.json";

fn run_canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .current_dir(repo)
        .args(args)
        .output()
        .expect("spawn canon binary")
}

fn run_git(repo: &Path, args: &[&str]) {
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
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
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

fn init_repo_without_roadmap_section() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path();
    run_git(root, &["init", "-b", "main"]);
    let init = run_canon(root, &["init", "--no-harness", "--no-agents-md", "--json"]);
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
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .expect("write canon.yaml without roadmap section");
    run_git(root, &["add", "-A"]);
    run_git(root, &["commit", "-qm", "seed"]);
    dir
}

fn valid_roadmap_json() -> String {
    serde_json::to_string_pretty(&json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m1-default",
                "title": "Default foundation",
                "order": 1,
                "owner": "platform-owner",
                "priority": "P0",
                "links": {
                    "canon": ["billing"],
                    "release": {"tagPrefix": "v", "version": "1.0.0"}
                }
            },
            {
                "id": "m2-followup",
                "title": "Follow-up",
                "order": 2,
                "dependsOn": ["m1-default"],
                "links": {
                    "directives": ["dir-001"]
                }
            }
        ]
    }))
    .expect("serialize roadmap")
}

fn texts_put(repo: &Path, id: &str, content: &str, expected: &str) -> Output {
    run_canon(
        repo,
        &[
            "texts",
            "put",
            id,
            "--content",
            content,
            "--expected",
            expected,
            "--actor",
            "planner-1",
            "--session",
            "sess-p1",
            "--json",
        ],
    )
}

// ── F3: roadmap.default.01..03 ──

#[test]
fn roadmap_default_01_texts_put_saves_and_validates_default_roadmap_when_canon_yaml_omits_roadmap()
{
    let dir = init_repo_without_roadmap_section();
    let root = dir.path();
    let content = valid_roadmap_json();

    assert!(
        !root.join(DEFAULT_ROADMAP_PATH).exists(),
        "default roadmap should not exist before texts put"
    );

    let out = texts_put(root, DEFAULT_ROADMAP_ID, &content, "none");
    let doc = parse_json(&out);
    assert!(out.status.success(), "texts put failed: {doc:#}");
    assert_eq!(doc["ok"], true);
    assert_eq!(doc["data"]["id"], DEFAULT_ROADMAP_ID);
    assert_eq!(doc["data"]["path"], DEFAULT_ROADMAP_PATH);
    assert_eq!(doc["data"]["kind"], "roadmap");
    assert_eq!(doc["data"].get("previous"), None);
    assert_eq!(
        std::fs::read_to_string(root.join(DEFAULT_ROADMAP_PATH)).expect("read saved roadmap"),
        content
    );

    // Updating the saved roadmap with its current sha256 also succeeds.
    let sha = doc["data"]["sha256"]
        .as_str()
        .expect("sha256 in put report")
        .to_string();
    let updated = serde_json::to_string_pretty(&json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m1-default",
                "title": "Updated default foundation",
                "order": 1,
                "links": {
                    "canon": ["billing"]
                }
            }
        ]
    }))
    .expect("serialize updated roadmap");
    let out2 = texts_put(root, DEFAULT_ROADMAP_ID, &updated, &sha);
    let doc2 = parse_json(&out2);
    assert!(out2.status.success(), "second texts put failed: {doc2:#}");
    assert_eq!(doc2["data"]["previous"], sha);
    assert_eq!(
        std::fs::read_to_string(root.join(DEFAULT_ROADMAP_PATH)).expect("read updated roadmap"),
        updated
    );

    // Explicit roadmap.path under `.canon/` is also recognized by texts put.
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: .canon/custom-roadmap.json\n",
    )
    .expect("write canon.yaml with .canon/custom-roadmap.json");
    let custom = texts_put(root, ".canon~custom-roadmap.json", &updated, "none");
    let custom_doc = parse_json(&custom);
    assert!(
        custom.status.success(),
        "custom .canon roadmap put failed: {custom_doc:#}"
    );
    assert_eq!(custom_doc["data"]["path"], ".canon/custom-roadmap.json");
    assert_eq!(custom_doc["data"]["kind"], "roadmap");
}

#[test]
fn roadmap_default_02_texts_list_and_texts_get_expose_default_roadmap_after_saving() {
    let dir = init_repo_without_roadmap_section();
    let root = dir.path();
    let content = valid_roadmap_json();

    // Absent before saving.
    let before_list = parse_json(&run_canon(root, &["texts", "list", "--all", "--json"]));
    let before_entries = before_list["data"]["texts"]
        .as_array()
        .expect("texts array");
    assert!(
        !before_entries
            .iter()
            .any(|entry| entry["path"] == DEFAULT_ROADMAP_PATH),
        "default roadmap should not be listed before saving: {before_list:#}"
    );

    let saved = texts_put(root, DEFAULT_ROADMAP_ID, &content, "none");
    let saved_doc = parse_json(&saved);
    assert!(saved.status.success(), "texts put failed: {saved_doc:#}");
    let expected_sha = saved_doc["data"]["sha256"]
        .as_str()
        .expect("sha256")
        .to_string();

    // Appears in `texts list`.
    let listed_out = run_canon(root, &["texts", "list", "--all", "--json"]);
    let listed = parse_json(&listed_out);
    assert!(listed_out.status.success(), "texts list failed: {listed:#}");
    let entry = listed["data"]["texts"]
        .as_array()
        .expect("texts array")
        .iter()
        .find(|item| item["path"] == DEFAULT_ROADMAP_PATH)
        .unwrap_or_else(|| panic!("default roadmap missing from texts list: {listed:#}"));
    assert_eq!(entry["id"], DEFAULT_ROADMAP_ID);
    assert_eq!(entry["kind"], "roadmap");
    assert_eq!(entry["state"], "present");
    assert_eq!(entry["sha256"], expected_sha);

    // Readable via `texts get`.
    let got_out = run_canon(root, &["texts", "get", DEFAULT_ROADMAP_ID, "--json"]);
    let got = parse_json(&got_out);
    assert!(got_out.status.success(), "texts get failed: {got:#}");
    assert_eq!(got["data"]["id"], DEFAULT_ROADMAP_ID);
    assert_eq!(got["data"]["path"], DEFAULT_ROADMAP_PATH);
    assert_eq!(got["data"]["kind"], "roadmap");
    assert_eq!(got["data"]["sha256"], expected_sha);
    assert_eq!(got["data"]["body"], content);
}

#[test]
fn roadmap_default_03_texts_put_rejects_invalid_default_roadmap_without_modifying_prior_file() {
    let dir = init_repo_without_roadmap_section();
    let root = dir.path();

    // Rejecting a brand-new invalid file leaves no `.canon/roadmap.json` behind.
    let create_bad = texts_put(root, DEFAULT_ROADMAP_ID, "{not valid json", "none");
    let create_bad_doc = parse_json(&create_bad);
    assert_eq!(
        create_bad.status.code(),
        Some(2),
        "expected refusal on invalid new roadmap: {create_bad_doc:#}"
    );
    assert_eq!(create_bad_doc["error"]["code"], "TEXT_INVALID");
    assert!(
        !root.join(DEFAULT_ROADMAP_PATH).exists(),
        "failed new write must not leave .canon/roadmap.json on disk"
    );

    // Seed a valid `.canon/roadmap.json`.
    let original = valid_roadmap_json();
    let seed = texts_put(root, DEFAULT_ROADMAP_ID, &original, "none");
    let seed_doc = parse_json(&seed);
    assert!(seed.status.success(), "seed put failed: {seed_doc:#}");
    let original_sha = seed_doc["data"]["sha256"]
        .as_str()
        .expect("sha256")
        .to_string();
    let original_bytes = std::fs::read(root.join(DEFAULT_ROADMAP_PATH)).expect("read original");

    let manual_status = serde_json::to_string_pretty(&json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m1-default",
                "title": "Has manual status",
                "order": 1,
                "status": "done",
                "links": {"canon": ["billing"]}
            }
        ]
    }))
    .expect("serialize manual status");

    let bad_version = serde_json::to_string_pretty(&json!({
        "schemaVersion": 1,
        "milestones": [
            {
                "id": "m1-default",
                "title": "Old schema version",
                "order": 1,
                "links": {"canon": ["billing"]}
            }
        ]
    }))
    .expect("serialize bad version");

    let cycle = serde_json::to_string_pretty(&json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m1-a",
                "title": "Cycle A",
                "order": 1,
                "dependsOn": ["m2-b"],
                "links": {"canon": ["billing"]}
            },
            {
                "id": "m2-b",
                "title": "Cycle B",
                "order": 2,
                "dependsOn": ["m1-a"],
                "links": {"directives": ["dir-001"]}
            }
        ]
    }))
    .expect("serialize cycle");

    for (label, payload, expected_needle) in [
        (
            "malformed JSON",
            "{not valid json",
            "ROADMAP_INVALID_SCHEMA",
        ),
        (
            "manual status field",
            manual_status.as_str(),
            "ROADMAP_MANUAL_STATUS_FORBIDDEN",
        ),
        (
            "unsupported schemaVersion",
            bad_version.as_str(),
            "ROADMAP_INVALID_SCHEMA",
        ),
        (
            "dependency cycle",
            cycle.as_str(),
            "ROADMAP_DEPENDENCY_CYCLE",
        ),
    ] {
        let out = texts_put(root, DEFAULT_ROADMAP_ID, payload, &original_sha);
        let doc = parse_json(&out);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{label}: expected exit code 2, got: {doc:#}"
        );
        assert_eq!(doc["error"]["code"], "TEXT_INVALID", "{label}: {doc:#}");
        let msg = doc["error"]["message"].as_str().unwrap_or_default();
        assert!(
            msg.contains(expected_needle),
            "{label}: expected `{expected_needle}` in message `{msg}`"
        );
        let after_bytes =
            std::fs::read(root.join(DEFAULT_ROADMAP_PATH)).expect("read file after rollback");
        assert_eq!(
            after_bytes, original_bytes,
            "{label}: prior .canon/roadmap.json bytes must remain unchanged"
        );
    }
}

// ── F4: roadmap.default.04..06 ──

#[test]
fn roadmap_default_04_commands_load_default_roadmap_automatically_when_canon_yaml_omits_roadmap() {
    let dir = init_repo_without_roadmap_section();
    let root = dir.path();
    let content = valid_roadmap_json();
    let put = texts_put(root, DEFAULT_ROADMAP_ID, &content, "none");
    assert!(
        put.status.success(),
        "texts put failed: {}",
        parse_json(&put)
    );

    // 1) `canon roadmap check`
    let check_out = run_canon(root, &["roadmap", "check", "--json"]);
    let check_doc = parse_json(&check_out);
    assert!(
        check_out.status.success(),
        "roadmap check failed: {check_doc:#}"
    );
    assert_eq!(check_doc["data"]["ok"], true);
    assert_eq!(check_doc["data"]["roadmapHealth"], "ok");
    assert_eq!(check_doc["data"]["statusHealth"], "disabled");
    assert_eq!(check_doc["data"]["milestones"], 2);

    // 2) `canon milestones list` and `canon milestones get`
    let list_out = run_canon(root, &["milestones", "list", "--json"]);
    let list_doc = parse_json(&list_out);
    assert!(
        list_out.status.success(),
        "milestones list failed: {list_doc:#}"
    );
    let ids: Vec<&str> = list_doc["data"]["milestones"]
        .as_array()
        .expect("milestones array")
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert_eq!(ids, ["m1-default", "m2-followup"]);

    let get_out = run_canon(root, &["milestones", "get", "m1-default", "--json"]);
    let get_doc = parse_json(&get_out);
    assert!(
        get_out.status.success(),
        "milestones get failed: {get_doc:#}"
    );
    assert_eq!(get_doc["data"]["milestone"]["id"], "m1-default");

    // 3) `canon status`
    let status_out = run_canon(root, &["status", "--json"]);
    let status_doc = parse_json(&status_out);
    assert!(status_out.status.success(), "status failed: {status_doc:#}");
    assert_eq!(status_doc["data"]["roadmap"]["roadmapHealth"], "ok");
    assert_eq!(status_doc["data"]["roadmap"]["statusHealth"], "disabled");
    assert_eq!(status_doc["data"]["roadmap"]["milestones"], 2);
    assert_eq!(status_doc["data"]["roadmap"]["violationsCount"], 0);

    // 4) `canon board`
    let board_out = run_canon(root, &["board", "--json"]);
    let board_doc = parse_json(&board_out);
    assert!(board_out.status.success(), "board failed: {board_doc:#}");
    let board_ids: Vec<&str> = board_doc["data"]["milestones"]
        .as_array()
        .expect("board milestones array")
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert_eq!(board_ids, ["m1-default", "m2-followup"]);
}

#[test]
fn roadmap_default_05_repos_without_roadmap_config_or_default_file_emit_no_missing_violations() {
    let dir = init_repo_without_roadmap_section();
    let root = dir.path();

    // 1) `canon roadmap check` passes cleanly with 0 violations.
    let check_out = run_canon(root, &["roadmap", "check", "--json"]);
    let check_doc = parse_json(&check_out);
    assert!(
        check_out.status.success(),
        "roadmap check failed: {check_doc:#}"
    );
    assert_eq!(check_doc["data"]["ok"], true);
    assert_eq!(check_doc["data"]["roadmapHealth"], "missing");
    assert_eq!(
        check_doc["data"]["violations"]
            .as_array()
            .expect("violations")
            .len(),
        0
    );

    // 2) `canon status` omits `roadmap` summary.
    let status_out = run_canon(root, &["status", "--json"]);
    let status_doc = parse_json(&status_out);
    assert!(status_out.status.success(), "status failed: {status_doc:#}");
    assert!(
        status_doc["data"].get("roadmap").is_none() || status_doc["data"]["roadmap"].is_null(),
        "roadmap-less repo should omit status.roadmap: {status_doc:#}"
    );

    // 3) `canon gate check` emits no roadmap violation and no `roadmap_missing` advisory.
    let gate_out = run_canon(root, &["gate", "check", "--json"]);
    let gate_doc = parse_json(&gate_out);
    assert!(gate_out.status.success(), "gate check failed: {gate_doc:#}");
    assert_eq!(gate_doc["data"]["clean"], true);
    let violations_str = gate_doc["data"]["violations"].to_string();
    assert!(
        !violations_str.contains("ROADMAP"),
        "unexpected roadmap violation: {violations_str}"
    );
    let has_missing_advisory = gate_doc["data"]["advisories"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|a| a["kind"] == "roadmap_missing"));
    assert!(
        !has_missing_advisory,
        "unexpected roadmap_missing advisory: {gate_doc:#}"
    );

    // 4) `canon milestones list` returns empty list cleanly.
    let list_out = run_canon(root, &["milestones", "list", "--json"]);
    let list_doc = parse_json(&list_out);
    assert!(
        list_out.status.success(),
        "milestones list failed: {list_doc:#}"
    );
    assert_eq!(list_doc["data"]["milestones"], json!([]));
}

#[test]
fn roadmap_default_06_explicit_roadmap_config_keeps_configured_path_and_fails_when_required_file_missing(
) {
    let dir = init_repo_without_roadmap_section();
    let root = dir.path();

    // Place a valid `.canon/roadmap.json` so we prove explicit config never silently falls back to it.
    std::fs::write(root.join(DEFAULT_ROADMAP_PATH), valid_roadmap_json())
        .expect("write .canon/roadmap.json");

    // 1) Explicit custom path with `require_present: true`.
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap:\n  path: spec/custom-roadmap.json\n  require_present: true\n",
    )
    .expect("write canon.yaml with explicit custom path");

    let check_out = run_canon(root, &["roadmap", "check", "--json"]);
    let check_doc = parse_json(&check_out);
    assert!(
        !check_out.status.success(),
        "explicit missing roadmap must fail: {check_doc:#}"
    );
    assert_eq!(check_doc["data"]["roadmapHealth"], "missing");
    let violations = check_doc["data"]["violations"]
        .as_array()
        .expect("violations");
    assert_eq!(violations.len(), 1, "{check_doc:#}");
    assert_eq!(violations[0]["code"], "ROADMAP_MISSING");
    assert_eq!(violations[0]["path"], "spec/custom-roadmap.json");

    // 2) Explicit empty `roadmap: {}` continues defaulting to `spec/roadmap.json`.
    std::fs::write(
        root.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nroadmap: {}\n",
    )
    .expect("write canon.yaml with roadmap: {}");

    let default_cfg_out = run_canon(root, &["roadmap", "check", "--json"]);
    let default_cfg_doc = parse_json(&default_cfg_out);
    assert!(
        !default_cfg_out.status.success(),
        "explicit `roadmap: {{}}` with missing spec/roadmap.json must fail: {default_cfg_doc:#}"
    );
    assert_eq!(default_cfg_doc["data"]["roadmapHealth"], "missing");
    let default_violations = default_cfg_doc["data"]["violations"]
        .as_array()
        .expect("violations");
    assert_eq!(default_violations[0]["code"], "ROADMAP_MISSING");
    assert_eq!(default_violations[0]["path"], "spec/roadmap.json");
}
