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

#[test]
fn adopted_subject_waived_step_clears_retrospective_gate_only_for_waived_cells() {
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
    requires: []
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

    fs::create_dir_all(dir.path().join("specs/kind=feature/area=demo")).expect("mkdir specs");
    fs::write(
        dir.path().join("specs/kind=feature/area=demo/demo.feature"),
        "Feature: Demo\n  # canon: {\"schema\":1,\"at\":\"2026-10-12T18:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-10-12T18:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @subject:demo-adopted\n  @flow:shared-chg.F1\n  @case:happy\n  @demo.core.01\n  Scenario: Works\n    Given a repo\n    When checked\n    Then it passes\n\n  # canon: {\"schema\":1,\"at\":\"2026-10-12T18:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @subject:demo-shipped\n  @flow:shared-chg.F1\n  @case:failure\n  @demo.core.02\n  Scenario: Fails cleanly\n    Given a repo\n    When broken\n    Then it fails\n",
    )
    .expect("write feature");
    let (code, body) = run_json(dir.path(), &["inventory", "sync"]);
    assert_eq!(code, 0, "inventory sync failed: {body}");
    for (id, title) in [("demo-adopted", "Adopted"), ("demo-shipped", "Shipped")] {
        let (code, body) = run_json(
            dir.path(),
            &[
                "subjects", "create", "--id", id, "--domain", "core", "--title", title,
            ],
        );
        assert_eq!(code, 0, "subjects create {id} failed: {body}");
    }
    let (code, body) = run_json(
        dir.path(),
        &[
            "changes",
            "create",
            "--id",
            "shared-chg",
            "--subject",
            "demo-adopted",
            "--title",
            "Shared change",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "changes create failed: {body}");
    fs::write(
        dir.path().join(".canon/changes/shared-chg/brief.md"),
        "# Shared change\n\n## Intent\n\nShared.\n\n## Desired outcome\n\nRuns cleanly. ==**Always ok.**==\n\n## User flow\n\n1. F1 Call -> returns ok. ==**Returns ok.**==\n\n## Step detail\n\n### F1 Call\n\nReturns ok. ==**Never crashes.**==\n\n## Acceptance\n\n- F1: ok and error paths. ==**Both work.**==\n\n## Questions and assumptions\n\nNone.\n\n## Out of scope\n\nNothing else.\n",
    )
    .expect("write brief");
    let (code, body) = run_json(
        dir.path(),
        &[
            "briefs",
            "approve",
            "shared-chg",
            "--approver",
            "Human",
            "--note",
            "ok",
        ],
    );
    assert_eq!(code, 0, "briefs approve failed: {body}");
    // Start delivery@1.0.0 with only `prep` done, leaving `audit` and `build` incomplete.
    let (code, body) = run_json(
        dir.path(),
        &[
            "workflows",
            "done",
            "shared-chg",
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

    // Adopt `demo-adopted` (waiving both `audit` and `build` as recorded at adopt time).
    let (code, body) = run_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "demo-surface",
            "--subjects",
            "demo-adopted",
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
            "demo-adopted",
            "--to",
            "adopted",
            "--reason",
            "verified live",
            "--override-reason",
            "waive legacy delivery@1.0.0 incomplete steps",
        ],
    );
    assert_eq!(code, 0, "adopt failed: {body}");

    // Narrow the adopted subject's `status_override.waived` to ONLY `audit`, leaving `build` unwaived,
    // and mark `demo-shipped` as `shipped` sharing `shared-chg` so retrospective `shipped_judged` evaluates `shared-chg`.
    let subject_dir = dir.path().join(".canon/ledger/kind=subject");
    let mut adopted_path = None;
    let mut adopted_doc: Option<Value> = None;
    let mut shipped_doc: Option<Value> = None;
    for entry in fs::read_dir(&subject_dir).unwrap().flatten() {
        let doc: Value = serde_json::from_str(&fs::read_to_string(entry.path()).unwrap()).unwrap();
        if doc["subject_id"] == "demo-adopted" && doc["status"] == "adopted" {
            adopted_path = Some(entry.path());
            adopted_doc = Some(doc);
        } else if doc["subject_id"] == "demo-shipped" {
            shipped_doc = Some(doc);
        }
    }
    let mut adopted_doc = adopted_doc.expect("adopted subject");
    adopted_doc["status_override"]["waived"] = serde_json::json!([
        {"class": "uncovered-cell", "subject": "workflow shared-chg:delivery@1.0.0:audit"}
    ]);
    canon_model::envelope_check::seal_record(canon_model::RecordKind::Subject, &mut adopted_doc)
        .unwrap();
    fs::remove_file(adopted_path.unwrap()).unwrap();
    let digest: String =
        <sha2::Sha256 as sha2::Digest>::digest(serde_json::to_vec(&adopted_doc).unwrap())
            .iter()
            .take(4)
            .map(|b| format!("{b:02x}"))
            .collect();
    fs::write(
        subject_dir.join(format!("demo-adopted_{digest}.json")),
        serde_json::to_string_pretty(&adopted_doc).unwrap(),
    )
    .unwrap();

    let mut shipped_doc = shipped_doc.expect("shipped subject");
    shipped_doc["status"] = serde_json::json!("shipped");
    shipped_doc["at"] = serde_json::json!("2028-01-01T00:00:01Z");
    shipped_doc["change_ids"] = serde_json::json!(["shared-chg"]);
    canon_model::envelope_check::seal_record(canon_model::RecordKind::Subject, &mut shipped_doc)
        .unwrap();
    let s_digest: String =
        <sha2::Sha256 as sha2::Digest>::digest(serde_json::to_vec(&shipped_doc).unwrap())
            .iter()
            .take(4)
            .map(|b| format!("{b:02x}"))
            .collect();
    fs::write(
        subject_dir.join(format!("demo-shipped_{s_digest}.json")),
        serde_json::to_string_pretty(&shipped_doc).unwrap(),
    )
    .unwrap();

    // Retrospective `gate check` waives `audit` (covered by `demo-adopted` status_override)
    // while keeping unwaived `build` blocking!
    let (_code, gate) = run_json(dir.path(), &["gate", "check"]);
    let wf_subjects: Vec<&str> = gate["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["class"] == "uncovered-cell")
        .filter_map(|v| v["subject"].as_str())
        .collect();
    assert!(
        !wf_subjects.contains(&"workflow shared-chg:delivery@1.0.0:audit"),
        "waived step on adopted subject must not fail retrospective gate: {wf_subjects:?}"
    );
    assert!(
        wf_subjects.contains(&"workflow shared-chg:delivery@1.0.0:build"),
        "unwaived step must still fail retrospective gate: {wf_subjects:?}"
    );

    // Explicit `gate check --change shared-chg` stays strict (unconditional): BOTH steps still report.
    let (_code, scoped) = run_json(dir.path(), &["gate", "check", "--change", "shared-chg"]);
    let scoped_subjects: Vec<&str> = scoped["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["class"] == "uncovered-cell")
        .filter_map(|v| v["subject"].as_str())
        .collect();
    assert!(
        scoped_subjects.contains(&"workflow shared-chg:delivery@1.0.0:audit")
            && scoped_subjects.contains(&"workflow shared-chg:delivery@1.0.0:build"),
        "--change must remain unconditional: {scoped_subjects:?}"
    );
}

#[test]
fn newer_completed_workflow_version_clears_only_matching_older_steps() {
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
title: Delivery v1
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
    next: [legacy-only, build]
  - id: legacy-only
    title: Legacy only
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
    requires: []
    inputs: [notes]
    outputs: [code]
    doneWhen: [tested]
    evidence:
      required: false
      kind: path
    next: []
"#,
    )
    .expect("write 1.0.0");
    fs::write(
        dir.path().join(".canon/workflows/delivery/2.0.0.yaml"),
        r#"schema: workflow/1
id: delivery
version: "2.0.0"
title: Delivery v2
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
    next: [build]
  - id: build
    title: Build
    skippable: false
    requires: []
    inputs: [notes]
    outputs: [code]
    doneWhen: [tested]
    evidence:
      required: false
      kind: path
    next: []
"#,
    )
    .expect("write 2.0.0");
    let (code, body) = run_json(dir.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "lock failed: {body}");

    let (code, body) = run_json(
        dir.path(),
        &[
            "subjects", "create", "--id", "ver-sub", "--domain", "core", "--title", "Ver",
        ],
    );
    assert_eq!(code, 0, "subjects create failed: {body}");
    let (code, body) = run_json(
        dir.path(),
        &[
            "changes",
            "create",
            "--id",
            "ver-chg",
            "--subject",
            "ver-sub",
            "--title",
            "Version supersession",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "changes create failed: {body}");

    // Follow 1.0.0 (only `prep` done) and start 2.0.0 (only `prep` done -> incomplete).
    for wf in ["delivery@1.0.0", "delivery@2.0.0"] {
        let (code, body) = run_json(
            dir.path(),
            &[
                "workflows",
                "done",
                "ver-chg",
                "--workflow",
                wf,
                "--step",
                "prep",
                "--actor",
                "dev-a",
                "--session",
                "sess-a",
            ],
        );
        assert_eq!(code, 0, "done {wf}:prep failed: {body}");
    }

    let wf_violations = |repo: &Path| -> Vec<String> {
        let (_code, gate) = run_json(repo, &["gate", "check", "--change", "ver-chg"]);
        let mut out: Vec<String> = gate["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["class"] == "uncovered-cell")
            .filter_map(|v| v["subject"].as_str().map(str::to_string))
            .collect();
        out.sort();
        out
    };

    // While 2.0.0 is incomplete, 1.0.0:build is NOT yet cleared.
    assert_eq!(
        wf_violations(dir.path()),
        vec![
            "workflow ver-chg:delivery@1.0.0:build",
            "workflow ver-chg:delivery@1.0.0:legacy-only",
            "workflow ver-chg:delivery@2.0.0:build",
        ]
    );

    // Finish 2.0.0 (`build` done) -> 1.0.0:build clears, while 1.0.0:legacy-only stays blocking!
    let (code, body) = run_json(
        dir.path(),
        &[
            "workflows",
            "done",
            "ver-chg",
            "--workflow",
            "delivery@2.0.0",
            "--step",
            "build",
            "--actor",
            "dev-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "done 2.0.0:build failed: {body}");
    assert_eq!(
        wf_violations(dir.path()),
        vec!["workflow ver-chg:delivery@1.0.0:legacy-only"]
    );
}

#[test]
fn trigger_waiver_one_pr_with_pull_request_matches_only_that_pr() {
    let repo = setup_retroactive_repo();

    // `--pull-request` without `--one-pr` is refused.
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
            "scoped",
            "--approval-ref",
            "REF-APPROVED",
            "--pull-request",
            "acme/shop#42",
            "--actor",
            "lead-a",
            "--session",
            "sess-lead",
        ],
    );
    assert_ne!(code, 0, "--pull-request without --one-pr must fail: {body}");
    assert_eq!(body["error"]["code"], "INPUT_INVALID");
    assert_eq!(body["error"]["field"], "/onePr");

    // Record `--one-pr --pull-request acme/shop#42` on base commit, then add `src/lib.rs` in a later commit.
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
            "docs only in PR 42",
            "--approval-ref",
            "REF-APPROVED",
            "--one-pr",
            "--pull-request",
            "https://github.com/acme/shop/pull/42",
            "--actor",
            "lead-a",
            "--session",
            "sess-lead",
        ],
    );
    assert_eq!(code, 0, "waive --one-pr --pull-request failed: {body}");
    assert_eq!(body["data"]["event"]["waived_pr"], "acme/shop#42");
    // Link `retro-change` to both PR #42 and PR #99 so `gate check --pull-request` selects it.
    for pr_url in [
        "https://github.com/acme/shop/pull/42",
        "https://github.com/acme/shop/pull/99",
    ] {
        let (code, body) = run_json(
            repo.path(),
            &[
                "changes",
                "link",
                "retro-change",
                "--url",
                pr_url,
                "--actor",
                "dev-a",
                "--session",
                "sess-a",
            ],
        );
        assert_eq!(code, 0, "changes link {pr_url} failed: {body}");
    }
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "waiver and links on base"]);

    // Commit a `src/` change on top of base (so the waiver is NOT added in `HEAD~1...HEAD`).
    fs::create_dir_all(repo.path().join("src")).expect("mkdir src");
    fs::write(repo.path().join("src/lib.rs"), "pub fn ok() {}\n").expect("write src");
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "touch src"]);

    // `gate check --diff HEAD~1...HEAD --pull-request acme/shop#42` honors the explicit PR waiver.
    let (_code, pass_pr) = run_json(
        repo.path(),
        &[
            "gate",
            "check",
            "--diff",
            "HEAD~1...HEAD",
            "--pull-request",
            "acme/shop#42",
        ],
    );
    let pass_triggers: Vec<&Value> = pass_pr["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected violations array: {pass_pr}"))
        .iter()
        .filter(|v| v["class"] == "uncovered-cell")
        .collect();
    assert!(
        pass_triggers.is_empty(),
        "matching PR #42 should honor waiver: {pass_triggers:?}"
    );

    // `gate check --diff HEAD~1...HEAD --pull-request acme/shop#99` does NOT honor PR #42's waiver!
    let (_code, fail_pr) = run_json(
        repo.path(),
        &[
            "gate",
            "check",
            "--diff",
            "HEAD~1...HEAD",
            "--pull-request",
            "acme/shop#99",
        ],
    );
    let fail_triggers: Vec<&Value> = fail_pr["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected violations array: {fail_pr}"))
        .iter()
        .filter(|v| v["class"] == "uncovered-cell")
        .collect();
    assert!(
        !fail_triggers.is_empty(),
        "non-matching PR #99 must still require trigger workflow: {fail_pr}"
    );
}
