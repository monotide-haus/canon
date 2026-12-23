//! canon carries a brief's digest from one command to the next (0.62.3 `canon-0-62-2-machine-digests`, scenarios
//! `subject.machine-digest.01-08`, a happy and a failure case per flow step) against the built `canon` binary: `briefs get --body` notes
//! what it showed, and `briefs approve --relayed-via` and `reviews brief` take it when they name no digest. The tests read
//! machine fields only, never the wording of a message or a hint.
//!
//! Tests are named by scenario id (`subject_machine_digest_01_…` proves `subject.machine-digest.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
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

/// The reviews recorded in `repo`, of any brief.
fn reviews(repo: &Path) -> usize {
    std::fs::read_dir(repo.join(".canon/ledger/kind=review")).map_or(0, |records| records.count())
}

/// The digest `approve` or `review` recorded.
fn recorded(o: &Output) -> String {
    done(o)["digest"]
        .as_str()
        .expect("a recorded digest")
        .to_string()
}

fn prefix(digest: &str, hex: usize) -> String {
    digest[.."sha256:".len() + hex].to_string()
}

/// subject.machine-digest.01 (F1): showing a brief notes it in the git directory and changes nothing in the work tree.
#[test]
fn subject_machine_digest_01_a_shown_brief_is_noted_outside_the_work_tree() {
    let dir = repo();
    let r = dir.path();
    let status = || git(r, &["status", "--porcelain", "--untracked-files=all"]);
    let before = status();
    show(r, Some("s1"), "a");
    assert!(r.join(".git/canon/shown").is_dir(), "the note");
    assert_eq!(status(), before, "nothing in the work tree changed");
}

/// subject.machine-digest.02 (F1, failure): where the note cannot be written the brief is shown all the same, and an
/// approval that names no digest asks for one.
#[test]
fn subject_machine_digest_02_a_note_that_cannot_be_written_leaves_the_read() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(r.join(".git/canon"), "a file where the notes would go").unwrap();
    let digest = show(r, Some("s1"), "a");
    assert!(digest.starts_with("sha256:"), "{digest}");
    refused(
        &approve(r, Some("s1"), "a", None),
        "INPUT_INVALID",
        Some("/relayedVia"),
    );
    assert!(!approved(r, "a"));
}

/// subject.machine-digest.03 (F2): a review and a relayed approval that name no digest record the one shown, and a
/// relayed approval from a session that was shown none takes the work tree's.
#[test]
fn subject_machine_digest_03_approval_and_review_take_the_shown_text() {
    let dir = repo();
    let r = dir.path();
    let shown = show(r, Some("rev"), "a");
    let reviewed = done(&review(r, "rev", "a", None));
    assert_eq!(reviewed["digest"], shown.as_str());
    assert_eq!(reviewed["title"], "Change");
    assert_eq!(reviews(r), 1);

    // The session that relays the answer was shown nothing: the work tree was shown one text of the brief.
    let recorded = done(&approve(r, Some("s2"), "a", None));
    assert_eq!(recorded["digest"], shown.as_str());
    assert_eq!(recorded["title"], "Change");
    assert!(approved(r, "a"));

    // Without a session id on either side, the work tree's note serves.
    let shown = show(r, None, "b");
    let recorded = done(&approve(r, None, "b", None));
    assert_eq!(recorded["digest"], shown.as_str());
}

/// subject.machine-digest.04 (F2, failure): a brief never shown is refused, and so is a review by a session that never
/// opened it; neither records anything.
#[test]
fn subject_machine_digest_04_a_text_nobody_was_shown_is_not_taken() {
    let dir = repo();
    let r = dir.path();
    refused(
        &approve(r, Some("s1"), "a", None),
        "INPUT_INVALID",
        Some("/relayedVia"),
    );
    show(r, Some("s1"), "a");
    refused(
        &review(r, "rev", "a", None),
        "INPUT_INVALID",
        Some("/digest"),
    );
    assert!(!approved(r, "a"));
    assert_eq!(reviews(r), 0);
}

/// subject.machine-digest.05 (F3): shown again after an edit, the brief is reviewed and approved as it is now.
#[test]
fn subject_machine_digest_05_a_brief_shown_again_after_an_edit_is_taken() {
    let dir = repo();
    let r = dir.path();
    let first = show(r, Some("s1"), "a");
    edit(r, "a");
    let second = show(r, Some("s1"), "a");
    assert_ne!(first, second);
    assert_eq!(show(r, Some("rev"), "a"), second);
    assert_eq!(recorded(&review(r, "rev", "a", None)), second);
    assert_eq!(recorded(&approve(r, Some("s1"), "a", None)), second);
    assert!(approved(r, "a"));
}

/// subject.machine-digest.06 (F3, failure): a brief changed after it was shown is refused and nothing is recorded,
/// whatever another session has been shown since.
#[test]
fn subject_machine_digest_06_a_brief_changed_after_it_was_shown_is_refused() {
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

    // Another session reads the new text: which one the person was shown cannot be told.
    show(r, Some("s2"), "a");
    // s1 and the reviewer were shown the first text: what s2 was shown since is not theirs.
    refused(
        &approve(r, Some("s1"), "a", None),
        "RELAY_DIGEST_STALE",
        None,
    );
    refused(&review(r, "rev", "a", None), "RELAY_DIGEST_STALE", None);
    // A subagent has a session of its own, and a review never takes what another session was shown.
    refused(
        &review(r, "sub", "a", None),
        "INPUT_INVALID",
        Some("/digest"),
    );
    let sessionless = canon(
        r,
        None,
        &[
            "reviews",
            "brief",
            "a",
            "--actor",
            "reviewer-1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--json",
        ],
    );
    refused(&sessionless, "INPUT_INVALID", None);
    refused(
        &approve(r, Some("s3"), "a", None),
        "INPUT_INVALID",
        Some("/relayedVia"),
    );
    assert!(!approved(r, "a"));
    assert_eq!(reviews(r), 0);
}

/// subject.machine-digest.07 (F5): a given digest is taken by its first eight or more hex digits, the whole digest is
/// recorded, and it wins over the note.
#[test]
fn subject_machine_digest_07_a_digest_is_taken_by_its_prefix() {
    let dir = repo();
    let r = dir.path();
    let old = show(r, Some("s1"), "a");
    show(r, Some("rev"), "a");
    edit(r, "a");
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "briefs"]);
    // Only `other` is shown the new text: what s1 and the reviewer have noted is the old one.
    let now = show(r, Some("other"), "a");
    assert_ne!(old, now);

    let given = prefix(&now, 8);
    assert_eq!(recorded(&review(r, "rev", "a", Some(&given))), now);
    let given = prefix(&now, 12);
    assert_eq!(recorded(&approve(r, Some("s1"), "a", Some(&given))), now);
    assert!(approved(r, "a"));
}

/// subject.machine-digest.08 (F5, failure): a prefix of another text, one under eight hex digits, and the prefix of a
/// text that is only on disk are refused.
#[test]
fn subject_machine_digest_08_a_prefix_that_is_not_the_read_brief_is_refused() {
    let dir = repo();
    let r = dir.path();
    let old = show(r, Some("s1"), "a");
    edit(r, "a");
    let now = show(r, Some("s1"), "a");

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

    // A prefix finds only a text shown here or committed, never one that is merely on disk.
    std::fs::remove_dir_all(r.join(".git/canon")).unwrap();
    refused(
        &approve(r, Some("s1"), "a", Some(&prefix(&now, 8))),
        "INPUT_INVALID",
        Some("/digest"),
    );
    assert!(!approved(r, "a"));
    assert_eq!(reviews(r), 0);
}
