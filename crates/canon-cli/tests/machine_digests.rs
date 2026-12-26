//! canon carries a brief's digest from one command to the next (0.62.3 `canon-0-62-2-machine-digests`, scenarios
//! `subject.machine-digest.01-08`, a happy and a failure case per flow step) against the built `canon` binary: `briefs get --body` notes
//! what it showed, and `briefs approve --relayed-via` and `reviews brief` take it when they name no digest. The tests read
//! machine fields only, never the wording of a message or a hint.
//!
//! The short numbers of `canon-0-62-3-short-numbers` (`subject.short-number.01-10`, a happy and a failure case per flow
//! step) are tested here too: a text answer shows eight digits, a command takes them back, and `--json` keeps the long value.
//!
//! Tests are named by scenario id (`subject_machine_digest_01_…` proves `subject.machine-digest.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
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
    for id in ["a", "b"] {
        change(repo, id);
    }
    dir
}

/// The change `id` of the subject `s`, with a clean brief.
fn change(repo: &Path, id: &str) {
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
            id,
            "--subject",
            "s",
            "--title",
            id,
            "--json",
        ],
    ));
    std::fs::write(brief_path(repo, id), BRIEF).unwrap();
    attribute(repo, id);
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
    records::records_below(&repo.join(".canon/ledger/kind=review")).len()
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

/// The text answer of `canon <args>` in `session`, which succeeds.
fn said(repo: &Path, session: &str, args: &[&str]) -> String {
    let out = canon(repo, Some(session), args);
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The short number of the id `id`: the first eight hex digits of its SHA-256.
fn short(id: &str) -> String {
    format!("{:x}", Sha256::digest(id))[..8].to_string()
}

/// A plan review of `a` by a reviewer that read it: its long id.
fn reviewed(repo: &Path) -> String {
    show(repo, Some("rev"), "a");
    done(&review(repo, "rev", "a", None))["reviewId"]
        .as_str()
        .expect("a review id")
        .to_string()
}

/// `findings create` of a note on the review `of`.
fn finding(repo: &Path, of: &str) -> Output {
    canon(
        repo,
        Some("rev"),
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "reviewer-1",
            "--summary",
            "a note",
            "--review",
            of,
            "--json",
        ],
    )
}

/// Every record file under `.canon` of a finding, as one text.
fn findings_on_disk(repo: &Path) -> String {
    let mut all = String::new();
    let mut dirs = vec![repo.join(".canon")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.to_string_lossy().contains("kind=finding") {
                all.push_str(&std::fs::read_to_string(path).unwrap());
            }
        }
    }
    all
}

/// The arguments of a plan review of `a`, for a text answer.
const REVIEW_A: &[&str] = &[
    "reviews",
    "brief",
    "a",
    "--actor",
    "reviewer-1",
    "--round",
    "1",
    "--verdict",
    "approve",
];

/// Two ids whose SHA-256 both begin 74626748 and differ at the ninth digit.
const TWINS: [&str; 2] = ["01YWY9WHKZ9WVWXRX99TF6QPXP", "01Q39K1VK454DYPPH6V5YRWG60"];

/// The `digest:` line of `briefs get a --body` in `session`, and the whole answer.
fn body(repo: &Path, session: &str) -> (String, String) {
    let body = said(repo, session, &["briefs", "get", "a", "--body"]);
    let digest = body
        .lines()
        .last()
        .and_then(|line| line.strip_prefix("digest: "))
        .expect("the digest line")
        .to_string();
    (digest, body)
}

/// subject.short-number.01 (F1): the `digest:` line of `briefs get --body` is eight hex digits and goes back in as it
/// stands, and the whole digest is recorded.
#[test]
fn subject_short_number_01_a_digest_is_shown_in_eight_digits_and_taken_back() {
    let dir = repo();
    let r = dir.path();
    let (digest, _) = body(r, "s1");
    assert_eq!(digest.len(), 8, "{digest}");
    let whole = recorded(&approve(r, Some("s9"), "a", Some(&digest)));
    assert!(
        whole.starts_with(&format!("sha256:{digest}")) && whole.len() == "sha256:".len() + 64,
        "{whole}"
    );
}

/// subject.short-number.02 (F1, failure): a file's text is shown as it stands, with the whole digest of its `Approved:`
/// line; and where no note can be kept, the digest line is whole too, since eight digits would find nothing.
#[test]
fn subject_short_number_02_a_files_text_is_shown_as_it_stands() {
    let dir = repo();
    let r = dir.path();
    let shown = show(r, Some("s1"), "a");
    done(&approve(r, Some("s1"), "a", None));
    let (digest, body) = body(r, "s1");
    assert_eq!(digest.len(), 8, "{digest}");
    assert!(body.contains(&format!("(brief {shown})")), "{body}");

    let dir = repo();
    let r = dir.path();
    std::fs::write(r.join(".git/canon"), "a file where the notes would go").unwrap();
    let (digest, _) = self::body(r, "s1");
    assert_eq!(digest.len(), "sha256:".len() + 64, "{digest}");
    done(&approve(r, Some("s9"), "a", Some(&digest)));
}

/// subject.short-number.03 (F2): a text answer shows a review id as its short number.
#[test]
fn subject_short_number_03_a_record_id_is_shown_as_its_short_number() {
    let dir = repo();
    let r = dir.path();
    show(r, Some("rev"), "a");
    let answer = said(r, "rev", REVIEW_A);
    let long = done(&review(r, "rev", "a", None))["reviewId"]
        .as_str()
        .expect("a review id")
        .to_string();
    assert!(answer.contains(&short(&long)), "{answer}");
    assert!(!answer.contains(&long), "{answer}");
}

/// subject.short-number.04 (F2, failure): the change's slug, a name, is shown whole, also when parts of it are written as
/// a commit hash and as an id, which are shown short where they stand alone. That a session id is shown whole is the unit
/// test of `short`.
#[test]
fn subject_short_number_04_a_name_is_shown_whole() {
    let dir = repo();
    let r = dir.path();
    let slug = "revert-be4de02cd338aa0f4c1a4c1b2c5d6e7f8091a2b3-of-01mahrtksyfpgmjbtw981aqcck";
    change(r, slug);
    // With `a` and `b` approved, the brief the answer names is the one of this change.
    for other in ["a", "b"] {
        let digest = show(r, None, other);
        done(&approve(r, None, other, Some(&digest)));
    }
    show(r, Some("rev"), slug);
    let mut args = REVIEW_A.to_vec();
    args[2] = slug;
    let answer = said(r, "rev", &args);
    assert!(
        answer.contains(&format!(".canon/changes/{slug}/brief.md")),
        "{answer}"
    );
}

/// subject.short-number.05 (F3): a command given the short number records the long id, the long id still works, and a
/// plan digest, which there is nothing to find in, is shown whole.
#[test]
fn subject_short_number_05_a_short_number_is_taken_and_the_long_id_recorded() {
    let dir = repo();
    let r = dir.path();
    let long = reviewed(r);
    done(&finding(r, &short(&long)));
    let written = findings_on_disk(r);
    assert!(written.contains(&long), "{written}");
    assert!(
        !written.contains(&format!("\"{}\"", short(&long))),
        "{written}"
    );

    let dir = repo();
    let r = dir.path();
    let long = reviewed(r);
    done(&finding(r, &long));

    // A blob no record binds: there is something to preview.
    let store = r.join(".canon/artifacts/sha256");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join(format!("{:x}", Sha256::digest(b"one"))), b"one").unwrap();
    let preview = said(r, "s1", &["artifacts", "prune"]);
    let plan = preview
        .split("planDigest sha256:")
        .nth(1)
        .and_then(|rest| rest.split(';').next())
        .expect("a plan digest");
    assert_eq!(plan.len(), 64, "{preview}");
}

/// subject.short-number.06 (F3, failure): a number that names nothing is refused and nothing is written.
#[test]
fn subject_short_number_06_a_number_that_names_nothing_is_refused() {
    let dir = repo();
    let r = dir.path();
    reviewed(r);
    refused(&finding(r, "00000000"), "INPUT_INVALID", Some("/review"));
    assert_eq!(findings_on_disk(r), "");
}

/// subject.short-number.07 (F4): the longer number of one of two records that begin alike names it.
#[test]
fn subject_short_number_07_a_longer_number_names_one_of_two() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(r.join(".canon/twins"), TWINS.join("\n")).unwrap();
    let nine = format!("{:x}", Sha256::digest(TWINS[0]))[..9].to_string();
    let out = finding(r, &nine);
    // It is no review: the command's own answer names the one id it found.
    refused(&out, "FINDING_REVIEW_NOT_FOUND", Some("/review"));
    let message = json(&out)["error"]["message"].to_string();
    assert!(message.contains(TWINS[0]), "{message}");
}

/// subject.short-number.08 (F4, failure): a number two records share lists both, longer until they differ, and nothing
/// is written.
#[test]
fn subject_short_number_08_a_number_that_names_two_records_chooses_neither() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(r.join(".canon/twins"), TWINS.join("\n")).unwrap();
    let out = finding(r, "74626748");
    refused(&out, "INPUT_INVALID", Some("/review"));
    let listed = json(&out)["error"]["expected"].to_string();
    assert!(
        listed.contains("746267489") && listed.contains("746267485"),
        "{}",
        text(&out)
    );
    assert_eq!(findings_on_disk(r), "");
}

/// subject.short-number.09 (F5): `--json` and the record keep the long values.
#[test]
fn subject_short_number_09_json_and_records_keep_the_long_values() {
    let dir = repo();
    let r = dir.path();
    let digest = show(r, Some("rev"), "a");
    assert_eq!(digest.len(), "sha256:".len() + 64);
    let data = done(&review(r, "rev", "a", None));
    assert_eq!(data["digest"], digest.as_str());
    let id = data["reviewId"].as_str().expect("a review id");
    assert_eq!(id.len(), 26, "{data}");
    let written: String = records::record_files(&r.join(".canon/ledger/kind=review"))
        .iter()
        .map(|record| std::fs::read_to_string(record).unwrap())
        .collect();
    assert!(written.contains(id), "{written}");
    assert!(written.contains(&digest["sha256:".len()..]), "{written}");
}

/// subject.short-number.10 (F5, failure): the same answers in text show none of the long values.
#[test]
fn subject_short_number_10_a_text_answer_shows_no_long_value() {
    let dir = repo();
    let r = dir.path();
    let digest = show(r, Some("rev"), "a");
    let hex = &digest["sha256:".len()..];
    let answer = said(r, "rev", REVIEW_A);
    let (_, body) = body(r, "rev");
    for text in [answer, body] {
        assert!(!text.contains(hex), "{text}");
    }
}
