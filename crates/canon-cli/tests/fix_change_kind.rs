//! End-to-end tests for the `fix` change kind (`--change-kind fix` + `delegation.kinds: [fix]`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const STRICT_REVIEW_POLICY: &str = "\
lint:
  rules:
    review-missing: error
    open-blocker: error
    blocker-unverified: error
    evidence-missing: { level: error, options: { scope: all } }
    evidence-divergent: { level: error, options: { scope: all } }
";

const CLEAN_FIX_BRIEF: &str = "\
---
kind: fix
touches: []
---

# Fix null email panic

## Problem

Submitting an empty email address crashes the login handler instead of returning a validation error.

## Fix

Reject empty email addresses before looking up the account record. ==**Empty email input returns a validation error.**==

## Verification

Add a regression test for empty email submission and re-run the login test suite. ==**The regression test passes.**==
";

const CLEAN_CHORE_BRIEF: &str = "\
---
kind: chore
touches: []
---

# Bump HTTP client

## Intent

Bump the HTTP client dependency for a security patch.

## Category

dependency

## Invariants

- Request and response payloads remain identical. ==**No behavior changes.**==

## Checks

- The full test suite runs again at the chore commit. ==**All existing tests pass.**==

## Out of scope

None.
";

const CLEAN_FEATURE_BRIEF: &str = "\
---
touches: []
---

# Add passkey login

## Intent

Let returning visitors sign in with a passkey instead of a password.

## Desired outcome

A returning visitor signs in with a registered passkey. ==**Passkey sign-in opens a session.**==

## User flow

1. F1 The visitor clicks passkey sign-in → completes the browser challenge → lands on the dashboard. ==**Only verified assertions open a session.**==

## Step detail

### F1 Passkey challenge

The server verifies the signed challenge against the stored public key. ==**Expired challenges are rejected.**==

## Acceptance

- F1: valid passkey opens the dashboard; expired challenge shows an error and opens no session. ==**F1 covers both happy and failure paths.**==

## Questions and assumptions

None.

## Out of scope

Passkey recovery codes.
";

fn git(repo: &Path, args: &[&str]) {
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
}

fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "seed"],
    ] {
        git(repo, args);
    }
}

fn commit_all(repo: &Path, msg: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", msg]);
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

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn setup_repo(policy_body: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git_seed(r);
    ok(r, &["init"]);
    std::fs::write(
        r.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nwrite:\n  promote: auto\nspecs:\n  roots:\n    - id: demo\n      root: .canon/specs\n",
    )
    .unwrap();
    std::fs::create_dir_all(r.join(".canon/specs")).unwrap();
    policy::put(r, policy_body);
    ok(
        r,
        &[
            "subjects", "create", "--id", "auth", "--domain", "core", "--title", "Auth",
        ],
    );
    commit_all(r, "init");
    dir
}

fn write_junit(repo: &Path, rel: &str, scenario_ids: &[&str]) {
    let path = repo.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let cases: String = scenario_ids
        .iter()
        .map(|id| format!("  <testcase classname=\"suite\" name=\"{id}\" time=\"0.01\"/>\n"))
        .collect();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuite tests=\"{}\">\n{cases}</testsuite>\n",
        scenario_ids.len()
    );
    std::fs::write(path, xml).unwrap();
}

#[test]
fn fix_brief_create_check_and_reject_empty() {
    let dir = setup_repo(STRICT_REVIEW_POLICY);
    let r = dir.path();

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
            "fix-null-email",
            "--subject",
            "auth",
            "--title",
            "Fix null email panic",
            "--change-kind",
            "fix",
        ],
    );

    let brief_path = r.join(".canon/changes/fix-null-email/brief.md");
    let scaffolded = std::fs::read_to_string(&brief_path).unwrap();
    assert!(
        scaffolded.starts_with("---\nkind: fix\ntouches:\n---\n\n"),
        "{scaffolded}"
    );
    assert!(
        scaffolded.contains("## Problem\n\nFix null email panic\n"),
        "{scaffolded}"
    );
    assert!(scaffolded.contains("## Fix\n"), "{scaffolded}");
    assert!(scaffolded.contains("## Verification\n"), "{scaffolded}");
    assert!(!scaffolded.contains("## User flow"), "{scaffolded}");
    assert!(!scaffolded.contains("## Out of scope"), "{scaffolded}");

    // Empty scaffold blocks on placeholders (touches, fix, verification).
    let empty_check = run(r, &["briefs", "check", "fix-null-email", "--json"]);
    assert!(!empty_check.status.success());
    let empty_doc = json(&empty_check);
    let rules: Vec<&str> = empty_doc["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["rule"].as_str())
        .collect();
    assert!(rules.contains(&"brief.placeholder"), "{empty_doc:#}");

    // Writing "None." into Problem/Fix/Verification triggers `brief.fix-empty`.
    let none_brief = "\
---
kind: fix
touches: []
---

# Fix null email panic

## Problem

None.

## Fix

==**None.**==

## Verification

==**None.**==
";
    std::fs::write(&brief_path, none_brief).unwrap();
    let none_check = run(r, &["briefs", "check", "fix-null-email", "--json"]);
    assert!(!none_check.status.success());
    let none_doc = json(&none_check);
    let fix_empty_sections: Vec<&str> = none_doc["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["rule"] == "brief.fix-empty")
        .filter_map(|f| f["section"].as_str())
        .collect();
    assert_eq!(
        fix_empty_sections,
        vec!["problem", "fix", "verification"],
        "{none_doc:#}"
    );

    // Concise filled fix brief passes cleanly with zero blockers and no User flow.
    std::fs::write(&brief_path, CLEAN_FIX_BRIEF).unwrap();
    let clean_check = ok(r, &["briefs", "check", "fix-null-email", "--json"]);
    let clean_doc = json(&clean_check);
    assert_eq!(clean_doc["data"]["counts"]["blockers"], 0, "{clean_doc:#}");
}

#[test]
fn fix_delegation_kinds_allows_fix_and_chore_and_refuses_feature() {
    let delegated_policy = "\
lint:
  rules:
    review-missing: error
    evidence-missing: { level: error, options: { scope: all } }
delegation:
  - approver: Ana
    to: orchestrator
    acts: [brief-approve]
    requires: clean-plan-review
    kinds: [chore, fix]
";
    let dir = setup_repo(delegated_policy);
    let r = dir.path();
    let pol_out = ok(r, &["policy", "approve", "--approver", "Ana", "--json"]);
    let pol_doc = json(&pol_out);
    let has_invalid = ["data", "meta"]
        .iter()
        .flat_map(|part| pol_doc[*part]["warnings"].as_array().into_iter().flatten())
        .any(|w| w["code"] == "DELEGATION_INVALID");
    assert!(
        !has_invalid,
        "policy with kinds: [chore, fix] must be valid: {pol_doc:#}"
    );

    let create_and_review = |slug: &str, kind: &str, body: &str| {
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
                slug,
                "--subject",
                "auth",
                "--title",
                slug,
                "--change-kind",
                kind,
            ],
        );
        std::fs::write(r.join(format!(".canon/changes/{slug}/brief.md")), body).unwrap();
        ok(
            r,
            &[
                "briefs",
                "attribute",
                slug,
                "--actor",
                "planner-1",
                "--session",
                "plan-s1",
            ],
        );
        commit_all(r, slug);
        let got = ok(r, &["briefs", "get", slug, "--body", "--json"]);
        let digest = json(&got)["data"]["digest"]
            .as_str()
            .expect("brief digest")
            .to_string();
        let digest_arg = format!("{slug}={digest}");
        ok(
            r,
            &[
                "reviews",
                "brief",
                slug,
                "--actor",
                "reviewer-1",
                "--session",
                "rev-s1",
                "--round",
                "1",
                "--verdict",
                "approve",
                "--digest",
                &digest_arg,
            ],
        );
    };

    create_and_review("fix-null-email", "fix", CLEAN_FIX_BRIEF);
    create_and_review("chore-bump", "chore", CLEAN_CHORE_BRIEF);
    create_and_review("feat-passkey", "feature", CLEAN_FEATURE_BRIEF);

    // `fix` approves under `kinds: [chore, fix]`.
    ok(
        r,
        &[
            "briefs",
            "approve",
            "fix-null-email",
            "--delegated",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-s1",
            "--json",
        ],
    );

    // `chore` also approves under `kinds: [chore, fix]`.
    ok(
        r,
        &[
            "briefs",
            "approve",
            "chore-bump",
            "--delegated",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-s1",
            "--json",
        ],
    );

    // `feature` is refused with `SCOPE_KINDS`.
    let refused = run(
        r,
        &[
            "briefs",
            "approve",
            "feat-passkey",
            "--delegated",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-s1",
            "--json",
        ],
    );
    assert!(!refused.status.success(), "{}", text(&refused));
    let doc = json(&refused);
    assert_eq!(doc["error"]["code"], "DELEGATION_REQUIRED", "{doc:#}");
    assert_eq!(doc["error"]["reason"], "SCOPE_KINDS", "{doc:#}");
}

#[test]
fn fix_only_delegation_accepts_fix_and_refuses_chore() {
    let delegated_policy = "\
lint:
  rules:
    review-missing: error
delegation:
  - approver: Ana
    to: orchestrator
    acts: [brief-approve]
    requires: approver-reading
    kinds: [fix]
";
    let dir = setup_repo(delegated_policy);
    let r = dir.path();
    ok(r, &["policy", "approve", "--approver", "Ana"]);

    for (slug, kind, body) in [
        ("fix-one", "fix", CLEAN_FIX_BRIEF),
        ("chore-one", "chore", CLEAN_CHORE_BRIEF),
    ] {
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
                slug,
                "--subject",
                "auth",
                "--title",
                slug,
                "--change-kind",
                kind,
            ],
        );
        std::fs::write(r.join(format!(".canon/changes/{slug}/brief.md")), body).unwrap();
        ok(
            r,
            &[
                "briefs",
                "attribute",
                slug,
                "--actor",
                "planner-1",
                "--session",
                "plan-s1",
            ],
        );
    }
    commit_all(r, "briefs");

    ok(
        r,
        &[
            "briefs",
            "approve",
            "fix-one",
            "--delegated",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-s1",
            "--note",
            "Looks good.",
        ],
    );

    let refused = run(
        r,
        &[
            "briefs",
            "approve",
            "chore-one",
            "--delegated",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-s1",
            "--note",
            "Looks good.",
            "--json",
        ],
    );
    assert!(!refused.status.success());
    let doc = json(&refused);
    assert_eq!(doc["error"]["reason"], "SCOPE_KINDS", "{doc:#}");
}

#[test]
fn fix_end_to_end_gate_and_ship_lifecycle_with_change_review() {
    let dir = setup_repo(STRICT_REVIEW_POLICY);
    let r = dir.path();

    // Seed an existing baseline scenario on `auth`, evidenced and reviewed before the fix.
    let spec_rel = ".canon/specs/kind=feature/area=auth/auth.feature";
    let spec_path = r.join(spec_rel);
    std::fs::create_dir_all(spec_path.parent().unwrap()).unwrap();
    std::fs::write(
        &spec_path,
        "Feature: Auth\n  # canon: {\"schema\":1,\"at\":\"2026-01-01T00:00:00Z\",\"actor\":{\"agent_id\":\"planner-1\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-01-01T00:00:00Z\",\"actor\":{\"agent_id\":\"planner-1\"}}\n  @subject:auth @case:happy\n  @auth.login.01\n  Scenario: Valid login\n    Given a valid account\n    When the user signs in\n    Then a session is created\n",
    )
    .unwrap();
    ok(r, &["inventory", "sync"]);
    for status in ["specced", "building"] {
        ok(r, &["subjects", "move", "auth", "--to", status]);
    }
    std::fs::write(r.join("login.rs"), "pub fn login() -> bool { true }\n").unwrap();
    commit_all(r, "baseline code");
    write_junit(r, "reports/junit.xml", &["auth.login.01"]);
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--report",
            "junit:reports/junit.xml",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "impl-s1",
        ],
    );
    ok(
        r,
        &[
            "reviews",
            "scenario",
            "auth.login.01",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
            "--role",
            "reviewer",
            "--original-spec-ref",
            spec_rel,
        ],
    );
    ok(r, &["subjects", "move", "auth", "--to", "verifying"]);

    // Adopt a `fix` change on `auth`.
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
            "fix-null-email",
            "--subject",
            "auth",
            "--title",
            "Fix null email panic",
            "--change-kind",
            "fix",
        ],
    );
    std::fs::write(
        r.join(".canon/changes/fix-null-email/brief.md"),
        CLEAN_FIX_BRIEF,
    )
    .unwrap();
    commit_all(r, "fix brief");

    // Cannot ship while the fix brief is unapproved.
    let unapproved_ship = run(
        r,
        &["subjects", "move", "auth", "--to", "shipped", "--json"],
    );
    assert!(
        !unapproved_ship.status.success(),
        "{}",
        text(&unapproved_ship)
    );

    // Approve the fix brief.
    ok(
        r,
        &[
            "briefs",
            "approve",
            "fix-null-email",
            "--approver",
            "Ana",
            "--note",
            "Approved fix.",
        ],
    );

    // Modify code to implement the fix.
    std::fs::write(
        r.join("login.rs"),
        "pub fn login(email: &str) -> bool { !email.is_empty() }\n",
    )
    .unwrap();
    commit_all(r, "apply fix");

    // Shipping fails before fresh evidence and independent review.
    let before_evidence = run(
        r,
        &["subjects", "move", "auth", "--to", "shipped", "--json"],
    );
    assert!(
        !before_evidence.status.success(),
        "{}",
        text(&before_evidence)
    );

    // Record fresh evidence after the fix approval.
    write_junit(r, "reports/junit.xml", &["auth.login.01"]);
    ok(
        r,
        &[
            "evidence",
            "add-all",
            "--report",
            "junit:reports/junit.xml",
            "--role",
            "implementer",
            "--actor",
            "impl-2",
            "--session",
            "impl-s2",
        ],
    );

    // Shipping still fails until an independent review covers the fix.
    let before_review = run(
        r,
        &["subjects", "move", "auth", "--to", "shipped", "--json"],
    );
    assert!(!before_review.status.success(), "{}", text(&before_review));
    let before_review_text = text(&before_review);
    assert!(
        before_review_text.contains("fix change `fix-null-email`"),
        "{before_review_text}"
    );

    // Record an independent change-level review for the `fix` change.
    ok(
        r,
        &[
            "reviews",
            "change",
            "fix-null-email",
            "--actor",
            "rev-2",
            "--session",
            "rev-s2",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/changes/fix-null-email/brief.md",
        ],
    );

    // Ship succeeds with zero F1/F2 user-flow demand, and `canon gate check` is clean.
    ok(r, &["subjects", "move", "auth", "--to", "shipped"]);
    let gate = ok(r, &["gate", "check", "--json"]);
    let gate_doc = json(&gate);
    assert_eq!(gate_doc["data"]["clean"], true, "{gate_doc:#}");
}

#[test]
fn fix_end_to_end_ship_with_regression_scenario_review() {
    let dir = setup_repo(STRICT_REVIEW_POLICY);
    let r = dir.path();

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
            "fix-null-email",
            "--subject",
            "auth",
            "--title",
            "Fix null email panic",
            "--change-kind",
            "fix",
        ],
    );
    std::fs::write(
        r.join(".canon/changes/fix-null-email/brief.md"),
        CLEAN_FIX_BRIEF,
    )
    .unwrap();
    commit_all(r, "fix brief");

    ok(
        r,
        &[
            "briefs",
            "approve",
            "fix-null-email",
            "--approver",
            "Ana",
            "--note",
            "Approved fix.",
        ],
    );

    // Add a regression scenario (no `@flow:` tag required for `fix`) and code fix.
    let spec_rel = ".canon/specs/kind=feature/area=auth/auth.feature";
    let spec_path = r.join(spec_rel);
    std::fs::create_dir_all(spec_path.parent().unwrap()).unwrap();
    std::fs::write(
        &spec_path,
        "Feature: Auth\n  # canon: {\"schema\":1,\"at\":\"2026-01-01T00:00:00Z\",\"actor\":{\"agent_id\":\"planner-1\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-01-01T00:00:00Z\",\"actor\":{\"agent_id\":\"planner-1\"}}\n  @subject:auth @case:failure\n  @auth.login.01\n  Scenario: Empty email rejected\n    Given an empty email\n    When the user submits login\n    Then a validation error is returned\n",
    )
    .unwrap();
    std::fs::write(
        r.join("login.rs"),
        "pub fn login(email: &str) -> bool { !email.is_empty() }\n",
    )
    .unwrap();
    commit_all(r, "regression test and fix");

    ok(r, &["inventory", "sync"]);
    for status in ["specced", "building"] {
        ok(r, &["subjects", "move", "auth", "--to", status]);
    }
    write_junit(r, "reports/junit.xml", &["auth.login.01"]);
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--report",
            "junit:reports/junit.xml",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "impl-s1",
        ],
    );
    ok(
        r,
        &[
            "reviews",
            "scenario",
            "auth.login.01",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
            "--role",
            "reviewer",
            "--original-spec-ref",
            spec_rel,
        ],
    );
    ok(r, &["subjects", "move", "auth", "--to", "verifying"]);

    // Per-scenario review recorded after fix approval satisfies the fix review requirement directly.
    ok(r, &["subjects", "move", "auth", "--to", "shipped"]);
    let gate = ok(r, &["gate", "check", "--json"]);
    let gate_doc = json(&gate);
    assert_eq!(gate_doc["data"]["clean"], true, "{gate_doc:#}");
}
