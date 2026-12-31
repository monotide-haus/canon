//! A delegated approval binds to the digest its approver read, and a plan review carries its reviewer's session (0.57 `canon-0-57-fixes`,
//! scenarios `gate.delegated-digest.01-04` and `gate.plan-session.01-03`, issues #247 and #249) against the built `canon` binary. The tests read
//! machine fields only (codes, reasons, exit values, digests, bytes), never the wording of a message or a hint.
//!
//! Tests are named by scenario id (`gate_delegated_digest_01_…` proves `gate.delegated-digest.01`).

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
    run_env(repo, args, &[])
}

/// `run` with `env` set on the command: the harness session variables a session is defaulted from.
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

/// What a refused call leaves alone: the changes (briefs and `authors.jsonl`), the policy approval and the ledger.
fn state(r: &Path) -> (Files, Vec<u8>, Files) {
    (
        tree(&r.join(".canon/changes")),
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default(),
        tree(&r.join(".canon/ledger")),
    )
}

fn create_change(r: &Path, change: &str, actor: &str, session: &str) {
    let out = run(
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
    );
    assert!(out.status.success(), "{}", text(&out));
    std::fs::write(brief_path(r, change), brief()).unwrap();
    attribute(r, change, actor, session);
}

fn attribute(r: &Path, change: &str, actor: &str, session: &str) {
    ok(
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
    );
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
    create_change(r, "a", "a1", "s1");
    dir
}

/// The args of one plan review of `change` by `actor`, round 1, approving, bound to `digest`; `session` is `--session` (none: the call gives none).
fn review_args<'a>(
    change: &'a str,
    actor: &'a str,
    session: Option<&'a str>,
    digest: &'a str,
) -> Vec<&'a str> {
    let mut args = vec![
        "reviews", "brief", change, "--as", "reviewer", "--actor", actor,
    ];
    if let Some(session) = session {
        args.extend(["--session", session]);
    }
    args.extend([
        "--round",
        "1",
        "--verdict",
        "approve",
        "--digest",
        digest,
        "--json",
    ]);
    args
}

/// One approving plan review of `change` by `actor` in session `s-<actor>`.
fn review(r: &Path, change: &str, actor: &str) {
    let bound = format!("{change}={}", digest(r, change));
    let session = format!("s-{actor}");
    let out = run(r, &review_args(change, actor, Some(&session), &bound));
    assert!(out.status.success(), "{}", text(&out));
}

/// `canon briefs approve <changes> --delegated` as the orchestrator `o2` in session `s2`, with `digests` as `--digest` entries.
fn approve(r: &Path, changes: &[&str], digests: &[String]) -> Output {
    let mut args: Vec<&str> = vec!["briefs", "approve"];
    args.extend(changes);
    args.extend([
        "--as",
        "orchestrator",
        "--actor",
        "o2",
        "--session",
        "s2",
        "--delegated",
    ]);
    for entry in digests {
        args.extend(["--digest", entry]);
    }
    args.push("--json");
    run(r, &args)
}

fn approved_line(r: &Path, change: &str) -> Option<String> {
    std::fs::read_to_string(brief_path(r, change))
        .unwrap()
        .lines()
        .find(|line| line.starts_with("Approved: "))
        .map(str::to_string)
}

fn refused(out: &Output, want_code: &str) {
    assert_eq!(out.status.code(), Some(2), "{}", text(out));
    assert_eq!(error_of(out, "code"), want_code, "{}", text(out));
}

/// brief.contract.46 (F1): a `--digest` read before a Materials edit still names the brief.
#[test]
fn brief_contract_46_a_digest_read_before_a_materials_edit_still_approves() {
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let read = format!("a={}", digest(r, "a"));
    std::fs::write(
        brief_path(r, "a"),
        format!("{}\n## Materials\n\n- The kickoff notes.\n", brief()),
    )
    .unwrap();
    let out = approve(r, &["a"], &[read]);
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.delegated-digest.01 (F1): `--delegated --digest <change>=<the digest now>` approves the brief as a plain `--delegated` call does.
#[test]
fn gate_delegated_digest_01_the_digest_now_approves_as_a_plain_call_does() {
    let pinned = repo();
    let r = pinned.path();
    review(r, "a", "r3");
    let now = format!("a={}", digest(r, "a"));
    let out = approve(r, &["a"], &[now]);
    assert!(out.status.success(), "{}", text(&out));
    let pinned_line = approved_line(r, "a").expect("an approval line");
    assert!(
        pinned_line.contains("delegated to orchestrator o2"),
        "{pinned_line}"
    );

    let plain = repo();
    let p = plain.path();
    review(p, "a", "r3");
    assert!(approve(p, &["a"], &[]).status.success());
    let plain_line = approved_line(p, "a").expect("an approval line");
    let tail = |line: &str| {
        line.rsplit_once(" (brief ")
            .map(|(_, digest)| digest.to_string())
    };
    assert!(tail(&pinned_line).is_some());
    assert_eq!(
        tail(&pinned_line),
        tail(&plain_line),
        "the same brief digest is bound as by a plain call"
    );
    assert!(plain_line.contains("delegated to orchestrator o2"));
}

/// gate.delegated-digest.02 (F1, failure path): after an edit and `briefs attribute`, the old digest is `RELAY_DIGEST_STALE`; the brief,
/// `authors.jsonl` and the ledger are byte-identical afterwards, and the digest is read before any other delegation condition.
#[test]
fn gate_delegated_digest_02_a_stale_digest_is_refused_and_nothing_is_written() {
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let old = format!("a={}", digest(r, "a"));
    std::fs::write(
        brief_path(r, "a"),
        brief().replace("Social sign-in.", "Social sign-in and SSO."),
    )
    .unwrap();
    attribute(r, "a", "p2", "s-p2");
    let before = state(r);

    let out = approve(r, &["a"], std::slice::from_ref(&old));
    refused(&out, "RELAY_DIGEST_STALE");
    assert_eq!(state(r), before, "a refused call writes nothing");

    // Without the digest the same call is refused for the next condition (the review is of the older text), so the digest was read first.
    let plain = approve(r, &["a"], &[]);
    refused(&plain, "DELEGATION_REQUIRED");
    assert_eq!(error_of(&plain, "reason"), "NO_REVIEW");
}

/// gate.delegated-digest.03 (F1, failure path): a digest naming a change the call does not approve is `INPUT_INVALID`, nothing written.
#[test]
fn gate_delegated_digest_03_a_digest_of_another_change_is_refused() {
    let dir = repo();
    let r = dir.path();
    review(r, "a", "r3");
    let before = state(r);
    let stray = [
        format!("a={}", digest(r, "a")),
        "other=sha256:0123456789abcdef".to_string(),
    ];
    let out = approve(r, &["a"], &stray);
    refused(&out, "INPUT_INVALID");
    assert_eq!(state(r), before);
    assert!(approved_line(r, "a").is_none());
}

/// gate.delegated-digest.04 (F1, failure path): a digest that names only one of two approved changes is `INPUT_INVALID`; a stale digest on one
/// of two approvable changes refuses both with `RELAY_DIGEST_STALE`; with no change operand the digest must name the only live change, and a stale
/// one is `RELAY_DIGEST_STALE`. Nothing is written in any of them.
#[test]
fn gate_delegated_digest_04_the_digest_covers_every_change_the_call_approves() {
    let dir = repo();
    let r = dir.path();
    create_change(r, "b", "a1", "s1");
    review(r, "a", "r3");
    review(r, "b", "r3");
    let before = state(r);
    let a = format!("a={}", digest(r, "a"));

    refused(
        &approve(r, &["a", "b"], std::slice::from_ref(&a)),
        "INPUT_INVALID",
    );
    assert_eq!(state(r), before, "one of two named: nothing written");

    let stale_b =
        "b=sha256:0000000000000000000000000000000000000000000000000000000000000000".to_string();
    refused(
        &approve(r, &["a", "b"], &[a, stale_b]),
        "RELAY_DIGEST_STALE",
    );
    assert_eq!(
        state(r),
        before,
        "the stale digest of b refuses a too: nothing written for any change"
    );
    assert!(approved_line(r, "a").is_none() && approved_line(r, "b").is_none());

    // No change operand: the only live change is read. Two live changes refuse that by themselves, so use a repo with one.
    let single = repo();
    let s = single.path();
    review(s, "a", "r3");
    let before = state(s);
    let stale =
        "a=sha256:0000000000000000000000000000000000000000000000000000000000000000".to_string();
    refused(&approve(s, &[], &[stale]), "RELAY_DIGEST_STALE");
    assert_eq!(state(s), before);
    let other =
        "other=sha256:0000000000000000000000000000000000000000000000000000000000000000".to_string();
    refused(&approve(s, &[], &[other]), "INPUT_INVALID");
    assert_eq!(state(s), before);
}

/// The review records of the ledger, as bodies.
fn reviews(r: &Path) -> Vec<Value> {
    tree(&r.join(".canon/ledger/kind=review"))
        .into_iter()
        .map(|(_, bytes)| serde_json::from_slice(&bytes).unwrap())
        .collect()
}

/// gate.plan-session.01 (F2): with the harness session set, a plan review without `--session` records that session.
#[test]
fn gate_plan_session_01_the_harness_session_is_the_reviewers() {
    let dir = repo();
    let r = dir.path();
    let bound = format!("a={}", digest(r, "a"));
    let args = review_args("a", "r9", None, &bound);
    let out = run_env(r, &args, &[("PI_SESSION_ID", "s7")]);
    assert!(out.status.success(), "{}", text(&out));
    let recorded = reviews(r);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0]["actor"]["session_id"], "s7");

    // `CANON_SESSION` fills it as well, and an explicit session that equals the harness's is accepted.
    let again = review_args("a", "r8", Some("s7"), &bound);
    assert!(
        run_env(r, &again, &[("PI_SESSION_ID", "s7")])
            .status
            .success()
    );
    let env_filled = review_args("a", "r6", None, &bound);
    assert!(
        run_env(r, &env_filled, &[("CANON_SESSION", "s5")])
            .status
            .success()
    );
    let sessions: Vec<String> = reviews(r)
        .iter()
        .map(|review| review["actor"]["session_id"].as_str().unwrap().to_string())
        .collect();
    assert!(sessions.contains(&"s5".to_string()), "{sessions:?}");
}

/// gate.plan-session.02 (F2, failure path): the author `a1` in session `s1` records a plan review as actor `r9` with the harness session `s1` and no
/// `--session`: a delegated approval by a third party is refused with `SELF_REVIEW`, naming the session of the author record.
#[test]
fn gate_plan_session_02_a_review_from_the_authors_session_is_self_review() {
    let dir = repo();
    let r = dir.path();
    let bound = format!("a={}", digest(r, "a"));
    let args = review_args("a", "r9", None, &bound);
    let out = run_env(r, &args, &[("PI_SESSION_ID", "s1")]);
    assert!(out.status.success(), "{}", text(&out));
    let before = state(r);

    let refusal = approve(r, &["a"], &[]);
    refused(&refusal, "DELEGATION_REQUIRED");
    assert_eq!(error_of(&refusal, "reason"), "SELF_REVIEW");
    let message = error_of(&refusal, "message");
    assert!(message.contains("session `s1`"), "{message}");
    assert_eq!(state(r), before);
}

/// gate.plan-session.03 (F2, failure path): no `--session`, no `CANON_SESSION` and no harness variable is `INPUT_INVALID`; with the harness
/// session `s1`, `--session s9` is refused the same way. No review is written by either.
#[test]
fn gate_plan_session_03_a_missing_or_foreign_session_is_refused_and_no_review_written() {
    let dir = repo();
    let r = dir.path();
    let bound = format!("a={}", digest(r, "a"));
    let before = state(r);

    let none = run(r, &review_args("a", "r9", None, &bound));
    refused(&none, "INPUT_INVALID");
    assert_eq!(state(r), before);

    let foreign_args = review_args("a", "r9", Some("s9"), &bound);
    let foreign = run_env(r, &foreign_args, &[("PI_SESSION_ID", "s1")]);
    refused(&foreign, "INPUT_INVALID");
    assert_eq!(state(r), before);
    assert!(reviews(r).is_empty());
}

use canon_model::{Actor, ChangeId, Envelope, Finding, FindingSeverity, RecordKind, RoleId};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;

/// One approving plan review of `change` by `actor` in session `s-<actor>`; its review id.
fn review_with_id(r: &Path, change: &str, actor: &str) -> String {
    let bound = format!("{change}={}", digest(r, change));
    let session = format!("s-{actor}");
    let out = run(r, &review_args(change, actor, Some(&session), &bound));
    assert!(out.status.success(), "{}", text(&out));
    json(&out)["data"]["reviewId"].as_str().unwrap().to_string()
}

/// `reviewer`'s blocker `a_1_1`, raised in the plan review `review_id`.
fn blocker(r: &Path, review_id: &str, reviewer: &str) {
    let out = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--review",
            review_id,
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--actor",
            reviewer,
            "--summary",
            "A's blocker",
            "--introduced-unknown",
            "--promote",
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.finding-fold.02 (F4, failure path): a second reviewer's finding recorded later under the id of the plan review's open blocker does not hide
/// it: `--delegated` is refused with `OPEN_BLOCKER` naming the id.
#[test]
fn gate_finding_fold_02_a_later_finding_under_the_same_id_does_not_hide_the_blocker() {
    let dir = repo();
    let r = dir.path();
    let id = review_with_id(r, "a", "r3");
    blocker(r, &id, "r3");
    let later = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            chrono::Utc::now() + chrono::Duration::seconds(5),
            Actor::new("r4", RoleId::parse("reviewer").unwrap()),
        ),
        ChangeId::parse("a").unwrap(),
        1,
        1,
        FindingSeverity::Note,
        "r4",
        "B's note",
    );
    GitTier::new(r.join(".canon/ledger")).write(&later).unwrap();
    let before = state(r);

    let out = approve(r, &["a"], &[]);
    refused(&out, "DELEGATION_REQUIRED");
    assert_eq!(error_of(&out, "reason"), "OPEN_BLOCKER");
    assert!(text(&out).contains("a_1_1"), "{}", text(&out));
    assert_eq!(state(r), before);
}

/// gate.finding-fold.03 (F4, failure path): reviewer A's plan review leaves an open blocker and reviewer B's later plan review of the same digest
/// approves: `--delegated` is refused with `OPEN_BLOCKER` naming A's finding, and approves once A's finding is closed.
#[test]
fn gate_finding_fold_03_a_later_reviewers_approve_does_not_hide_an_open_blocker() {
    let dir = repo();
    let r = dir.path();
    let first = review_with_id(r, "a", "r3");
    blocker(r, &first, "r3");
    review_with_id(r, "a", "r4");
    let before = state(r);

    let out = approve(r, &["a"], &[]);
    refused(&out, "DELEGATION_REQUIRED");
    assert_eq!(error_of(&out, "reason"), "OPEN_BLOCKER");
    assert!(text(&out).contains("a_1_1"), "{}", text(&out));
    assert_eq!(state(r), before);

    let closed = run(
        r,
        &[
            "findings",
            "close",
            "a_1_1",
            "--disposition",
            "fixed",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--promote",
            "--json",
        ],
    );
    assert!(closed.status.success(), "{}", text(&closed));
    let out = approve(r, &["a"], &[]);
    assert!(out.status.success(), "{}", text(&out));
}
