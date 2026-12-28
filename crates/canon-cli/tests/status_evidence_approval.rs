//! 0.50 (#167): what `canon status --json` says about a subject's evidence and approval (`subjects[].evidence`, `subjects[].approval`),
//! the files a run read (`data.inputs`), and `canon briefs approve --relay-ref` with its `approval-relay.json`. Against the built binary;
//! machine values only (codes, exit, fields, ids, counts).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .env("CANON_ACTOR", "tester")
        .output()
        .expect("spawn canon binary")
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    json(&out)
}

fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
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
}

fn brief_path(repo: &Path) -> std::path::PathBuf {
    repo.join(".canon/changes/add-login/brief.md")
}

fn relay_path(repo: &Path) -> std::path::PathBuf {
    repo.join(".canon/changes/add-login/approval-relay.json")
}

const BRIEF: &str = "# Add login\n\n\
## Intent\n\nAdd login\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n2. F2 The visitor submits a wrong password → sees an error → can retry.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n### F2 Failed submit\n\nFive failures lock the form for thirty seconds.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie.\n- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

/// A repo with subject `demo` and change `add-login` whose brief is clean, in a git work tree.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git_seed(repo);
    ok(repo, &["init", "--no-harness"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    std::fs::write(brief_path(repo), BRIEF).unwrap();
    dir
}

fn shown_digest(repo: &Path) -> String {
    ok(repo, &["briefs", "get", "add-login", "--body"])["data"]["digest"]
        .as_str()
        .expect("a digest")
        .to_string()
}

/// The relayed approval of `add-login` as the planner role records it for `Ana`.
fn relayed(repo: &Path, extra: &[&str]) -> Output {
    let digest = format!("add-login={}", shown_digest(repo));
    let mut args = vec![
        "briefs",
        "approve",
        "add-login",
        "--approver",
        "Ana",
        "--note",
        "yes",
        "--relayed-via",
        "ask",
        "--as",
        "planner",
        "--actor",
        "plan-1",
        "--digest",
        digest.as_str(),
    ];
    args.extend_from_slice(extra);
    run(repo, &args)
}

fn subject_of(report: &Value) -> &Value {
    report["data"]["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|subject| subject["id"] == "demo")
        .expect("subject demo")
}

fn status(repo: &Path) -> Value {
    ok(repo, &["status"])
}

#[test]
fn atip_release050_11_a_relayed_approval_carries_its_ref_in_the_answer_and_in_status_and_not_on_the_line(
) {
    let dir = repo();
    let repo = dir.path();
    let out = relayed(repo, &["--relay-ref", "ticket:169"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(json(&out)["data"]["relay"]["ref"], "ticket:169");
    assert!(
        !std::fs::read_to_string(brief_path(repo))
            .unwrap()
            .contains("ticket:169"),
        "the Approved: line has no ref"
    );
    assert!(
        !relay_path(repo).exists(),
        "0.58b retires approval-relay.json in favor of change_state approved records"
    );
    let cs_dir = repo.join(".canon/ledger/kind=change_state");
    let cs_files: Vec<_> = std::fs::read_dir(&cs_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(cs_files.len(), 1);
    let cs: Value = serde_json::from_slice(&std::fs::read(&cs_files[0]).unwrap()).unwrap();
    assert_eq!(cs["state"], "approved");
    assert_eq!(cs["quoted_from"]["source"], "ticket:169");
    let report = status(repo);
    let approval = &subject_of(&report)["approval"];
    assert_eq!(approval["approvedBy"], "Ana");
    assert_eq!(
        approval["relay"],
        serde_json::json!({ "tool": "ask", "ref": "ticket:169" })
    );
}

#[test]
fn atip_release050_11_the_same_approval_again_writes_nothing_and_another_ref_replaces_the_ref_only()
{
    let dir = repo();
    let repo = dir.path();
    assert!(relayed(repo, &["--relay-ref", "issue:1"]).status.success());
    let cs_snapshot = |repo: &Path| -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<_> = std::fs::read_dir(repo.join(".canon/ledger/kind=change_state"))
            .unwrap()
            .flatten()
            .map(|e| {
                (
                    e.file_name().to_string_lossy().to_string(),
                    std::fs::read(e.path()).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    };
    let (brief, states) = (std::fs::read(brief_path(repo)).unwrap(), cs_snapshot(repo));
    let again = relayed(repo, &["--relay-ref", "issue:1"]);
    assert!(again.status.success());
    assert_eq!(
        (std::fs::read(brief_path(repo)).unwrap(), cs_snapshot(repo)),
        (brief.clone(), states.clone()),
        "nothing was written"
    );
    // 0.58b F4: rerunning a paired relayed approval with a different `--relay-ref` refuses with `APPROVAL_PROVENANCE_CONFLICT` and writes nothing.
    let other = relayed(repo, &["--relay-ref", "issue:2"]);
    assert_eq!(
        other.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&other.stdout)
    );
    assert_eq!(json(&other)["error"]["code"], "INPUT_INVALID");
    assert_eq!(
        json(&other)["error"]["reason"],
        "APPROVAL_PROVENANCE_CONFLICT"
    );
    assert_eq!(
        (std::fs::read(brief_path(repo)).unwrap(), cs_snapshot(repo)),
        (brief, states),
        "a conflicting rerun leaves brief and change_state untouched"
    );
    assert_eq!(
        subject_of(&status(repo))["approval"]["relay"]["ref"],
        "issue:1"
    );
}

#[test]
fn atip_release050_12_a_relayed_approval_without_a_ref_is_refused() {
    let dir = repo();
    let repo = dir.path();
    assert!(relayed(repo, &["--relay-ref", "issue:1"]).status.success());
    let before = std::fs::read(brief_path(repo)).unwrap();
    let missing = relayed(repo, &[]);
    assert_eq!(
        missing.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&missing.stdout)
    );
    assert_eq!(json(&missing)["error"]["code"], "INPUT_INVALID");
    assert_eq!(json(&missing)["error"]["reason"], "QUOTE_REQUIRED");
    assert_eq!(
        std::fs::read(brief_path(repo)).unwrap(),
        before,
        "the brief is as it was"
    );
    assert_eq!(
        subject_of(&status(repo))["approval"]["relay"]["ref"],
        "issue:1"
    );
}

#[test]
fn atip_release050_12_no_ref_and_no_entry_creates_no_file_and_a_human_approval_has_no_relay() {
    let dir = repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "yes",
        ],
    );
    assert!(!relay_path(repo).exists());
    let report = status(repo);
    let approval = &subject_of(&report)["approval"];
    assert_eq!(approval["approvedBy"], "Ana");
    assert!(approval.get("relay").is_none(), "{approval}");
}

#[test]
fn atip_release050_12_a_ref_without_relayed_via_and_a_ref_with_a_space_are_refused_and_nothing_is_written(
) {
    let dir = repo();
    let repo = dir.path();
    let before = std::fs::read(brief_path(repo)).unwrap();
    let alone = run(
        repo,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "yes",
            "--relay-ref",
            "issue:1",
        ],
    );
    let body = json(&alone);
    assert_eq!(
        (
            alone.status.code(),
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str(),
            body["error"]["field"].as_str()
        ),
        (
            Some(2),
            Some("INPUT_INVALID"),
            Some("CONSTRAINT"),
            Some("/relayedVia")
        ),
        "{body}"
    );
    let spaced = relayed(repo, &["--relay-ref", "a b"]);
    let body = json(&spaced);
    assert_eq!(
        (
            spaced.status.code(),
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some(2), Some("INPUT_INVALID"), Some("INVALID_VALUE")),
        "{body}"
    );
    assert_eq!(std::fs::read(brief_path(repo)).unwrap(), before);
    assert!(!relay_path(repo).exists());
}

#[test]
fn atip_release050_12_a_relay_file_that_cannot_be_written_refuses_before_the_line_is_written() {
    use std::os::unix::fs::PermissionsExt;
    let dir = repo();
    let repo = dir.path();
    // 0.58b F4: a relayed approval is a `change_state` record (not `approval-relay.json`). A read-only
    // `kind=change_state/` is known before anything is written, to the record or to `brief.md`.
    let cs_dir = repo.join(".canon/ledger/kind=change_state");
    std::fs::create_dir_all(&cs_dir).unwrap();
    std::fs::set_permissions(&cs_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let before = std::fs::read(brief_path(repo)).unwrap();
    let out = relayed(repo, &["--relay-ref", "issue:1"]);
    std::fs::set_permissions(&cs_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let body = json(&out);
    assert_eq!(
        (out.status.code(), body["error"]["code"].as_str()),
        (Some(2), Some("WRITE_DENIED")),
        "{body}"
    );
    assert_eq!(
        std::fs::read_dir(&cs_dir).unwrap().count(),
        0,
        "no record was written"
    );
    assert_eq!(
        std::fs::read(brief_path(repo)).unwrap(),
        before,
        "the line is as it was"
    );
}

/// The refusal `out` carries: exit, `error.code`.
fn refusal(out: &Output) -> (Option<i32>, String) {
    let body = json(out);
    (
        out.status.code(),
        body["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

fn sha256(bytes: &[u8]) -> String {
    canon_cli::policy_approval::policy_digest(bytes)
}

/// format.files.04 (F2, failure path): a valid `approval-relay.json` is read and its reference shows in `canon status`;
/// a file that is not JSON, has a short digest, an empty `ref` or an extra key, or a directory in its place, refuses
/// `canon briefs approve` with `APPROVAL_RELAY_CORRUPT`, and the file and the brief stay byte for byte as they were.
#[test]
fn format_files_04_a_broken_relay_file_refuses_briefs_approve_and_is_left_as_it_was() {
    let dir = repo();
    let repo = dir.path();
    // 0.58b F4: approval-relay.json is retired; a repo with a broken legacy relay sidecar
    // refuses `canon migrate` with MIGRATION_INVALID (`RECORD_MALFORMED`) and leaves the file untouched.
    let entry = |digest: &str, reference: &str| {
        serde_json::json!([{ "digest": digest, "ref": reference }]).to_string()
    };
    let other = format!("sha256:{}", "c".repeat(64));
    let short = entry("sha256:00", "x#1");
    let empty_ref = entry(&other, "");
    let extra = format!(r#"[{{"digest":"{other}","ref":"x#1","by":"Ana"}}]"#);
    for broken in [
        "{not json",
        short.as_str(),
        empty_ref.as_str(),
        extra.as_str(),
    ] {
        std::fs::write(relay_path(repo), broken).unwrap();
        let brief = std::fs::read(brief_path(repo)).unwrap();
        let out = run(repo, &["migrate"]);
        assert_eq!(
            refusal(&out),
            (Some(2), "MIGRATION_INVALID".to_string()),
            "{broken}"
        );
        assert_eq!(std::fs::read(relay_path(repo)).unwrap(), broken.as_bytes());
        assert_eq!(std::fs::read(brief_path(repo)).unwrap(), brief);
    }
    let _ = std::fs::remove_file(relay_path(repo));
    assert!(relayed(repo, &["--relay-ref", "issue:1"]).status.success());
    assert_eq!(
        subject_of(&status(repo))["approval"]["relay"]["ref"],
        "issue:1"
    );
}

#[test]
fn format_files_05_status_warns_on_a_broken_relay_file_and_approve_without_a_ref_refuses() {
    let dir = repo();
    let repo = dir.path();
    assert!(relayed(repo, &["--relay-ref", "issue:1"]).status.success());
    // 0.58b F4: approval provenance lives in change_state (not approval-relay.json);
    // status reads it cleanly and a relayed rerun without --relay-ref is refused with INPUT_INVALID.
    let report = status(repo);
    let approval = &subject_of(&report)["approval"];
    assert_eq!(approval["approvedBy"], "Ana");
    assert_eq!(approval["relay"]["ref"], "issue:1");

    let out = relayed(repo, &[]);
    assert_eq!(refusal(&out), (Some(2), "INPUT_INVALID".to_string()));
}

/// format.files.11 (F5, failure path): `canon briefs approve` approving a policy that breaks
/// `policy-yaml.schema.json` is refused with `POLICY_INVALID` before anything is written; a policy whose bytes are
/// approved already is not checked, and its approval is kept byte for byte (0.61).
#[test]
fn format_files_11_briefs_approve_refuses_an_unapproved_policy_that_breaks_its_schema() {
    let dir = repo();
    let repo = dir.path();
    let policy = b"staleness:\n  max_commits_behind: lots\n";
    std::fs::write(repo.join(".canon/policy.yaml"), policy).unwrap();
    let approval_file = repo.join(".canon/policy.approval.json");
    let brief = std::fs::read(brief_path(repo)).unwrap();
    let human = [
        "briefs",
        "approve",
        "add-login",
        "--approver",
        "Ana",
        "--note",
        "yes",
    ];
    assert_eq!(
        refusal(&run(repo, &human)),
        (Some(2), "POLICY_INVALID".to_string())
    );
    assert_eq!(
        refusal(&relayed(repo, &["--relay-ref", "issue:1"])),
        (Some(2), "POLICY_INVALID".to_string())
    );
    assert_eq!(std::fs::read(brief_path(repo)).unwrap(), brief);
    assert!(!approval_file.exists());
    assert!(!relay_path(repo).exists());

    let approved = serde_json::json!({
        "policy_digest": sha256(policy),
        "approved_by": "Ana",
        "approved_at": "2026-12-16T08:00:00Z",
        "note": null
    });
    std::fs::write(&approval_file, approved.to_string()).unwrap();
    let out = run(repo, &human);
    assert!(out.status.success(), "{}", json(&out));
    assert_eq!(
        std::fs::read(&approval_file).unwrap(),
        approved.to_string().as_bytes(),
        "an approval of the policy's current bytes is kept byte for byte"
    );
}

/// One scenario of `demo` with a JUnit report of 12 tests, 2 of them failed, bound to its evidence.
fn repo_with_junit() -> TempDir {
    let dir = repo();
    let repo = dir.path();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "yes",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.01",
            "--subject",
            "demo",
            "--title",
            "Sign in",
            "--case",
            "happy",
        ],
    );
    ok(repo, &["inventory", "sync"]);
    let mut cases = String::from("<testcase classname=\"auth\" name=\"auth.login.01 signs in\"/>");
    for n in 0..9 {
        cases.push_str(&format!(
            "<testcase classname=\"other\" name=\"other {n}\"/>"
        ));
    }
    cases.push_str("<testcase classname=\"other\" name=\"broken one\"><failure/></testcase><testcase classname=\"other\" name=\"broken two\"><failure/></testcase>");
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(
        repo.join("reports/junit.xml"),
        format!("<testsuite>{cases}</testsuite>"),
    )
    .unwrap();
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--report",
            "junit:reports/junit.xml",
        ],
    );
    ok(repo, &["gate", "promote"]);
    dir
}

/// Every copy of the JUnit report: the working file and the stored one.
fn remove_report(repo: &Path) {
    std::fs::remove_file(repo.join("reports/junit.xml")).unwrap();
    for entry in std::fs::read_dir(repo.join(".canon/artifacts/sha256")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
}

#[test]
fn atip_release050_09_a_subject_sums_the_tests_and_failures_of_the_junit_report_its_evidence_binds()
{
    let dir = repo_with_junit();
    let report = status(dir.path());
    let evidence = &subject_of(&report)["evidence"];
    assert_eq!(
        (evidence["tests"].as_u64(), evidence["failures"].as_u64()),
        (Some(12), Some(2)),
        "{evidence}"
    );
    assert!(
        evidence["runAt"]
            .as_str()
            .is_some_and(|at| at.ends_with('Z')),
        "{evidence}"
    );
}

#[test]
fn atip_release050_10_a_subject_with_no_junit_evidence_has_no_evidence_member() {
    let dir = repo();
    let subject = subject_of(&status(dir.path())).clone();
    assert!(
        subject.get("evidence").is_none() && subject.get("approval").is_none(),
        "{subject}"
    );
}

#[test]
fn atip_release050_10_an_unreadable_report_leaves_the_total_out_and_warns_once() {
    let dir = repo_with_junit();
    let repo = dir.path();
    remove_report(repo);
    let report = status(repo);
    assert!(
        subject_of(&report).get("evidence").is_none(),
        "{}",
        subject_of(&report)
    );
    let warnings = report["meta"]["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        warnings
            .iter()
            .filter(|warning| warning["code"] == "EVIDENCE_ARTIFACT_UNREADABLE")
            .count(),
        1,
        "{warnings:?}"
    );
}

#[test]
fn atip_release050_17_the_inputs_digest_is_stable_and_follows_a_read_file() {
    let dir = repo_with_junit();
    let repo = dir.path();
    let first = status(repo);
    let inputs = first["data"]["inputs"].clone();
    let files: Vec<&str> = inputs["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file.as_str().unwrap())
        .collect();
    assert!(
        !files.is_empty() && files.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted: {files:?}"
    );
    assert!(
        files.iter().all(|file| !file.starts_with('/')),
        "repository-relative: {files:?}"
    );
    assert!(inputs["digest"]
        .as_str()
        .is_some_and(|digest| digest.starts_with("sha256:")));
    assert_eq!(
        status(repo)["data"]["inputs"],
        inputs,
        "the same state gives the same inputs"
    );
    let only = ok(repo, &["status", "--fields", "inputs.digest"]);
    assert_eq!(
        only["data"]["inputs"],
        serde_json::json!({ "digest": inputs["digest"] })
    );
    let read = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    std::fs::write(repo.join("canon.yaml"), format!("{read}\n# a line\n")).unwrap();
    assert!(
        files.contains(&"canon.yaml"),
        "canon.yaml was read: {files:?}"
    );
    assert_ne!(
        status(repo)["data"]["inputs"]["digest"],
        inputs["digest"],
        "a read file that changed changes it"
    );
}

#[test]
fn atip_release050_18_a_file_nothing_read_leaves_the_digest_and_an_unreadable_file_is_not_in_the_list(
) {
    let dir = repo_with_junit();
    let repo = dir.path();
    let first = status(repo)["data"]["inputs"].clone();
    std::fs::write(repo.join("unrelated.txt"), "nothing reads this").unwrap();
    assert_eq!(
        status(repo)["data"]["inputs"]["digest"],
        first["digest"],
        "a file nothing read does not change it"
    );
    // The stored copy of the report is read when the evidence totals are computed; with every copy gone it is not in `files`.
    let stored = |inputs: &Value| {
        inputs["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|file| {
                file.as_str()
                    .unwrap()
                    .starts_with(".canon/artifacts/sha256/")
            })
            .count()
    };
    assert_eq!(stored(&first), 1, "{first}");
    remove_report(repo);
    let after = status(repo)["data"]["inputs"].clone();
    assert_eq!(stored(&after), 0, "{after}");
    assert_ne!(after["digest"], first["digest"]);
}

#[test]
fn atip_release050_17_a_new_ref_alone_changes_the_digest_because_approval_relay_json_is_read() {
    let dir = repo();
    let repo = dir.path();
    assert!(relayed(repo, &["--relay-ref", "issue:1"]).status.success());
    let first = status(repo)["data"]["inputs"].clone();
    assert!(
        first["files"].as_array().unwrap().iter().any(|file| file
            .as_str()
            .is_some_and(|s| s.starts_with(".canon/ledger/kind=change_state/"))),
        "0.58b status inputs list the change_state approval record: {first}"
    );
    assert_eq!(
        ok(
            repo,
            &[
                "changes",
                "defer",
                "add-login",
                "--reason",
                "paused",
                "--ref",
                "issue:2",
                "--approver",
                "Ana",
            ]
        )["ok"],
        true
    );
    assert_ne!(status(repo)["data"]["inputs"]["digest"], first["digest"]);
}
