//! Integration tests for `canon-0-61-1-reverify-supersedes`: `canon gate check` re-checks the passing verifies that
//! settle a step now (the ones `canon workflows status` counts), not the ones a later pass superseded. Each test is
//! named after its scenario id (`workflow_reverify_03_…` proves `workflow.reverify.03`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, SessionId, VerifyVerdict, WorkflowEvent,
    WorkflowEventId, WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

const CHANGE: &str = "chg-one";
const WF: &str = "reverify@1.0.0";
const STEP: &str = "prepare";
const STALE: &str = "stale-evidence";
const MALFORMED: &str = "malformed-evidence";

/// A verified step whose verification records an artifact with the key `verdict`; `verify` is the YAML of its `verify:`
/// entries besides the evidence.
fn workflow(verify: &str, verdict_required: bool) -> String {
    format!(
        "schema: workflow/1
id: reverify
version: 1.0.0
title: Reverify
steps:
  - id: prepare
    title: Prepare
    requires: []
    evidence: {{ required: false, kind: path }}
    verify:
      independent: true
{verify}
      evidence:
        required: {verdict_required}
        kind: artifact
        requiredKeys: [\"verdict\"]
    next: []
"
    )
}

/// Roles `role-a` and `role-b` verify; `mode` is `any` (the default) or `all`.
fn two_roles(mode: &str) -> String {
    let mode = if mode == "any" {
        String::new()
    } else {
        format!("\n      mode: {mode}")
    };
    format!("      role: [role-a, role-b]{mode}")
}

fn run_as(repo: &Path, actor: &str, session: &str, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", actor)
        .env("CANON_SESSION", session)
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

/// A committed repository with one change and the workflow `wf`.
fn repo_with(wf: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main", "."]);
    let init = run_as(repo, "planner-1", "sess-plan", &["init", "--no-harness"]);
    assert!(init.status.success(), "init: {}", text(&init));
    let yaml = std::fs::read_to_string(repo.join("canon.yaml")).expect("read canon.yaml");
    write_file(
        repo,
        "canon.yaml",
        &format!("{yaml}\nworkflows:\n  root: workflows\n"),
    );
    write_file(repo, "workflows/reverify/1.0.0.yaml", wf);
    for args in [
        &["workflows", "lock"][..],
        &[
            "subjects", "create", "--id", "ui", "--domain", "app", "--title", "UI",
        ],
        &[
            "changes",
            "create",
            "--id",
            CHANGE,
            "--subject",
            "ui",
            "--title",
            "Change One",
            "--actor",
            "planner-1",
            "--session",
            "sess-plan",
        ],
    ] {
        let out = run_as(repo, "planner-1", "sess-plan", args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
    }
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "base"]);
    dir
}

/// The step recorded done by `doer` in `sess-doer`.
fn done(repo: &Path) {
    let out = run_as(
        repo,
        "doer",
        "sess-doer",
        &[
            "workflows",
            "done",
            CHANGE,
            "--workflow",
            WF,
            "--step",
            STEP,
        ],
    );
    assert!(out.status.success(), "done: {}", text(&out));
}

/// A verification as `actor` in `session`, with the workflow role and the artifact when given; the event id.
fn verify(
    repo: &Path,
    actor: &str,
    session: &str,
    role: Option<&str>,
    artifact: Option<&str>,
    result: &str,
) -> String {
    let mut args = vec![
        "workflows",
        "verify",
        CHANGE,
        "--workflow",
        WF,
        "--step",
        STEP,
        "--result",
        result,
    ];
    if let Some(role) = role {
        args.extend(["--workflow-role", role]);
    }
    if let Some(artifact) = artifact {
        args.extend(["--evidence", artifact]);
    }
    let out = run_as(repo, actor, session, &args);
    assert!(out.status.success(), "verify {args:?}: {}", text(&out));
    json(&out)["data"]["event"]["event_id"]
        .as_str()
        .unwrap_or_else(|| panic!("no event id: {}", text(&out)))
        .to_string()
}

/// A receipt whose bytes depend on `n` and that carries the key the step requires.
fn receipt(repo: &Path, rel: &str, n: u32) {
    write_file(repo, rel, &format!("{{\"verdict\":\"pass\",\"n\":{n}}}"));
}

/// The violations of the step: `(class, message)`, from `canon gate check` with `extra` arguments.
fn gate(repo: &Path, extra: &[&str]) -> Vec<(String, String)> {
    let mut args = vec!["gate", "check", "--change", CHANGE];
    args.extend(extra);
    let out = run_as(repo, "checker", "sess-check", &args);
    let subject = format!("workflow {CHANGE}:{WF}:{STEP}");
    json(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter(|v| v["subject"].as_str() == Some(subject.as_str()))
        .map(|v| {
            (
                v["class"].as_str().unwrap_or_default().to_string(),
                v["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The classes of the violations that name `event_id`.
fn classes<'a>(found: &'a [(String, String)], event_id: &str) -> Vec<&'a str> {
    found
        .iter()
        .filter(|(_, message)| message.contains(event_id))
        .map(|(class, _)| class.as_str())
        .collect()
}

/// The re-check violations (`stale-evidence`, `malformed-evidence`) among `found`.
fn rechecks(found: &[(String, String)]) -> Vec<&(String, String)> {
    found
        .iter()
        .filter(|(class, _)| class == STALE || class == MALFORMED)
        .collect()
}

/// A step verified by `role-a` against a receipt, then again against the receipt after it changed:
/// `(repo, first event, second event)`.
fn reverified(mode: &str) -> (TempDir, String, String) {
    let dir = repo_with(&workflow(&two_roles(mode), true));
    let repo = dir.path();
    done(repo);
    receipt(repo, "artifacts/v.json", 1);
    let first = verify(
        repo,
        "rev-a",
        "sess-a1",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    receipt(repo, "artifacts/v.json", 2);
    let second = verify(
        repo,
        "rev-a",
        "sess-a2",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    (dir, first, second)
}

#[test]
fn workflow_reverify_01_default_mode_reverify_leaves_no_stale_evidence() {
    let (dir, _first, _second) = reverified("any");
    let found = gate(dir.path(), &[]);
    assert!(
        rechecks(&found).is_empty(),
        "a superseded pass must not be re-checked: {found:?}"
    );
}

#[test]
fn workflow_reverify_02_artifact_change_after_the_counted_pass_is_stale_on_it_only() {
    let (dir, first, second) = reverified("any");
    let repo = dir.path();
    receipt(repo, "artifacts/v.json", 3);
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &second), [STALE], "{found:?}");
    assert!(classes(&found, &first).is_empty(), "{found:?}");
}

#[test]
fn workflow_reverify_03_missing_key_after_the_counted_pass_is_malformed_on_it_only() {
    let (dir, first, second) = reverified("any");
    let repo = dir.path();
    write_file(repo, "artifacts/v.json", "{\"n\":2}");
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &second), [MALFORMED], "{found:?}");
    assert!(classes(&found, &first).is_empty(), "{found:?}");
}

#[test]
fn workflow_reverify_04_default_mode_later_pass_of_another_role_supersedes() {
    let dir = repo_with(&workflow(&two_roles("any"), true));
    let repo = dir.path();
    done(repo);
    receipt(repo, "artifacts/v.json", 1);
    let first = verify(
        repo,
        "rev-a",
        "sess-a",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    receipt(repo, "artifacts/v.json", 2);
    let second = verify(
        repo,
        "rev-b",
        "sess-b",
        Some("role-b"),
        Some("artifacts/v.json"),
        "pass",
    );
    let found = gate(repo, &[]);
    assert!(classes(&found, &first).is_empty(), "{found:?}");
    assert!(rechecks(&found).is_empty(), "{found:?}");
    receipt(repo, "artifacts/v.json", 3);
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &second), [STALE], "{found:?}");
    assert!(classes(&found, &first).is_empty(), "{found:?}");
}

/// `verify.mode: all`, `role-a` against `artifacts/a.json` and `role-b` against `artifacts/b.json` from their own
/// sessions, then `role-a` again after `a.json` changed, from a third session: `(repo, a1, b1, a2)`.
fn all_mode_reverified() -> (TempDir, String, String, String) {
    let dir = repo_with(&workflow(&two_roles("all"), true));
    let repo = dir.path();
    done(repo);
    receipt(repo, "artifacts/a.json", 1);
    receipt(repo, "artifacts/b.json", 1);
    let a1 = verify(
        repo,
        "rev-a",
        "sess-a",
        Some("role-a"),
        Some("artifacts/a.json"),
        "pass",
    );
    let b1 = verify(
        repo,
        "rev-b",
        "sess-b",
        Some("role-b"),
        Some("artifacts/b.json"),
        "pass",
    );
    receipt(repo, "artifacts/a.json", 2);
    let a2 = verify(
        repo,
        "rev-a",
        "sess-c",
        Some("role-a"),
        Some("artifacts/a.json"),
        "pass",
    );
    (dir, a1, b1, a2)
}

#[test]
fn workflow_reverify_05_all_mode_a_role_reverifying_replaces_its_own_pass_only() {
    let (dir, _a1, _b1, _a2) = all_mode_reverified();
    let found = gate(dir.path(), &[]);
    assert!(
        rechecks(&found).is_empty(),
        "no pass of either role is stale: {found:?}"
    );
}

#[test]
fn workflow_reverify_06_all_mode_other_roles_pass_is_still_rechecked() {
    let (dir, a1, b1, a2) = all_mode_reverified();
    let repo = dir.path();
    receipt(repo, "artifacts/b.json", 2);
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &b1), [STALE], "{found:?}");
    assert!(classes(&found, &a1).is_empty(), "{found:?}");
    assert!(classes(&found, &a2).is_empty(), "{found:?}");
}

#[test]
fn workflow_reverify_07_latest_pass_counts_whatever_workflow_role_each_pass_carries() {
    // The definition names one verifier role; the ledger holds a pass of role `x` and a later pass with none.
    let dir = repo_with(&workflow("      role: reviewer", true));
    let repo = dir.path();
    done(repo);
    receipt(repo, "artifacts/v.json", 1);
    let first = commit_verify(repo, "rev-a", "sess-a", 2, Some("x"), "artifacts/v.json");
    receipt(repo, "artifacts/v.json", 2);
    let second = commit_verify(repo, "rev-b", "sess-b", 3, None, "artifacts/v.json");
    let found = gate(repo, &[]);
    assert!(classes(&found, &first).is_empty(), "{found:?}");
    assert!(rechecks(&found).is_empty(), "{found:?}");
    receipt(repo, "artifacts/v.json", 3);
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &second), [STALE], "{found:?}");
    assert!(classes(&found, &first).is_empty(), "{found:?}");
}

/// A passing verify event as the ledger would hold it, which the write path refuses to record: `role` may be outside
/// the step's list or absent, `artifact` (when not empty) is recorded with the digest of its bytes now.
fn commit_verify(
    repo: &Path,
    actor: &str,
    session: &str,
    seq: u32,
    role: Option<&str>,
    artifact: &str,
) -> String {
    let mut event = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new(actor, RoleId::parse("reviewer").unwrap())
                .with_session(SessionId::parse(session).unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse(CHANGE).unwrap(),
        seq,
        WorkflowEventKind::Verify,
    );
    event.workflow = Some(WF.to_string());
    event.step = Some(STEP.to_string());
    event.verdict = Some(VerifyVerdict::Pass);
    event.workflow_role = role.map(str::to_string);
    if !artifact.is_empty() {
        let bytes = std::fs::read(repo.join(artifact)).expect("read artifact");
        event.evidence = Some(artifact.to_string());
        event.evidence_digest = Some(format!("sha256:{:x}", Sha256::digest(bytes)));
    }
    let mut val = serde_json::to_value(&event).expect("serialize synthetic workflow_event");
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut val)
        .expect("seal synthetic workflow_event");
    let sealed: WorkflowEvent =
        serde_json::from_value(val).expect("deserialize sealed workflow_event");
    GitTier::new(repo.join(".canon/ledger"))
        .write(&sealed)
        .expect("write synthetic workflow_event");
    event.event_id.to_string()
}

#[test]
fn workflow_reverify_08_superseded_pass_from_the_done_session_is_still_a_self_verify() {
    let dir = repo_with(&workflow(&two_roles("any"), false));
    let repo = dir.path();
    done(repo);
    // `done` is event 1; a verify from the doer's own session is event 2, a verify from another session event 3.
    let forged = commit_verify(repo, "other-actor", "sess-doer", 2, Some("role-a"), "");
    let counted = verify(repo, "rev-b", "sess-b", Some("role-b"), None, "pass");
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &forged), [MALFORMED], "{found:?}");
    assert!(
        found
            .iter()
            .any(|(_, m)| m.contains(&forged) && m.contains("WORKFLOW_SELF_VERIFY")),
        "{found:?}"
    );
    assert!(classes(&found, &counted).is_empty(), "{found:?}");
}

#[test]
fn workflow_reverify_09_diff_gate_gives_the_same_answers() {
    let dir = repo_with(&workflow(&two_roles("any"), true));
    let repo = dir.path();
    let base = git(repo, &["rev-parse", "HEAD"]);
    done(repo);
    receipt(repo, "artifacts/v.json", 1);
    let first = verify(
        repo,
        "rev-a",
        "sess-a",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    receipt(repo, "artifacts/v.json", 2);
    let second = verify(
        repo,
        "rev-a",
        "sess-a2",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "settle"]);
    let range = format!("{base}..HEAD");
    let diff = ["--diff", range.as_str()];

    let plain = gate(repo, &[]);
    let ranged = gate(repo, &diff);
    assert!(rechecks(&plain).is_empty(), "{plain:?}");
    assert_eq!(plain, ranged);

    receipt(repo, "artifacts/v.json", 3);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "receipt changes"]);
    let plain = gate(repo, &[]);
    let ranged = gate(repo, &diff);
    assert_eq!(classes(&ranged, &second), [STALE], "{ranged:?}");
    assert!(classes(&ranged, &first).is_empty(), "{ranged:?}");
    assert_eq!(plain, ranged);
}

#[test]
fn workflow_reverify_10_failing_verify_and_new_done_clear_the_passes() {
    let dir = repo_with(&workflow(&two_roles("any"), false));
    let repo = dir.path();
    done(repo);
    receipt(repo, "artifacts/v.json", 1);
    let passed = verify(
        repo,
        "rev-a",
        "sess-a",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    receipt(repo, "artifacts/v.json", 2);
    // Before anything clears it, the pass is stale.
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &passed), [STALE], "{found:?}");

    // A failing verify clears it.
    verify(repo, "rev-b", "sess-b", Some("role-b"), None, "fail");
    let found = gate(repo, &[]);
    assert!(classes(&found, &passed).is_empty(), "{found:?}");

    // A new done, then a pass that changes later: the pass before the new done is cleared, the one after is not.
    done(repo);
    let after = verify(
        repo,
        "rev-a",
        "sess-a2",
        Some("role-a"),
        Some("artifacts/v.json"),
        "pass",
    );
    receipt(repo, "artifacts/v.json", 3);
    let found = gate(repo, &[]);
    assert_eq!(classes(&found, &after), [STALE], "{found:?}");
    done(repo);
    let found = gate(repo, &[]);
    assert!(classes(&found, &after).is_empty(), "{found:?}");
    assert!(classes(&found, &passed).is_empty(), "{found:?}");
}
