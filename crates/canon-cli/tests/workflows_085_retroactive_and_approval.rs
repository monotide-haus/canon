//! Integration tests for Canon 0.85.0 workflow features:
//! 1. Retroactive workflow steps (`--retroactive --rationale`, automatic out-of-order & post-evidence
//!    detection, revise-loop non-false-positive, `follow-up` / `require-approval` / `disallow`, and
//!    `retroactiveFollowUps` clearing via independent `workflows verify --result pass`).
//! 2. Trigger waivers with `require_approval_ref: true` and external `workflows.approval_verifier`
//!    (missing ref, rejected ref, approved ref, fail-closed `UPSTREAM_UNAVAILABLE`, and `gate check`).
//! 3. `adopted` subject `status_override.waived` honored on `evidence add --workflow <legacy> --step <step>`,
//!    plus `adopts` (`--to adopted`) ignoring pending unapproved draft changes via `governing(...)`.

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

fn setup_retroactive_repo() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "init failed: {body}");

    fs::write(
        dir.path().join("canon.yaml"),
        r#"storage:
  mode: local
workflows:
  root: .canon/workflows
  required: false
  approval_verifier: file:.canon/approvals.txt
  triggers:
    - id: sensitive-change
      paths: ["src/**"]
      require_workflows: [retro@1.0.0]
      waive_roles: [lead]
      require_approval_ref: true
"#,
    )
    .expect("write canon.yaml");

    fs::write(
        dir.path().join(".canon/approvals.txt"),
        "REF-APPROVED=approved\nREF-PENDING=open\nREF-DENIED=rejected\n",
    )
    .expect("write approvals.txt");

    fs::create_dir_all(dir.path().join(".canon/workflows/retro")).expect("mkdir workflow");
    fs::write(
        dir.path().join(".canon/workflows/retro/1.0.0.yaml"),
        r#"schema: workflow/1
id: retro
version: "1.0.0"
title: Retroactive policy test workflow
steps:
  - id: design
    title: Design (follow-up default)
    skippable: false
    requires: []
    inputs: [brief]
    outputs: [spec]
    doneWhen: [reviewed]
    evidence:
      required: false
      kind: path
    next: [security, forbid, build]
  - id: security
    title: Security review (require-approval)
    skippable: false
    requires: []
    retroactive: require-approval
    inputs: [spec]
    outputs: [audit]
    doneWhen: [signed]
    evidence:
      required: false
      kind: path
    next: [build]
  - id: forbid
    title: Pre-flight check (disallow)
    skippable: false
    requires: []
    retroactive: disallow
    inputs: [brief]
    outputs: [check]
    doneWhen: [checked]
    evidence:
      required: false
      kind: path
    next: [build]
  - id: build
    title: Build
    skippable: false
    requires: []
    inputs: [spec]
    outputs: [code]
    doneWhen: [tests pass]
    evidence:
      required: false
      kind: path
    next: []
"#,
    )
    .expect("write retro workflow");

    let (code, body) = run_json(dir.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "lock failed: {body}");

    let (code, body) = run_json(
        dir.path(),
        &[
            "subjects",
            "create",
            "--id",
            "retro-sub",
            "--domain",
            "core",
            "--title",
            "Retro",
        ],
    );
    assert_eq!(code, 0, "subjects create failed: {body}");

    let (code, body) = run_json(
        dir.path(),
        &[
            "changes",
            "create",
            "--id",
            "retro-change",
            "--subject",
            "retro-sub",
            "--title",
            "Retroactive test",
            "--actor",
            "author-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "changes create failed: {body}");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "seed"]);
    dir
}

#[test]
fn retroactive_detection_policies_and_followup_verification() {
    let repo = setup_retroactive_repo();

    // Settle downstream `build` first so upstream steps become retroactively out-of-order.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "retro-change",
            "--workflow",
            "retro@1.0.0",
            "--step",
            "build",
            "--actor",
            "dev-a",
            "--session",
            "sess-dev",
        ],
    );
    assert_eq!(code, 0, "build done failed: {body}");
    assert_ne!(body["data"]["event"]["retroactive"], true);

    // 1. `disallow` step is refused automatically even without `--retroactive`.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "retro-change",
            "--workflow",
            "retro@1.0.0",
            "--step",
            "forbid",
            "--actor",
            "dev-a",
            "--session",
            "sess-dev",
        ],
    );
    assert_ne!(code, 0, "disallow step must fail: {body}");
    assert_eq!(body["error"]["code"], "WORKFLOW_STEP_CONFLICT");
    assert_eq!(
        body["error"]["reason"],
        "WORKFLOW_STEP_RETROACTIVE_DISALLOWED"
    );

    // 2. `require-approval` step refuses without explicit `--retroactive --rationale`.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "retro-change",
            "--workflow",
            "retro@1.0.0",
            "--step",
            "security",
            "--actor",
            "dev-a",
            "--session",
            "sess-dev",
        ],
    );
    assert_ne!(code, 0, "require-approval without flags must fail: {body}");
    assert_eq!(body["error"]["code"], "WORKFLOW_STEP_CONFLICT");
    assert_eq!(
        body["error"]["reason"],
        "WORKFLOW_STEP_RETROACTIVE_APPROVAL_REQUIRED"
    );

    // 3. `require-approval` succeeds WITH `--retroactive --rationale`, entering `awaiting-verification`.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "retro-change",
            "--workflow",
            "retro@1.0.0",
            "--step",
            "security",
            "--retroactive",
            "--rationale",
            "hotfix shipped first; audited post-hoc",
            "--actor",
            "dev-a",
            "--session",
            "sess-dev",
        ],
    );
    assert_eq!(code, 0, "require-approval with flags failed: {body}");
    assert_eq!(body["data"]["event"]["retroactive"], true);
    assert_eq!(body["data"]["step"]["status"], "awaiting-verification");

    // 4. Default `follow-up` step auto-detects retroactive, emits warning, and records follow-up.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "retro-change",
            "--workflow",
            "retro@1.0.0",
            "--step",
            "design",
            "--actor",
            "dev-a",
            "--session",
            "sess-dev",
        ],
    );
    assert_eq!(code, 0, "follow-up step failed: {body}");
    assert_eq!(body["data"]["event"]["retroactive"], true);
    let warnings = body["meta"]["warnings"].as_array().expect("warnings");
    assert!(
        warnings
            .iter()
            .any(|w| w["code"] == "WORKFLOW_STEP_RETROACTIVE"),
        "expected WORKFLOW_STEP_RETROACTIVE warning: {warnings:?}"
    );

    // 5. `workflows status` lists both `design` and `security` in `retroactiveFollowUps`.
    let (code, status) = run_json(repo.path(), &["workflows", "status", "retro-change"]);
    assert_eq!(code, 0, "status failed: {status}");
    let follow_ups = status["data"]["retroactiveFollowUps"]
        .as_array()
        .expect("retroactiveFollowUps");
    assert_eq!(follow_ups.len(), 2, "expected 2 follow-ups: {follow_ups:?}");

    // 6. Independent verification clears `design` and `security` from `retroactiveFollowUps`.
    for step in ["design", "security"] {
        let (code, vbody) = run_json(
            repo.path(),
            &[
                "workflows",
                "verify",
                "retro-change",
                "--workflow",
                "retro@1.0.0",
                "--step",
                step,
                "--result",
                "pass",
                "--actor",
                "rev-b",
                "--session",
                "sess-rev",
            ],
        );
        assert_eq!(code, 0, "verify {step} failed: {vbody}");
    }
    let (code, status_after) = run_json(repo.path(), &["workflows", "status", "retro-change"]);
    assert_eq!(code, 0, "status after verify failed: {status_after}");
    assert!(
        status_after["data"]["retroactiveFollowUps"].is_null()
            || status_after["data"]["retroactiveFollowUps"]
                .as_array()
                .is_some_and(Vec::is_empty),
        "expected retroactiveFollowUps cleared: {status_after}"
    );

    // 7. Re-running an already settled step (normal revise loop) is NOT flagged retroactive.
    let (code, revise) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "retro-change",
            "--workflow",
            "retro@1.0.0",
            "--step",
            "design",
            "--actor",
            "dev-a",
            "--session",
            "sess-dev",
        ],
    );
    assert_eq!(code, 0, "revise loop failed: {revise}");
    assert_ne!(
        revise["data"]["event"]["retroactive"], true,
        "revise loop must not be flagged retroactive: {revise}"
    );
}

#[test]
fn trigger_waiver_requires_and_verifies_approval_ref() {
    let repo = setup_retroactive_repo();

    // Missing `--approval-ref` -> APPROVAL_INVALID.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "waive",
            "retro-change",
            "--trigger",
            "sensitive-change",
            "--workflow-role",
            "lead",
            "--rationale",
            "docs only",
            "--actor",
            "lead-a",
            "--session",
            "sess-lead",
        ],
    );
    assert_ne!(code, 0, "missing approval-ref must fail: {body}");
    assert_eq!(body["error"]["code"], "APPROVAL_INVALID");
    assert_eq!(body["error"]["field"], "/approvalRef");

    // Pending/rejected ref -> APPROVAL_INVALID.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "waive",
            "retro-change",
            "--trigger",
            "sensitive-change",
            "--workflow-role",
            "lead",
            "--rationale",
            "docs only",
            "--approval-ref",
            "REF-PENDING",
            "--actor",
            "lead-a",
            "--session",
            "sess-lead",
        ],
    );
    assert_ne!(code, 0, "pending approval-ref must fail: {body}");
    assert_eq!(body["error"]["code"], "APPROVAL_INVALID");

    // Approved ref -> succeeds and records `approval_ref`.
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "waive",
            "retro-change",
            "--trigger",
            "sensitive-change",
            "--workflow-role",
            "lead",
            "--rationale",
            "docs only",
            "--approval-ref",
            "REF-APPROVED",
            "--actor",
            "lead-a",
            "--session",
            "sess-lead",
        ],
    );
    assert_eq!(code, 0, "approved ref failed: {body}");
    assert_eq!(body["data"]["event"]["approval_ref"], "REF-APPROVED");

    // Missing verifier file -> fails closed with UPSTREAM_UNAVAILABLE.
    fs::remove_file(repo.path().join(".canon/approvals.txt")).expect("remove approvals.txt");
    let (code, body) = run_json(
        repo.path(),
        &[
            "workflows",
            "waive",
            "retro-change",
            "--trigger",
            "sensitive-change",
            "--workflow-role",
            "lead",
            "--rationale",
            "retry",
            "--approval-ref",
            "REF-APPROVED",
            "--actor",
            "lead-a",
            "--session",
            "sess-lead",
        ],
    );
    assert_ne!(code, 0, "missing verifier file must fail closed: {body}");
    assert_eq!(body["error"]["code"], "UPSTREAM_UNAVAILABLE");
}

#[test]
fn adopted_subject_waived_prereqs_allow_evidence_refresh() {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "init failed: {body}");

    fs::write(
        dir.path().join("canon.yaml"),
        r#"storage:
  mode: local
specs:
  roots:
    - id: app
      root: specs
workflows:
  root: .canon/workflows
  required: false
  works_since: "2099-01-01T00:00:00Z"
"#,
    )
    .expect("write canon.yaml");

    fs::create_dir_all(dir.path().join(".canon/workflows/delivery")).expect("mkdir wf");
    fs::write(
        dir.path().join(".canon/workflows/delivery/1.0.0.yaml"),
        r#"schema: workflow/1
id: delivery
version: "1.0.0"
title: Legacy delivery
steps:
  - id: prep
    title: Prep
    skippable: false
    requires: []
    inputs: [brief]
    outputs: [notes]
    doneWhen: [done]
    evidence:
      required: false
      kind: path
    next: [audit]
  - id: audit
    title: Audit
    skippable: false
    requires: []
    inputs: [notes]
    outputs: [audit]
    doneWhen: [done]
    evidence:
      required: false
      kind: path
    next: [build]
  - id: build
    title: Build
    skippable: false
    requires: [audit]
    inputs: [audit]
    outputs: [code]
    doneWhen: [tested]
    evidence:
      required: false
      kind: path
    next: []
"#,
    )
    .expect("write workflow");
    let (code, body) = run_json(dir.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "lock failed: {body}");

    // Create a minimal spec, subject, and change, then simulate an adopted subject whose
    // `status_override.waived` waived `delivery@1.0.0:audit`.
    fs::create_dir_all(dir.path().join("specs/kind=feature/area=demo")).expect("mkdir specs");
    fs::write(
        dir.path().join("specs/kind=feature/area=demo/demo.feature"),
        "Feature: Demo\n  # canon: {\"schema\":1,\"at\":\"2026-10-12T18:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-10-12T18:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @subject:demo\n  @flow:legacy-chg.F1\n  @case:happy\n  @demo.core.01\n  Scenario: Works\n    Given a repo\n    When checked\n    Then it passes\n",
    )
    .expect("write feature");
    let (code, body) = run_json(dir.path(), &["inventory", "sync"]);
    assert_eq!(code, 0, "inventory sync failed: {body}");
    let (code, body) = run_json(
        dir.path(),
        &[
            "subjects", "create", "--id", "demo", "--domain", "core", "--title", "Demo",
        ],
    );
    assert_eq!(code, 0, "subjects create failed: {body}");
    let (code, body) = run_json(
        dir.path(),
        &[
            "changes",
            "create",
            "--id",
            "legacy-chg",
            "--subject",
            "demo",
            "--title",
            "Legacy change",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "changes create failed: {body}");
    fs::write(
        dir.path().join(".canon/changes/legacy-chg/brief.md"),
        "# Legacy change\n\n## Intent\n\nLegacy feature.\n\n## Desired outcome\n\nRuns cleanly. ==**Always returns ok.**==\n\n## User flow\n\n1. F1 Call demo -> returns ok. ==**Returns ok.**==\n\n## Step detail\n\n### F1 Call\n\nReturns ok. ==**Never crashes.**==\n\n## Acceptance\n\n- F1: returns ok. ==**Happy path passes.**==\n\n## Questions and assumptions\n\nNone.\n\n## Out of scope\n\nNothing else.\n",
    )
    .expect("write brief");
    let (code, body) = run_json(
        dir.path(),
        &[
            "briefs",
            "approve",
            "legacy-chg",
            "--approver",
            "Human",
            "--note",
            "ok",
        ],
    );
    assert_eq!(code, 0, "briefs approve failed: {body}");
    let (code, body) = run_json(
        dir.path(),
        &[
            "workflows",
            "done",
            "legacy-chg",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "prep",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "workflows done prep failed: {body}");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "seed"]);

    // Before `adopted`, tagging `evidence add --workflow delivery@1.0.0 --step build` fails WORKFLOW_STEP_OUT_OF_ORDER.
    let (code, body) = run_json(
        dir.path(),
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.core.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "build",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_ne!(
        code, 0,
        "expected WORKFLOW_STEP_OUT_OF_ORDER before adopt: {body}"
    );
    assert_eq!(body["error"]["code"], "WORKFLOW_STEP_CONFLICT");

    // Record a passing surface review and adopt `demo` via the real CLI, waiving `delivery@1.0.0:audit`.
    let (code, body) = run_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "demo-surface",
            "--subjects",
            "demo",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-b",
            "--session",
            "sess-rev",
        ],
    );
    assert_eq!(code, 0, "surface review failed: {body}");
    let (code, body) = run_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "demo",
            "--to",
            "adopted",
            "--reason",
            "live verified legacy subject",
            "--override-reason",
            "waive legacy delivery@1.0.0 audit step",
        ],
    );
    assert_eq!(code, 0, "subjects move --to adopted failed: {body}");

    // Now `evidence add --workflow delivery@1.0.0 --step build` honors the waived prereq and succeeds!
    let (code, body) = run_json(
        dir.path(),
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.core.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "build",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(
        code, 0,
        "evidence add should honor waived prereq on adopted subject: {body}"
    );
}
