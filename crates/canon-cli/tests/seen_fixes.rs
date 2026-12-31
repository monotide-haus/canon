//! `canon-0-68-seen-before-shipping` F1 and F3, against the built `canon` binary, reading machine fields and the commands a message names.
//! Scenarios `gate.fix-look.01-27` (#438): a blocker closed `fixed` waits for new evidence and for one signed review by somebody who did not
//! write the fix. Scenarios `finding.closer.11-17` (#440): a finding is dismissed by a reviewer who did not write the fix. Tests are named by
//! scenario id (`gate_fix_look_03_…` proves `gate.fix-look.03`).
//!
//! The subject `s` stands at `verifying` with the approved change `a` and two scenarios, evidenced by `impl` in `s-impl` and reviewed by
//! `rev-0` before any blocker was closed.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const POLICY: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
const SCENARIOS: [&str; 2] = ["shop.cart.01", "shop.cart.02"];
const FEATURE: &str = ".canon/specs/kind=feature/area=shop/cart.feature";

const BRIEF: &str = "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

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
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
}

/// The policy where the reviewer may be the author.
fn nobody_compared() -> String {
    let own = "{ level: error, options: { distinct_actor: false } }";
    let mut policy = POLICY.to_string();
    for rule in ["review-missing", "blocker-unverified"] {
        policy = policy.replace(&format!("{rule}: error"), &format!("{rule}: {own}"));
    }
    policy
}

/// A commit that changes the code, and its sha.
fn commit(repo: &Path, content: &str) -> String {
    std::fs::write(repo.join("lib.rs"), content).unwrap();
    git(repo, &["add", "lib.rs"]);
    git(repo, &["commit", "-q", "-m", content]);
    git(repo, &["rev-parse", "HEAD"])
}

fn evidence_from(repo: &Path, scenario: &str, reference: &str, actor: &str, session: &str) {
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            scenario,
            "--class",
            "test-run",
            "--ref",
            reference,
            "--role",
            "implementer",
            "--actor",
            actor,
            "--session",
            session,
            "--promote",
        ],
    );
}

/// Every scenario of the subject evidenced again by its implementer.
fn evidence(repo: &Path, reference: &str) {
    for id in SCENARIOS {
        evidence_from(repo, id, reference, "impl", "s-impl");
    }
}

fn review(repo: &Path, scenario: &str, actor: &str, session: &str, extra: &[&str]) -> Value {
    let mut args = vec![
        "reviews",
        "scenario",
        scenario,
        "--project",
        "root",
        "--original-spec-ref",
        "specs/cart.feature",
        "--actor",
        actor,
        "--role",
        "reviewer",
        "--session",
        session,
        "--json",
    ];
    args.extend_from_slice(extra);
    json_of(&ok(repo, &args))
}

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
    commit(repo, "first");
    ok(
        repo,
        &["init", "--no-harness", "--no-agents-md", "--no-policy"],
    );
    ok(
        repo,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    ok(
        repo,
        &[
            "features",
            "create",
            "--id",
            "shop.cart",
            "--title",
            "Cart",
            "--actor",
            "u",
        ],
    );
    for status in ["specced", "building", "verifying"] {
        ok(repo, &["subjects", "move", "s", "--to", status]);
    }
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "author",
            "--session",
            "author-session",
            "--id",
            "a",
            "--subject",
            "s",
            "--title",
            "a",
        ],
    );
    std::fs::write(repo.join(".canon/changes/a/brief.md"), BRIEF).unwrap();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go",
        ],
    );
    for (id, case) in SCENARIOS.into_iter().zip(["happy", "failure"]) {
        ok(
            repo,
            &[
                "scenarios",
                "create",
                "--id",
                id,
                "--title",
                id,
                "--subject",
                "s",
                "--case",
                case,
            ],
        );
        edit_feature(
            repo,
            &format!("  @{id}\n"),
            &format!("  @flow:a.F1\n  @{id}\n"),
        );
    }
    policy::put(repo, POLICY);
    evidence(repo, "first run");
    for id in SCENARIOS {
        review(repo, id, "rev-0", "s-rev-0", &[]);
    }
    dir
}

fn edit_feature(repo: &Path, from: &str, to: &str) {
    let feature = repo.join(FEATURE);
    let spec = std::fs::read_to_string(&feature).unwrap();
    assert!(spec.contains(from), "{spec}");
    std::fs::write(&feature, spec.replace(from, to)).unwrap();
}

/// A blocker on `a`, raised by `rev-0` in `s-rev-0`.
fn raise(repo: &Path, seq: u32, extra: &[&str]) {
    let seq = seq.to_string();
    let mut args = vec![
        "findings",
        "create",
        "--change",
        "a",
        "--round",
        "1",
        "--seq",
        &seq,
        "--severity",
        "blocker",
        "--introduced-unknown",
        "--actor",
        "rev-0",
        "--session",
        "s-rev-0",
        "--summary",
        "the cart drops an item",
    ];
    args.extend_from_slice(extra);
    ok(repo, &args);
}

fn close(repo: &Path, seq: u32, extra: &[&str]) {
    let id = format!("a_1_{seq}");
    let mut args = vec!["findings", "close", id.as_str(), "--disposition", "fixed"];
    args.extend_from_slice(extra);
    ok(repo, &args);
}

/// How the implementer closes: its own name and session, no role.
const BY_IMPL: [&str; 4] = ["--actor", "impl", "--session", "s-impl"];

/// A blocker raised, fixed by a commit, closed by the implementer and evidenced again by the same checks; the fix commit.
fn fixed_blocker(repo: &Path) -> String {
    raise(repo, 1, &[]);
    let fix = commit(repo, "fixed");
    close(repo, 1, &BY_IMPL);
    evidence(repo, "second run");
    fix
}

/// The `open-blocker` violations of `canon gate check`, `(subject, message)`.
fn open_blockers(repo: &Path) -> Vec<(String, String)> {
    let out = run(repo, &["gate", "check", "--json"]);
    json_of(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter(|v| v["class"] == "open-blocker")
        .map(|v| {
            (
                v["subject"].as_str().unwrap().to_string(),
                v["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn waiting(repo: &Path) -> Vec<String> {
    open_blockers(repo)
        .into_iter()
        .map(|(subject, message)| {
            assert!(message.contains("canon reviews scenario "), "{message}");
            subject
        })
        .collect()
}

fn assert_settled(repo: &Path, when: &str) {
    let found = open_blockers(repo);
    assert!(found.is_empty(), "{when}: {found:?}");
}

/// The files of `kind` in the ledger, each with its record.
fn records(repo: &Path, kind: &str) -> Vec<(PathBuf, Value)> {
    let mut found = Vec::new();
    let mut stack = vec![repo.join(format!(".canon/ledger/kind={kind}"))];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let body = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
                found.push((path, body));
            }
        }
    }
    found
}

/// The ledger's one closing record of seq `seq`.
fn closed(repo: &Path, seq: u32) -> (PathBuf, Value) {
    records(repo, "finding")
        .into_iter()
        .find(|(_, body)| body["seq"] == seq && body["disposition"] == "fixed")
        .expect("a closed finding")
}

/// Rewrites the closing record of `seq` as a canon before 0.68 wrote it: without the mark.
fn unmark(repo: &Path, seq: u32) {
    rewrite_close(repo, seq, |body| {
        body.as_object_mut()
            .unwrap()
            .remove("first_fixed")
            .expect("this canon marks a close");
    });
}

/// Puts what `edit` makes of the closing record of `seq` in its place.
fn rewrite_close(repo: &Path, seq: u32, edit: impl FnOnce(&mut Value)) {
    let (path, mut body) = closed(repo, seq);
    edit(&mut body);
    canon_model::envelope_check::seal_record(canon_model::RecordKind::Finding, &mut body).unwrap();
    let relative =
        canon_store::partition::expected_relative_path(canon_model::RecordKind::Finding, &body)
            .unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::write(
        repo.join(".canon/ledger").join(relative),
        serde_json::to_string_pretty(&body).unwrap(),
    )
    .unwrap();
}

#[test]
fn gate_fix_look_01_new_evidence_alone_does_not_ship_a_fix_nobody_else_read() {
    let dir = fixture();
    let repo = dir.path();
    let fix = fixed_blocker(repo);
    let found = open_blockers(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    let (subject, message) = &found[0];
    assert_eq!(subject, "a#1.1");
    assert!(
        message.contains(&fix)
            && message.contains("canon reviews scenario shop.cart.01 --project root"),
        "{message}"
    );
    assert!(!message.contains("canon evidence"), "{message}");

    // A step that holds a value only the reviewer knows is in the text answer alone, which shortens commits.
    let steps = text(&ok(repo, &["status"]));
    assert!(
        steps.contains("canon reviews scenario shop.cart.01 --project root")
            && steps.contains("a#1.1")
            && steps.contains(&fix[..8]),
        "{steps}"
    );
    assert!(!steps.contains("--to shipped"), "{steps}");

    let refused = run(
        repo,
        &["subjects", "move", "s", "--to", "shipped", "--json"],
    );
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    let error = &json_of(&refused)["error"];
    assert_eq!(error["reason"], "OPEN_BLOCKER", "{error}");
    assert!(error["message"].as_str().unwrap().contains(&fix), "{error}");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("canon reviews scenario shop.cart.01") && !hint.contains("canon evidence"),
        "{error}"
    );
}

#[test]
fn gate_fix_look_02_one_review_from_another_session_settles_it_and_the_subject_ships() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    review(repo, SCENARIOS[1], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "one scenario was reviewed after the close");
    ok(repo, &["subjects", "move", "s", "--to", "shipped"]);
}

#[test]
fn gate_fix_look_03_the_closers_review_the_authors_and_an_earlier_one_are_no_look() {
    let dir = fixture();
    let repo = dir.path();
    // The closer recorded no evidence, so only the close itself stands against its reviews.
    raise(repo, 1, &[]);
    review(repo, SCENARIOS[0], "rev-early", "s-rev-early", &[]);
    commit(repo, "fixed");
    close(repo, 1, &["--actor", "fixer", "--session", "s-fixer"]);
    evidence(repo, "second run");
    assert_eq!(waiting(repo), ["a#1.1"], "a review from before the close");
    review(repo, SCENARIOS[0], "fixer", "s-other", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "the actor that closed it");
    review(repo, SCENARIOS[0], "rev-1", "s-fixer", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "the session that closed it");
    // Whoever recorded the evidence, under another session.
    review(repo, SCENARIOS[0], "impl", "s-impl-2", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "the actor of the evidence");
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "an independent review");
}

#[test]
fn gate_fix_look_04_look_and_evidence_count_in_either_order_and_one_look_settles_both_blockers() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    raise(repo, 2, &["--scenario", SCENARIOS[0]]);
    commit(repo, "fixed");
    close(repo, 1, &BY_IMPL);
    close(repo, 2, &BY_IMPL);
    let before = open_blockers(repo);
    assert!(
        before.len() == 2
            && before.iter().all(|(_, message)| {
                message.contains("canon evidence") && message.contains("canon reviews scenario")
            }),
        "both halves are named at once: {before:?}"
    );
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_eq!(
        open_blockers(repo).len(),
        2,
        "the evidence is still missing"
    );
    evidence(repo, "second run");
    assert_settled(repo, "evidence after the look");
}

#[test]
fn gate_fix_look_05_a_blocker_that_names_a_scenario_waits_for_a_look_at_that_one() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &["--scenario", SCENARIOS[1]]);
    commit(repo, "fixed");
    close(repo, 1, &BY_IMPL);
    evidence(repo, "second run");
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    let found = open_blockers(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].1.contains("canon reviews scenario shop.cart.02"),
        "{found:?}"
    );
    review(repo, SCENARIOS[1], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "the scenario it names was reviewed");
}

#[test]
fn gate_fix_look_06_a_reviewer_who_closes_it_has_looked() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    commit(repo, "fixed");
    close(
        repo,
        1,
        &[
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s-rev-1",
        ],
    );
    assert_eq!(open_blockers(repo).len(), 1, "the evidence is still owed");
    evidence(repo, "second run");
    assert_settled(repo, "the reviewer read the fix it closed");
}

#[test]
fn gate_fix_look_07_a_close_as_reviewer_with_no_session_or_the_authors_is_no_look() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    raise(repo, 2, &[]);
    commit(repo, "fixed");
    close(repo, 1, &["--as", "reviewer", "--actor", "rev-1"]);
    close(
        repo,
        2,
        &[
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s-impl",
        ],
    );
    evidence(repo, "second run");
    assert_eq!(waiting(repo), ["a#1.1", "a#1.2"]);
}

#[test]
fn gate_fix_look_08_a_blocker_closed_before_0_68_is_asked_for_nothing_new() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    unmark(repo, 1);
    assert_settled(repo, "the record has no mark");
    let head = commit(repo, "fixed better");
    close(
        repo,
        1,
        &[
            "--resolution-rev",
            &head,
            "--actor",
            "impl",
            "--session",
            "s-impl",
        ],
    );
    evidence(repo, "third run");
    assert_settled(repo, "closing it again marks nothing");
    let marked: Vec<Value> = records(repo, "finding")
        .into_iter()
        .map(|(_, body)| body)
        .filter(|body| body.get("first_fixed").is_some())
        .collect();
    assert!(marked.is_empty(), "{marked:?}");
}

#[test]
fn gate_fix_look_09_a_look_once_taken_keeps_counting() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    let mark = closed(repo, 1).1["first_fixed"].clone();
    assert!(mark.is_object(), "{mark}");
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    edit_feature(
        repo,
        "Scenario: shop.cart.01",
        "Scenario: the cart keeps an item",
    );
    ok(repo, &["inventory", "sync"]);
    assert_settled(repo, "the review went stale");
    let head = commit(repo, "fixed better");
    close(
        repo,
        1,
        &[
            "--resolution-rev",
            &head,
            "--actor",
            "impl",
            "--session",
            "s-impl",
        ],
    );
    evidence(repo, "third run");
    assert_settled(repo, "closed again with another commit");
    let again = records(repo, "finding")
        .into_iter()
        .map(|(_, body)| body)
        .find(|body| body["resolution_sha"] == head.as_str())
        .expect("the second close");
    assert_eq!(
        again["first_fixed"], mark,
        "the first close stays the first"
    );
}

#[test]
fn gate_fix_look_10_a_review_of_a_commit_without_the_fix_counts_and_warns() {
    let dir = fixture();
    let repo = dir.path();
    let before = git(repo, &["rev-parse", "HEAD"]);
    let fix = fixed_blocker(repo);
    let answer = review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &["--rev", &before]);
    let warnings = answer["meta"]["warnings"].to_string();
    assert!(
        warnings.contains("REVIEW_FIX_ABSENT")
            && warnings.contains("a#1.1")
            && warnings.contains(&fix),
        "{answer}"
    );
    assert_settled(repo, "the review counts");
    let answer = review(repo, SCENARIOS[1], "rev-1", "s-rev-1", &["--rev", &before]);
    assert!(
        !answer.to_string().contains("REVIEW_FIX_ABSENT"),
        "nothing waits for a look any more: {answer}"
    );
}

#[test]
fn gate_fix_look_11_the_same_review_is_written_again_once_a_blocker_was_closed_after_it() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    close(repo, 1, &BY_IMPL);
    evidence(repo, "second run");
    let again = review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_ne!(again["data"]["unchanged"], true, "{again}");
    assert_settled(repo, "the second review is after the close");
    let repeat = review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_eq!(repeat["data"]["unchanged"], true, "{repeat}");
}

#[test]
fn gate_fix_look_12_without_distinct_actor_the_look_may_be_the_closers_own() {
    let dir = fixture();
    let repo = dir.path();
    policy::put(repo, nobody_compared());
    raise(repo, 1, &[]);
    commit(repo, "fixed");
    let fixer = ["--actor", "fixer", "--session", "s-fixer"];
    close(repo, 1, &fixer);
    evidence(repo, "second run");
    assert_eq!(waiting(repo), ["a#1.1"]);
    review(repo, SCENARIOS[0], "fixer", "s-fixer", &[]);
    assert_settled(repo, "nobody is compared");
}

#[test]
fn gate_fix_look_13_a_person_ships_over_the_missing_look() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    ok(
        repo,
        &[
            "subjects",
            "move",
            "s",
            "--to",
            "shipped",
            "--override-reason",
            "I read it myself",
        ],
    );
    assert_settled(repo, "the waiver covers it");
    let gate = json_of(&run(repo, &["gate", "check", "--json"]));
    let waived = gate["data"]["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|advisory| advisory["kind"] == "review_waivers")
        .unwrap_or_else(|| panic!("no waiver is listed: {gate}"));
    assert!(waived.to_string().contains("a#1.1"), "{waived}");
    let subject = records(repo, "subject")
        .into_iter()
        .map(|(_, body)| body)
        .find(|body| body["status"] == "shipped")
        .expect("the shipped subject");
    assert!(
        subject["status_override"]["waived"]
            .to_string()
            .contains("a#1.1"),
        "{subject}"
    );
}

#[test]
fn gate_fix_look_14_when_what_it_names_is_retired_any_evidenced_scenario_gives_the_look() {
    let dir = fixture();
    let repo = dir.path();
    // A surface keeps a scenario of each case, so the one retired is a third.
    let third = "shop.cart.03";
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            third,
            "--title",
            third,
            "--subject",
            "s",
            "--case",
            "failure",
        ],
    );
    edit_feature(
        repo,
        &format!("  @{third}\n"),
        &format!("  @flow:a.F1\n  @{third}\n"),
    );
    evidence_from(repo, third, "first run", "impl", "s-impl");
    review(repo, third, "rev-0", "s-rev-0", &[]);
    raise(repo, 1, &["--scenario", third]);
    commit(repo, "fixed");
    close(repo, 1, &BY_IMPL);
    evidence_from(repo, third, "second run", "impl", "s-impl");
    evidence(repo, "second run");
    assert!(
        open_blockers(repo)[0]
            .1
            .contains("canon reviews scenario shop.cart.03"),
        "while it stands, the look is of what the blocker names"
    );
    ok(
        repo,
        &[
            "scenarios",
            "retire",
            third,
            "--reason",
            "the shop dropped it",
            "--approver",
            "Ana",
        ],
    );
    let found = open_blockers(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].1.contains("canon reviews scenario shop.cart.01"),
        "{found:?}"
    );
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "a scenario that is left was reviewed");
}

/// How an independent reviewer closes: its own name and session, and the role.
const BY_REVIEWER: [&str; 6] = [
    "--as",
    "reviewer",
    "--actor",
    "rev-1",
    "--session",
    "s-rev-1",
];

#[test]
fn gate_fix_look_15_evidence_the_reviewer_records_later_leaves_the_blocker_settled() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    raise(repo, 2, &["--scenario", SCENARIOS[1]]);
    close(repo, 2, &BY_REVIEWER);
    evidence(repo, "third run");
    review(repo, SCENARIOS[0], "rev-2", "s-rev-2", &[]);
    assert_settled(repo, "one was reviewed, one closed by its reviewer");
    evidence_from(repo, SCENARIOS[0], "their own run", "rev-2", "s-rev-2");
    evidence_from(repo, SCENARIOS[1], "their own run", "rev-1", "s-rev-1");
    assert_settled(repo, "the reviewers recorded evidence after they looked");
    for id in SCENARIOS {
        review(repo, id, "rev-3", "s-rev-3", &[]);
    }
    ok(repo, &["subjects", "move", "s", "--to", "shipped"]);
    evidence_from(repo, SCENARIOS[0], "after it shipped", "rev-2", "s-rev-2");
    evidence_from(repo, SCENARIOS[1], "after it shipped", "rev-1", "s-rev-1");
    assert_settled(repo, "a shipped subject does not turn red");
}

/// The text of `scenario` in the `.feature` file, from the blank line before it to the next.
fn block_of(repo: &Path, scenario: &str) -> String {
    let spec = std::fs::read_to_string(repo.join(FEATURE)).unwrap();
    spec.split("\n\n")
        .find(|block| block.contains(&format!("  @{scenario}\n")))
        .unwrap_or_else(|| panic!("{scenario} is not in {spec}"))
        .to_string()
}

#[test]
fn gate_fix_look_16_a_look_keeps_counting_when_its_scenario_is_deleted_or_moves() {
    for moves in [false, true] {
        let dir = fixture();
        let repo = dir.path();
        fixed_blocker(repo);
        review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
        assert_settled(repo, "one scenario was reviewed");
        let block = block_of(repo, SCENARIOS[0]);
        if moves {
            ok(
                repo,
                &[
                    "subjects", "create", "--id", "t", "--domain", "dev", "--title", "T",
                ],
            );
            edit_feature(repo, &block, &block.replace("@subject:s\n", "@subject:t\n"));
        } else {
            edit_feature(repo, &block, "");
        }
        ok(repo, &["inventory", "sync"]);
        assert_settled(repo, if moves { "it moved" } else { "it was deleted" });
        // The same reviewer again, which sends its earlier review of a scenario to the archive.
        review(repo, SCENARIOS[1], "rev-1", "s-rev-1", &[]);
        assert_settled(repo, "a later review of another scenario");
    }
}

#[test]
fn gate_fix_look_17_a_blocker_deferred_and_fixed_again_is_not_looked_at_twice() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    raise(repo, 2, &[]);
    close(repo, 2, &BY_REVIEWER);
    evidence(repo, "third run");
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "both were looked at");
    let marks = [1, 2].map(|seq| closed(repo, seq).1["first_fixed"].clone());
    for seq in [1, 2] {
        let out = dismiss(repo, seq, "deferred", &[], &BY_REVIEWER);
        assert!(out.status.success(), "{}", text(&out));
    }
    commit(repo, "fixed again");
    for (seq, mark) in [1, 2].into_iter().zip(&marks) {
        close(repo, seq, &BY_IMPL);
        let again = closed(repo, seq).1;
        assert_eq!(
            &again["first_fixed"], mark,
            "the first close stays the first"
        );
    }
    evidence(repo, "fourth run");
    assert_settled(repo, "fixed again after it was deferred");
}

#[test]
fn gate_fix_look_18_evidence_somebody_else_recorded_later_hides_no_author() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    commit(repo, "fixed");
    close(repo, 1, &["--actor", "orch", "--session", "s-orch"]);
    for id in SCENARIOS {
        evidence_from(repo, id, "ci run", "ci", "s-ci");
    }
    review(repo, SCENARIOS[0], "impl", "s-impl", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "the author of the first evidence");
    review(repo, SCENARIOS[1], "rev-1", "s-impl", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "its session under another name");
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "an independent review");
}

#[test]
fn gate_fix_look_19_a_blocker_born_fixed_is_read_only_by_a_declared_reviewer() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &["--disposition", "fixed"]);
    raise(repo, 2, &["--disposition", "fixed", "--role", "reviewer"]);
    evidence(repo, "second run");
    assert_eq!(waiting(repo), ["a#1.1"], "no role was declared for it");
    review(repo, SCENARIOS[0], "rev-0", "s-rev-0", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "it closed the blocker itself");
    let before = records(repo, "finding").len();
    raise(repo, 1, &["--disposition", "fixed"]);
    assert_eq!(records(repo, "finding").len(), before, "a repeat");
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "an independent review");
}

#[test]
fn gate_fix_look_20_whoever_closed_it_again_before_the_look_has_not_looked() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    commit(repo, "fixed");
    close(repo, 1, &["--actor", "one", "--session", "s-one"]);
    let better = commit(repo, "fixed better");
    close(
        repo,
        1,
        &[
            "--resolution-rev",
            &better,
            "--actor",
            "two",
            "--session",
            "s-two",
        ],
    );
    evidence(repo, "second run");
    for (actor, session) in [("two", "s-two"), ("one", "s-one")] {
        review(repo, SCENARIOS[0], actor, session, &[]);
        assert_eq!(waiting(repo), ["a#1.1"], "{actor} closed it");
    }
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "an independent review");
}

#[test]
fn gate_fix_look_21_a_review_from_before_the_close_is_named_with_both_times() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    review(repo, SCENARIOS[0], "rev-early", "s-rev-early", &[]);
    commit(repo, "fixed");
    close(repo, 1, &BY_IMPL);
    evidence(repo, "second run");
    let found = open_blockers(repo);
    let to_millis = |stamp: &Value| stamp.as_str().unwrap()[..23].to_string();
    let reviewed = records(repo, "review")
        .into_iter()
        .map(|(_, body)| body)
        .find(|body| body["reviewer"] == "rev-early")
        .expect("the early review");
    let mark = closed(repo, 1).1["first_fixed"].clone();
    for time in [to_millis(&reviewed["at"]), to_millis(&mark["at"])] {
        assert!(found[0].1.contains(&time), "{time}: {found:?}");
    }
    // The closer's clock ran an hour ahead of the reviewer's.
    rewrite_close(repo, 1, |body| {
        body["first_fixed"]["at"] = (chrono::Utc::now() + chrono::Duration::hours(1))
            .to_rfc3339()
            .into();
    });
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "it was recorded after the close");
}

/// A blocker of which `orch` closed the fix that `impl` wrote.
fn closed_by_another(repo: &Path) {
    raise(repo, 1, &[]);
    commit(repo, "fixed");
    close(repo, 1, &["--actor", "orch", "--session", "s-orch"]);
}

/// Evidence of every scenario that stays in staging.
fn staged_evidence(repo: &Path, actor: &str, session: &str) {
    for id in SCENARIOS {
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--project",
                "root",
                "--scenario",
                id,
                "--class",
                "test-run",
                "--ref",
                "a staged run",
                "--role",
                "implementer",
                "--actor",
                actor,
                "--session",
                session,
                "--no-promote",
            ],
        );
    }
}

/// Every file that holds evidence, staged or not.
fn evidence_files(repo: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![repo.join(".canon")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.to_string_lossy().contains("kind=evidence") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// `canon evidence <command> --json` by `dev` in `s-dev`.
fn evidence_by_dev(repo: &Path, command: &str, extra: &[&str]) -> Output {
    let mut args = vec!["evidence", command, "--project", "root", "--json"];
    args.extend(["--role", "implementer", "--actor", "dev"]);
    args.extend(["--session", "s-dev"]);
    args.extend(extra);
    run(repo, &args)
}

/// The refusal of `dev`'s evidence of `scenario`, committed and staged, after which no file is new.
fn dev_is_refused(repo: &Path, scenario: &str) {
    let before = evidence_files(repo);
    for promote in ["--promote", "--no-promote"] {
        let one = ["--scenario", scenario, "--class", "test-run"];
        let more = ["--ref", "their run", promote];
        let out = evidence_by_dev(repo, "add", &[&one[..], &more].concat());
        assert_eq!(out.status.code(), Some(2), "{}", text(&out));
        let error = json_of(&out)["error"].clone();
        assert_eq!(error["code"], "EVIDENCE_DENIED", "{error}");
        assert_eq!(error["reason"], "SELF_REVIEW", "{error}");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("a#1.1") && message.contains(scenario),
            "{error}"
        );
        assert_eq!(evidence_files(repo), before, "nothing is written");
    }
}

#[test]
fn gate_fix_look_22_whoever_looked_does_not_record_the_first_new_evidence() {
    for closes in [false, true] {
        let dir = fixture();
        let repo = dir.path();
        if closes {
            raise(repo, 1, &[]);
            commit(repo, "fixed");
            close(
                repo,
                1,
                &["--as", "reviewer", "--actor", "dev", "--session", "s-dev"],
            );
        } else {
            closed_by_another(repo);
            review(repo, SCENARIOS[0], "dev", "s-dev", &[]);
        }
        for id in SCENARIOS {
            dev_is_refused(repo, id);
            evidence_from(repo, id, "ci run", "ci", "s-ci");
        }
        assert_settled(repo, "CI recorded what `dev` read");
        for id in SCENARIOS {
            evidence_from(repo, id, "their run", "dev", "s-dev");
        }
        assert_settled(repo, "`dev` records as before");
    }
    let dir = fixture();
    let repo = dir.path();
    let policy = nobody_compared();
    policy::put(repo, policy);
    closed_by_another(repo);
    review(repo, SCENARIOS[0], "dev", "s-dev", &[]);
    for id in SCENARIOS {
        evidence_from(repo, id, "their run", "dev", "s-dev");
    }
    assert_settled(repo, "nobody is compared");
}

#[test]
fn gate_fix_look_23_a_settled_blocker_stays_settled_whatever_evidence_comes() {
    // Evidence staged and promoted after another's.
    let dir = fixture();
    let repo = dir.path();
    closed_by_another(repo);
    review(repo, SCENARIOS[0], "dev", "s-dev", &[]);
    dev_is_refused(repo, SCENARIOS[0]);
    evidence(repo, "second run");
    assert_settled(repo, "it was looked at and evidenced");
    staged_evidence(repo, "dev", "s-dev");
    evidence(repo, "third run");
    ok(repo, &["gate", "promote"]);
    assert_settled(repo, "their staged evidence was promoted");

    // A change two subjects hold, of which one ships first.
    let dir = fixture();
    let repo = dir.path();
    ok(
        repo,
        &[
            "subjects", "create", "--id", "t", "--domain", "dev", "--title", "T",
        ],
    );
    ok(repo, &["subjects", "adopt", "t", "--change", "a"]);
    let block = block_of(repo, SCENARIOS[1]);
    edit_feature(repo, &block, &block.replace("@subject:s\n", "@subject:t\n"));
    ok(repo, &["inventory", "sync"]);
    closed_by_another(repo);
    review(repo, SCENARIOS[1], "dev", "s-dev", &[]);
    evidence_from(repo, SCENARIOS[0], "ci run", "ci", "s-ci");
    review(repo, SCENARIOS[0], "rev-3", "s-rev-3", &[]);
    ok(repo, &["subjects", "move", "s", "--to", "shipped"]);
    dev_is_refused(repo, SCENARIOS[1]);
    evidence_from(repo, SCENARIOS[1], "ci run", "ci", "s-ci");
    assert_settled(repo, "both subjects have their evidence");
    evidence_from(repo, SCENARIOS[1], "their run", "dev", "s-dev");
    assert_settled(repo, "the shipped subject does not turn red");

    // The look on one branch and its author's evidence on another meet unjudged.
    let dir = fixture();
    let repo = dir.path();
    closed_by_another(repo);
    let record = |message: &str| {
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", message]);
    };
    record("closed");
    git(repo, &["checkout", "-q", "-b", "other"]);
    for id in SCENARIOS {
        evidence_from(repo, id, "their run", "dev", "s-dev");
    }
    record("their evidence");
    git(repo, &["checkout", "-q", "main"]);
    review(repo, SCENARIOS[0], "dev", "s-dev", &[]);
    evidence(repo, "second run");
    record("looked at and evidenced");
    assert_settled(repo, "before the merge");
    git(repo, &["merge", "-q", "--no-edit", "other"]);
    assert_settled(repo, "after the merge");
}

#[test]
fn gate_fix_look_24_a_look_at_the_fix_of_another_branch_is_no_look() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    assert_settled(repo, "it was looked at");
    rewrite_close(repo, 1, |body| {
        let at = body["first_fixed"]["at"].as_str().unwrap();
        let at = chrono::DateTime::parse_from_rfc3339(at).unwrap();
        body["first_fixed"]["at"] = (at - chrono::Duration::milliseconds(1)).to_rfc3339().into();
    });
    assert_eq!(
        waiting(repo),
        ["a#1.1"],
        "it was closed apart from the look"
    );
}

#[test]
fn gate_fix_look_25_evidence_in_staging_tells_its_author() {
    let dir = fixture();
    let repo = dir.path();
    closed_by_another(repo);
    staged_evidence(repo, "dev", "s-dev");
    evidence(repo, "second run");
    review(repo, SCENARIOS[0], "dev", "s-dev", &[]);
    assert_eq!(waiting(repo), ["a#1.1"], "its evidence is staged");
}

#[test]
fn gate_fix_look_26_a_look_in_the_archive_counts() {
    let dir = fixture();
    let repo = dir.path();
    fixed_blocker(repo);
    review(repo, SCENARIOS[0], "rev-1", "s-rev-1", &[]);
    let (look, _) = records(repo, "review")
        .into_iter()
        .find(|(_, body)| body["fixes_seen"].is_array())
        .expect("the look");
    let below = look.strip_prefix(repo.join(".canon/ledger")).unwrap();
    let archived = repo.join(".canon/archive").join(below);
    std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
    std::fs::rename(&look, archived).unwrap();
    let left = records(repo, "review");
    assert!(
        left.iter()
            .all(|(_, body)| body.get("fixes_seen").is_none())
    );
    assert_settled(repo, "an older canon archived the look");
}

#[test]
fn gate_fix_look_27_a_batch_skips_the_scenario_its_recorder_looked_at() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &["--scenario", SCENARIOS[0]]);
    commit(repo, "fixed");
    close(repo, 1, &["--actor", "orch", "--session", "s-orch"]);
    review(repo, SCENARIOS[0], "dev", "s-dev", &[]);
    let batch = |of: &[&str]| {
        let cases: String = of
            .iter()
            .map(|id| format!("<testcase classname=\"c\" name=\"{id} works\"/>"))
            .collect();
        let report = format!("<testsuite name=\"s\">{cases}</testsuite>");
        std::fs::write(repo.join(".canon/junit.xml"), report).unwrap();
        let report = ["--report", "junit:.canon/junit.xml", "--promote"];
        evidence_by_dev(repo, "add-all", &report)
    };
    let out = batch(&SCENARIOS);
    assert!(out.status.success(), "{}", text(&out));
    let answer = json_of(&out);
    assert_eq!(
        answer["data"]["lookSkipped"],
        serde_json::json!([{"scenarioId": SCENARIOS[0], "blockers": ["a#1.1"]}]),
        "{answer}"
    );
    let recorded = answer["data"]["records"].as_array().unwrap();
    assert_eq!(recorded.len(), 1, "{answer}");
    assert_eq!(recorded[0]["subject"], SCENARIOS[1], "{answer}");
    assert!(
        answer["meta"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning["code"] == "EVIDENCE_SCENARIO_SKIPPED"),
        "{answer}"
    );
    let before = evidence_files(repo);
    let out = batch(&SCENARIOS[..1]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let error = json_of(&out)["error"].clone();
    assert_eq!(error["code"], "EVIDENCE_DENIED", "{error}");
    assert_eq!(evidence_files(repo), before, "nothing is written");
}

/// `canon findings close a_1_<seq> --disposition <disposition> --reason … --json`, under `env`.
fn dismiss(
    repo: &Path,
    seq: u32,
    disposition: &str,
    env: &[(&str, &str)],
    extra: &[&str],
) -> Output {
    let id = format!("a_1_{seq}");
    hermetic::canon()
        .args([
            "findings",
            "close",
            id.as_str(),
            "--disposition",
            disposition,
        ])
        .args(["--reason", "works as designed", "--json"])
        .args(extra)
        .envs(env.iter().copied())
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

/// The refusal of a dismissal, after which the ledger holds what it held.
fn refused_dismissal(
    repo: &Path,
    seq: u32,
    disposition: &str,
    env: &[(&str, &str)],
    extra: &[&str],
) -> Value {
    let before = records(repo, "finding").len();
    let out = dismiss(repo, seq, disposition, env, extra);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let error = json_of(&out)["error"].clone();
    assert_eq!(error["code"], "FINDING_ROLE_DENIED", "{error}");
    assert_eq!(records(repo, "finding").len(), before, "nothing is written");
    error
}

#[test]
fn finding_closer_11_a_call_with_no_role_cannot_dismiss_a_finding() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    for disposition in ["rejected", "deferred"] {
        let error = refused_dismissal(repo, 1, disposition, &[], &[]);
        let hint = error["hint"]["text"].as_str().unwrap();
        assert!(
            hint.contains(&format!(
                "canon findings close a_1_1 --disposition {disposition}"
            )) && hint.contains("--as reviewer")
                && hint.contains("canon findings close a_1_1 --disposition fixed"),
            "{error}"
        );
    }
    let open = open_blockers(repo);
    assert!(
        open.len() == 1 && open[0].0 == "a#1.1",
        "the blocker still holds the gate: {open:?}"
    );
    for env in [&[("CANON_ROLE", "reviewer")][..], &[]] {
        let role: &[&str] = if env.is_empty() {
            &["--role", "reviewer"]
        } else {
            &[]
        };
        raise(repo, 7 + u32::from(env.is_empty()), &[]);
        let out = dismiss(repo, 7 + u32::from(env.is_empty()), "rejected", env, role);
        assert!(out.status.success(), "{}", text(&out));
    }
}

#[test]
fn finding_closer_12_the_session_of_the_evidence_cannot_dismiss_anothers_blocker() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    raise(repo, 2, &["--scenario", SCENARIOS[1]]);
    let as_reviewer = ["--as", "reviewer", "--actor", "rev-9"];
    let named = [&as_reviewer[..], &["--session", "s-impl"]].concat();
    for (seq, disposition) in [(1, "rejected"), (2, "deferred")] {
        let error = refused_dismissal(repo, seq, disposition, &[], &named);
        assert_eq!(error["reason"], "SELF_REVIEW", "{error}");
        assert!(
            error["hint"]["text"]
                .as_str()
                .unwrap()
                .contains("--session <the reviewer's session>"),
            "{error}"
        );
    }
    for harness in [
        "PI_SESSION_ID",
        "CLAUDE_SESSION_ID",
        "ANTIGRAVITY_CONVERSATION_ID",
        "CANON_SESSION",
    ] {
        let error = refused_dismissal(repo, 1, "rejected", &[(harness, "s-impl")], &as_reviewer);
        assert_eq!(error["reason"], "SELF_REVIEW", "{harness}: {error}");
    }
}

#[test]
fn finding_closer_13_an_independent_reviewer_and_ones_own_finding_are_not_refused() {
    let dir = fixture();
    let repo = dir.path();
    let as_reviewer = ["--as", "reviewer", "--actor", "rev-9"];
    let allowed = |seq: u32, env: &[(&str, &str)], extra: &[&str]| {
        let out = dismiss(
            repo,
            seq,
            "rejected",
            env,
            &[&as_reviewer[..], extra].concat(),
        );
        assert!(out.status.success(), "{seq}: {}", text(&out));
    };
    // A reviewer started inside the author's harness names its own session.
    raise(repo, 1, &[]);
    allowed(
        1,
        &[("CLAUDE_SESSION_ID", "s-impl")],
        &["--session", "s-rev-9"],
    );
    // No session anywhere: nothing to compare.
    raise(repo, 2, &[]);
    allowed(2, &[], &[]);
    let dismissed = records(repo, "finding")
        .into_iter()
        .map(|(_, body)| body)
        .find(|body| body["seq"] == 2 && body["disposition"] == "rejected")
        .unwrap();
    assert!(
        dismissed["actor"].get("session_id").is_none(),
        "{dismissed}"
    );
    // The author's own blocker, and a lighter finding of another.
    let created = |seq: &str, severity: &str, actor: &str, session: &str| {
        ok(
            repo,
            &[
                "findings",
                "create",
                "--change",
                "a",
                "--round",
                "1",
                "--seq",
                seq,
                "--severity",
                severity,
                "--introduced-unknown",
                "--actor",
                actor,
                "--session",
                session,
                "--summary",
                "found while testing",
            ],
        );
    };
    created("3", "blocker", "impl", "s-impl");
    allowed(3, &[], &["--session", "s-impl"]);
    created("4", "should-fix", "rev-0", "s-rev-0");
    allowed(4, &[], &["--session", "s-impl"]);
    // Where the policy asks for no reviewer apart from the author, nobody is compared.
    policy::put(repo, nobody_compared());
    raise(repo, 5, &[]);
    allowed(5, &[], &["--session", "s-impl"]);
}

#[test]
fn finding_closer_14_a_fixed_close_needs_no_role_and_records_the_harness_session() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    let out = hermetic::canon()
        .args(["findings", "close", "a_1_1", "--disposition", "fixed"])
        .args(["--actor", "fixer"])
        .env("PI_SESSION_ID", "s-harness")
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let body = closed(repo, 1).1;
    assert!(body["actor"].get("role").is_none(), "{body}");
    assert_eq!(body["actor"]["session_id"], "s-harness", "{body}");
    assert_eq!(body["first_fixed"]["by"], body["actor"], "{body}");
    assert_eq!(body["first_fixed"]["at"], body["at"], "{body}");
}

#[test]
fn finding_closer_15_who_raised_a_blocker_is_read_from_the_record_that_raised_it() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    close(repo, 1, &BY_IMPL);
    let error = refused_dismissal(
        repo,
        1,
        "rejected",
        &[],
        &["--as", "reviewer", "--actor", "impl", "--session", "s-impl"],
    );
    assert_eq!(error["reason"], "SELF_REVIEW", "{error}");
}

#[test]
fn finding_closer_16_a_session_whose_evidence_was_superseded_cannot_dismiss() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    for id in SCENARIOS {
        evidence_from(repo, id, "ci run", "ci", "s-ci");
    }
    let error = refused_dismissal(
        repo,
        1,
        "rejected",
        &[],
        &[
            "--as",
            "reviewer",
            "--actor",
            "rev-9",
            "--session",
            "s-impl",
        ],
    );
    assert_eq!(error["reason"], "SELF_REVIEW", "{error}");
}

#[test]
fn finding_closer_17_a_session_whose_evidence_is_staged_cannot_dismiss() {
    let dir = fixture();
    let repo = dir.path();
    raise(repo, 1, &[]);
    staged_evidence(repo, "dev", "s-dev");
    let by = ["--as", "reviewer", "--actor", "rev-9", "--session", "s-dev"];
    let error = refused_dismissal(repo, 1, "rejected", &[], &by);
    assert_eq!(error["reason"], "SELF_REVIEW", "{error}");
}
