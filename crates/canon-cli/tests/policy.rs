//! Integration tests for `canon policy approve` and the approval
//! advisory `canon gate check` and `canon status` print (0.15 D5,
//! dogfood eval 2 G12), through the built `canon` binary.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use sha2::{Digest, Sha256};

fn run_canon(args: &[&str], cwd: &Path) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn canon binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const APPROVAL: &str = ".canon/policy.approval.json";

/// A repo `canon init` set up, starter policy included, inside a git
/// work tree (so `.gitignore` questions have an answer).
fn initialized_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temp dir");
    let git = Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args(["init", "-q"])
        .status()
        .expect("git must be on PATH");
    assert!(git.success());
    let init = run_canon(&["init", "--no-agents-md"], dir.path());
    assert_eq!(init.status.code(), Some(0), "stderr: {}", stderr(&init));
    // One subject, so the gate has something to examine (an empty corpus is `unverifiable`, never clean).
    let subject = run_canon(
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
        dir.path(),
    );
    assert_eq!(
        subject.status.code(),
        Some(0),
        "stderr: {}",
        stderr(&subject)
    );
    dir
}

fn approval(repo: &Path) -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(repo.join(APPROVAL)).expect("reading the approval"),
    )
    .expect("valid JSON")
}

#[test]
fn approve_records_the_policy_digest_the_approver_the_time_and_the_note() {
    let dir = initialized_repo();
    let repo = dir.path();

    let started = chrono::Utc::now();
    let out = run_canon(
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "reviewed the starter policy",
        ],
        repo,
    );
    let finished = chrono::Utc::now();
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));

    let policy = std::fs::read(repo.join(".canon/policy.yaml")).unwrap();
    let recorded = approval(repo);
    assert_eq!(
        recorded["policy_digest"],
        format!("sha256:{:x}", Sha256::digest(&policy)),
        "{recorded}"
    );
    assert_eq!(recorded["approved_by"], "alice");
    assert_eq!(recorded["note"], "reviewed the starter policy");
    let at = chrono::DateTime::parse_from_rfc3339(recorded["approved_at"].as_str().unwrap())
        .expect("RFC3339")
        .with_timezone(&chrono::Utc);
    assert!(
        started - chrono::Duration::seconds(1) <= at
            && at <= finished + chrono::Duration::seconds(1),
        "approved_at is the time of the run: {at} not within {started}..{finished}"
    );
    let text = std::fs::read_to_string(repo.join(APPROVAL)).unwrap();
    assert!(text.starts_with("{\n  \""), "pretty JSON: {text}");

    let without_note = run_canon(&["policy", "approve", "--approver", "bob"], repo);
    assert_eq!(
        without_note.status.code(),
        Some(0),
        "stderr: {}",
        stderr(&without_note)
    );
    assert_eq!(
        approval(repo)["note"],
        serde_json::Value::Null,
        "a re-approval replaces the record"
    );
    assert_eq!(approval(repo)["approved_by"], "bob");

    // The approval is meant to be committed: neither the .gitignore `canon init`
    // wrote nor canon's own ignores it (`git check-ignore` exits 1 for "not ignored").
    let ignored_in = |tree: &Path| {
        Command::new("git")
            .arg("-C")
            .arg(tree)
            .args(["check-ignore", "-q", APPROVAL])
            .status()
            .expect("git must be on PATH")
            .code()
    };
    assert_eq!(
        ignored_in(repo),
        Some(1),
        "the .gitignore canon init writes must not ignore the approval"
    );
    let canon_tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(
        ignored_in(&canon_tree),
        Some(1),
        "canon's own .gitignore must not ignore the approval"
    );
}

#[test]
fn approve_refuses_a_repo_with_no_policy() {
    let dir = tempfile::tempdir().expect("a temp dir");
    std::fs::write(dir.path().join("canon.yaml"), "").unwrap();
    let out = run_canon(&["policy", "approve", "--approver", "alice"], dir.path());
    assert_eq!(out.status.code(), Some(2), "stdout: {}", stdout(&out));
    assert!(
        stderr(&out).contains("canon: POLICY_REQUIRED"),
        "{}",
        stderr(&out)
    );
    assert!(
        !dir.path().join(APPROVAL).exists(),
        "a refused approve writes nothing"
    );
}

#[test]
fn approve_refuses_an_empty_approver() {
    let dir = initialized_repo();
    let out = run_canon(&["policy", "approve", "--approver", "  "], dir.path());
    assert_eq!(out.status.code(), Some(2));
    assert!(!dir.path().join(APPROVAL).exists());
}

/// context.status.40: the advisory follows the policy's bytes: present
/// before approval, gone after it, back (naming both digests) once the
/// policy changes. `gate check`, `status` and `status --json` all say so,
/// both name the repair command. Never approved stays advisory (the gate
/// exits 0); a changed policy is a violation of `gate check` (0.22 D3).
#[test]
fn gate_check_and_status_advise_until_the_current_policy_is_approved() {
    let dir = initialized_repo();
    let repo = dir.path();

    let check = |expect: Option<&str>, gate_exit: i32| {
        let gate = run_canon(&["gate", "check"], repo);
        let status = run_canon(&["status"], repo);
        let json = run_canon(&["status", "--json"], repo);
        assert_eq!(
            gate.status.code(),
            Some(gate_exit),
            "gate exit: {}{}",
            stdout(&gate),
            stderr(&gate)
        );
        assert_eq!(status.status.code(), Some(0), "status: {}", stderr(&status));
        assert_eq!(
            json.status.code(),
            Some(0),
            "status --json: {}",
            stderr(&json)
        );
        let doc: serde_json::Value =
            serde_json::from_str(&stdout(&json)).expect("status --json prints one JSON document");
        let policy_codes: Vec<&str> = doc["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w["code"].as_str())
            .filter(|code| code.starts_with("POLICY_"))
            .collect();
        if let Some(code) = expect {
            assert_eq!(policy_codes, [code], "status --json: {doc}");
            for warning in doc["data"]["warnings"].as_array().unwrap() {
                // The text answer shows the digests short.
                let line = format!("warning: {}", warning.as_str().unwrap());
                let line = canon_cli::short::text(&line).into_owned();
                assert!(
                    stdout(&status).lines().any(|l| l == line),
                    "--json carries the same warning as the text: {}",
                    stdout(&status)
                );
            }
            assert_eq!(
                stdout(&gate).contains("unreviewed-promotion policy"),
                gate_exit == 1,
                "gate check: {}",
                stdout(&gate)
            );
        } else {
            assert!(
                !stdout(&gate).contains("unreviewed-promotion policy"),
                "gate check: {}",
                stdout(&gate)
            );
            assert!(policy_codes.is_empty(), "status --json: {doc}");
        }
        // The gate's own advisory: for a policy never approved, and in no other state.
        assert_eq!(
            stdout(&gate).contains("advisory: policy not approved: .canon/policy.yaml has no"),
            expect == Some("POLICY_NOT_APPROVED"),
            "gate check: {}",
            stdout(&gate)
        );
    };

    check(Some("POLICY_NOT_APPROVED"), 0);
    let approved = run_canon(&["policy", "approve", "--approver", "alice"], repo);
    assert_eq!(
        approved.status.code(),
        Some(0),
        "stderr: {}",
        stderr(&approved)
    );
    check(None, 0);

    let policy_path = repo.join(".canon/policy.yaml");
    let approved_digest = format!(
        "sha256:{:x}",
        Sha256::digest(std::fs::read(&policy_path).unwrap())
    );
    assert_eq!(approval(repo)["policy_digest"], approved_digest.as_str());
    let mut policy = std::fs::read_to_string(&policy_path).unwrap();
    policy.push_str("# loosened later\n");
    std::fs::write(&policy_path, &policy).unwrap();
    let current_digest = format!("sha256:{:x}", Sha256::digest(policy.as_bytes()));
    check(Some("POLICY_CHANGED_SINCE_APPROVAL"), 1);
    let gate = stdout(&run_canon(&["gate", "check"], repo));
    let changed = gate
        .lines()
        .find(|line| line.contains(canon_cli::short::of_hash(&current_digest)))
        .expect("the changed-policy violation names the current digest");
    assert!(
        changed.contains(canon_cli::short::of_hash(&approved_digest)),
        "and the approved one: {changed}"
    );
    assert_ne!(approved_digest, current_digest);

    assert_eq!(
        approved_digest,
        approval(repo)["policy_digest"].as_str().unwrap(),
        "the record still names the approved bytes"
    );
}

#[test]
fn a_repo_without_a_policy_gets_no_approval_advisory() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let init = run_canon(&["init", "--no-agents-md", "--no-policy"], dir.path());
    assert_eq!(init.status.code(), Some(0), "stderr: {}", stderr(&init));
    let status: serde_json::Value =
        serde_json::from_slice(&run_canon(&["status", "--json"], dir.path()).stdout)
            .expect("one JSON document");
    assert!(
        !status["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|w| w["code"] == "POLICY_NOT_APPROVED"),
        "{status}"
    );
}

/// The approval is authored and must reach git: neither the
/// `.gitignore` `canon init` writes nor canon's own ignores it.
#[test]
fn the_approval_file_is_never_ignored() {
    let ignored = |repo: &Path| {
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["check-ignore", "-q", APPROVAL])
            .status()
            .expect("git")
            .success()
    };

    let dir = initialized_repo();
    assert!(
        !ignored(dir.path()),
        "the .gitignore `canon init` writes must not ignore {APPROVAL}"
    );

    let canon_repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        !ignored(&canon_repo),
        "canon's own .gitignore must not ignore {APPROVAL}"
    );
}
