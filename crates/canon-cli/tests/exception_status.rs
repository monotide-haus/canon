//! Integration tests for exception statuses (`adopted`, `hotfixed`), surface reviews
//! (`canon reviews surface`), meaning-based `surface-review-stale`, `hotfix.max_pir_days`,
//! `hotfix-pir-overdue` subject scoping, PIR restoration, and `StepState::Skipped`.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;

use canon_model::{
    Actor, ChangeId, Envelope, HotfixInfo, RecordKind, RoleId, Subject, SubjectId, SubjectStatus,
    WorkflowEvent, WorkflowEventId, WorkflowEventKind,
};
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration, Utc};
use serde_json::Value;
use tempfile::TempDir;

fn run_canon(repo: &Path, args: &[&str]) -> std::process::Output {
    hermetic::canon()
        .current_dir(repo)
        .env_remove("CANON_SESSION")
        .env_remove("PI_SESSION_ID")
        .env_remove("CLAUDE_SESSION_ID")
        .env_remove("ANTIGRAVITY_CONVERSATION_ID")
        .args(args)
        .output()
        .expect("spawn canon")
}

fn run_canon_json(repo: &Path, args: &[&str]) -> (i32, Value) {
    let mut full: Vec<&str> = args.to_vec();
    full.push("--json");
    let out = run_canon(repo, &full);
    let code = out.status.code().unwrap_or(-1);
    let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "expected JSON from {:?} (exit {code}): {e}\nstdout: {}\nstderr: {}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, body)
}

fn git(repo: &Path, args: &[&str]) {
    GitCall::new(repo)
        .args(args)
        .run()
        .unwrap_or_else(|e| panic!("git {args:?} failed: {e}"));
}

fn init_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, _) = run_canon_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "canon init must succeed");
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/login.rs"), "pub fn login() {}\n").unwrap();
    std::fs::write(dir.path().join("src/other.rs"), "pub fn other() {}\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "initial"]);
    dir
}

#[test]
fn adopted_requires_passing_surface_review_and_records_skipped_steps() {
    let dir = init_repo();
    let (code, _) = run_canon_json(
        dir.path(),
        &[
            "subjects", "create", "--id", "login", "--domain", "core", "--title", "Login",
        ],
    );
    assert_eq!(code, 0);

    // Adopting without --reason is refused with SUBJECT_REASON_REQUIRED.
    let (code, body) = run_canon_json(
        dir.path(),
        &["subjects", "move", "login", "--to", "adopted"],
    );
    assert_eq!(code, 2);
    assert_eq!(body["error"]["code"], "SUBJECT_REASON_REQUIRED");

    // Adopting with --reason but without a surface review is refused (exit 2).
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "login",
            "--to",
            "adopted",
            "--reason",
            "pre-canon baseline",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "SUBJECT_APPROVAL_REQUIRED");

    // Surface review validation: pass + not-shown is refused.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "auth",
            "--subjects",
            "login",
            "--verdict",
            "pass",
            "--fidelity",
            "not-shown",
            "--actor",
            "reviewer-1",
            "--session",
            "rev-s1",
            "--note",
            "could not open",
        ],
    );
    assert_eq!(code, 2);
    assert_eq!(body["error"]["code"], "INPUT_INVALID");

    // Surface review with fidelity=partly does NOT qualify for adopted.
    let (code, _) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "auth",
            "--subjects",
            "login",
            "--verdict",
            "pass",
            "--fidelity",
            "partly",
            "--actor",
            "reviewer-1",
            "--session",
            "rev-s1",
            "--note",
            "only saw happy path",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "login",
            "--to",
            "adopted",
            "--reason",
            "pre-canon baseline",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "SUBJECT_APPROVAL_REQUIRED");

    // Full passing surface review (verdict=pass, fidelity=shown) unblocks adopted.
    let (code, sr) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "auth",
            "--subjects",
            "login",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--code-scope",
            "src/login.rs",
            "--actor",
            "reviewer-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0);
    assert_eq!(sr["data"]["surface"], "auth");
    assert_eq!(sr["data"]["verdict"], "pass");
    assert_eq!(sr["data"]["fidelity"], "shown");

    let (code, _) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "login",
            "--to",
            "adopted",
            "--reason",
            "pre-canon baseline",
        ],
    );
    assert_eq!(code, 0);

    // Honest step status reports skipped (never done) for pre-adopted steps.
    let (code, got) = run_canon_json(dir.path(), &["subjects", "get", "login"]);
    assert_eq!(code, 0, "{got:#}");
    assert_eq!(got["data"]["status"], "adopted", "{got:#}");
    let steps = got["data"]["steps"].as_array().expect("steps array");
    for step_name in ["proposed", "specced", "building", "verifying"] {
        let entry = steps
            .iter()
            .find(|s| s["step"] == step_name)
            .unwrap_or_else(|| panic!("missing step {step_name} in {steps:?}"));
        assert_eq!(entry["state"], "skipped", "{step_name}: {entry:#}");
    }
    let adopted_step = steps
        .iter()
        .find(|s| s["step"] == "adopted")
        .expect("adopted step");
    assert_eq!(adopted_step["state"], "current");
}

#[test]
fn surface_review_staleness_is_meaning_based_not_commit_count() {
    let dir = init_repo();
    let (code, _) = run_canon_json(
        dir.path(),
        &[
            "subjects", "create", "--id", "login", "--domain", "core", "--title", "Login",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "auth",
            "--subjects",
            "login",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--code-scope",
            "src/login.rs",
            "--actor",
            "reviewer-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0);

    // Several unrelated commits do NOT stale the surface review.
    for i in 0..3 {
        std::fs::write(
            dir.path().join("src/other.rs"),
            format!("pub fn other() {{ let _ = {i}; }}\n"),
        )
        .unwrap();
        git(dir.path(), &["add", "src/other.rs"]);
        git(
            dir.path(),
            &["commit", "-q", "-m", &format!("unrelated {i}")],
        );
    }
    let (code, gate) = run_canon_json(dir.path(), &["gate", "check"]);
    assert_eq!(code, 0, "{gate:#}");
    let stale_before = gate["data"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(gate["data"]["warnings"].as_array().into_iter().flatten())
        .any(|v| v["reason"] == "surface-review-stale");
    assert!(
        !stale_before,
        "unrelated commits must never stale a surface review: {gate:#}"
    );

    // Modifying a path matching code_scopes DOES emit surface-review-stale (default level: warn -> data.warnings).
    std::fs::write(
        dir.path().join("src/login.rs"),
        "pub fn login() { /* changed */ }\n",
    )
    .unwrap();
    git(dir.path(), &["add", "src/login.rs"]);
    git(dir.path(), &["commit", "-q", "-m", "touch login"]);

    let (_code, gate) = run_canon_json(dir.path(), &["gate", "check"]);
    let stale_after = gate["data"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(gate["data"]["warnings"].as_array().into_iter().flatten())
        .any(|v| v["reason"] == "surface-review-stale");
    assert!(
        stale_after,
        "changing a file matching surface code_scopes must emit surface-review-stale: {gate:#}"
    );
}

#[test]
fn hotfix_pir_cap_overdue_scoping_and_restoration() {
    let dir = init_repo();
    let (code, _) = run_canon_json(
        dir.path(),
        &[
            "subjects", "create", "--id", "checkout", "--domain", "core", "--title", "Checkout",
        ],
    );
    assert_eq!(code, 0);

    // --pir-days > 7 (hard cap) is refused by the argument domain (INPUT_INVALID).
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "checkout",
            "--to",
            "hotfixed",
            "--reason",
            "prod outage",
            "--pir-days",
            "8",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "INPUT_INVALID");

    // Entering hotfixed with --pir-days 3 records prior_status = proposed and pir_due_at.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "checkout",
            "--to",
            "hotfixed",
            "--reason",
            "prod outage",
            "--pir-days",
            "3",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    let (code, got) = run_canon_json(dir.path(), &["subjects", "get", "checkout"]);
    assert_eq!(code, 0, "{got:#}");
    assert_eq!(got["data"]["status"], "hotfixed", "{got:#}");
    assert_eq!(got["data"]["hotfix"]["prior_status"], "proposed", "{got:#}");
    let steps = got["data"]["steps"].as_array().expect("steps array");
    let pir_step = steps.iter().find(|s| s["step"] == "pir").expect("pir step");
    assert_eq!(pir_step["state"], "todo");

    // Attempting PIR restoration without post-hotfix evidence/review is refused (exit 2).
    let (code, body) = run_canon_json(
        dir.path(),
        &["subjects", "move", "checkout", "--to", "proposed"],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "SUBJECT_APPROVAL_REQUIRED");

    // Recording a post-hotfix passing surface review allows PIR restoration back to prior_status.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "checkout-flow",
            "--subjects",
            "checkout",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "reviewer-2",
            "--session",
            "rev-s2",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    let (code, body) = run_canon_json(
        dir.path(),
        &["subjects", "move", "checkout", "--to", "proposed"],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, got) = run_canon_json(dir.path(), &["subjects", "get", "checkout"]);
    assert_eq!(code, 0, "{got:#}");
    assert_eq!(got["data"]["status"], "proposed", "{got:#}");
    assert!(got["data"]["hotfix"].is_null(), "{got:#}");

    // Overdue hotfix PIR emits blocking violation scoped strictly to that subject.
    let mut overdue_subject = Subject::new(
        Envelope::current(
            RecordKind::Subject,
            Utc::now(),
            Actor::new("oncall", RoleId::parse("implementer").unwrap()),
        ),
        SubjectId::parse("checkout").unwrap(),
        "Checkout",
        "Checkout",
        "core",
        SubjectStatus::Hotfixed,
        RoleId::parse("implementer").unwrap(),
    );
    overdue_subject.hotfix = Some(HotfixInfo {
        prior_status: SubjectStatus::Shipped,
        change_id: None,
        pir_due_at: Utc::now() - Duration::hours(1),
        reason: "expired pir".into(),
        actor: Actor::new_unattributed("oncall"),
    });
    let tier = GitTier::new(dir.path().join(".canon/ledger"));
    tier.write(&overdue_subject).unwrap();

    let (code, gate) = run_canon_json(dir.path(), &["gate", "check"]);
    assert_eq!(code, 1);
    let pir_violations: Vec<&Value> = gate["data"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["reason"] == "hotfix-pir-overdue")
        .collect();
    assert_eq!(pir_violations.len(), 1);
    assert_eq!(pir_violations[0]["subject"], "checkout");
}

fn write_rel(repo: &Path, rel: &str, content: &str) {
    let target = repo.join(rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(target, content).unwrap();
}

fn git_head(repo: &Path) -> String {
    GitCall::new(repo)
        .args(["rev-parse", "HEAD"])
        .run()
        .unwrap()
        .stdout_trimmed()
}

#[test]
fn legacy_subject_without_workflow_records_exempts_surface_review_tag_and_records_reason() {
    let dir = init_repo();
    write_rel(
        dir.path(),
        "canon.yaml",
        "storage:\n  mode: local\nworkflows:\n  root: workflows\n  required: true\n",
    );
    write_rel(
        dir.path(),
        "workflows/delivery/1.0.0.yaml",
        "schema: workflow/1\nid: delivery\nversion: 1.0.0\ntitle: Delivery\nsteps:\n  - {id: build, title: Build, requires: [], evidence: {required: false, kind: path}, next: []}\n",
    );
    let (code, body) = run_canon_json(dir.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "{body:#}");

    // Legacy subject: change has zero workflow events and no brief workflow tag.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "create",
            "--id",
            "legacy-svc",
            "--domain",
            "core",
            "--title",
            "Legacy",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "changes",
            "create",
            "--id",
            "legacy-change",
            "--subject",
            "legacy-svc",
            "--title",
            "Legacy change",
            "--actor",
            "author-1",
            "--session",
            "author-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // Independent surface review without --workflow/--step succeeds and records workflowExemptReason.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "legacy-api",
            "--subjects",
            "legacy-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "reviewer-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    assert!(
        body["data"]["workflowExemptReason"]
            .as_str()
            .is_some_and(|s| s.contains("legacy-no-workflow-records")),
        "{body:#}"
    );

    // Adopting legacy-svc succeeds with that passing shown surface review.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "move",
            "legacy-svc",
            "--to",
            "adopted",
            "--reason",
            "Legacy verified live",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // A subject whose change HAS a workflow event is NOT exempted and still refuses with WORKFLOW_REQUIRED.
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects",
            "create",
            "--id",
            "modern-svc",
            "--domain",
            "core",
            "--title",
            "Modern",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "changes",
            "create",
            "--id",
            "modern-change",
            "--subject",
            "modern-svc",
            "--title",
            "Modern change",
            "--actor",
            "author-2",
            "--session",
            "author-s2",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "workflows",
            "done",
            "modern-change",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "build",
            "--actor",
            "author-2",
            "--session",
            "author-s2",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "modern-api",
            "--subjects",
            "modern-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "reviewer-2",
            "--session",
            "rev-s2",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORKFLOW_REQUIRED", "{body:#}");
}

#[test]
fn surface_review_code_scope_uses_canon_code_commit_and_triple_dot_diff() {
    let dir = init_repo();
    let commit_a = git_head(dir.path());

    write_rel(dir.path(), "src/app.rs", "pub fn app() -> u32 { 1 }\n");
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &["commit", "-q", "-m", "commit B modifies src/app.rs"],
    );
    let commit_b = git_head(dir.path());

    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "subjects", "create", "--id", "app-svc", "--domain", "core", "--title", "App",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // Record surface review at commit_b with --code-scope src/app.rs
    let (code, body) = run_canon_json(
        dir.path(),
        &[
            "reviews",
            "surface",
            "app-surface",
            "--subjects",
            "app-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--code-scope",
            "src/app.rs",
            "--rev",
            &commit_b,
            "--actor",
            "reviewer-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // Simulate canon-server where local git HEAD stays frozen at old commit_a while CANON_CODE_COMMIT = commit_b.
    git(dir.path(), &["update-ref", "--no-deref", "HEAD", &commit_a]);

    let out = hermetic::canon()
        .args(["gate", "check", "--json"])
        .current_dir(dir.path())
        .env("CANON_CODE_COMMIT", &commit_b)
        .output()
        .unwrap();
    let gate: Value = serde_json::from_slice(&out.stdout).unwrap();
    let stale: Vec<&Value> = gate["data"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["reason"] == "surface-review-stale")
        .collect();
    assert!(
        stale.is_empty(),
        "must not be stale when CANON_CODE_COMMIT == pin: {gate:#}"
    );

    // Transition to adopted succeeds under CANON_CODE_COMMIT = commit_b.
    let out = hermetic::canon()
        .args([
            "subjects",
            "move",
            "app-svc",
            "--to",
            "adopted",
            "--reason",
            "Verified at commit B",
            "--json",
        ])
        .current_dir(dir.path())
        .env("CANON_CODE_COMMIT", &commit_b)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // Now advance commit_c modifying src/app.rs and check with CANON_CODE_COMMIT = commit_c -> MUST be stale!
    git(dir.path(), &["checkout", "-q", "main"]);
    write_rel(dir.path(), "src/app.rs", "pub fn app() -> u32 { 2 }\n");
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &["commit", "-q", "-m", "commit C modifies src/app.rs"],
    );
    let commit_c = git_head(dir.path());
    git(dir.path(), &["update-ref", "--no-deref", "HEAD", &commit_a]);

    let out = hermetic::canon()
        .args(["gate", "check", "--json"])
        .current_dir(dir.path())
        .env("CANON_CODE_COMMIT", &commit_c)
        .output()
        .unwrap();
    let gate_c: Value = serde_json::from_slice(&out.stdout).unwrap();
    let stale_c: Vec<&Value> = gate_c["data"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(gate_c["data"]["warnings"].as_array().into_iter().flatten())
        .filter(|v| v["reason"] == "surface-review-stale")
        .collect();
    assert_eq!(
        stale_c.len(),
        1,
        "must flag stale after commit C touched src/app.rs: {gate_c:#}"
    );
}

#[test]
fn adopted_checks_attached_workflows_waives_newer_version_and_reports_guard_accurately() {
    let dir = init_repo();
    let root = dir.path();

    // Configure policy with review-missing + open-blocker on so report_review_guard prints its stderr lines.
    write_rel(
        root,
        ".canon/policy.yaml",
        "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n",
    );
    // Configure two workflow versions: flow@1.0.0 (1 step: plan) and flow@2.0.0 (2 steps: plan, verify).
    write_rel(
        root,
        "canon.yaml",
        "storage:\n  mode: local\nworkflows:\n  root: .canon/workflows\n  triggers:\n    - id: critical-v2\n      paths: [\"src/critical/**\"]\n      require_workflows: [\"flow@2.0.0\"]\n",
    );
    write_rel(
        root,
        ".canon/workflows/flow/1.0.0.yaml",
        "schema: workflow/1\nid: flow\nversion: 1.0.0\ntitle: Flow v1\nsteps:\n  - id: plan\n    title: Plan\n    evidence:\n      required: false\n      kind: path\n    next: []\n",
    );
    write_rel(
        root,
        ".canon/workflows/flow/2.0.0.yaml",
        "schema: workflow/1\nid: flow\nversion: 2.0.0\ntitle: Flow v2\nsteps:\n  - id: plan\n    title: Plan\n    evidence:\n      required: false\n      kind: path\n    next: [verify]\n  - id: verify\n    title: Verify\n    skippable: false\n    evidence:\n      required: false\n      kind: path\n    next: []\n",
    );
    let (code, body) = run_canon_json(root, &["workflows", "lock"]);
    assert_eq!(code, 0, "{body:#}");

    // Subject 1: legacy subject with zero attached workflow records -> adoption still succeeds and stderr says `ran surface-review` & `ran open-blocker`.
    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "legacy-svc",
            "--domain",
            "core",
            "--title",
            "Legacy",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "legacy-ch",
            "--subject",
            "legacy-svc",
            "--title",
            "Legacy change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "core-surface",
            "--subjects",
            "legacy-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
            "--note",
            "verified",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let out = hermetic::canon()
        .args([
            "subjects",
            "move",
            "legacy-svc",
            "--to",
            "adopted",
            "--reason",
            "legacy exemption",
        ])
        .current_dir(root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "legacy subject with zero workflows must still adopt: {stderr}"
    );
    assert!(
        stderr.contains("ran surface-review") && stderr.contains("ran open-blocker"),
        "stderr must report surface-review and open-blocker ran: {stderr}"
    );
    assert!(
        !stderr.contains("skipped unreviewed-promotion")
            && !stderr.contains("skipped open-blocker"),
        "stderr must not report skipped guards on adopted: {stderr}"
    );

    // Subject 2: original/only attached workflow (flow@2.0.0) has unfinished step `verify` -> refused even with `--override-reason`.
    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "unfinished-svc",
            "--domain",
            "core",
            "--title",
            "Unfinished",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "unfinished-ch",
            "--subject",
            "unfinished-svc",
            "--title",
            "Unfinished change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "unfinished-ch",
            "--workflow",
            "flow@2.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "core-surface-2",
            "--subjects",
            "unfinished-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s2",
            "--note",
            "verified",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "unfinished-svc",
            "--to",
            "adopted",
            "--reason",
            "trying to bypass",
            "--override-reason",
            "cannot waive original workflow",
        ],
    );
    assert_eq!(
        code, 2,
        "unfinished original attached workflow must refuse --to adopted even with --override-reason: {body:#}"
    );
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("verify"),
        "refusal must name unfinished step `verify`: {body:#}"
    );

    // Subject 3: completed earlier version (flow@1.0.0) + pending later version (flow@2.0.0)
    // -> refused without `--override-reason`, succeeds with `--override-reason`, and records `status_override.waived`.
    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "upgraded-svc",
            "--domain",
            "core",
            "--title",
            "Upgraded",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "upgraded-ch",
            "--subject",
            "upgraded-svc",
            "--title",
            "Upgraded change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "upgraded-ch",
            "--workflow",
            "flow@1.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "upgraded-ch",
            "--workflow",
            "flow@2.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "core-surface-3",
            "--subjects",
            "upgraded-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s3",
            "--note",
            "verified",
        ],
    );
    assert_eq!(code, 0);

    // Without --override-reason -> refused
    let (code, body) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "upgraded-svc",
            "--to",
            "adopted",
            "--reason",
            "adopting upgraded",
        ],
    );
    assert_eq!(
        code, 2,
        "later-attached pending workflow version must require --override-reason: {body:#}"
    );

    // With --override-reason -> succeeds and structurally records waived workflow step in status_override
    let (code, body) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "upgraded-svc",
            "--to",
            "adopted",
            "--reason",
            "adopting upgraded",
            "--override-reason",
            "flow@1.0.0 already completed all steps",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, got) = run_canon_json(root, &["subjects", "get", "upgraded-svc"]);
    assert_eq!(code, 0, "{got:#}");
    assert_eq!(got["data"]["status"], "adopted");
    let waived = got["data"]["status_override"]["waived"]
        .as_array()
        .expect("status_override.waived must be recorded");
    assert!(
        waived
            .iter()
            .any(|w| w["subject"] == "workflow upgraded-ch:flow@2.0.0:verify"),
        "waived must record unfinished later-version step structurally: {got:#}"
    );

    // Subject 4: MalformedEvidence (`WORKFLOW_STEP_NOT_SKIPPABLE`) on a triggered newer version
    // stays blocking even with `--override-reason` when an earlier version completed.
    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "skip-blocked-svc",
            "--domain",
            "core",
            "--title",
            "Skip blocked",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "skip-blocked-ch",
            "--subject",
            "skip-blocked-svc",
            "--title",
            "Skip blocked change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    write_rel(
        root,
        ".canon/changes/skip-blocked-ch/brief.md",
        "---\nkind: chore\ntouches:\n  - src/critical/guard.rs\n---\n# Skip blocked\n",
    );
    let (code, body) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "skip-blocked-ch",
            "--workflow",
            "flow@1.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, body) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "skip-blocked-ch",
            "--workflow",
            "flow@2.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let mut skipped_ev = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("op", RoleId::parse("implementer").unwrap()),
        ),
        WorkflowEventId::parse("01J00000000000000000000001").unwrap(),
        ChangeId::parse("skip-blocked-ch").unwrap(),
        3,
        WorkflowEventKind::Skip,
    );
    skipped_ev.workflow = Some("flow@2.0.0".into());
    skipped_ev.step = Some("verify".into());
    skipped_ev.rationale = Some("attempting to skip non-skippable step".into());
    let tier = GitTier::new(root.join(".canon/ledger"));
    tier.write(&skipped_ev).unwrap();

    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "core-surface-4",
            "--subjects",
            "skip-blocked-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s4",
            "--note",
            "verified",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "skip-blocked-svc",
            "--to",
            "adopted",
            "--reason",
            "trying to adopt over non-skippable skip",
            "--override-reason",
            "flow@1.0.0 completed",
        ],
    );
    assert_eq!(
        code, 2,
        "WORKFLOW_STEP_NOT_SKIPPABLE on triggered newer version must stay blocking even with --override-reason: {body:#}"
    );
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("WORKFLOW_STEP_NOT_SKIPPABLE"),
        "refusal must surface WORKFLOW_STEP_NOT_SKIPPABLE: {body:#}"
    );
}

#[test]
fn adopted_pre_cutoff_change_waives_unfinished_workflow_when_surface_passed() {
    let dir = init_repo();
    let root = dir.path();

    // Set `works_since` in the future so changes created now are pre-cutoff.
    write_rel(
        root,
        "canon.yaml",
        "storage:\n  mode: local\nworkflows:\n  root: .canon/workflows\n  works_since: \"2099-01-01T00:00:00Z\"\n",
    );
    write_rel(
        root,
        ".canon/workflows/flow/1.0.0.yaml",
        "schema: workflow/1\nid: flow\nversion: 1.0.0\ntitle: Flow v1\nsteps:\n  - id: plan\n    title: Plan\n    evidence:\n      required: false\n      kind: path\n    next: [verify]\n  - id: verify\n    title: Verify\n    skippable: false\n    evidence:\n      required: false\n      kind: path\n    next: []\n",
    );
    let (code, body) = run_canon_json(root, &["workflows", "lock"]);
    assert_eq!(code, 0, "{body:#}");

    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "pre-cutoff-svc",
            "--domain",
            "core",
            "--title",
            "Pre-cutoff service",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "pre-cutoff-ch",
            "--subject",
            "pre-cutoff-svc",
            "--title",
            "Pre-cutoff change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    // Start workflow but leave `verify` unfinished.
    let (code, body) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "pre-cutoff-ch",
            "--workflow",
            "flow@1.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // Case 2 (SEN): without surface review, pre-cutoff adoption MUST still be blocked even with `--override-reason`.
    let (code, blocked) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "pre-cutoff-svc",
            "--to",
            "adopted",
            "--reason",
            "pre-cutoff legacy",
            "--override-reason",
            "trying to bypass missing surface review",
        ],
    );
    assert_eq!(code, 2, "must block without surface review: {blocked:#}");
    assert_eq!(blocked["error"]["code"], "SUBJECT_APPROVAL_REQUIRED");

    // Record passing surface review (`verdict=pass`, `fidelity=shown`).
    let (code, sr) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "pre-cutoff-surface",
            "--subjects",
            "pre-cutoff-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
            "--note",
            "verified live",
        ],
    );
    assert_eq!(code, 0, "{sr:#}");

    // Case 1 (SEN): pre-cutoff + surface pass succeeds with `--override-reason`, waiving unfinished workflow.
    let (code, moved) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "pre-cutoff-svc",
            "--to",
            "adopted",
            "--reason",
            "pre-cutoff legacy adoption",
            "--override-reason",
            "pre-cutoff legacy workflow waived",
        ],
    );
    assert_eq!(
        code, 0,
        "pre-cutoff with surface pass must succeed: {moved:#}"
    );

    // `canon status` surfaces `adoptedWithWaivedWorkflows == 1`.
    let (code, status) = run_canon_json(root, &["status"]);
    assert_eq!(code, 0, "{status:#}");
    assert_eq!(
        status["data"]["adoptedWithWaivedWorkflows"], 1,
        "status must count adopted subjects with waived pre-cutoff workflows: {status:#}"
    );
}

#[test]
fn adopted_post_cutoff_unfinished_workflow_blocked_even_with_override_reason() {
    let dir = init_repo();
    let root = dir.path();

    // Set `works_since` in the past so changes created now are post-cutoff.
    write_rel(
        root,
        "canon.yaml",
        "storage:\n  mode: local\nworkflows:\n  root: .canon/workflows\n  works_since: \"2020-01-01T00:00:00Z\"\n",
    );
    write_rel(
        root,
        ".canon/workflows/flow/1.0.0.yaml",
        "schema: workflow/1\nid: flow\nversion: 1.0.0\ntitle: Flow v1\nsteps:\n  - id: plan\n    title: Plan\n    evidence:\n      required: false\n      kind: path\n    next: [verify]\n  - id: verify\n    title: Verify\n    skippable: false\n    evidence:\n      required: false\n      kind: path\n    next: []\n",
    );
    let (code, body) = run_canon_json(root, &["workflows", "lock"]);
    assert_eq!(code, 0, "{body:#}");

    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "post-cutoff-svc",
            "--domain",
            "core",
            "--title",
            "Post-cutoff service",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "post-cutoff-ch",
            "--subject",
            "post-cutoff-svc",
            "--title",
            "Post-cutoff change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "post-cutoff-ch",
            "--workflow",
            "flow@1.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "post-cutoff-surface",
            "--subjects",
            "post-cutoff-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
            "--note",
            "verified live",
        ],
    );
    assert_eq!(code, 0);

    // Case 3 (SEN): post-cutoff unfinished workflow MUST stay blocked even with --override-reason.
    let (code, body) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "post-cutoff-svc",
            "--to",
            "adopted",
            "--reason",
            "attempt post-cutoff adoption",
            "--override-reason",
            "trying to bypass post-cutoff workflow",
        ],
    );
    assert_eq!(
        code, 2,
        "post-cutoff unfinished workflow must stay blocked even with --override-reason: {body:#}"
    );
}

#[test]
fn workflows_close_closes_adopted_change_and_refuses_active_change() {
    let dir = init_repo();
    let root = dir.path();

    write_rel(
        root,
        "canon.yaml",
        "storage:\n  mode: local\nworkflows:\n  root: .canon/workflows\n  works_since: \"2099-01-01T00:00:00Z\"\n",
    );
    write_rel(
        root,
        ".canon/workflows/flow/1.0.0.yaml",
        "schema: workflow/1\nid: flow\nversion: 1.0.0\ntitle: Flow v1\nsteps:\n  - id: plan\n    title: Plan\n    evidence:\n      required: false\n      kind: path\n    next: [verify]\n  - id: verify\n    title: Verify\n    skippable: false\n    evidence:\n      required: false\n      kind: path\n    next: []\n",
    );
    let (code, body) = run_canon_json(root, &["workflows", "lock"]);
    assert_eq!(code, 0, "{body:#}");

    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "close-svc",
            "--domain",
            "core",
            "--title",
            "Close service",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "close-ch",
            "--subject",
            "close-svc",
            "--title",
            "Close change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "workflows",
            "done",
            "close-ch",
            "--workflow",
            "flow@1.0.0",
            "--step",
            "plan",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0);

    // Closing while subject is still active (proposed) MUST be refused with WORKFLOW_CLOSE_CONFLICT.
    let (code, refused) = run_canon_json(
        root,
        &["workflows", "close", "close-ch", "--workflow", "flow@1.0.0"],
    );
    assert_eq!(code, 2, "{refused:#}");
    assert_eq!(refused["error"]["code"], "WORKFLOW_CLOSE_CONFLICT");

    // Adopt the subject (pre-cutoff + passing surface review).
    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "close-surface",
            "--subjects",
            "close-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0);
    let (code, adopted_move) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "close-svc",
            "--to",
            "adopted",
            "--reason",
            "pre-cutoff adopted",
            "--override-reason",
            "pre-cutoff legacy workflow waived",
        ],
    );
    assert_eq!(code, 0, "{adopted_move:#}");

    // Dry-run (plan without --commit) returns plan digest without mutating.
    let (code, plan) = run_canon_json(
        root,
        &[
            "workflows",
            "close",
            "close-ch",
            "--workflow",
            "flow@1.0.0",
            "--rationale",
            "already adopted prior to workflow cutover",
            "--approver",
            "Alice",
        ],
    );
    assert_eq!(code, 0, "{plan:#}");
    assert_eq!(plan["data"]["committed"], false, "{plan:#}");
    let plan_digest = plan["data"]["planDigest"]
        .as_str()
        .expect("planDigest")
        .to_string();

    // Commit closes the workflow on the adopted change without fabricating `done` steps.
    let (code, closed) = run_canon_json(
        root,
        &[
            "workflows",
            "close",
            "close-ch",
            "--workflow",
            "flow@1.0.0",
            "--commit",
            "--plan-digest",
            &plan_digest,
            "--rationale",
            "already adopted prior to workflow cutover",
            "--approver",
            "Alice",
        ],
    );
    assert_eq!(code, 0, "{closed:#}");
    assert_eq!(closed["data"]["committed"], true, "{closed:#}");

    // `workflows status` records the `close` event, and `gate check` has zero workflow violations.
    let (code, wf_status) = run_canon_json(root, &["workflows", "status", "close-ch"]);
    assert_eq!(code, 0, "{wf_status:#}");
    assert!(
        wf_status["data"]["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|e| e["event"] == "close" && e["workflow"] == "flow@1.0.0"),
        "workflows status must record the close event: {wf_status:#}"
    );
    let (code, gate) = run_canon_json(root, &["gate", "check"]);
    assert_eq!(
        code, 0,
        "closed workflow must no longer fail gate check: {gate:#}"
    );
}

#[test]
fn adopting_subject_ignores_unreferenced_pending_draft_change() {
    let dir = init_repo();
    let root = dir.path();

    let (code, _) = run_canon_json(
        root,
        &[
            "subjects", "create", "--id", "svc", "--domain", "core", "--title", "Service",
        ],
    );
    assert_eq!(code, 0);

    // Create an already-governed change (`live-chg`, chore) AND a newer unreferenced pending draft
    // (`draft-chg`, feature with no brief approval and no tagged scenarios) carrying an open blocker.
    let (code, body) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "live-chg",
            "--subject",
            "svc",
            "--change-kind",
            "chore",
            "--title",
            "Existing live change",
            "--actor",
            "author-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "{body:#}");
    let (code, _) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "draft-chg",
            "--subject",
            "svc",
            "--title",
            "Pending draft",
            "--actor",
            "author-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0);
    let (code, body) = run_canon_json(
        root,
        &[
            "findings",
            "create",
            "--change",
            "draft-chg",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--summary",
            "Draft-only blocker",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // Record a passing surface review for `svc`.
    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "svc-surface",
            "--subjects",
            "svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-2",
            "--session",
            "rev-s2",
        ],
    );
    assert_eq!(code, 0);

    // Adopting `svc` must succeed because `draft-chg` is an unreferenced pending draft
    // (excluded by `brief::governing`, consistent with `ships` and `reopens`).
    let (code, moved) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "svc",
            "--to",
            "adopted",
            "--reason",
            "live service adopted before draft lands",
        ],
    );
    assert_eq!(
        code, 0,
        "pending draft change must not block --to adopted: {moved:#}"
    );
    assert_eq!(moved["data"]["status"], "adopted");
}

#[test]
fn adopted_waives_pre_cutoff_workflow_after_change_readopted_past_works_since() {
    let dir = init_repo();
    let root = dir.path();

    // `works_since` is in the past relative to `Utc::now()`, so any newly created or re-adopted
    // `Change` record carries a post-cutoff `envelope.at`.
    let works_since = (Utc::now() - Duration::days(2)).to_rfc3339();
    write_rel(
        root,
        "canon.yaml",
        &format!(
            "storage:\n  mode: local\nworkflows:\n  root: .canon/workflows\n  works_since: \"{works_since}\"\n"
        ),
    );
    write_rel(
        root,
        ".canon/workflows/flow/1.0.0.yaml",
        "schema: workflow/1\nid: flow\nversion: 1.0.0\ntitle: Flow v1\nsteps:\n  - id: plan\n    title: Plan\n    evidence:\n      required: false\n      kind: path\n    next: [verify]\n  - id: verify\n    title: Verify\n    skippable: false\n    evidence:\n      required: false\n      kind: path\n    next: []\n",
    );
    let (code, body) = run_canon_json(root, &["workflows", "lock"]);
    assert_eq!(code, 0, "{body:#}");

    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "shared-svc",
            "--domain",
            "core",
            "--title",
            "Shared service",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "subjects",
            "create",
            "--id",
            "split-svc",
            "--domain",
            "core",
            "--title",
            "Split service",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_canon_json(
        root,
        &[
            "changes",
            "create",
            "--id",
            "legacy-split-ch",
            "--subject",
            "shared-svc",
            "--title",
            "Legacy split change",
            "--change-kind",
            "chore",
            "--actor",
            "op",
            "--session",
            "op-s1",
        ],
    );
    assert_eq!(code, 0);

    // Record a pre-cutoff workflow event (before `works_since`), leaving `verify` unfinished.
    let mut pre_cutoff_ev = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now() - Duration::days(10),
            Actor::new("op", RoleId::parse("implementer").unwrap()),
        ),
        WorkflowEventId::parse("01J00000000000000000000009").unwrap(),
        ChangeId::parse("legacy-split-ch").unwrap(),
        1,
        WorkflowEventKind::Done,
    );
    pre_cutoff_ev.workflow = Some("flow@1.0.0".into());
    pre_cutoff_ev.step = Some("plan".into());
    let tier = GitTier::new(root.join(".canon/ledger"));
    tier.write(&pre_cutoff_ev).unwrap();

    // Re-adopt `legacy-split-ch` into `split-svc` AFTER `works_since`: this writes a new
    // post-cutoff `Change` record and archives the previous `Change` record.
    let (code, body) = run_canon_json(
        root,
        &[
            "subjects",
            "adopt",
            "split-svc",
            "--change",
            "legacy-split-ch",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    let (code, _) = run_canon_json(
        root,
        &[
            "reviews",
            "surface",
            "split-surface",
            "--subjects",
            "split-svc",
            "--verdict",
            "pass",
            "--fidelity",
            "shown",
            "--actor",
            "rev-1",
            "--session",
            "rev-s1",
        ],
    );
    assert_eq!(code, 0);

    // Without --override-reason, unfinished pre-cutoff workflow still blocks adoption.
    let (code, blocked) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "split-svc",
            "--to",
            "adopted",
            "--reason",
            "missing override",
        ],
    );
    assert_eq!(code, 2, "{blocked:#}");

    // With --override-reason, earliest activity (pre-cutoff workflow event) wins over the
    // post-cutoff re-adopted `Change` record, so adoption succeeds.
    let (code, moved) = run_canon_json(
        root,
        &[
            "subjects",
            "move",
            "split-svc",
            "--to",
            "adopted",
            "--reason",
            "verified live after subject split",
            "--override-reason",
            "pre-cutoff legacy workflow waived after split adoption",
        ],
    );
    assert_eq!(
        code, 0,
        "pre-cutoff change re-adopted after works_since must still allow --override-reason: {moved:#}"
    );
    assert_eq!(moved["data"]["status"], "adopted");
}
