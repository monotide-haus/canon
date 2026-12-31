//! Integration tests for `canon-0-59-workflow-gates`.
//!
//! Each test is named after its scenario id (`workflow.trigger.01..02`,
//! `workflow.verify-all.01..02`, `workflow.artifact.01..02`,
//! `workflow.diff-gate.01..02`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, SessionId, VerifyVerdict, WorkflowEvent,
    WorkflowEventId, WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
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

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
        .args(args)
        .current_dir(repo)
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "tester@example.invalid")
        .env("GIT_COMMITTER_NAME", "tester")
        .env("GIT_COMMITTER_EMAIL", "tester@example.invalid")
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write_file(repo: &Path, rel: &str, content: &str) {
    let path = repo.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent dirs");
    }
    std::fs::write(&path, content).expect("write file");
}

fn init_workflow_repo(
    canon_yaml_extra: &str,
    workflows: &[(&str, &str)],
    scale_yaml: Option<&str>,
) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main", "."]);
    let init = run(repo, &["init", "--no-harness"]);
    assert!(init.status.success(), "init failed: {}", text(&init));

    let base_yaml = std::fs::read_to_string(repo.join("canon.yaml")).expect("read canon.yaml");
    write_file(
        repo,
        "canon.yaml",
        &format!("{base_yaml}\n{canon_yaml_extra}\n"),
    );

    for (rel, body) in workflows {
        write_file(repo, rel, body);
    }
    if let Some(scale) = scale_yaml {
        write_file(repo, "workflows-scale/1.0.0.yaml", scale);
    }

    let lock = run(repo, &["workflows", "lock"]);
    assert!(
        lock.status.success(),
        "workflows lock failed: {}",
        text(&lock)
    );

    let subj = run(
        repo,
        &[
            "subjects", "create", "--id", "ui", "--domain", "app", "--title", "UI",
        ],
    );
    assert!(subj.status.success(), "subjects create: {}", text(&subj));

    let ch = run(
        repo,
        &[
            "changes",
            "create",
            "--id",
            "chg-one",
            "--subject",
            "ui",
            "--title",
            "Change One",
            "--actor",
            "planner-1",
            "--session",
            "sess-plan-1",
        ],
    );
    assert!(ch.status.success(), "changes create: {}", text(&ch));

    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "base"]);
    dir
}

fn commit_event(repo: &Path, event: &WorkflowEvent) -> PathBuf {
    let mut val = serde_json::to_value(event).expect("serialize synthetic workflow_event");
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut val)
        .expect("seal synthetic workflow_event");
    let sealed: WorkflowEvent =
        serde_json::from_value(val).expect("deserialize sealed workflow_event");
    let ledger = repo.join(".canon/ledger");
    let tier = GitTier::new(&ledger);
    let loc = PathBuf::from(
        tier.write(&sealed)
            .expect("write synthetic workflow_event")
            .location,
    );
    if loc.is_absolute() {
        loc
    } else {
        ledger.join(loc)
    }
}

// ---------------------------------------------------------------------------
// F1: workflow.trigger.01 & workflow.trigger.02
// ---------------------------------------------------------------------------

#[test]
fn workflow_trigger_01_path_triggered_workflows_and_authorized_waive() {
    let wf = r"schema: workflow/1
id: surface-review
version: 1.0.0
title: Surface Review
steps:
  - id: design
    title: Design
    requires: []
    evidence: { required: false, kind: path }
    next: [review]
  - id: review
    title: Review
    requires: [design]
    evidence: { required: false, kind: path }
    next: []
";
    let scale = r"schema: scale/1
version: 1.0.0
levels:
  - id: quick
    title: Quick
    criteria:
      - { id: touches-ui, text: Does it touch UI?, yes: true }
    steps: [design]
  - id: full
    title: Full
    criteria:
      - { id: touches-ui, text: Does it touch UI?, yes: true }
    steps: all
";
    let extra = r#"workflows:
  root: workflows
  scale: workflows-scale/1.0.0.yaml
  triggers:
    - id: ui-surface
      paths: ["apps/**/web/*.tsx", "ui/**"]
      exclude_paths: ["apps/**/web/*.test.tsx"]
      require_workflows: ["surface-review@1.0.0"]
      waive_roles: ["design-lead"]
"#;
    let dir = init_workflow_repo(
        extra,
        &[("workflows/surface-review/1.0.0.yaml", wf)],
        Some(scale),
    );
    let repo = dir.path();

    // `canon workflows check` passes with valid locked trigger.
    let check = run(repo, &["workflows", "check", "--json"]);
    assert!(
        check.status.success(),
        "workflows check failed: {}",
        text(&check)
    );

    // Excluded path change should NOT fire the trigger.
    let base_sha = git(repo, &["rev-parse", "HEAD"]);
    write_file(repo, "apps/portal/web/button.test.tsx", "test();\n");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "excluded test file"]);
    let excl_gate = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{base_sha}..HEAD"),
            "--change",
            "chg-one",
            "--json",
        ],
    );
    assert!(
        excl_gate.status.success(),
        "excluded path must not fire trigger: {}",
        text(&excl_gate)
    );

    // Matching path fires the trigger even when scale is `quick` (which only selects `design`).
    let pre_ui_sha = git(repo, &["rev-parse", "HEAD"]);
    write_file(
        repo,
        "apps/portal/web/button.tsx",
        "export const Btn = () => null;\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "touch ui"]);

    // Judge quick and complete ONLY `design` — gate MUST still fail because triggered workflow requires `steps: all`.
    let judge = run(
        repo,
        &[
            "workflows",
            "judge",
            "chg-one",
            "--level",
            "quick",
            "--answer",
            "touches-ui=no",
            "--actor",
            "impl-1",
            "--session",
            "s-impl-1",
        ],
    );
    assert!(judge.status.success(), "judge: {}", text(&judge));
    let done_design = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "surface-review@1.0.0",
            "--step",
            "design",
            "--actor",
            "impl-1",
            "--session",
            "s-impl-1",
        ],
    );
    assert!(
        done_design.status.success(),
        "done design: {}",
        text(&done_design)
    );

    let red = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{pre_ui_sha}..HEAD"),
            "--change",
            "chg-one",
            "--json",
        ],
    );
    assert_eq!(
        red.status.code(),
        Some(1),
        "quick scale must not bypass triggered step `review`: {}",
        text(&red)
    );
    let red_doc = json(&red);
    assert!(
        red_doc["data"]["violations"]
            .as_array()
            .expect("violations")
            .iter()
            .any(|v| v["subject"]
                .as_str()
                .unwrap_or("")
                .contains("surface-review@1.0.0:review")),
        "expected missing `review` violation, got: {red_doc}"
    );

    // Authorized role waiving the trigger satisfies the gate cleanly.
    let waive = run(
        repo,
        &[
            "workflows",
            "waive",
            "chg-one",
            "--trigger",
            "ui-surface",
            "--workflow-role",
            "design-lead",
            "--rationale",
            "non-visual copy change",
            "--actor",
            "lead-1",
            "--session",
            "s-lead-1",
            "--json",
        ],
    );
    assert!(waive.status.success(), "waive failed: {}", text(&waive));
    let waive_doc = json(&waive);
    assert_eq!(waive_doc["data"]["event"]["waived_trigger"], "ui-surface");
    assert_eq!(waive_doc["data"]["event"]["event"], "skip");

    let green = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{pre_ui_sha}..HEAD"),
            "--change",
            "chg-one",
            "--json",
        ],
    );
    assert!(
        green.status.success(),
        "authorized waive must satisfy trigger: {}",
        text(&green)
    );
}

#[test]
fn workflow_trigger_02_invalid_trigger_configs_and_unauthorized_waivers_refused() {
    let wf = r"schema: workflow/1
id: sec-check
version: 1.0.0
title: Security Check
steps:
  - id: scan
    title: Scan
    requires: []
    evidence: { required: false, kind: command }
    next: []
";
    let extra = r#"workflows:
  root: workflows
  triggers:
    - id: locked-strict
      paths: ["auth/**"]
      require_workflows: ["sec-check@1.0.0"]
    - id: waivable-ui
      paths: ["ui/**"]
      require_workflows: ["sec-check@1.0.0"]
      waive_roles: ["design-lead"]
"#;
    let dir = init_workflow_repo(extra, &[("workflows/sec-check/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    // 1. Unknown trigger refused with WORKFLOW_TRIGGER_UNKNOWN.
    let unknown = run(
        repo,
        &[
            "workflows",
            "waive",
            "chg-one",
            "--trigger",
            "no-such",
            "--workflow-role",
            "design-lead",
            "--rationale",
            "reason",
            "--actor",
            "a1",
            "--session",
            "s1",
            "--json",
        ],
    );
    assert_eq!(
        unknown.status.code(),
        Some(2),
        "unknown trigger: {}",
        text(&unknown)
    );
    let udoc = json(&unknown);
    assert_eq!(udoc["error"]["code"], "WORKFLOW_NOT_FOUND");
    assert_eq!(udoc["error"]["reason"], "WORKFLOW_TRIGGER_UNKNOWN");

    // 2. Empty `waive_roles` refused with WORKFLOW_TRIGGER_UNWAIVABLE.
    let unwaivable = run(
        repo,
        &[
            "workflows",
            "waive",
            "chg-one",
            "--trigger",
            "locked-strict",
            "--workflow-role",
            "design-lead",
            "--rationale",
            "reason",
            "--actor",
            "a1",
            "--session",
            "s1",
            "--json",
        ],
    );
    assert_eq!(
        unwaivable.status.code(),
        Some(2),
        "unwaivable: {}",
        text(&unwaivable)
    );
    let uwdoc = json(&unwaivable);
    assert_eq!(uwdoc["error"]["code"], "WORKFLOW_ROLE_DENIED");
    assert_eq!(uwdoc["error"]["reason"], "WORKFLOW_TRIGGER_UNWAIVABLE");

    // 3. Unauthorized role refused with WORKFLOW_ROLE_MISMATCH.
    let bad_role = run(
        repo,
        &[
            "workflows",
            "waive",
            "chg-one",
            "--trigger",
            "waivable-ui",
            "--workflow-role",
            "implementer",
            "--rationale",
            "reason",
            "--actor",
            "a1",
            "--session",
            "s1",
            "--json",
        ],
    );
    assert_eq!(
        bad_role.status.code(),
        Some(2),
        "bad role: {}",
        text(&bad_role)
    );
    let brdoc = json(&bad_role);
    assert_eq!(brdoc["error"]["code"], "WORKFLOW_ROLE_DENIED");
    assert_eq!(brdoc["error"]["reason"], "WORKFLOW_ROLE_MISMATCH");

    // 4. Hand-crafted unauthorized waiver AND tampered waiver with workflow/step set fail gate with malformed-evidence.
    let mut bad_waive = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("rogue", RoleId::parse("implementer").unwrap())
                .with_session(SessionId::parse("s-rogue").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("chg-one").unwrap(),
        1,
        WorkflowEventKind::Skip,
    );
    bad_waive.waived_trigger = Some("waivable-ui".to_string());
    bad_waive.workflow_role = Some("implementer".to_string());
    bad_waive.rationale = Some("unauthorized".to_string());
    let f1 = commit_event(repo, &bad_waive);

    let mut tampered = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("rogue", RoleId::parse("implementer").unwrap())
                .with_session(SessionId::parse("s-rogue").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("chg-one").unwrap(),
        2,
        WorkflowEventKind::Skip,
    );
    tampered.waived_trigger = Some("waivable-ui".to_string());
    tampered.workflow = Some("sec-check@1.0.0".to_string());
    tampered.step = Some("scan".to_string());
    tampered.workflow_role = Some("design-lead".to_string());
    tampered.rationale = Some("tampered".to_string());
    let f2 = commit_event(repo, &tampered);

    let gate = run(repo, &["gate", "check", "--json"]);
    assert_eq!(
        gate.status.code(),
        Some(1),
        "tampered waivers must fail gate: {}",
        text(&gate)
    );
    let gdoc = json(&gate);
    let violations = gdoc["data"]["violations"].as_array().expect("violations");
    assert!(
        violations.iter().any(|v| v["class"] == "malformed-evidence"
            && v["message"]
                .as_str()
                .unwrap_or("")
                .contains("WORKFLOW_ROLE_MISMATCH")),
        "expected unauthorized waiver malformed-evidence: {gdoc}"
    );
    assert!(
        violations.iter().any(|v| v["class"] == "malformed-evidence"
            && v["message"]
                .as_str()
                .unwrap_or("")
                .contains("WORKFLOW_TRIGGER_WAIVE_INVALID")),
        "expected tampered workflow/step waiver malformed-evidence: {gdoc}"
    );
    std::fs::remove_file(f1).unwrap();
    std::fs::remove_file(f2).unwrap();

    // 5. Invalid trigger configs (duplicate id, empty paths, unlocked required workflow) refused by `workflows check`.
    let orig_yaml = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    // Duplicate id -> CONFIG_INVALID
    let dup_yaml = orig_yaml.replace("id: waivable-ui", "id: locked-strict");
    write_file(repo, "canon.yaml", &dup_yaml);
    let dup_out = run(repo, &["workflows", "check", "--json"]);
    assert_eq!(
        dup_out.status.code(),
        Some(2),
        "dup trigger id: {}",
        text(&dup_out)
    );
    assert_eq!(json(&dup_out)["error"]["code"], "CONFIG_INVALID");

    // Empty paths -> CONFIG_INVALID
    let empty_paths = orig_yaml.replace("paths: [\"auth/**\"]", "paths: []");
    write_file(repo, "canon.yaml", &empty_paths);
    let ep_out = run(repo, &["workflows", "check", "--json"]);
    assert_eq!(
        ep_out.status.code(),
        Some(2),
        "empty paths: {}",
        text(&ep_out)
    );
    assert_eq!(json(&ep_out)["error"]["code"], "CONFIG_INVALID");

    // Unlocked required workflow -> workflows check exits 2 (WORKFLOW_LOCK_REQUIRED / WORKFLOW_UNLOCKED)
    write_file(repo, "canon.yaml", &orig_yaml);
    write_file(
        repo,
        "workflows/extra/1.0.0.yaml",
        wf.replace("id: sec-check", "id: extra").as_str(),
    );
    let unlocked_yaml = orig_yaml.replace("sec-check@1.0.0", "extra@1.0.0");
    write_file(repo, "canon.yaml", &unlocked_yaml);
    let unl_out = run(repo, &["workflows", "check", "--json"]);
    assert_eq!(
        unl_out.status.code(),
        Some(2),
        "unlocked workflow: {}",
        text(&unl_out)
    );
    assert_eq!(json(&unl_out)["error"]["code"], "WORKFLOW_LOCK_REQUIRED");

    // 6. `scale: quick` + `canon workflows skip` on a non-skippable triggered step MUST fail gate with malformed-evidence.
    write_file(repo, "canon.yaml", &orig_yaml);
    let quick_scale = r"schema: scale/1
version: 1.0.0
levels:
  - id: quick
    title: Quick
    criteria:
      - { id: touches-sec, text: Touches security?, yes: true }
    steps: []
  - id: full
    title: Full
    criteria:
      - { id: touches-sec, text: Touches security?, yes: true }
    steps: all
";
    write_file(repo, "workflows-scale/1.0.0.yaml", quick_scale);
    let with_scale = orig_yaml.replace(
        "  root: workflows",
        "  root: workflows\n  scale: workflows-scale/1.0.0.yaml",
    );
    write_file(repo, "canon.yaml", &with_scale);
    assert!(run(repo, &["workflows", "lock"]).status.success());
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "add scale"]);
    let pre_auth = git(repo, &["rev-parse", "HEAD"]);
    write_file(repo, "auth/login.rs", "pub fn login() {}\n");
    assert!(
        run(
            repo,
            &[
                "workflows",
                "judge",
                "chg-one",
                "--level",
                "quick",
                "--answer",
                "touches-sec=no",
                "--actor",
                "impl-1",
                "--session",
                "s-impl-1",
            ],
        )
        .status
        .success()
    );
    assert!(
        run(
            repo,
            &[
                "workflows",
                "skip",
                "chg-one",
                "--workflow",
                "sec-check@1.0.0",
                "--step",
                "scan",
                "--rationale",
                "skipped under quick scale",
                "--actor",
                "impl-1",
                "--session",
                "s-impl-1",
            ],
        )
        .status
        .success()
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "quick skip bypass attempt"]);
    let skip_bypass = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{pre_auth}..HEAD"),
            "--change",
            "chg-one",
            "--json",
        ],
    );
    assert_eq!(
        skip_bypass.status.code(),
        Some(1),
        "quick+skip bypass on triggered step must fail gate: {}",
        text(&skip_bypass)
    );
    assert!(
        json(&skip_bypass)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"
                && v["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("WORKFLOW_STEP_NOT_SKIPPABLE")),
        "expected malformed-evidence WORKFLOW_STEP_NOT_SKIPPABLE: {}",
        text(&skip_bypass)
    );
}

// ---------------------------------------------------------------------------
// F2: workflow.verify-all.01 & workflow.verify-all.02
// ---------------------------------------------------------------------------

#[test]
fn workflow_verify_all_01_multi_verifier_all_mode_settles_and_reopens_on_fail() {
    let wf = r"schema: workflow/1
id: dual-gate
version: 1.0.0
title: Dual Gate
steps:
  - id: review
    title: Review
    requires: []
    evidence: { required: false, kind: path }
    verify:
      role: [role-a, role-b]
      mode: all
      independent: true
    next: [ship]
  - id: ship
    title: Ship
    requires: [review]
    evidence: { required: false, kind: path }
    next: []
";
    let extra = "workflows:\n  root: workflows\n";
    let dir = init_workflow_repo(extra, &[("workflows/dual-gate/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    // Done by doer in session A.
    let done1 = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--actor",
            "doer",
            "--session",
            "sess-a",
            "--json",
        ],
    );
    assert!(done1.status.success(), "done1: {}", text(&done1));
    assert_eq!(
        json(&done1)["data"]["step"]["status"],
        "awaiting-verification"
    );
    assert_eq!(
        json(&done1)["data"]["step"]["pendingRoles"],
        serde_json::json!(["role-a", "role-b"])
    );

    // role-a passes in session B -> still awaiting-verification with pendingRoles: ["role-b"].
    let pass_a = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            "role-a",
            "--actor",
            "rev-a",
            "--session",
            "sess-b",
            "--json",
        ],
    );
    assert!(pass_a.status.success(), "pass_a: {}", text(&pass_a));
    let padoc = json(&pass_a);
    assert_eq!(padoc["data"]["step"]["status"], "awaiting-verification");
    assert!(padoc["data"]["step"]["verifiedRoles"]["role-a"].is_string());
    assert_eq!(
        padoc["data"]["step"]["pendingRoles"],
        serde_json::json!(["role-b"])
    );

    // Downstream step `ship` is still out-of-order until role-b passes.
    let early_ship = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "ship",
            "--actor",
            "doer",
            "--session",
            "sess-a",
            "--json",
        ],
    );
    assert_eq!(
        early_ship.status.code(),
        Some(2),
        "early ship must be refused: {}",
        text(&early_ship)
    );
    assert_eq!(
        json(&early_ship)["error"]["reason"],
        "WORKFLOW_STEP_OUT_OF_ORDER"
    );

    // role-b fails in session C -> reopens step and clears role-a's pass!
    let fail_b = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "fail",
            "--workflow-role",
            "role-b",
            "--actor",
            "rev-b",
            "--session",
            "sess-c",
            "--json",
        ],
    );
    assert!(fail_b.status.success(), "fail_b: {}", text(&fail_b));
    assert_eq!(json(&fail_b)["data"]["step"]["status"], "reopened");

    // Re-do `review`; now ONLY role-b passing must NOT settle (role-a was cleared).
    let done2 = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--actor",
            "doer",
            "--session",
            "sess-a",
        ],
    );
    assert!(done2.status.success(), "done2: {}", text(&done2));

    let pass_b2 = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            "role-b",
            "--actor",
            "rev-b",
            "--session",
            "sess-c",
            "--json",
        ],
    );
    assert!(pass_b2.status.success(), "pass_b2: {}", text(&pass_b2));
    assert_eq!(
        json(&pass_b2)["data"]["step"]["status"],
        "awaiting-verification"
    );
    assert_eq!(
        json(&pass_b2)["data"]["step"]["pendingRoles"],
        serde_json::json!(["role-a"])
    );

    // role-a passes in distinct session D -> step settles to `done`.
    let pass_a2 = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            "role-a",
            "--actor",
            "rev-a",
            "--session",
            "sess-d",
            "--json",
        ],
    );
    assert!(pass_a2.status.success(), "pass_a2: {}", text(&pass_a2));
    assert_eq!(json(&pass_a2)["data"]["step"]["status"], "done");
    assert!(json(&pass_a2)["data"]["step"]["verifiedRoles"]["role-a"].is_string());
    assert!(json(&pass_a2)["data"]["step"]["verifiedRoles"]["role-b"].is_string());

    // Now `ship` succeeds and gate check is clean.
    let ship = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "ship",
            "--actor",
            "doer",
            "--session",
            "sess-a",
        ],
    );
    assert!(ship.status.success(), "ship: {}", text(&ship));

    let gate = run(repo, &["gate", "check", "--change", "chg-one", "--json"]);
    assert!(
        gate.status.success(),
        "gate clean after both roles pass: {}",
        text(&gate)
    );
}

#[test]
fn workflow_verify_all_02_session_collision_and_missing_session_refused() {
    let wf = r"schema: workflow/1
id: dual-gate
version: 1.0.0
title: Dual Gate
steps:
  - id: review
    title: Review
    requires: []
    evidence: { required: false, kind: path }
    verify:
      role: [role-a, role-b]
      mode: all
      independent: true
    next: []
";
    let extra = "workflows:\n  root: workflows\n";
    let dir = init_workflow_repo(extra, &[("workflows/dual-gate/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    assert!(
        run(
            repo,
            &[
                "workflows",
                "done",
                "chg-one",
                "--workflow",
                "dual-gate@1.0.0",
                "--step",
                "review",
                "--actor",
                "doer",
                "--session",
                "sess-doer",
            ],
        )
        .status
        .success()
    );

    // 1. Self-verification from the doer's own session is refused with WORKFLOW_SELF_VERIFY.
    let self_v = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            "role-a",
            "--actor",
            "doer",
            "--session",
            "sess-doer",
            "--json",
        ],
    );
    assert_eq!(self_v.status.code(), Some(2));
    assert_eq!(json(&self_v)["error"]["reason"], "WORKFLOW_SELF_VERIFY");

    // 2. role-a passes in sess-b.
    assert!(
        run(
            repo,
            &[
                "workflows",
                "verify",
                "chg-one",
                "--workflow",
                "dual-gate@1.0.0",
                "--step",
                "review",
                "--result",
                "pass",
                "--workflow-role",
                "role-a",
                "--actor",
                "rev-a",
                "--session",
                "sess-b",
            ],
        )
        .status
        .success()
    );

    // 3. role-b tries to verify using the SAME session `sess-b` -> WORKFLOW_VERIFY_SESSION_COLLISION!
    let coll = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            "role-b",
            "--actor",
            "rev-b",
            "--session",
            "sess-b",
            "--json",
        ],
    );
    assert_eq!(
        coll.status.code(),
        Some(2),
        "collision must be refused: {}",
        text(&coll)
    );
    let cdoc = json(&coll);
    assert_eq!(cdoc["error"]["code"], "WORKFLOW_ROLE_DENIED");
    assert_eq!(cdoc["error"]["reason"], "WORKFLOW_VERIFY_SESSION_COLLISION");

    // and with no session at all, at write time: refused before anything is written.
    let events = || {
        std::fs::read_dir(repo.join(".canon/ledger/kind=workflow_event"))
            .unwrap()
            .count()
    };
    let before = events();
    let unnamed = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "dual-gate@1.0.0",
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            "role-b",
            "--actor",
            "rev-b",
            "--json",
        ],
    );
    assert_eq!(unnamed.status.code(), Some(2), "{}", text(&unnamed));
    let udoc = json(&unnamed);
    assert_eq!(udoc["error"]["code"], "INPUT_INVALID", "{udoc}");
    assert_eq!(udoc["error"]["field"], "/session", "{udoc}");
    assert_eq!(events(), before, "nothing was written");

    // 4. Hand-crafted ledger session collision AND missing session_id fail `canon gate check` with malformed-evidence.
    let mut forged_coll = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("rev-b", RoleId::parse("reviewer").unwrap())
                .with_session(SessionId::parse("sess-b").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("chg-one").unwrap(),
        3,
        WorkflowEventKind::Verify,
    );
    forged_coll.workflow = Some("dual-gate@1.0.0".to_string());
    forged_coll.step = Some("review".to_string());
    forged_coll.verdict = Some(VerifyVerdict::Pass);
    forged_coll.workflow_role = Some("role-b".to_string());
    let f_coll = commit_event(repo, &forged_coll);

    let gate1 = run(repo, &["gate", "check", "--json"]);
    assert_eq!(
        gate1.status.code(),
        Some(1),
        "forged collision must fail gate: {}",
        text(&gate1)
    );
    assert!(
        json(&gate1)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"
                && v["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("WORKFLOW_VERIFY_SESSION_COLLISION")),
        "expected session collision violation: {}",
        text(&gate1)
    );
    std::fs::remove_file(f_coll).unwrap();

    // Missing `session_id: null` under `verify.mode: all` + `independent: true` must also fail closed!
    let mut no_sess = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("rev-b", RoleId::parse("reviewer").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("chg-one").unwrap(),
        3,
        WorkflowEventKind::Verify,
    );
    no_sess.workflow = Some("dual-gate@1.0.0".to_string());
    no_sess.step = Some("review".to_string());
    no_sess.verdict = Some(VerifyVerdict::Pass);
    no_sess.workflow_role = Some("role-b".to_string());
    commit_event(repo, &no_sess);

    let gate2 = run(repo, &["gate", "check", "--json"]);
    assert_eq!(
        gate2.status.code(),
        Some(1),
        "sessionless verify under mode:all must fail gate: {}",
        text(&gate2)
    );
    assert!(
        json(&gate2)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"
                && v["message"].as_str().unwrap_or("").contains("session_id")),
        "expected missing session_id violation: {}",
        text(&gate2)
    );
}

// ---------------------------------------------------------------------------
// F3: workflow.artifact.01 & workflow.artifact.02
// ---------------------------------------------------------------------------

#[test]
fn workflow_artifact_01_hashes_json_yaml_and_verifies_required_keys() {
    let wf = r#"schema: workflow/1
id: artifact-wf
version: 1.0.0
title: Artifact Workflow
steps:
  - id: prepare
    title: Prepare
    requires: []
    evidence:
      required: true
      kind: artifact
      requiredKeys: ["class", "refs.items", "/meta/version", "blockersCount", "waived"]
    verify:
      role: verifier
      independent: true
      evidence:
        required: true
        kind: artifact
        requiredKeys: ["verdict"]
    next: []
"#;
    let extra = "workflows:\n  root: workflows\n";
    let dir = init_workflow_repo(extra, &[("workflows/artifact-wf/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    write_file(
        repo,
        "artifacts/receipt.json",
        r#"{"class":"A","refs":{"items":["ref-1"]},"meta":{"version":"1.0"},"blockersCount":0,"waived":false}"#,
    );
    write_file(repo, "artifacts/verdict.yaml", "verdict: pass\nnotes: ok\n");

    // a file that lacks a required key is refused on `done`, and nothing of it is taken
    write_file(
        repo,
        "artifacts/unwaived.json",
        r#"{"class":"A","refs":{"items":["ref-1"]},"meta":{"version":"1.0"},"blockersCount":0}"#,
    );
    let lacking = |operation: &[&str], evidence: &str, key: &str| {
        let refused = run(
            repo,
            &[
                &["workflows"][..],
                operation,
                &[
                    "chg-one",
                    "--workflow",
                    "artifact-wf@1.0.0",
                    "--step",
                    "prepare",
                    "--evidence",
                    evidence,
                    "--json",
                ],
            ]
            .concat(),
        );
        assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
        let doc = json(&refused);
        assert_eq!(doc["error"]["reason"], "WORKFLOW_EVIDENCE_SCHEMA", "{doc}");
        let message = doc["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(key), "{message}");
    };
    lacking(
        &["done", "--actor", "doer", "--session", "sess-1"],
        "artifacts/unwaived.json",
        "`waived`",
    );

    let done = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--evidence",
            "artifacts/receipt.json",
            "--actor",
            "doer",
            "--session",
            "sess-1",
            "--json",
        ],
    );
    assert!(
        done.status.success(),
        "done artifact failed: {}",
        text(&done)
    );
    let done_doc = json(&done);
    let digest = done_doc["data"]["event"]["evidence_digest"]
        .as_str()
        .expect("evidence_digest");
    assert!(
        digest.starts_with("sha256:") && digest.len() == 71,
        "bad digest: {digest}"
    );

    // and on `verify`, which has keys of its own
    write_file(repo, "artifacts/unsaid.yaml", "notes: ok\n");
    lacking(
        &[
            "verify",
            "--result",
            "pass",
            "--workflow-role",
            "verifier",
            "--actor",
            "rev",
            "--session",
            "sess-2",
        ],
        "artifacts/unsaid.yaml",
        "`verdict`",
    );

    let verify = run(
        repo,
        &[
            "workflows",
            "verify",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--result",
            "pass",
            "--workflow-role",
            "verifier",
            "--evidence",
            "artifacts/verdict.yaml",
            "--actor",
            "rev",
            "--session",
            "sess-2",
            "--json",
        ],
    );
    assert!(
        verify.status.success(),
        "verify artifact failed: {}",
        text(&verify)
    );
    let vdoc = json(&verify);
    let vdigest = vdoc["data"]["event"]["evidence_digest"]
        .as_str()
        .expect("verify evidence_digest");
    assert!(vdigest.starts_with("sha256:") && vdigest.len() == 71);

    let gate = run(repo, &["gate", "check", "--change", "chg-one", "--json"]);
    assert!(
        gate.status.success(),
        "gate check with intact artifacts failed: {}",
        text(&gate)
    );
}

#[test]
fn workflow_artifact_02_missing_escaping_schema_and_tampered_artifact_fail() {
    let wf = r#"schema: workflow/1
id: artifact-wf
version: 1.0.0
title: Artifact Workflow
steps:
  - id: prepare
    title: Prepare
    requires: []
    evidence:
      required: true
      kind: artifact
      requiredKeys: ["class", "refs.items"]
    verify:
      role: verifier
      independent: true
      evidence:
        required: true
        kind: artifact
        requiredKeys: ["verdict"]
    next: []
"#;
    let extra = "workflows:\n  root: workflows\n";
    let dir = init_workflow_repo(extra, &[("workflows/artifact-wf/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    // 1. Missing file -> WORKFLOW_EVIDENCE_MISSING.
    let miss = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--evidence",
            "artifacts/missing.json",
            "--actor",
            "doer",
            "--session",
            "sess-1",
            "--json",
        ],
    );
    assert_eq!(miss.status.code(), Some(2));
    assert_eq!(json(&miss)["error"]["code"], "WORKFLOW_EVIDENCE_INVALID");
    assert_eq!(json(&miss)["error"]["reason"], "WORKFLOW_EVIDENCE_MISSING");

    // 2. Escaping `..` path -> WORKFLOW_EVIDENCE_PATTERN; symlink escaping repo root -> WORKFLOW_EVIDENCE_MISSING.
    let escape_dot = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--evidence",
            "../outside.json",
            "--actor",
            "doer",
            "--session",
            "sess-1",
            "--json",
        ],
    );
    assert_eq!(escape_dot.status.code(), Some(2));
    assert_eq!(
        json(&escape_dot)["error"]["reason"],
        "WORKFLOW_EVIDENCE_PATTERN"
    );

    #[cfg(unix)]
    assert_symlink_escape(repo);

    // 3. Empty required key or invalid JSON -> WORKFLOW_EVIDENCE_SCHEMA.
    write_file(
        repo,
        "artifacts/empty.json",
        r#"{"class":"A","refs":{"items":[]}}"#,
    );
    let empty_key = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--evidence",
            "artifacts/empty.json",
            "--actor",
            "doer",
            "--session",
            "sess-1",
            "--json",
        ],
    );
    assert_eq!(empty_key.status.code(), Some(2));
    assert_eq!(
        json(&empty_key)["error"]["reason"],
        "WORKFLOW_EVIDENCE_SCHEMA"
    );

    write_file(repo, "artifacts/broken.json", "{not-json");
    let bad_json = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--evidence",
            "artifacts/broken.json",
            "--actor",
            "doer",
            "--session",
            "sess-1",
            "--json",
        ],
    );
    assert_eq!(bad_json.status.code(), Some(2));
    assert_eq!(
        json(&bad_json)["error"]["reason"],
        "WORKFLOW_EVIDENCE_SCHEMA"
    );

    // 4. Record valid artifact, then tamper (still valid schema -> stale-evidence), corrupt required key (malformed-evidence), and delete (stale-evidence).
    write_file(
        repo,
        "artifacts/receipt.json",
        r#"{"class":"A","refs":{"items":["one"]}}"#,
    );
    assert!(
        run(
            repo,
            &[
                "workflows",
                "done",
                "chg-one",
                "--workflow",
                "artifact-wf@1.0.0",
                "--step",
                "prepare",
                "--evidence",
                "artifacts/receipt.json",
                "--actor",
                "doer",
                "--session",
                "sess-1",
            ],
        )
        .status
        .success()
    );

    // An escaping path at gate time. A link out of the repository that holds the very bytes recorded: only where the file
    // is stands against it.
    #[cfg(unix)]
    {
        let receipt = repo.join("artifacts/receipt.json");
        let outside = TempDir::new().expect("outside dir");
        let copy = outside.path().join("receipt.json");
        std::fs::copy(&receipt, &copy).unwrap();
        std::fs::remove_file(&receipt).unwrap();
        std::os::unix::fs::symlink(&copy, &receipt).unwrap();
        assert_gate_says(
            repo,
            "stale-evidence",
            "resolved path escapes the repository root",
        );
        std::fs::remove_file(&receipt).unwrap();
        std::fs::copy(&copy, &receipt).unwrap()
    };
    // A record somebody wrote by hand with a path that climbs out.
    let mut climbing = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("doer", RoleId::parse("implementer").unwrap())
                .with_session(SessionId::parse("sess-1").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("chg-one").unwrap(),
        2,
        WorkflowEventKind::Done,
    );
    climbing.workflow = Some("artifact-wf@1.0.0".to_string());
    climbing.step = Some("prepare".to_string());
    climbing.evidence = Some("../outside.json".to_string());
    climbing.evidence_digest = Some(format!("sha256:{}", "0".repeat(64)));
    let forged = commit_event(repo, &climbing);
    assert_gate_says(
        repo,
        "malformed-evidence",
        "`../outside.json` is not a clean repository-relative path",
    );
    std::fs::remove_file(forged).unwrap();

    // Modify non-empty value -> digest mismatch -> stale-evidence.
    write_file(
        repo,
        "artifacts/receipt.json",
        r#"{"class":"A","refs":{"items":["tampered"]}}"#,
    );
    let stale_gate = run(repo, &["gate", "check", "--json"]);
    assert_eq!(stale_gate.status.code(), Some(1));
    assert!(
        json(&stale_gate)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "stale-evidence"),
        "expected stale-evidence on digest mismatch: {}",
        text(&stale_gate)
    );

    // Corrupt required key -> malformed-evidence.
    write_file(
        repo,
        "artifacts/receipt.json",
        r#"{"class":"A","refs":{"items":[]}}"#,
    );
    let mal_gate = run(repo, &["gate", "check", "--json"]);
    assert_eq!(mal_gate.status.code(), Some(1));
    assert!(
        json(&mal_gate)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"),
        "expected malformed-evidence on corrupted requiredKey: {}",
        text(&mal_gate)
    );

    // Delete file -> stale-evidence.
    std::fs::remove_file(repo.join("artifacts/receipt.json")).unwrap();
    let del_gate = run(repo, &["gate", "check", "--json"]);
    assert_eq!(del_gate.status.code(), Some(1));
    assert!(
        json(&del_gate)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "stale-evidence"),
        "expected stale-evidence on deleted artifact: {}",
        text(&del_gate)
    );
}

/// `canon gate check` fails with a violation of `class` whose message holds `words`.
fn assert_gate_says(repo: &Path, class: &str, words: &str) {
    let gate = run(repo, &["gate", "check", "--json"]);
    assert_eq!(gate.status.code(), Some(1), "{}", text(&gate));
    let doc = json(&gate);
    let said = doc["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["class"] == class && v["message"].as_str().unwrap_or_default().contains(words));
    assert!(said, "no {class} saying {words:?}: {}", text(&gate));
}

#[cfg(unix)]
fn assert_symlink_escape(repo: &Path) {
    let outside = TempDir::new().expect("outside dir");
    let secret_file = outside.path().join("outside.json");
    std::fs::write(&secret_file, r#"{"class":"A","refs":{"items":["x"]}}"#).unwrap();
    std::fs::create_dir_all(repo.join("artifacts")).unwrap();
    std::os::unix::fs::symlink(&secret_file, repo.join("artifacts/escape.json")).unwrap();
    let sym_out = run(
        repo,
        &[
            "workflows",
            "done",
            "chg-one",
            "--workflow",
            "artifact-wf@1.0.0",
            "--step",
            "prepare",
            "--evidence",
            "artifacts/escape.json",
            "--actor",
            "doer",
            "--session",
            "sess-1",
            "--json",
        ],
    );
    assert_eq!(
        sym_out.status.code(),
        Some(2),
        "symlink escape must fail: {}",
        text(&sym_out)
    );
    assert_eq!(
        json(&sym_out)["error"]["reason"],
        "WORKFLOW_EVIDENCE_MISSING"
    );
}

// ---------------------------------------------------------------------------
// F4: workflow.diff-gate.01 & workflow.diff-gate.02
// ---------------------------------------------------------------------------

fn feature_brief(touches: &str, materials: &str, extra_section: &str) -> String {
    format!(
        "---\n\
         touches: [{touches}]\n\
         ---\n\
         # Feature Brief\n\n\
         ## Intent\n\n\
         Provide a clear behavior for users.\n\n\
         ## Desired outcome\n\n\
         Users get consistent feedback. ==**Every flow works reliably.**==\n\n\
         ## User flow\n\n\
         1. F1 User opens the view and confirms the action.\n\n\
         ## Step detail\n\n\
         ### F1 Open and confirm\n\n\
         The action completes cleanly. ==**Invalid inputs fail closed.**==\n\n\
         ## Acceptance\n\n\
         - F1: valid input succeeds and invalid input fails closed.\n\n\
         ## Questions and assumptions\n\n\
         None.\n\n\
         ## Out of scope\n\n\
         Unrelated screens.\n\n\
         {materials}\
         {extra_section}"
    )
}

/// brief.contract.34 (F1, failure path): a path the approval read and the brief then dropped still requires its workflow, and
/// the violation names it.
#[test]
fn brief_contract_34_a_path_dropped_after_the_approval_still_requires_its_workflow() {
    let wf = r"schema: workflow/1
id: ui-check
version: 1.0.0
title: UI Check
steps:
  - id: verify-ui
    title: Verify UI
    requires: []
    evidence: { required: false, kind: path }
    next: []
";
    let extra = r#"workflows:
  root: workflows
  triggers:
    - id: ui-surface
      paths: ["apps/**/web/*.tsx"]
      require_workflows: ["ui-check@1.0.0"]
"#;
    let dir = init_workflow_repo(extra, &[("workflows/ui-check/1.0.0.yaml", wf)], None);
    let repo = dir.path();
    let brief = ".canon/changes/chg-one/brief.md";
    write_file(repo, brief, &feature_brief("apps/app/web/view.tsx", "", ""));
    let approved = run(
        repo,
        &[
            "briefs",
            "approve",
            "chg-one",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    assert!(approved.status.success(), "{}", text(&approved));
    write_file(repo, brief, &feature_brief("", "", ""));
    let gate = run(repo, &["gate", "check", "--change", "chg-one", "--json"]);
    assert!(
        json(&gate)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |v| v["subject"] == "workflow chg-one:ui-check@1.0.0:verify-ui"
                    && v["message"]
                        .as_str()
                        .is_some_and(|m| m.contains("apps/app/web/view.tsx"))
            ),
        "{}",
        text(&gate)
    );
}

#[test]
fn workflow_diff_gate_01_diff_check_and_conditional_brief_refs_pass() {
    let wf = r"schema: workflow/1
id: ui-check
version: 1.0.0
title: UI Check
steps:
  - id: verify-ui
    title: Verify UI
    requires: []
    evidence: { required: false, kind: path }
    next: []
";
    let extra = r#"workflows:
  root: workflows
  triggers:
    - id: ui-surface
      paths: ["apps/**/web/*.tsx"]
      require_workflows: ["ui-check@1.0.0"]
briefs:
  require_refs:
    conditional:
      - id: ui-refs
        when_touches: ["apps/**/web/*.tsx"]
        design:
          paths: ["docs/design/*.md"]
          anchor: true
        required_sections: ["Visual references"]
"#;
    let dir = init_workflow_repo(extra, &[("workflows/ui-check/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    write_file(
        repo,
        "docs/design/composer.md",
        "# Composer\n\n## States {#states}\n\nDetails.\n",
    );

    // 1. Matching brief with design link + anchor and required section passes `briefs check`.
    write_file(
        repo,
        ".canon/changes/chg-one/brief.md",
        &feature_brief(
            "apps/app/web/view.tsx",
            "## Materials\n\n- [states](docs/design/composer.md#states)\n\n",
            "## Visual references\n\n- Captured before/after states.\n",
        ),
    );
    let b_ok = run(repo, &["briefs", "check", "chg-one", "--json"]);
    assert!(
        b_ok.status.success(),
        "matching brief with refs must pass: {}",
        text(&b_ok)
    );

    // 2. Non-matching brief skips conditional rule completely.
    let ch2 = run(
        repo,
        &[
            "changes",
            "create",
            "--id",
            "chg-backend",
            "--subject",
            "ui",
            "--title",
            "Backend Only",
            "--actor",
            "p1",
            "--session",
            "sp1",
        ],
    );
    assert!(ch2.status.success(), "ch2: {}", text(&ch2));
    write_file(
        repo,
        ".canon/changes/chg-backend/brief.md",
        &feature_brief("crates/core/lib.rs", "", ""),
    );
    let b_skip = run(repo, &["briefs", "check", "chg-backend", "--json"]);
    assert!(
        b_skip.status.success(),
        "non-matching brief must skip conditional rule: {}",
        text(&b_skip)
    );

    // 3. Diff touching matching UI file passes `canon gate check --diff <base>..HEAD --change chg-one` once workflow completes.
    let base_sha = git(repo, &["rev-parse", "HEAD"]);
    write_file(
        repo,
        "apps/app/web/view.tsx",
        "export const View = () => null;\n",
    );
    assert!(
        run(
            repo,
            &[
                "workflows",
                "done",
                "chg-one",
                "--workflow",
                "ui-check@1.0.0",
                "--step",
                "verify-ui",
                "--actor",
                "impl",
                "--session",
                "s-impl",
            ],
        )
        .status
        .success()
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "ui change with workflow"]);

    let gate = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{base_sha}..HEAD"),
            "--change",
            "chg-one",
            "--json",
        ],
    );
    assert!(
        gate.status.success(),
        "diff gate must pass once triggered workflow completes: {}",
        text(&gate)
    );
}

#[test]
fn workflow_diff_gate_02_diff_failures_flag_injection_and_conditional_brief_blockers() {
    let wf = r"schema: workflow/1
id: ui-check
version: 1.0.0
title: UI Check
steps:
  - id: verify-ui
    title: Verify UI
    requires: []
    evidence: { required: false, kind: path }
    next: []
";
    let extra = r#"workflows:
  root: workflows
  triggers:
    - id: ui-surface
      paths: ["apps/**/web/*.tsx"]
      require_workflows: ["ui-check@1.0.0"]
briefs:
  require_refs:
    conditional:
      - id: ui-refs
        when_touches: ["apps/**/web/*.tsx"]
        design:
          paths: ["docs/design/*.md"]
          anchor: true
        required_sections: ["Visual references"]
"#;
    let dir = init_workflow_repo(extra, &[("workflows/ui-check/1.0.0.yaml", wf)], None);
    let repo = dir.path();

    // 1. Diff matches trigger with NO change in diff -> uncovered-cell.
    let base_sha = git(repo, &["rev-parse", "HEAD"]);
    write_file(
        repo,
        "apps/app/web/card.tsx",
        "export const Card = () => null;\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "ui without change"]);

    let no_change = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{base_sha}..HEAD"),
            "--json",
        ],
    );
    assert_eq!(
        no_change.status.code(),
        Some(1),
        "missing change must fail: {}",
        text(&no_change)
    );
    assert!(
        json(&no_change)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |v| v["class"] == "uncovered-cell" && v["subject"] == "workflow trigger:ui-surface"
            ),
        "expected trigger uncovered-cell: {}",
        text(&no_change)
    );

    // 2. Invalid revision range AND flag-like injection (`--output=...`) fail closed with GATE_DIFF_INVALID (exit 2).
    let bad_rev = run(
        repo,
        &["gate", "check", "--diff", "nonexistent..HEAD", "--json"],
    );
    assert_eq!(
        bad_rev.status.code(),
        Some(2),
        "bad rev must exit 2: {}",
        text(&bad_rev)
    );
    assert_eq!(json(&bad_rev)["error"]["code"], "GATE_DIFF_INVALID");

    let flag_inj = run(
        repo,
        &["gate", "check", "--diff=--output=pwned.txt", "--json"],
    );
    assert_eq!(
        flag_inj.status.code(),
        Some(2),
        "flag injection must exit 2: {}",
        text(&flag_inj)
    );
    assert_eq!(json(&flag_inj)["error"]["code"], "GATE_DIFF_INVALID");
    assert!(
        !repo.join("pwned.txt").exists(),
        "git option injection must never create files"
    );

    // 3. Matching brief omitting required design link and section emits `brief.conditional-ref` blocker.
    write_file(
        repo,
        ".canon/changes/chg-one/brief.md",
        &feature_brief("apps/app/web/card.tsx", "", ""),
    );
    let b_fail = run(repo, &["briefs", "check", "chg-one", "--json"]);
    assert_eq!(
        b_fail.status.code(),
        Some(1),
        "missing conditional refs must block: {}",
        text(&b_fail)
    );
    let bdoc = json(&b_fail);
    let findings = bdoc["data"]["findings"].as_array().expect("findings");
    assert!(
        findings
            .iter()
            .any(|f| f["rule"] == "brief.conditional-ref" && f["level"] == "error"),
        "expected brief.conditional-ref blocker: {bdoc}"
    );

    // 4. Piggybacking a completed change via `.canon/changes/<slug>/tasks.md` MUST NOT satisfy `--diff` auto-candidate lookup.
    assert!(
        run(
            repo,
            &[
                "workflows",
                "done",
                "chg-one",
                "--workflow",
                "ui-check@1.0.0",
                "--step",
                "verify-ui",
                "--actor",
                "impl-1",
                "--session",
                "s-impl-1",
            ],
        )
        .status
        .success()
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "complete chg-one"]);
    let pre_piggy = git(repo, &["rev-parse", "HEAD"]);
    write_file(
        repo,
        "apps/app/web/card2.tsx",
        "export const Card2 = () => null;\n",
    );
    write_file(repo, ".canon/changes/chg-one/tasks.md", "- trivial edit\n");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "piggyback tasks.md"]);
    let piggy = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{pre_piggy}..HEAD"),
            "--json",
        ],
    );
    assert_eq!(
        piggy.status.code(),
        Some(1),
        "tasks.md piggyback must not satisfy diff trigger: {}",
        text(&piggy)
    );
    assert!(
        json(&piggy)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |v| v["class"] == "uncovered-cell" && v["subject"] == "workflow trigger:ui-surface"
            ),
        "expected trigger uncovered-cell on tasks.md piggyback: {}",
        text(&piggy)
    );

    // 5. Closed (`set_aside`) change MUST be excluded from `--diff` auto-candidates AND fail closed under explicit `--change`.
    let defer_out = run(
        repo,
        &[
            "changes",
            "defer",
            "chg-one",
            "--reason",
            "superseded",
            "--ref",
            "test-ref",
            "--approver",
            "alice",
        ],
    );
    assert!(
        defer_out.status.success(),
        "defer chg-one: {}",
        text(&defer_out)
    );
    let closed_explicit = run(repo, &["gate", "check", "--change", "chg-one", "--json"]);
    assert_eq!(
        closed_explicit.status.code(),
        Some(1),
        "closed explicit --change must fail gate: {}",
        text(&closed_explicit)
    );
    assert!(
        json(&closed_explicit)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"
                && v["message"].as_str().unwrap_or("").contains("closed")),
        "expected malformed-evidence on closed explicit --change: {}",
        text(&closed_explicit)
    );

    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "defer chg-one"]);
    let pre_closed_diff = git(repo, &["rev-parse", "HEAD"]);
    write_file(
        repo,
        "apps/app/web/card3.tsx",
        "export const Card3 = () => null;\n",
    );
    write_file(
        repo,
        ".canon/changes/chg-one/brief.md",
        &feature_brief("apps/app/web/card3.tsx", "", ""),
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "touch closed brief in diff"]);
    let closed_auto = run(
        repo,
        &[
            "gate",
            "check",
            "--diff",
            &format!("{pre_closed_diff}..HEAD"),
            "--json",
        ],
    );
    assert_eq!(
        closed_auto.status.code(),
        Some(1),
        "closed change brief.md must not satisfy diff trigger: {}",
        text(&closed_auto)
    );
    assert!(
        json(&closed_auto)["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |v| v["class"] == "uncovered-cell" && v["subject"] == "workflow trigger:ui-surface"
            ),
        "expected trigger uncovered-cell when only closed change is in diff: {}",
        text(&closed_auto)
    );
}
