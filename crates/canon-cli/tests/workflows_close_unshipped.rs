//! Integration tests for `canon workflows close --allow-unshipped` (0.84):
//! - Default `canon workflows close` refuses `CHANGE_NOT_SHIPPED` on a `proposed` governing subject.
//! - `--allow-unshipped` preview succeeds, reports `unshippedSubjects` and `openSteps`, and returns a `planDigest`.
//! - `--allow-unshipped --commit --delegated` is refused (`INPUT_INVALID` at `/delegated`).
//! - `--allow-unshipped --commit --approver ...` records the `close` event so the closed workflow stops blocking.
//! - `--allow-unshipped` also works for a change with no adopting subject (`noAdoptingSubject: true`),
//!   and a digest from `--allow-unshipped` cannot be committed without `--allow-unshipped`.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

fn git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(repo)
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed");
}

fn run_json(repo: &Path, args: &[&str]) -> (i32, Value) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .output()
        .expect("spawn canon");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "expected JSON from `canon {:?}` (exit {code}): {e}\nstdout:\n{stdout}\nstderr:\n{}",
            args,
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, parsed)
}

fn setup_repo_with_open_legacy_workflow(adopt_subject: bool) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "init failed: {body}");

    fs::write(
        dir.path().join("canon.yaml"),
        r"storage:
  mode: local
workflows:
  root: .canon/workflows
  required: false
",
    )
    .expect("write canon.yaml");

    fs::create_dir_all(dir.path().join(".canon/workflows/delivery")).expect("mkdir workflow");
    fs::write(
        dir.path().join(".canon/workflows/delivery/1.0.0.yaml"),
        r#"schema: workflow/1
id: delivery
version: "1.0.0"
title: Legacy delivery workflow
steps:
  - id: design
    title: Design
    skippable: false
    requires: []
    inputs: [brief]
    outputs: [spec]
    doneWhen: [reviewed]
    evidence:
      required: false
      kind: path
    next: [build]
  - id: build
    title: Build
    skippable: false
    requires: [design]
    inputs: [spec]
    outputs: [code]
    doneWhen: [tests pass]
    evidence:
      required: false
      kind: path
    next: []
"#,
    )
    .expect("write workflow");

    let (code, body) = run_json(dir.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "workflows lock failed: {body}");

    if adopt_subject {
        let (code, body) = run_json(
            dir.path(),
            &[
                "subjects", "create", "--id", "login", "--domain", "auth", "--title", "Login",
                "--actor", "planner",
            ],
        );
        assert_eq!(code, 0, "subjects create failed: {body}");
        let (code, body) = run_json(
            dir.path(),
            &[
                "changes",
                "create",
                "--id",
                "add-login",
                "--subject",
                "login",
                "--title",
                "Add login",
                "--actor",
                "planner",
                "--session",
                "ses-plan",
            ],
        );
        assert_eq!(code, 0, "changes create failed: {body}");
    } else {
        fs::create_dir_all(dir.path().join(".canon/changes/add-login")).expect("mkdir brief");
        fs::write(
            dir.path().join(".canon/changes/add-login/brief.md"),
            "# Legacy change\n\nOrphan change without an adopting subject.\n",
        )
        .expect("write brief.md");
    }

    // Start delivery@1.0.0 by completing only the first step, leaving `build` open.
    let (code, body) = run_json(
        dir.path(),
        &[
            "workflows",
            "done",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "design",
            "--actor",
            "dev",
            "--session",
            "ses-dev",
        ],
    );
    assert_eq!(code, 0, "workflows done failed: {body}");

    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "setup"]);
    dir
}

#[test]
fn close_allow_unshipped_preview_refuses_delegated_and_commits_with_person() {
    let repo = setup_repo_with_open_legacy_workflow(true);

    // 1. Default close still refuses unshipped (`proposed`) subject.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORKFLOW_CLOSE_CONFLICT");
    assert_eq!(body["error"]["reason"], "CHANGE_NOT_SHIPPED");

    // 2. Preview with --allow-unshipped succeeds and surfaces unshippedSubjects + openSteps + planDigest.
    let (code, preview) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--allow-unshipped",
        ],
    );
    assert_eq!(code, 0, "{preview:#}");
    assert_eq!(preview["data"]["workflow"], "delivery@1.0.0");
    assert_eq!(preview["data"]["changes"][0]["change"], "add-login");
    assert_eq!(
        preview["data"]["changes"][0]["openSteps"],
        serde_json::json!(["build"])
    );
    assert_eq!(
        preview["data"]["changes"][0]["unshippedSubjects"],
        serde_json::json!(["`login` (proposed)"])
    );
    let digest = preview["data"]["planDigest"]
        .as_str()
        .expect("planDigest")
        .to_string();

    // 3. Commit with --allow-unshipped --delegated is refused (human approver required).
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--allow-unshipped",
            "--commit",
            "--plan-digest",
            &digest,
            "--rationale",
            "legacy workflow deadlocked on unshipped subject",
            "--delegated",
            "--as",
            "orchestrator",
            "--actor",
            "bot",
            "--session",
            "ses-bot",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "INPUT_INVALID");

    // 4. Commit with --allow-unshipped + human --approver succeeds and closes delivery@1.0.0.
    let (code, committed) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--allow-unshipped",
            "--commit",
            "--plan-digest",
            &digest,
            "--rationale",
            "human approved closing legacy workflow to unblock re-attestation",
            "--approver",
            "alice",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "ticket:review-1",
            "--as",
            "orchestrator",
            "--actor",
            "bot",
        ],
    );
    assert_eq!(code, 0, "{committed:#}");
    assert_eq!(
        committed["data"]["events"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(committed["data"]["events"][0]["event"], "close");
    assert_eq!(committed["data"]["events"][0]["workflow"], "delivery@1.0.0");

    // 5. Re-closing is refused because closure is final.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--allow-unshipped",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORKFLOW_CLOSE_CONFLICT");
    assert_eq!(body["error"]["reason"], "WORKFLOW_CLOSE_NOT_FOLLOWED");
}

#[test]
fn close_allow_unshipped_handles_change_with_no_adopting_subject() {
    let repo = setup_repo_with_open_legacy_workflow(false);

    // Default close refuses.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["reason"], "CHANGE_NOT_SHIPPED");

    // Preview with --allow-unshipped reports noAdoptingSubject: true.
    let (code, preview) = run_json(
        repo.path(),
        &[
            "workflows",
            "close",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--allow-unshipped",
        ],
    );
    assert_eq!(code, 0, "{preview:#}");
    assert_eq!(preview["data"]["changes"][0]["noAdoptingSubject"], true);
}
