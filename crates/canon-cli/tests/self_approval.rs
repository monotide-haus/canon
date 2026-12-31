//! A delegated approval refuses the brief's own author (0.56 `canon-0-56-self-approval`, scenarios `gate.self-approval.01-09`) against the built
//! `canon` binary: `authors.jsonl` written by `canon changes create` and `canon briefs attribute`, `SELF_APPROVAL` and `UNATTRIBUTED` of
//! `canon briefs approve --delegated`, and the human approval that no author record touches. The tests read machine fields only (codes, reasons,
//! fields, exit values, digests, counts, bytes), never the wording of a message or a hint.
//!
//! Tests are named by scenario id (`gate_self_approval_01_…` proves `gate.self-approval.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(String, Vec<u8>)>;

const ENTRY: &str = "\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";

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
        assert!(out.status.success(), "git {args:?}");
    }
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

/// `run` with `env` set on the command: the harness session variables the author records are defaulted from.
fn run_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    hermetic::canon()
        .args(args)
        .envs(env.iter().copied())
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

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn error_of(o: &Output, field: &str) -> String {
    json(o)["error"][field]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn brief() -> String {
    "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
        .to_string()
}

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn authors_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/authors.jsonl"))
}

/// The author records of `change`, oldest first.
fn authors(repo: &Path, change: &str) -> Vec<Value> {
    std::fs::read_to_string(authors_path(repo, change))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("a record per line"))
        .collect()
}

fn digest(repo: &Path, change: &str) -> String {
    json(&ok(repo, &["briefs", "get", change, "--body", "--json"]))["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string()
}

fn tree(dir: &Path) -> Files {
    fn walk(dir: &Path, out: &mut Files) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out
}

/// What a refused call leaves alone: the changes, the policy approval and the ledger.
fn state(r: &Path) -> (Files, Vec<u8>, Files) {
    (
        tree(&r.join(".canon/changes")),
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default(),
        tree(&r.join(".canon/ledger")),
    )
}

fn create_change(r: &Path, change: &str, actor: &str, session: &str) -> Output {
    run(
        r,
        &[
            "changes",
            "create",
            "--id",
            change,
            "--subject",
            "s",
            "--title",
            change,
            "--actor",
            actor,
            "--session",
            session,
            "--json",
        ],
    )
}

fn attribute(r: &Path, change: &str, actor: &str, session: &str) -> Output {
    run(
        r,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            actor,
            "--session",
            session,
            "--json",
        ],
    )
}

/// A repo with the subject `s`, the delegation to the orchestrator approved by a human, and the change `a` created by `a1` in session `s1`
/// whose brief is clean and attributed to `a1`/`s1` as it is.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git_seed(r);
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    let path = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&path).unwrap();
    let base = current.split("\ndelegation:").next().unwrap().trim_end();
    std::fs::write(&path, format!("{base}\n{ENTRY}")).unwrap();
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    assert!(create_change(r, "a", "a1", "s1").status.success());
    std::fs::write(brief_path(r, "a"), brief()).unwrap();
    assert!(attribute(r, "a", "a1", "s1").status.success());
    dir
}

/// One plan review of `change` by `actor`, in session `s-<actor>`, round 1, approving; its review id.
fn review(r: &Path, change: &str, actor: &str) -> String {
    review_in(r, change, actor, &format!("s-{actor}"))
}

/// One plan review of `change` by `actor` in `session`, round 1, approving; its review id.
fn review_in(r: &Path, change: &str, actor: &str, session: &str) -> String {
    let digest = format!("{change}={}", digest(r, change));
    let out = run(
        r,
        &[
            "reviews",
            "brief",
            change,
            "--as",
            "reviewer",
            "--actor",
            actor,
            "--session",
            session,
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &digest,
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    json(&out)["data"]["reviewId"].as_str().unwrap().to_string()
}

/// `canon briefs approve --delegated` as the orchestrator `actor`, in `session` (none: no `--session`).
fn approve(r: &Path, actor: &str, session: Option<&str>) -> Output {
    let mut args = vec![
        "briefs",
        "approve",
        "a",
        "--as",
        "orchestrator",
        "--actor",
        actor,
    ];
    if let Some(session) = session {
        args.extend(["--session", session]);
    }
    args.extend(["--delegated", "--json"]);
    run(r, &args)
}

fn refused(out: &Output, want_code: &str, want_reason: &str) {
    assert_eq!(out.status.code(), Some(2), "{}", text(out));
    assert_eq!(error_of(out, "code"), want_code, "{}", text(out));
    assert_eq!(error_of(out, "reason"), want_reason, "{}", text(out));
}

/// gate.self-approval.01 (F1): `changes create` writes the first author record and `briefs attribute` after an edit appends a second one without
/// touching the first.
#[test]
fn gate_self_approval_01_create_and_attribute_accumulate_author_records() {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git_seed(r);
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    let created = create_change(r, "a", "a1", "s1");
    assert!(created.status.success(), "{}", text(&created));
    let first = authors(r, "a");
    assert_eq!(first.len(), 1);
    assert_eq!(
        (first[0]["actor"].as_str(), first[0]["session"].as_str()),
        (Some("a1"), Some("s1"))
    );
    assert_eq!(first[0]["digest"].as_str(), Some(digest(r, "a").as_str()));
    let before = digest(r, "a");

    std::fs::write(
        brief_path(r, "a"),
        format!(
            "{}\nMore.\n",
            std::fs::read_to_string(brief_path(r, "a")).unwrap()
        ),
    )
    .unwrap();
    let out = attribute(r, "a", "p2", "s2");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(json(&out)["data"]["recorded"], true);
    let records = authors(r, "a");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0], first[0], "the earlier record is kept as it was");
    assert_eq!(
        (records[1]["actor"].as_str(), records[1]["session"].as_str()),
        (Some("p2"), Some("s2"))
    );
    assert_ne!(records[1]["digest"].as_str(), Some(before.as_str()));
    assert_eq!(records[1]["digest"].as_str(), Some(digest(r, "a").as_str()));
}

/// gate.self-approval.02 (F1, failure path): without a session both writers are refused with `INPUT_INVALID` and write nothing.
#[test]
fn gate_self_approval_02_a_missing_session_is_refused_and_writes_nothing() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(
        brief_path(r, "a"),
        format!(
            "{}\nMore.\n",
            std::fs::read_to_string(brief_path(r, "a")).unwrap()
        ),
    )
    .unwrap();
    let before = state(r);
    let out = run(r, &["briefs", "attribute", "a", "--actor", "p2", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "INPUT_INVALID", "{}", text(&out));
    assert_eq!(state(r), before, "a refused attribute writes nothing");

    let out = run(
        r,
        &[
            "changes",
            "create",
            "--id",
            "b",
            "--subject",
            "s",
            "--title",
            "B",
            "--actor",
            "p2",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "INPUT_INVALID", "{}", text(&out));
    assert!(
        !r.join(".canon/changes/b").exists(),
        "a refused create makes no change"
    );
    assert_eq!(state(r), before);
}

/// gate.self-approval.03 (F1): `briefs attribute` on an unchanged brief writes no second record, and `briefs check` never writes one.
#[test]
fn gate_self_approval_03_an_unchanged_brief_gets_no_second_record_and_check_writes_nothing() {
    let dir = repo();
    let r = dir.path();
    let before = state(r);
    let out = attribute(r, "a", "p2", "s2");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(json(&out)["data"]["recorded"], false);
    assert_eq!(
        authors(r, "a").len(),
        2,
        "the create and the first attribute"
    );
    assert_eq!(state(r), before, "nothing was written");

    // An edit nobody attributed: `briefs check` reads it and still writes nothing.
    std::fs::write(
        brief_path(r, "a"),
        format!(
            "{}\nMore.\n",
            std::fs::read_to_string(brief_path(r, "a")).unwrap()
        ),
    )
    .unwrap();
    let edited = state(r);
    let _ = run(r, &["briefs", "check", "a"]);
    assert_eq!(state(r), edited);
    assert_eq!(authors(r, "a").len(), 2);
}

/// gate.self-approval.04 (F2): the author's actor in the author's own session is refused with `SELF_APPROVAL`, the
/// record named, and nothing is written; a distinct non-empty session under the same actor id (subagent cross-review)
/// is independent and may approve once reviewed.
#[test]
fn gate_self_approval_04_the_authors_actor_is_refused_in_same_session_and_allowed_in_distinct_session()
 {
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let before = state(r);
    let out = approve(r, "a1", Some("s1"));
    refused(&out, "DELEGATION_REQUIRED", "SELF_APPROVAL");
    assert_eq!(error_of(&out, "field"), "/actor");
    let record = &authors(r, "a")[0];
    assert!(
        error_of(&out, "message").contains(record["digest"].as_str().unwrap()),
        "the refusal names the record: {}",
        text(&out)
    );
    assert_eq!(state(r), before, "a refused call writes nothing");

    // Distinct non-empty session under the same actor id (subagent) is treated as independent.
    let subagent = approve(r, "a1", Some("s9"));
    assert!(subagent.status.success(), "{}", text(&subagent));
}

/// gate.self-approval.05 (F2, failure paths): another actor in the author's session is refused the same way, and no session is `INPUT_INVALID`.
#[test]
fn gate_self_approval_05_the_authors_session_is_refused_under_any_actor_and_a_session_is_required()
{
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let before = state(r);
    let out = approve(r, "o2", Some("s1"));
    refused(&out, "DELEGATION_REQUIRED", "SELF_APPROVAL");
    assert_eq!(error_of(&out, "field"), "/session");
    let out = approve(r, "o2", None);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "INPUT_INVALID", "{}", text(&out));
    assert_eq!(state(r), before);
}

/// gate.self-approval.06 (F2, failure path): a brief edited after its last record is `UNATTRIBUTED` (before `NO_REVIEW`), and `briefs get` says so
/// with `canon briefs attribute` as the planner's next step.
#[test]
fn gate_self_approval_06_an_edit_without_attribute_is_unattributed_and_briefs_get_says_so() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(
        brief_path(r, "a"),
        brief().replace("Social sign-in.", "Social sign-in and SSO."),
    )
    .unwrap();
    let before = state(r);
    // No plan review is bound to the new text: UNATTRIBUTED is read first.
    let out = approve(r, "o2", Some("s2"));
    refused(&out, "DELEGATION_REQUIRED", "UNATTRIBUTED");
    assert_eq!(state(r), before);

    let show = json(&ok(r, &["briefs", "get", "a", "--json"]));
    let entries = show["data"]["delegation"].as_array().unwrap();
    assert_eq!(entries[0]["unmet"], "UNATTRIBUTED", "{show}");
    let next = show["data"]["next"].as_array().unwrap();
    assert!(
        next.iter().any(|step| step["why"]
            .as_str()
            .is_some_and(|why| why.starts_with("canon briefs attribute a"))),
        "{show}"
    );

    // The planner records it; the refusal moves on: that planner's own session is `SELF_APPROVAL` (it reads no review), another one `NO_REVIEW`.
    assert!(attribute(r, "a", "p2", "s2").status.success());
    refused(
        &approve(r, "o2", Some("s2")),
        "DELEGATION_REQUIRED",
        "SELF_APPROVAL",
    );
    refused(
        &approve(r, "o2", Some("s3")),
        "DELEGATION_REQUIRED",
        "NO_REVIEW",
    );
}

/// gate.self-approval.07 (F3): another actor in another session approves an attributed brief after an approving review by a third reviewer; the
/// author file does not move the brief's digest.
#[test]
fn gate_self_approval_07_a_third_party_approves_an_attributed_brief() {
    let dir = repo();
    let r = dir.path();
    let digest_before = digest(r, "a");
    let authors_before = std::fs::read(authors_path(r, "a")).unwrap();
    review(r, "a", "r3");
    let out = approve(r, "o2", Some("s2"));
    assert!(out.status.success(), "{}", text(&out));
    let line = std::fs::read_to_string(brief_path(r, "a")).unwrap();
    assert!(
        line.lines()
            .any(|l| l.starts_with("Approved: ") && l.contains("delegated to orchestrator o2")),
        "{line}"
    );
    assert_eq!(
        digest(r, "a"),
        digest_before,
        "the author file is outside the brief's digest"
    );
    assert_eq!(std::fs::read(authors_path(r, "a")).unwrap(), authors_before);
}

/// gate.self-approval.08 (F3, failure path): the same call with an open blocker is refused with `OPEN_BLOCKER`, as before.
#[test]
fn gate_self_approval_08_an_open_blocker_is_refused_as_before() {
    let dir = repo();
    let r = dir.path();
    let id = review(r, "a", "r3");
    let finding = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--review",
            &id,
            "--severity",
            "blocker",
            "--round",
            "1",
            "--seq",
            "1",
            "--actor",
            "r3",
            "--summary",
            "x",
            "--introduced-unknown",
            "--json",
        ],
    );
    assert!(finding.status.success(), "{}", text(&finding));
    let before = state(r);
    refused(
        &approve(r, "o2", Some("s2")),
        "DELEGATION_REQUIRED",
        "OPEN_BLOCKER",
    );
    assert_eq!(state(r), before);
}

/// gate.self-approval.09 (F3): a human approval reads no author record: it is written with the author's own name as the approver, and with no
/// `authors.jsonl` at all.
#[test]
fn gate_self_approval_09_a_human_approval_has_no_author_check() {
    let dir = repo();
    let r = dir.path();
    std::fs::remove_file(authors_path(r, "a")).unwrap();
    let out = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "a1",
            "--note",
            "Go.",
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let brief = std::fs::read_to_string(brief_path(r, "a")).unwrap();
    let line = brief
        .lines()
        .find(|l| l.starts_with("Approved: "))
        .expect("an approval line");
    assert!(
        line.starts_with("Approved: a1 ") && !line.contains("delegated"),
        "{line}"
    );
}

/// gate.self-approval.10 (F2, failure path): a plan review by an author (by actor or by session) is refused with `SELF_REVIEW` naming the review,
/// `briefs get` shows it without a caller, and a review by a third party approves.
#[test]
fn gate_self_approval_10_a_plan_review_by_an_author_is_refused_as_self_review() {
    let dir = repo();
    let r = dir.path();
    let id = review_in(r, "a", "a1", "s1");
    let before = state(r);
    let out = approve(r, "o2", Some("s2"));
    refused(&out, "DELEGATION_REQUIRED", "SELF_REVIEW");
    assert!(
        error_of(&out, "message").contains(&id),
        "the refusal names the review: {}",
        text(&out)
    );
    assert!(
        error_of(&out, "message").contains(authors(r, "a")[0]["digest"].as_str().unwrap()),
        "and the record: {}",
        text(&out)
    );
    assert_eq!(state(r), before, "a refused call writes nothing");

    // `briefs get` reads no caller and shows it, with a new review as the next step.
    let show = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(
        show["data"]["delegation"][0]["unmet"], "SELF_REVIEW",
        "{show}"
    );
    assert!(
        show["data"]["next"]
            .to_string()
            .contains("canon reviews brief a"),
        "{show}"
    );

    // The session alone matches, under another actor id.
    let dir = repo();
    let r = dir.path();
    review_in(r, "a", "r3", "s1");
    refused(
        &approve(r, "o2", Some("s2")),
        "DELEGATION_REQUIRED",
        "SELF_REVIEW",
    );

    // A review by r3 in session s3 is by no author: the same call approves.
    let dir = repo();
    let r = dir.path();
    review_in(r, "a", "r3", "s3");
    let out = approve(r, "o2", Some("s2"));
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.self-approval.11 (F2, failure path): `--session` defaults to the harness variable (the first set of `PI_SESSION_ID`, `CLAUDE_SESSION_ID`,
/// `ANTIGRAVITY_CONVERSATION_ID`) on `briefs attribute` and `briefs approve --delegated`, and an explicit one that differs is `INPUT_INVALID`.
#[test]
fn gate_self_approval_11_the_harness_session_fills_in_and_a_different_one_is_refused() {
    let dir = repo();
    let r = dir.path();
    let edit = |more: &str| {
        std::fs::write(
            brief_path(r, "a"),
            format!(
                "{}\n{more}\n",
                std::fs::read_to_string(brief_path(r, "a")).unwrap()
            ),
        )
        .unwrap();
    };
    edit("One.");
    let before = state(r);
    for env in [
        &[("PI_SESSION_ID", "s1"), ("CANON_SESSION", "s9")][..],
        &[("PI_SESSION_ID", "s1")][..],
    ] {
        let args: &[&str] = if env.len() == 1 {
            &[
                "briefs",
                "attribute",
                "a",
                "--actor",
                "p2",
                "--session",
                "s9",
                "--json",
            ]
        } else {
            &["briefs", "attribute", "a", "--actor", "p2", "--json"]
        };
        let out = run_env(r, args, env);
        assert_eq!(out.status.code(), Some(2), "{}", text(&out));
        assert_eq!(error_of(&out, "code"), "INPUT_INVALID", "{}", text(&out));
        assert_eq!(state(r), before, "a refused attribute writes nothing");
    }

    // Only the harness variable: it fills in.
    let out = run_env(
        r,
        &["briefs", "attribute", "a", "--actor", "p2", "--json"],
        &[("PI_SESSION_ID", "s1")],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(authors(r, "a")[2]["session"].as_str(), Some("s1"));

    // The first of the three that is set wins.
    edit("Two.");
    let out = run_env(
        r,
        &["briefs", "attribute", "a", "--actor", "p2", "--json"],
        &[
            ("CLAUDE_SESSION_ID", "s5"),
            ("ANTIGRAVITY_CONVERSATION_ID", "s6"),
            ("PI_SESSION_ID", "s4"),
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(authors(r, "a")[3]["session"].as_str(), Some("s4"));
    edit("Three.");
    let out = run_env(
        r,
        &["briefs", "attribute", "a", "--actor", "p2", "--json"],
        &[
            ("CLAUDE_SESSION_ID", "s5"),
            ("ANTIGRAVITY_CONVERSATION_ID", "s6"),
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(authors(r, "a")[4]["session"].as_str(), Some("s5"));

    // A delegated approval takes the session from the harness too, and refuses an explicit one that differs.
    review_in(r, "a", "r3", "s3");
    let delegated = |extra: &[&str], env: &[(&str, &str)]| {
        let mut args = vec![
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "o2",
        ];
        args.extend(extra);
        args.extend(["--delegated", "--json"]);
        run_env(r, &args, env)
    };
    let before = state(r);
    let out = delegated(&["--session", "s9"], &[("PI_SESSION_ID", "s2")]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "INPUT_INVALID", "{}", text(&out));
    assert_eq!(state(r), before);
    let out = delegated(&[], &[("PI_SESSION_ID", "s1")]);
    refused(&out, "DELEGATION_REQUIRED", "SELF_APPROVAL");
    let out = delegated(&[], &[("PI_SESSION_ID", "s2")]);
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.self-approval.12 (F2, failure path): an `authors.jsonl` line that does not parse refuses `--delegated` with `UNATTRIBUTED` naming the line;
/// `briefs get` shows it and `briefs attribute` does not repair it, until the line is removed.
#[test]
fn gate_self_approval_12_an_unparsable_author_line_is_unattributed_naming_the_line() {
    let dir = repo();
    let r = dir.path();
    review_in(r, "a", "r3", "s3");
    let good = std::fs::read_to_string(authors_path(r, "a")).unwrap();
    std::fs::write(authors_path(r, "a"), format!("{good}<<<<<<< HEAD\n")).unwrap();
    let before = state(r);
    let out = approve(r, "o2", Some("s2"));
    refused(&out, "DELEGATION_REQUIRED", "UNATTRIBUTED");
    assert!(
        error_of(&out, "message").contains("line 3"),
        "the refusal names the line: {}",
        text(&out)
    );
    assert_eq!(state(r), before, "a refused call writes nothing");

    let show = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(
        show["data"]["delegation"][0]["unmet"], "UNATTRIBUTED",
        "{show}"
    );

    // `briefs attribute` appends a record only for a new digest and does not touch the line: the refusal stays.
    assert!(attribute(r, "a", "p2", "s2").status.success());
    refused(
        &approve(r, "o2", Some("s2")),
        "DELEGATION_REQUIRED",
        "UNATTRIBUTED",
    );

    // Removing the line is the repair.
    std::fs::write(authors_path(r, "a"), good).unwrap();
    let out = approve(r, "o2", Some("s2"));
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.self-approval.13 (F1): editing a brief under a delegated policy causes `briefs check` to exit 1 with
/// blocker `brief.unattributed` and a `canon briefs attribute` hint; attributing clears it to 0 blockers.
#[test]
fn gate_self_approval_13_briefs_check_blocks_unattributed_edit_in_delegated_repo() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(
        brief_path(r, "a"),
        brief().replace("Social sign-in.", "Social sign-in and passkeys."),
    )
    .unwrap();

    let out = run(r, &["briefs", "check", "a", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let body = json(&out);
    assert_eq!(body["error"]["code"], "BRIEF_CHECK_FAILED", "{body}");
    let findings = body["data"]["findings"].as_array().unwrap();
    let unattr = findings
        .iter()
        .find(|f| f["rule"] == "brief.unattributed")
        .unwrap_or_else(|| panic!("expected brief.unattributed finding in {body}"));
    assert_eq!(unattr["level"], "error", "{body}");
    assert!(
        unattr["hint"]
            .as_str()
            .is_some_and(|h| h.contains("canon briefs attribute a")),
        "hint must name briefs attribute: {body}"
    );

    assert!(attribute(r, "a", "p2", "s2").status.success());
    let clean = run(r, &["briefs", "check", "a", "--json"]);
    assert!(clean.status.success(), "{}", text(&clean));
    assert_eq!(json(&clean)["data"]["counts"]["blockers"], 0);
}

/// gate.self-approval.14 (F1, failure path): invalid UTF-8 or a corrupt line in `authors.jsonl` produces
/// `brief.unattributed` with a file-repair hint (never `briefs attribute`), and waiving `brief.unattributed`
/// produces `brief.waiver-invalid`. Also verifies `delegation::check` surfaces invalid UTF-8 with repair hint.
#[test]
fn gate_self_approval_14_corrupt_or_non_utf8_authors_and_waiver_rejected_by_briefs_check() {
    let dir = repo();
    let r = dir.path();

    // Corrupt line: repair hint naming the line, not `briefs attribute`.
    let good = std::fs::read_to_string(authors_path(r, "a")).unwrap();
    std::fs::write(authors_path(r, "a"), format!("{good}not-json\n")).unwrap();
    let out = run(r, &["briefs", "check", "a", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let body = json(&out);
    let finding = body["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["rule"] == "brief.unattributed")
        .unwrap_or_else(|| panic!("expected brief.unattributed in {body}"));
    assert!(
        finding["excerpt"]
            .as_str()
            .is_some_and(|e| e.contains("line 3")),
        "expected corrupt line number in {body}"
    );
    assert!(
        finding["hint"]
            .as_str()
            .is_some_and(|h| h.contains("fix or remove line 3")),
        "expected repair hint in {body}"
    );

    // Invalid UTF-8 bytes: repair hint (not `briefs attribute`), and `--delegated` also surfaces repair hint.
    std::fs::write(authors_path(r, "a"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let out = run(r, &["briefs", "check", "a", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let body = json(&out);
    let finding = body["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["rule"] == "brief.unattributed")
        .unwrap_or_else(|| panic!("expected brief.unattributed for invalid UTF-8 in {body}"));
    assert!(
        finding["hint"]
            .as_str()
            .is_some_and(|h| h.contains("cannot repair unreadable bytes")),
        "expected file-repair hint in {body}"
    );
    let del = approve(r, "o2", Some("s2"));
    refused(&del, "DELEGATION_REQUIRED", "UNATTRIBUTED");
    assert!(
        json(&del)["error"]["hint"]["text"]
            .as_str()
            .is_some_and(|h| h.contains("cannot repair unreadable bytes")),
        "expected file-repair hint on delegated approval: {}",
        text(&del)
    );

    // Attempting to waive `brief.unattributed` in frontmatter is rejected as `brief.waiver-invalid`. The frontmatter is
    // outside the contract, so the author record still stands for it: the contract edit is what leaves it unattributed.
    std::fs::write(authors_path(r, "a"), &good).unwrap();
    let waived = format!(
        "---\nwaive:\n  - rule: \"brief.unattributed\"\n    section: \"brief\"\n    reason: \"skip\"\n---\n{}",
        brief().replace("Social sign-in.", "Social sign-in and passkeys.")
    );
    std::fs::write(brief_path(r, "a"), waived).unwrap();
    let out = run(r, &["briefs", "check", "a", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let body = json(&out);
    let rules: Vec<&str> = body["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["rule"].as_str())
        .collect();
    assert!(
        rules.contains(&"brief.waiver-invalid"),
        "expected brief.waiver-invalid in {body}"
    );
    assert!(
        rules.contains(&"brief.unattributed"),
        "waiver must not suppress brief.unattributed in {body}"
    );
}

/// gate.self-approval.15 (F1): repos without `delegation:` and already-approved briefs emit no `brief.unattributed`;
/// human `briefs approve --approver` still succeeds without `authors.jsonl`, and `--delegated` keeps `DELEGATION_REQUIRED / UNATTRIBUTED`.
#[test]
fn gate_self_approval_15_non_delegated_approved_and_human_approval_unaffected() {
    // 1. Delegated repo: human approval works without authors.jsonl, and approved brief emits no brief.unattributed.
    let dir = repo();
    let r = dir.path();
    std::fs::remove_file(authors_path(r, "a")).unwrap();
    let del = approve(r, "o2", Some("s2"));
    refused(&del, "DELEGATION_REQUIRED", "UNATTRIBUTED");

    let human = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Approved.",
            "--json",
        ],
    );
    assert!(human.status.success(), "{}", text(&human));
    let after = run(r, &["briefs", "check", "a", "--json"]);
    assert!(after.status.success(), "{}", text(&after));
    assert_eq!(json(&after)["data"]["counts"]["blockers"], 0);

    // 2. Non-delegated repo (no `delegation:` in policy): unattributed brief emits no brief.unattributed.
    let dir2 = repo();
    let r2 = dir2.path();
    let policy_path = r2.join(".canon/policy.yaml");
    let policy_text = std::fs::read_to_string(&policy_path).unwrap();
    let stripped = policy_text
        .split("\ndelegation:")
        .next()
        .unwrap()
        .to_string();
    std::fs::write(&policy_path, stripped).unwrap();
    std::fs::remove_file(authors_path(r2, "a")).unwrap();
    let check = run(r2, &["briefs", "check", "a", "--json"]);
    assert!(check.status.success(), "{}", text(&check));
    assert_eq!(json(&check)["data"]["counts"]["blockers"], 0);
}

/// gate.self-approval.16 (F2): `canon reviews brief` on an unattributed brief exits 2 with `BRIEF_INVALID`
/// reason `UNATTRIBUTED`, hints `canon briefs attribute`, and writes nothing; after attributing, it succeeds.
#[test]
fn gate_self_approval_16_reviews_brief_refuses_unattributed_and_succeeds_after_attribute() {
    let dir = repo();
    let r = dir.path();
    std::fs::write(
        brief_path(r, "a"),
        brief().replace("Social sign-in.", "Social sign-in and hardware keys."),
    )
    .unwrap();
    let d = digest(r, "a");
    let before = state(r);
    let out = run(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s3",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("a={d}"),
            "--json",
        ],
    );
    refused(&out, "BRIEF_INVALID", "UNATTRIBUTED");
    assert!(
        json(&out)["error"]["hint"]["text"]
            .as_str()
            .is_some_and(|h| h.contains("canon briefs attribute a")),
        "expected attribute hint: {}",
        text(&out)
    );
    assert_eq!(state(r), before, "refused reviews brief must write nothing");

    assert!(attribute(r, "a", "p2", "s2").status.success());
    let ok_out = run(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s3",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("a={d}"),
            "--json",
        ],
    );
    assert!(ok_out.status.success(), "{}", text(&ok_out));
}

/// gate.self-approval.17 (F2, failure path): invalid UTF-8 or a corrupt line in `authors.jsonl` refuses
/// `reviews brief` with `BRIEF_INVALID` reason `UNATTRIBUTED` and a repair hint, while a stale `--digest`
/// still refuses with `RELAY_DIGEST_STALE` first.
#[test]
fn gate_self_approval_17_reviews_brief_corrupt_or_non_utf8_authors_and_stale_digest_order() {
    let dir = repo();
    let r = dir.path();
    let d = digest(r, "a");

    // Stale digest still fails with RELAY_DIGEST_STALE even when authors.jsonl is missing.
    std::fs::remove_file(authors_path(r, "a")).unwrap();
    let stale = run(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s3",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("a=sha256:{}", "0".repeat(64)),
            "--json",
        ],
    );
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    assert_eq!(
        error_of(&stale, "code"),
        "RELAY_DIGEST_STALE",
        "{}",
        text(&stale)
    );

    // Corrupt line in authors.jsonl: BRIEF_INVALID / UNATTRIBUTED with line-repair hint.
    std::fs::write(authors_path(r, "a"), "corrupt-line\n").unwrap();
    let before = state(r);
    let bad_line = run(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s3",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("a={d}"),
            "--json",
        ],
    );
    refused(&bad_line, "BRIEF_INVALID", "UNATTRIBUTED");
    assert!(
        error_of(&bad_line, "message").contains("line 1"),
        "expected corrupt line number: {}",
        text(&bad_line)
    );
    assert!(
        json(&bad_line)["error"]["hint"]["text"]
            .as_str()
            .is_some_and(|h| h.contains("fix or remove line 1")),
        "expected repair hint: {}",
        text(&bad_line)
    );
    assert_eq!(state(r), before);

    // Invalid UTF-8 bytes in authors.jsonl: BRIEF_INVALID / UNATTRIBUTED with file-repair hint.
    std::fs::write(authors_path(r, "a"), [0xff, 0xfe, 0x80]).unwrap();
    let before = state(r);
    let non_utf8 = run(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s3",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("a={d}"),
            "--json",
        ],
    );
    refused(&non_utf8, "BRIEF_INVALID", "UNATTRIBUTED");
    assert!(
        json(&non_utf8)["error"]["hint"]["text"]
            .as_str()
            .is_some_and(|h| h.contains("cannot repair unreadable bytes")),
        "expected file-repair hint: {}",
        text(&non_utf8)
    );
    assert_eq!(state(r), before);
}

/// The `actor` of the approved `change_state` record of the change `a`.
fn approving_actor(r: &Path) -> Value {
    tree(&r.join(".canon/ledger"))
        .into_iter()
        .filter(|(path, _)| path.contains("/kind=change_state/"))
        .map(|(_, bytes)| serde_json::from_slice::<Value>(&bytes).unwrap())
        .find(|record| record["change_id"] == "a" && record["state"] == "approved")
        .expect("an approved change_state")["actor"]
        .clone()
}

/// gate.self-approval.18 (0.61.6 F3): a delegated approval by another session stores that session on its record.
#[test]
fn gate_self_approval_18_a_delegated_approval_records_the_approving_session() {
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let out = approve(r, "o2", Some("s2"));
    assert!(out.status.success(), "{}", text(&out));
    let actor = approving_actor(r);
    assert_eq!(actor["agent_id"], "o2", "{actor}");
    assert_eq!(actor["session_id"], "s2", "{actor}");
}

/// gate.self-approval.19 (0.61.6 F3, failure path): the writer's session is refused under another actor name, and under
/// another label while the harness names the session; neither writes anything.
#[test]
fn gate_self_approval_19_the_writers_session_is_refused_under_another_actor_or_label() {
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let before = state(r);
    refused(
        &approve(r, "o2", Some("s1")),
        "DELEGATION_REQUIRED",
        "SELF_APPROVAL",
    );
    let out = run_env(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "o2",
            "--session",
            "a-label",
            "--delegated",
            "--json",
        ],
        &[("PI_SESSION_ID", "s1")],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "INPUT_INVALID", "{}", text(&out));
    assert_eq!(state(r), before, "nothing is written");
}
