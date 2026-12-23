//! canon carries the digest from one command to the next (0.62.2 `canon-0-62-2-machine-digests`, scenarios
//! `subject.machine-digest.01-05`, one per flow step) against the built `canon` binary: `briefs get --body` notes what it
//! showed, `briefs approve --relayed-via` and `reviews brief` take it when they name no digest, and `--commit` takes the
//! digest of the session's preview. The tests read machine fields only, never the wording of a message or a hint.
//!
//! Tests are named by scenario id (`subject_machine_digest_01_…` proves `subject.machine-digest.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `canon <args>` in `repo`, in the session `session` when there is one.
fn canon(repo: &Path, session: Option<&str>, args: &[&str]) -> Output {
    let mut command = hermetic::canon();
    command.args(args).current_dir(repo);
    if let Some(session) = session {
        command.env("PI_SESSION_ID", session);
    }
    command.output().expect("spawn canon binary")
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

fn done(o: &Output) -> Value {
    assert!(o.status.success(), "{}", text(o));
    json(o)["data"].clone()
}

/// `o` is a refusal (exit 2) with `code`, at `field` when one is given.
fn refused(o: &Output, code: &str, field: Option<&str>) {
    assert_eq!(o.status.code(), Some(2), "{}", text(o));
    let body = json(o);
    assert_eq!(body["error"]["code"], code, "{body}");
    if let Some(field) = field {
        assert_eq!(body["error"]["field"], field, "{body}");
    }
}

/// A clean brief: `canon briefs approve` accepts it.
const BRIEF: &str = "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn attribute(repo: &Path, change: &str) {
    done(&canon(
        repo,
        None,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            "author",
            "--session",
            "author-session",
            "--json",
        ],
    ));
}

/// Changes the contract of the brief of `change`, as its author.
fn edit(repo: &Path, change: &str) {
    let path = brief_path(repo, change);
    let now = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, now + "\nAn edit after it was shown.\n").unwrap();
    attribute(repo, change);
}

/// A committed git repository with the changes `a` and `b`, each with a clean brief.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
    done(&canon(
        repo,
        None,
        &["init", "--no-harness", "--no-agents-md", "--json"],
    ));
    done(&canon(
        repo,
        None,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S", "--json",
        ],
    ));
    for change in ["a", "b"] {
        done(&canon(
            repo,
            None,
            &[
                "changes",
                "create",
                "--actor",
                "author",
                "--session",
                "author-session",
                "--id",
                change,
                "--subject",
                "s",
                "--title",
                change,
                "--json",
            ],
        ));
        std::fs::write(brief_path(repo, change), BRIEF).unwrap();
        attribute(repo, change);
    }
    dir
}

/// `briefs get <change> --body` in `session`: the digest it showed.
fn show(repo: &Path, session: Option<&str>, change: &str) -> String {
    let data = done(&canon(
        repo,
        session,
        &["briefs", "get", change, "--body", "--json"],
    ));
    data["digest"].as_str().expect("a digest").to_string()
}

/// A relayed approval of `change` in `session`, naming `digest` when one is given.
fn approve(repo: &Path, session: Option<&str>, change: &str, digest: Option<&str>) -> Output {
    let mut args = vec![
        "briefs",
        "approve",
        change,
        "--approver",
        "Ana",
        "--note",
        "go",
        "--relayed-via",
        "ask",
        "--relay-ref",
        "issue:1",
        "--actor",
        "plan-1",
        "--as",
        "planner",
        "--json",
    ];
    let entry = digest.map(|digest| format!("{change}={digest}"));
    if let Some(entry) = &entry {
        args.extend(["--digest", entry]);
    }
    canon(repo, session, &args)
}

/// A plan review of `change` by the reviewer whose session is `session`, naming `digest` when one is given.
fn review(repo: &Path, session: &str, change: &str, digest: Option<&str>) -> Output {
    let mut args = vec![
        "reviews",
        "brief",
        change,
        "--actor",
        "reviewer-1",
        "--round",
        "1",
        "--verdict",
        "approve",
        "--json",
    ];
    let entry = digest.map(|digest| format!("{change}={digest}"));
    if let Some(entry) = &entry {
        args.extend(["--digest", entry]);
    }
    canon(repo, Some(session), &args)
}

fn approved(repo: &Path, change: &str) -> bool {
    std::fs::read_to_string(brief_path(repo, change))
        .unwrap()
        .contains("Approved:")
}

/// subject.machine-digest.01 (F1): showing a brief notes it in the git directory and changes nothing in the work tree;
/// failure path: where the note cannot be written the brief is shown all the same, and the approval asks for the digest.
#[test]
fn subject_machine_digest_01_a_shown_brief_is_noted_outside_the_work_tree() {
    let dir = repo();
    let r = dir.path();
    let status = || git(r, &["status", "--porcelain", "--untracked-files=all"]);
    let before = status();
    show(r, Some("s1"), "a");
    assert!(r.join(".git/canon/shown").is_dir(), "the note");
    assert_eq!(status(), before, "nothing in the work tree changed");

    let dir = repo();
    let r = dir.path();
    std::fs::write(r.join(".git/canon"), "a file where the notes would go").unwrap();
    let digest = show(r, Some("s1"), "a");
    assert!(digest.starts_with("sha256:"), "{digest}");
    refused(
        &approve(r, Some("s1"), "a", None),
        "INPUT_INVALID",
        Some("/digest"),
    );
    assert!(!approved(r, "a"));
}

/// subject.machine-digest.02 (F2): an approval and a review that name no digest record the one shown; a relayed approval
/// from a session that was shown none takes the work tree's. Failure path: a brief never shown is refused, and so is a
/// review by a session that never opened it.
#[test]
fn subject_machine_digest_02_approval_and_review_take_the_shown_text() {
    let dir = repo();
    let r = dir.path();
    refused(
        &approve(r, Some("s1"), "a", None),
        "INPUT_INVALID",
        Some("/digest"),
    );
    assert!(!approved(r, "a"));

    let shown = show(r, Some("s1"), "a");
    refused(
        &review(r, "rev", "a", None),
        "INPUT_INVALID",
        Some("/digest"),
    );
    assert_eq!(show(r, Some("rev"), "a"), shown);
    let reviewed = done(&review(r, "rev", "a", None));
    assert_eq!(reviewed["digest"], shown.as_str());
    assert_eq!(reviewed["title"], "Change");

    // The session that relays the answer was shown nothing: the work tree was shown one text of the brief.
    let recorded = done(&approve(r, Some("s2"), "a", None));
    assert_eq!(recorded["digest"], shown.as_str());
    assert_eq!(recorded["title"], "Change");
    assert!(approved(r, "a"));
}

/// subject.machine-digest.03 (F3): a brief changed after it was shown is refused and nothing is recorded; shown again it
/// is approved. Failure path: a session shown nothing gets no text where the work tree was shown two.
#[test]
fn subject_machine_digest_03_a_brief_changed_after_it_was_shown_is_refused() {
    let dir = repo();
    let r = dir.path();
    show(r, Some("s1"), "a");
    show(r, Some("rev"), "a");
    edit(r, "a");
    refused(
        &approve(r, Some("s1"), "a", None),
        "RELAY_DIGEST_STALE",
        None,
    );
    refused(&review(r, "rev", "a", None), "RELAY_DIGEST_STALE", None);
    assert!(!approved(r, "a"));

    // Another session reads the new text: which one the person was shown cannot be told.
    let second = show(r, Some("s2"), "a");
    refused(
        &approve(r, Some("s3"), "a", None),
        "INPUT_INVALID",
        Some("/digest"),
    );
    assert!(!approved(r, "a"));

    assert_eq!(show(r, Some("s1"), "a"), second);
    let recorded = done(&approve(r, Some("s1"), "a", None));
    assert_eq!(recorded["digest"], second.as_str());
    assert!(approved(r, "a"));
}

fn blob(repo: &Path, bytes: &[u8]) -> PathBuf {
    let store = repo.join(".canon/artifacts/sha256");
    std::fs::create_dir_all(&store).unwrap();
    let path = store.join(format!("{:x}", Sha256::digest(bytes)));
    std::fs::write(&path, bytes).unwrap();
    path
}

/// subject.machine-digest.04 (F4): `--commit` alone carries out the preview of the same arguments the session made, and
/// a caller with no session id the last one made without one. Failure path: without its own preview, with other
/// arguments, or after a change, nothing is deleted.
#[test]
fn subject_machine_digest_04_commit_takes_the_digest_of_the_sessions_preview() {
    let dir = repo();
    let r = dir.path();
    let first = blob(r, b"one");
    let prune = |session: Option<&str>, more: &[&str]| {
        let mut args = vec!["artifacts", "prune", "--json"];
        args.extend(more);
        canon(r, session, &args)
    };
    let unpreviewed = |o: &Output| refused(o, "INPUT_INVALID", Some("/planDigest"));

    unpreviewed(&prune(Some("s1"), &["--commit"]));
    done(&prune(Some("s1"), &[]));
    unpreviewed(&prune(Some("s2"), &["--commit"]));
    unpreviewed(&prune(None, &["--commit"]));
    unpreviewed(&prune(Some("s1"), &["--commit", "--keep-days", "30"]));
    assert!(first.is_file());

    let second = blob(r, b"two");
    refused(&prune(Some("s1"), &["--commit"]), "PLAN_STALE", None);
    assert!(first.is_file() && second.is_file());

    done(&prune(Some("s1"), &[]));
    done(&prune(Some("s1"), &["--commit"]));
    assert!(!first.exists() && !second.exists());

    let third = blob(r, b"three");
    done(&prune(None, &[]));
    done(&prune(None, &["--commit"]));
    assert!(!third.exists());
}

/// subject.machine-digest.05 (F5): a given digest is taken by its first eight or more hex digits and wins over the note.
/// Failure path: a shorter prefix, and the prefix of another text, are refused.
#[test]
fn subject_machine_digest_05_a_digest_is_taken_by_its_prefix() {
    let dir = repo();
    let r = dir.path();
    let old = show(r, Some("s1"), "a");
    edit(r, "a");
    let now = show(r, Some("s1"), "a");
    let prefix = |digest: &str, hex: usize| digest[.."sha256:".len() + hex].to_string();

    for wrong in [prefix(&now, 7), prefix(&old, 8), prefix(&old, 64)] {
        refused(
            &approve(r, Some("s1"), "a", Some(&wrong)),
            "RELAY_DIGEST_STALE",
            None,
        );
        refused(
            &review(r, "rev", "a", Some(&wrong)),
            "RELAY_DIGEST_STALE",
            None,
        );
    }
    assert!(!approved(r, "a"));

    let reviewed = done(&review(r, "rev", "a", Some(&prefix(&now, 8))));
    assert_eq!(
        reviewed["digest"],
        now.as_str(),
        "the whole digest is recorded"
    );
    let recorded = done(&approve(r, Some("s9"), "a", Some(&prefix(&now, 12))));
    assert_eq!(recorded["digest"], now.as_str());
}
