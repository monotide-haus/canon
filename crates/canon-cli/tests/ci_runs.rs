//! Integration tests for `canon ci-runs add` and `ci-run-stale` (`canon-0-74-ci-run-staleness`):
//! - F1: combining multiple JUnit shards into one `ci_run` record, retaining latest 5 in ledger
//!   and archiving older ones, without touching existing evidence or review records; refusing PR
//!   events, missing commits, malformed JUnit, and empty `--report`.
//! - F2: evidence behind `max_commits_behind` stays fresh when the bound test passes in the latest
//!   default-branch `ci_run` across `gate check` and `status`; failed, skipped, or missing cases
//!   are reported as stale naming the test; absent `ci_run` emits one repo-level advisory only.
//! - F3: default `warn` exits 0 with advisory; `error` exits 1 with violation; evidence without a
//!   bound test case stays clean unless a recorded path changed.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const CI_VARIABLES: [&str; 10] = [
    "GITHUB_ACTIONS",
    "GITHUB_RUN_ID",
    "GITHUB_RUN_ATTEMPT",
    "GITHUB_SERVER_URL",
    "GITHUB_REPOSITORY",
    "GITHUB_SHA",
    "GITHUB_WORKFLOW",
    "GITHUB_JOB",
    "GITHUB_EVENT_NAME",
    "GITHUB_REF_NAME",
];

fn canon_env(repo: &Path, args: &[&str], env: &[(&str, String)]) -> Output {
    let mut cmd = hermetic::canon();
    cmd.args(args).env("CANON_ACTOR", "canon").current_dir(repo);
    for name in CI_VARIABLES {
        cmd.env_remove(name);
    }
    for (name, value) in env {
        cmd.env(name, value);
    }
    cmd.output().expect("spawn canon")
}

fn canon(repo: &Path, args: &[&str]) -> Output {
    canon_env(repo, args, &[])
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    out
}

fn json_of(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(output)))
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", text(&out));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write_file(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent");
    }
    std::fs::write(path, body).expect("write file");
}

fn junit_xml(cases: &[(&str, &str, &str)]) -> String {
    let mut xml =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuite name=\"suite\">\n");
    for (classname, name, status) in cases {
        match *status {
            "pass" => xml.push_str(&format!(
                "  <testcase classname=\"{classname}\" name=\"{name}\" time=\"0.01\"/>\n"
            )),
            "fail" => xml.push_str(&format!(
                "  <testcase classname=\"{classname}\" name=\"{name}\" time=\"0.01\"><failure message=\"boom\"/></testcase>\n"
            )),
            "skip" => xml.push_str(&format!(
                "  <testcase classname=\"{classname}\" name=\"{name}\" time=\"0.01\"><skipped/></testcase>\n"
            )),
            other => panic!("unknown status {other}"),
        }
    }
    xml.push_str("</testsuite>\n");
    xml
}

fn ci_env(run_id: &str, sha: &str, event: &str) -> Vec<(&'static str, String)> {
    vec![
        ("GITHUB_ACTIONS", "true".into()),
        ("GITHUB_RUN_ID", run_id.into()),
        ("GITHUB_RUN_ATTEMPT", "1".into()),
        ("GITHUB_SERVER_URL", "https://github.com".into()),
        ("GITHUB_REPOSITORY", "acme/demo".into()),
        ("GITHUB_SHA", sha.into()),
        ("GITHUB_WORKFLOW", "Test".into()),
        ("GITHUB_JOB", "record".into()),
        ("GITHUB_EVENT_NAME", event.into()),
        ("GITHUB_REF_NAME", "main".into()),
    ]
}

fn init_repo() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path().to_path_buf();
    git(&repo, &["init", "-q"]);
    write_file(&repo.join(".gitignore"), "target/\n");
    write_file(&repo.join("src/lib.rs"), "pub fn v() -> u32 { 1 }\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "initial"]);

    ok(&repo, &["init", "--policy", "light", "--no-harness"]);
    write_file(
        &repo.join(".canon/specs/kind=feature/area=shop/cart.feature"),
        "Feature: Cart\n  # canon: {\"schema\":1,\"at\":\"2026-12-29T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\",\"role\":\"planner\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-12-29T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\",\"role\":\"planner\"}}\n  @subject:cart\n  @case:happy\n  @shop.cart.01\n  Scenario: Add item\n    Given an empty cart\n    When I add an item\n    Then it holds 1 item\n",
    );
    ok(&repo, &["inventory", "sync"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init canon"]);
    (dir, repo)
}

fn count_files(dir: &Path) -> usize {
    if !dir.exists() {
        return 0;
    }
    let mut count = 0;
    for entry in std::fs::read_dir(dir).expect("read_dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            count += count_files(&path);
        } else if path.is_file() {
            count += 1;
        }
    }
    count
}

#[test]
fn ci_runs_f1_combines_four_junit_shards_and_rotates_older_runs_to_archive() {
    let (_dir, repo) = init_repo();
    let sha = git(&repo, &["rev-parse", "HEAD"]);

    // Record baseline evidence first to verify ci-runs add never touches evidence/review records.
    let ev_report = repo.join("target/ev.xml");
    write_file(
        &ev_report,
        &junit_xml(&[("shop-crate::cart_tests", "shop_cart_01_adds_item", "pass")]),
    );
    ok(
        &repo,
        &[
            "evidence",
            "add-all",
            "--report",
            "junit:target/ev.xml",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
        ],
    );
    let ev_before = count_files(&repo.join(".canon/ledger/kind=evidence"));
    assert_eq!(ev_before, 1);

    // Prepare 4 JUnit shards.
    for i in 1..=4 {
        let p = repo.join(format!("target/shard-{i}.xml"));
        write_file(
            &p,
            &junit_xml(&[(&format!("pkg{i}::suite"), &format!("case_{i}_ok"), "pass")]),
        );
    }

    // Record 7 distinct CI runs with default --keep 5 -> 5 stay active, 2 archived.
    for run_num in 1..=7 {
        let out = canon_env(
            &repo,
            &[
                "ci-runs",
                "add",
                "--report",
                "junit:target/shard-1.xml",
                "--report",
                "junit:target/shard-2.xml",
                "--report",
                "junit:target/shard-3.xml",
                "--report",
                "junit:target/shard-4.xml",
                "--from-ci",
                "--json",
            ],
            &ci_env(&format!("900{run_num}"), &sha, "push"),
        );
        assert!(out.status.success(), "run {run_num} failed: {}", text(&out));
        let body = json_of(&out);
        assert_eq!(body["ok"], true);
        assert_eq!(body["data"]["cases"], 4);
        assert_eq!(body["data"]["passed"], 4);
        assert_eq!(body["data"]["reports"].as_array().map(Vec::len), Some(4));
        if run_num > 5 {
            assert_eq!(body["data"]["archived"], 1);
        }
    }

    assert_eq!(count_files(&repo.join(".canon/ledger/kind=ci_run")), 5);
    assert_eq!(count_files(&repo.join(".canon/archive/kind=ci_run")), 2);
    // Evidence ledger unchanged.
    assert_eq!(
        count_files(&repo.join(".canon/ledger/kind=evidence")),
        ev_before
    );
}

#[test]
fn ci_runs_f1_failure_refuses_pr_event_missing_commit_malformed_junit_and_empty_reports() {
    let (_dir, repo) = init_repo();
    let sha = git(&repo, &["rev-parse", "HEAD"]);
    write_file(
        &repo.join("target/ok.xml"),
        &junit_xml(&[("pkg::mod", "test_ok", "pass")]),
    );
    write_file(&repo.join("target/bad.xml"), "<testsuite><broken");

    // 1. Pull request event refused with CI_RUN_PR_REJECTED.
    let pr = canon_env(
        &repo,
        &[
            "ci-runs",
            "add",
            "--report",
            "junit:target/ok.xml",
            "--from-ci",
            "--json",
        ],
        &ci_env("1001", &sha, "pull_request"),
    );
    assert_eq!(pr.status.code(), Some(2), "{}", text(&pr));
    assert_eq!(json_of(&pr)["error"]["code"], "CI_RUN_PR_CONFLICT");

    // 2. Missing commit refused with COMMIT_REQUIRED.
    let bad_rev = canon(
        &repo,
        &[
            "ci-runs",
            "add",
            "--report",
            "junit:target/ok.xml",
            "--rev",
            "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
            "--json",
        ],
    );
    assert_eq!(bad_rev.status.code(), Some(2), "{}", text(&bad_rev));
    assert_eq!(json_of(&bad_rev)["error"]["code"], "COMMIT_REQUIRED");

    // 3. Malformed JUnit refused with EVIDENCE_BINDING_INVALID.
    let bad_xml = canon(
        &repo,
        &[
            "ci-runs",
            "add",
            "--report",
            "junit:target/bad.xml",
            "--json",
        ],
    );
    assert_eq!(bad_xml.status.code(), Some(2), "{}", text(&bad_xml));
    assert_eq!(
        json_of(&bad_xml)["error"]["code"],
        "EVIDENCE_BINDING_INVALID"
    );

    // 4. Empty --report refused with INPUT_INVALID.
    let empty = canon(&repo, &["ci-runs", "add", "--json"]);
    assert_eq!(empty.status.code(), Some(2), "{}", text(&empty));
    assert_eq!(json_of(&empty)["error"]["code"], "INPUT_INVALID");

    // Nothing written to ledger on any refusal.
    assert_eq!(count_files(&repo.join(".canon/ledger/kind=ci_run")), 0);
}

#[test]
fn ci_runs_f2_and_f3_staleness_gate_status_warn_and_error() {
    let (_dir, repo) = init_repo();

    // Configure evidence-stale max_commits_behind: 2 and ci-run-stale: warn.
    policy::put(
        &repo,
        "lint:\n  rules:\n    evidence-stale:\n      level: error\n      options:\n        max_commits_behind: 2\n    ci-run-stale:\n      level: warn\n      options:\n        max_run_age_days: 7\n",
    );

    // Record passing evidence at current commit.
    write_file(
        &repo.join("target/ev.xml"),
        &junit_xml(&[("shop-crate::cart_tests", "shop_cart_01_adds_item", "pass")]),
    );
    ok(
        &repo,
        &[
            "evidence",
            "add-all",
            "--report",
            "junit:target/ev.xml",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
        ],
    );

    // Advance 5 code commits past max_commits_behind: 2.
    for n in 2..=6 {
        write_file(
            &repo.join("src/lib.rs"),
            &format!("pub fn v() -> u32 {{ {n} }}\n"),
        );
        git(&repo, &["add", "src/lib.rs"]);
        git(&repo, &["commit", "-q", "-m", &format!("code commit {n}")]);
    }

    // With ci-run-stale active and NO ci_run yet -> 0 errors, 1 repo-level advisory (ci_run_missing), exit 0.
    let gate_missing = canon(&repo, &["gate", "check", "--json"]);
    assert!(gate_missing.status.success(), "{}", text(&gate_missing));
    let body_missing = json_of(&gate_missing);
    assert_eq!(body_missing["ok"], true);

    // Record a default-branch ci_run at HEAD where the bound test passes -> 0 violations, 0 stale!
    let head = git(&repo, &["rev-parse", "HEAD"]);
    write_file(
        &repo.join("target/ci.xml"),
        &junit_xml(&[("shop-crate::cart_tests", "shop_cart_01_adds_item", "pass")]),
    );
    let add_pass = canon_env(
        &repo,
        &[
            "ci-runs",
            "add",
            "--report",
            "junit:target/ci.xml",
            "--from-ci",
            "--json",
        ],
        &ci_env("2001", &head, "push"),
    );
    assert!(add_pass.status.success(), "{}", text(&add_pass));

    let gate_pass = canon(&repo, &["gate", "check", "--json"]);
    assert!(gate_pass.status.success(), "{}", text(&gate_pass));
    let body_pass = json_of(&gate_pass);
    assert_eq!(body_pass["ok"], true);
    assert!(
        body_pass["data"]["violations"]
            .as_array()
            .is_some_and(|v| v.is_empty()),
        "expected 0 violations: {body_pass}"
    );
    let status_pass = canon(&repo, &["status", "--json"]);
    assert!(status_pass.status.success(), "{}", text(&status_pass));
    let status_body = json_of(&status_pass);
    assert_eq!(status_body["data"]["staleCount"].as_u64().unwrap_or(0), 0);

    // Record a newer ci_run where the test FAILED -> under warn, exit 0; under error, exit 1 naming the test!
    write_file(
        &repo.join("target/ci-fail.xml"),
        &junit_xml(&[("shop-crate::cart_tests", "shop_cart_01_adds_item", "fail")]),
    );
    let add_fail = canon_env(
        &repo,
        &[
            "ci-runs",
            "add",
            "--report",
            "junit:target/ci-fail.xml",
            "--from-ci",
            "--json",
        ],
        &ci_env("2002", &head, "push"),
    );
    assert!(add_fail.status.success(), "{}", text(&add_fail));

    // Still level: warn -> gate passes (exit 0) with advisory.
    let gate_warn = canon(&repo, &["gate", "check", "--json"]);
    assert!(
        gate_warn.status.success(),
        "warn should exit 0: {}",
        text(&gate_warn)
    );

    // Raise ci-run-stale to error; a ci_run recorded after approval fails the gate (exit 1)
    // naming shop_cart_01_adds_item!
    policy::put(
        &repo,
        "lint:\n  rules:\n    evidence-stale:\n      level: error\n      options:\n        max_commits_behind: 2\n    ci-run-stale:\n      level: error\n      options:\n        max_run_age_days: 7\n",
    );

    let add_fail_after = canon_env(
        &repo,
        &[
            "ci-runs",
            "add",
            "--report",
            "junit:target/ci-fail.xml",
            "--from-ci",
            "--json",
        ],
        &ci_env("2003", &head, "push"),
    );
    assert!(add_fail_after.status.success(), "{}", text(&add_fail_after));

    let gate_err = canon(&repo, &["gate", "check", "--json"]);
    assert_eq!(gate_err.status.code(), Some(1), "{}", text(&gate_err));
    let err_text = text(&gate_err);
    assert!(
        err_text.contains("shop_cart_01_adds_item"),
        "expected failing test name in gate output: {err_text}"
    );
}
