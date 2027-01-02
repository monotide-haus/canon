//! Tests for `canon gate check --pull-request` auto-diff resolution and fail-closed behavior on unevaluated
//! `workflows.triggers`.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const DELIVERY_WORKFLOW: &str = "\
schema: workflow/1
id: delivery
version: 1.0.0
title: Delivery
steps:
  - id: review
    title: Review
    requires: []
    evidence:
      required: false
      kind: command
    next: []
";

const TRIGGERS_SECTION: &str = "\
workflows:
  root: .canon/workflows
  triggers:
    - id: screens
      paths: [\"apps/**\"]
      require_workflows: [\"delivery@1.0.0\"]
";

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_ACTOR")
        .output()
        .expect("spawn canon binary")
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    })
}

fn setup_repo(branch: &str, with_triggers: bool) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", branch]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    ok(r, &["init"]);
    let mut cfg = String::from(
        "storage:\n  mode: local\n  attachments: git\nwrite:\n  promote: auto\nspecs:\n  roots:\n    - id: demo\n      root: .canon/specs\n",
    );
    if with_triggers {
        cfg.push_str(TRIGGERS_SECTION);
        std::fs::create_dir_all(r.join(".canon/workflows/delivery")).unwrap();
        std::fs::write(
            r.join(".canon/workflows/delivery/1.0.0.yaml"),
            DELIVERY_WORKFLOW,
        )
        .unwrap();
    }
    std::fs::write(r.join("canon.yaml"), cfg).unwrap();
    std::fs::create_dir_all(r.join(".canon/specs")).unwrap();
    if with_triggers {
        ok(r, &["workflows", "lock"]);
    }
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "base"]);
    let base = git(r, &["rev-parse", "HEAD"]);
    (dir, base)
}

fn commit_file(repo: &Path, rel: &str, body: &str, msg: &str) -> String {
    let path = repo.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, body).unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", msg]);
    git(repo, &["rev-parse", "HEAD"])
}

#[test]
fn gate_pr_autodiff_resolves_feature_branch_and_evaluates_triggers() {
    let (dir, _base) = setup_repo("main", true);
    let r = dir.path();

    // Branch 1: modifies a triggered file (`apps/cart.ts`).
    git(r, &["checkout", "-qb", "feat/ui"]);
    let ui_head = commit_file(r, "apps/cart.ts", "export const cart = 1;\n", "add cart");

    // Unlinked PR without `--diff` auto-resolves `main..ui_head` and fails on the `screens` trigger.
    let unlinked = run(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "7",
            "--rev",
            &ui_head,
            "--json",
        ],
    );
    assert_eq!(unlinked.status.code(), Some(1));
    let doc = json(&unlinked);
    assert_eq!(doc["data"]["verdict"], "fail", "{doc:#}");
    assert_eq!(doc["data"]["clean"], false, "{doc:#}");
    let violations = doc["data"]["violations"].as_array().unwrap();
    assert!(
        violations
            .iter()
            .any(|v| v["subject"] == "workflow trigger:screens"
                && v["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("apps/cart.ts"))),
        "{doc:#}"
    );

    // Linked PR on the same branch touching `apps/cart.ts` without running `delivery@1.0.0` also fails (never silent pass).
    ok(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "core", "--title", "Shop",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "planner-1",
            "--session",
            "plan-s1",
            "--id",
            "ui-change",
            "--subject",
            "shop",
            "--title",
            "Update cart screen",
            "--change-kind",
            "fix",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "link",
            "ui-change",
            "--url",
            "https://github.com/acme/shop/pull/9",
            "--actor",
            "impl-1",
            "--session",
            "impl-s1",
        ],
    );
    let linked_head = commit_file(r, "apps/cart.ts", "export const cart = 2;\n", "edit cart");
    let linked = run(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "acme/shop#9",
            "--rev",
            &linked_head,
            "--json",
        ],
    );
    assert_eq!(linked.status.code(), Some(1));
    let linked_doc = json(&linked);
    assert_eq!(linked_doc["data"]["verdict"], "fail", "{linked_doc:#}");
    assert!(
        linked_doc["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["message"]
                .as_str()
                .is_some_and(|m| m.contains("delivery@1.0.0") || m.contains("screens"))),
        "{linked_doc:#}"
    );

    // Branch 2: modifies only an untriggered file (`notes.txt`).
    git(r, &["checkout", "-q", "main"]);
    git(r, &["checkout", "-qb", "feat/docs"]);
    let docs_head = commit_file(r, "notes.txt", "hello\n", "add notes");
    let quiet = ok(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "8",
            "--rev",
            &docs_head,
            "--json",
        ],
    );
    let quiet_doc = json(&quiet);
    assert_eq!(quiet_doc["data"]["verdict"], "none", "{quiet_doc:#}");
    assert_eq!(quiet_doc["data"]["clean"], true, "{quiet_doc:#}");
}

#[test]
fn gate_pr_autodiff_fails_closed_when_diff_range_cannot_be_resolved() {
    // Case 1: head is on `main` itself (merge-base == head), so PR diff cannot be inferred.
    let (dir, main_sha) = setup_repo("main", true);
    let r = dir.path();
    let out = run(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "7",
            "--rev",
            &main_sha,
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    let doc = json(&out);
    assert_eq!(doc["error"]["code"], "UNVERIFIABLE", "{doc:#}");
    assert_eq!(doc["data"]["verdict"], "unverifiable", "{doc:#}");
    assert_eq!(doc["data"]["clean"], false, "{doc:#}");
    assert!(
        doc["data"]["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .any(
                |reason| reason.contains("file-based workflow triggers were not evaluated")
                    && reason.contains("--diff")
            ),
        "{doc:#}"
    );

    // Case 2: repo has no default branch ref (`origin/HEAD`, `main`, `master`) and has a linked change.
    let (dir2, _base2) = setup_repo("trunk", true);
    let r2 = dir2.path();
    ok(
        r2,
        &[
            "subjects", "create", "--id", "shop", "--domain", "core", "--title", "Shop",
        ],
    );
    ok(
        r2,
        &[
            "changes",
            "create",
            "--actor",
            "planner-1",
            "--session",
            "plan-s1",
            "--id",
            "fix-cart",
            "--subject",
            "shop",
            "--title",
            "Fix cart",
            "--change-kind",
            "fix",
        ],
    );
    ok(
        r2,
        &[
            "changes",
            "link",
            "fix-cart",
            "--url",
            "https://github.com/acme/shop/pull/11",
            "--actor",
            "impl-1",
            "--session",
            "impl-s1",
        ],
    );
    let head2 = commit_file(r2, "apps/cart.ts", "export const cart = 3;\n", "change");
    let out2 = run(
        r2,
        &[
            "gate",
            "check",
            "--pull-request",
            "acme/shop#11",
            "--rev",
            &head2,
            "--json",
        ],
    );
    assert_eq!(out2.status.code(), Some(1));
    let doc2 = json(&out2);
    assert_eq!(doc2["error"]["code"], "UNVERIFIABLE", "{doc2:#}");
    assert_eq!(doc2["data"]["verdict"], "unverifiable", "{doc2:#}");
    assert_eq!(doc2["data"]["clean"], false, "{doc2:#}");
    assert!(
        doc2["data"]["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .any(|reason| reason.contains("file-based workflow triggers were not evaluated")),
        "{doc2:#}"
    );
}

#[test]
fn gate_pr_autodiff_without_triggers_preserves_existing_behavior() {
    let (dir, main_sha) = setup_repo("main", false);
    let r = dir.path();

    // Unlinked PR without `--diff` and without `workflows.triggers` stays `none` (exit 0).
    let unlinked = ok(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "7",
            "--rev",
            &main_sha,
            "--json",
        ],
    );
    let unlinked_doc = json(&unlinked);
    assert_eq!(unlinked_doc["data"]["verdict"], "none", "{unlinked_doc:#}");
    assert_eq!(unlinked_doc["data"]["clean"], true, "{unlinked_doc:#}");

    // Linked clean PR without `--diff` and without `workflows.triggers` stays `pass` (exit 0).
    ok(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "core", "--title", "Shop",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "planner-1",
            "--session",
            "plan-s1",
            "--id",
            "fix-cart",
            "--subject",
            "shop",
            "--title",
            "Fix cart",
            "--change-kind",
            "fix",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "link",
            "fix-cart",
            "--url",
            "https://github.com/acme/shop/pull/12",
            "--actor",
            "impl-1",
            "--session",
            "impl-s1",
        ],
    );
    let head = commit_file(r, "README.md", "updated\n", "update readme");
    let linked = ok(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "acme/shop#12",
            "--rev",
            &head,
            "--json",
        ],
    );
    let linked_doc = json(&linked);
    assert_eq!(linked_doc["data"]["verdict"], "pass", "{linked_doc:#}");
    assert_eq!(linked_doc["data"]["clean"], true, "{linked_doc:#}");
}

#[test]
fn gate_pr_autodiff_fails_closed_on_malformed_canon_yaml_for_unlinked_pr() {
    let (dir, _base) = setup_repo("main", false);
    let r = dir.path();

    // Corrupt `canon.yaml` with invalid YAML and commit on a feature branch.
    git(r, &["checkout", "-qb", "feat/broken-config"]);
    let head = commit_file(
        r,
        "canon.yaml",
        "workflows:\n  triggers: [\n",
        "break canon.yaml",
    );

    // Unlinked PR without `--diff` must fail closed instead of falling back to `verdict: "none"`.
    let out = run(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "77",
            "--rev",
            &head,
            "--json",
        ],
    );
    assert_ne!(
        out.status.code(),
        Some(0),
        "malformed canon.yaml must not exit 0: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let doc = json(&out);
    assert_eq!(doc["ok"], false, "{doc:#}");
    assert!(
        doc["error"]["code"].is_string(),
        "expected structured error code: {doc:#}"
    );
    assert_ne!(doc["data"]["verdict"], "none", "{doc:#}");
}

/// A feature with no scenario yet fails the check of the pull request whose files hold it, and of no other.
#[test]
fn a_feature_with_no_scenario_fails_the_pull_request_that_holds_it_alone() {
    let (dir, _base) = setup_repo("main", false);
    let r = dir.path();
    ok(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "core", "--title", "Shop",
        ],
    );
    for (change, number) in [("add-later", "9"), ("fix-cart", "11")] {
        ok(
            r,
            &[
                "changes",
                "create",
                "--actor",
                "planner-1",
                "--session",
                "plan-s1",
                "--id",
                change,
                "--subject",
                "shop",
                "--title",
                change,
                "--change-kind",
                "fix",
            ],
        );
        ok(
            r,
            &[
                "changes",
                "link",
                change,
                "--url",
                &format!("https://github.com/acme/shop/pull/{number}"),
                "--actor",
                "impl-1",
                "--session",
                "impl-s1",
            ],
        );
    }
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "changes"]);
    let check = |pull: &str, head: &str| {
        run(
            r,
            &[
                "gate",
                "check",
                "--pull-request",
                pull,
                "--rev",
                head,
                "--json",
            ],
        )
    };
    let stub = ".canon/specs/kind=feature/area=cart/later.feature";

    git(r, &["checkout", "-qb", "feat/later"]);
    ok(
        r,
        &[
            "features",
            "create",
            "--id",
            "cart.later",
            "--title",
            "Later",
        ],
    );
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "stub"]);
    let head = git(r, &["rev-parse", "HEAD"]);
    let holding = check("acme/shop#9", &head);
    assert_eq!(holding.status.code(), Some(1));
    let doc = json(&holding);
    assert_eq!(doc["data"]["verdict"], "fail", "{doc:#}");
    assert!(
        doc["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["message"].as_str().is_some_and(|m| m.contains(stub))),
        "{doc:#}"
    );

    // once it is on the default branch, another pull request passes and is told of it
    git(r, &["checkout", "-q", "main"]);
    git(r, &["merge", "-q", "--ff-only", "feat/later"]);
    git(r, &["checkout", "-qb", "fix/cart"]);
    let other = commit_file(r, "notes.txt", "hello\n", "notes");
    let quiet = ok(
        r,
        &[
            "gate",
            "check",
            "--pull-request",
            "acme/shop#11",
            "--rev",
            &other,
            "--json",
        ],
    );
    let doc = json(&quiet);
    assert_eq!(doc["data"]["verdict"], "pass", "{doc:#}");
    assert!(
        doc["data"]["advisories"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "feature_without_scenario" && a["items"][0] == stub),
        "{doc:#}"
    );
}
