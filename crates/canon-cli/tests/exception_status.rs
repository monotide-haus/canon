//! Integration tests for exception statuses (`adopted`, `hotfixed`), surface reviews
//! (`canon reviews surface`), meaning-based `surface-review-stale`, `hotfix.max_pir_days`,
//! `hotfix-pir-overdue` subject scoping, PIR restoration, and `StepState::Skipped`.

use std::path::Path;
use std::process::Command;

use canon_model::{
    Actor, Envelope, HotfixInfo, RecordKind, RoleId, Subject, SubjectId, SubjectStatus,
};
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration, Utc};
use serde_json::Value;
use tempfile::TempDir;

fn canon_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_canon"))
}

fn run_canon(repo: &Path, args: &[&str]) -> std::process::Output {
    canon_bin()
        .current_dir(repo)
        .env_remove("CANON_ROLE")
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
