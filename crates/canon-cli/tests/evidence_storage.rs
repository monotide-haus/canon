//! 0.63.1 `canon-0-63-1-evidence-storage` through the real binary: one evidence file for each command (F1), and `canon migrate`,
//! which brings the files of canon 0.30 to 0.63.0 there without a record lost, doubled or changed (F2).
//!
//! Each test is named by the scenario it proves (`.canon/specs/kind=feature/area=evidence/storage.feature`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

#[path = "support/before_0631.rs"]
mod before_0631;
#[path = "support/hermetic.rs"]
mod hermetic;

use before_0631::{digests, files_below, records_in, take_apart};
use canon_model::evidence_file::{self, is_summary};
use canon_model::{
    Actor, ChangeId, Envelope, Finding, FindingSeverity, PlanReview, PlanVerdict, ProjectId,
    ProvenanceRef, RecordActivity, RecordKind, Review, ReviewId, RoleId,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::{StoredRecord, Tier};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

const EVIDENCE: &str = ".canon/ledger/kind=evidence";
const FEATURE: &str = ".canon/specs/kind=feature/area=shop/cart.feature";

fn digest8(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))[..8].to_string()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn git_out(repo: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .current_dir(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .expect("spawn git")
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = git_out(repo, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout).trim().to_string()
}

fn commit(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", message]);
}

fn command(repo: &Path, args: &[&str]) -> Command {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", "impl-agent")
        .env("CANON_SESSION", "impl-1")
        .current_dir(repo);
    command
}

fn canon(repo: &Path, args: &[&str]) -> Output {
    command(repo, args).output().expect("spawn canon")
}

fn ok(repo: &Path, args: &[&str]) -> String {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

/// The exit status and the document of `canon <args> --json`.
fn json_of(repo: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = canon(repo, &[args, &["--json"]].concat());
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {}", text(&out.stderr)));
    (out.status.code(), body)
}

/// A repository on `main` with the scenarios `shop.cart.0001` to `count`.
fn shop(count: usize) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    ok(
        repo,
        &["init", "--repo", ".", "--no-policy", "--no-harness"],
    );
    let mut feature = String::from("Feature: shop cart\n  # canon: {\"schema\":1,\"at\":\"2026-10-12T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n");
    for n in 1..=count {
        feature.push_str(&format!(
            "\n  # canon: {{\"schema\":1,\"at\":\"2026-10-12T00:00:00Z\",\"actor\":{{\"agent_id\":\"canon\"}}}}\n  @shop.cart.{n:04}\n  Scenario: Cart behavior number {n}\n    When the shopper does thing {n}\n    Then the cart shows result {n}\n"
        ));
    }
    let path = repo.join(FEATURE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, feature).unwrap();
    // a report is no code: it does not change what the evidence was recorded about
    let ignored = std::fs::read_to_string(repo.join(".gitignore")).unwrap_or_default();
    std::fs::write(repo.join(".gitignore"), ignored + "reports/\n").unwrap();
    ok(repo, &["inventory", "sync"]);
    commit(repo, "the shop");
    dir
}

/// Write a report of the tests of `scenarios`, outside the repository's records.
fn report(repo: &Path, scenarios: impl Iterator<Item = usize>) {
    let cases: String = scenarios
        .map(|n| format!(r#"<testcase classname="cart" name="shop.cart.{n:04} works"/>"#))
        .collect();
    let path = repo.join("reports/junit.xml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("<testsuite>{cases}</testsuite>")).unwrap();
}

const ADD_ALL: [&str; 11] = [
    "evidence",
    "add-all",
    "--report",
    "junit:reports/junit.xml",
    "--class",
    "test-run",
    "--ref",
    "npm test",
    "--role",
    "implementer",
    "--project=root",
];

/// Record evidence for `scenarios` with one command.
fn attest(repo: &Path, scenarios: impl Iterator<Item = usize>) {
    report(repo, scenarios);
    ok(repo, &ADD_ALL);
}

fn evidence_files(repo: &Path) -> Vec<PathBuf> {
    files_below(&repo.join(EVIDENCE))
}

/// What `canon query` answers for the evidence, by scenario: the digests.
fn queried(repo: &Path) -> BTreeMap<String, Vec<String>> {
    let (exit, body) = json_of(repo, &["query", "--kind", "evidence", "--limit", "5000"]);
    assert_eq!(exit, Some(0), "{body}");
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for record in body["data"]["records"].as_array().unwrap() {
        found
            .entry(record["scenario_id"].as_str().unwrap().to_string())
            .or_default()
            .push(record["digest"].as_str().unwrap().to_string());
    }
    found
}

/// `canon migrate`, previewed and committed: the answer of the commit, `None` when nothing had to move.
fn migrate(repo: &Path) -> Option<Value> {
    let (exit, preview) = json_of(repo, &["migrate"]);
    assert_eq!(exit, Some(0), "{preview}");
    if preview["data"]["effects"]
        .as_array()
        .is_none_or(Vec::is_empty)
    {
        return None;
    }
    let plan = preview["data"]["planDigest"].as_str().unwrap();
    let (exit, done) = json_of(repo, &["migrate", "--commit", "--plan-digest", plan]);
    assert_eq!(exit, Some(0), "{done}");
    Some(done["data"].clone())
}

/// The files `canon gate check` could not read, or found in the wrong place.
fn unreadable(repo: &Path) -> Vec<String> {
    let (_, gate) = json_of(repo, &["gate", "check"]);
    let violations = gate["data"]["violations"].as_array().unwrap();
    violations
        .iter()
        .filter(|v| ["malformed-evidence", "old-layout"].contains(&v["class"].as_str().unwrap()))
        .map(ToString::to_string)
        .collect()
}

/// The gate's violations and the whole answer of `canon status`, without the list of the files it read.
fn answers(repo: &Path) -> (Value, Value) {
    let (_, gate) = json_of(repo, &["gate", "check"]);
    let (exit, mut status) = json_of(repo, &["status"]);
    assert_eq!(exit, Some(0), "{status}");
    let data = status["data"].as_object_mut().unwrap();
    data.remove("inputs");
    (
        gate["data"]["violations"].clone(),
        Value::from(data.clone()),
    )
}

fn at(second: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_797_000_000 + second, 0).unwrap()
}

/// `record` as the store writes it, with its digest.
fn sealed(record: &dyn StoredRecord) -> Value {
    let dir = tempfile::tempdir().unwrap();
    GitTier::new(dir.path()).write(record).unwrap();
    let files = files_below(dir.path());
    records_in(&files[0]).remove(0)
}

/// A review of the brief of `add-cart` by `reviewer`; a later one of the same reviewer supersedes it.
fn review(reviewer: &str, second: i64) -> Value {
    let actor = Actor::new(reviewer, RoleId::parse("reviewer").unwrap());
    let review = Review::for_plan(
        Envelope::current(RecordKind::Review, at(second), actor)
            .with_activity(RecordActivity::PlanReview),
        ProjectId::parse("root").unwrap(),
        ChangeId::parse("add-cart").unwrap(),
        reviewer,
        "a".repeat(40),
        ProvenanceRef::OriginalSpecRef(".canon/changes/add-cart/brief.md".to_string()),
        PlanReview {
            round: 1,
            verdict: PlanVerdict::Approve,
            digest: format!("sha256:{}", "0".repeat(64)),
            escalation: None,
        },
    )
    .with_review_id(ReviewId::new());
    sealed(&review)
}

fn finding(seq: u32) -> Value {
    let actor = Actor::new("rev-1", RoleId::parse("reviewer").unwrap());
    sealed(&Finding::new(
        Envelope::current(RecordKind::Finding, at(i64::from(seq)), actor),
        ChangeId::parse("add-cart").unwrap(),
        1,
        seq,
        FindingSeverity::Note,
        "rev-1",
        format!("Note {seq}"),
    ))
}

/// `record` in the ledger as canon before 0.63.1 laid it.
fn put_old(repo: &Path, record: &Value) {
    before_0631::put(&repo.join(".canon/ledger"), record, digest8);
}

/// Evidence for `scenarios`, recorded in a repository of its own, as files of canon before 0.63.1 in `repo`.
fn attest_old(repo: &Path, scenarios: impl Iterator<Item = usize>) {
    let elsewhere = shop(8);
    attest(elsewhere.path(), scenarios);
    for file in evidence_files(elsewhere.path()) {
        for record in records_in(&file) {
            put_old(repo, &record);
        }
    }
}

/// A repository of canon 0.63.0 with evidence of two commands, reviews of two reviewers and two findings, committed.
fn old_repo() -> TempDir {
    let dir = shop(8);
    let repo = dir.path();
    attest(repo, 1..=4);
    attest(repo, 5..=6);
    take_apart(&repo.join(".canon"), digest8);
    for record in [
        review("rev-1", 0),
        review("rev-2", 1),
        finding(1),
        finding(2),
    ] {
        put_old(repo, &record);
    }
    commit(repo, "records of canon 0.63.0");
    dir
}

// ---------------------------------------------------------------------------------------------- F1

#[test]
fn evidence_storage_01_one_report_of_1453_scenarios_is_one_file() {
    let dir = shop(1453);
    let repo = dir.path();
    attest(repo, 1..=1453);
    let files = evidence_files(repo);
    assert_eq!(files.len(), 1, "{files:?}");
    let records = records_in(&files[0]);
    assert_eq!(records.len(), 1453);

    // the folder is the month, and the name says when the first of them was recorded
    let first = records
        .iter()
        .map(|r| r["at"].as_str().unwrap())
        .min()
        .unwrap();
    let month = files[0].parent().unwrap().file_name().unwrap();
    assert_eq!(month.to_str().unwrap(), format!("month={}", &first[..7]));
    let stamp: String = first[..19]
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let name = files[0].file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with(&stamp.to_lowercase()), "{name} {first}");
    assert!(
        name.ends_with(&format!(
            "_{}.jsonl",
            digest8(&std::fs::read(&files[0]).unwrap())
        )),
        "{name}"
    );

    // a line is the record as it was before: every scenario has its own
    assert_eq!(queried(repo).len(), 1453);
    // one scenario alone is a file with one line
    attest(repo, 7..=7);
    let sizes: Vec<usize> = evidence_files(repo)
        .iter()
        .map(|f| records_in(f).len())
        .collect();
    assert_eq!(sizes, [1453, 1]);
}

#[test]
fn evidence_storage_02_evidence_of_two_branches_merges_without_a_conflict() {
    let dir = shop(6);
    let repo = dir.path();
    git(repo, &["switch", "-q", "-c", "side"]);
    attest(repo, 1..=4);
    commit(repo, "evidence of the branch");
    git(repo, &["switch", "-q", "main"]);
    attest(repo, 3..=6);
    commit(repo, "evidence of main");
    git(repo, &["merge", "-q", "--no-edit", "side"]);
    assert_eq!(evidence_files(repo).len(), 2);
    let queried = queried(repo);
    assert_eq!(queried.len(), 6, "{queried:?}");
}

#[test]
fn evidence_storage_03_a_command_killed_at_any_moment_leaves_no_part_of_a_file() {
    let dir = shop(300);
    let repo = dir.path();
    report(repo, 1..=300);
    for step in 0..40 {
        let mut child = command(repo, &ADD_ALL)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(20 * step));
        let finished = child
            .try_wait()
            .unwrap()
            .is_some_and(|status| status.success());
        child.kill().unwrap();
        child.wait().unwrap();
        for file in files_below(&repo.join(".canon/ledger")) {
            if file.extension().is_some_and(|e| e == "jsonl") {
                assert_eq!(records_in(&file).len(), 300, "{}", file.display());
            }
        }
        if finished {
            break;
        }
    }
    // a run killed before it promoted left its file staged, whole, and the next one finds it
    ok(repo, &ADD_ALL);
    ok(repo, &["gate", "promote"]);
    assert_eq!(queried(repo).len(), 300);
    assert_eq!(unreadable(repo), [""; 0]);
}

#[test]
fn evidence_storage_04_reviews_lie_by_area_and_findings_by_change() {
    let dir = shop(1);
    let repo = dir.path();
    attest(repo, 1..=1);
    commit(repo, "evidence");
    let sha = git(repo, &["rev-parse", "HEAD"]);
    for (record, folder) in [
        (review("rev-1", 0), ".canon/ledger/kind=review/area=-"),
        (finding(1), ".canon/ledger/kind=finding/change=add-cart"),
    ] {
        let raw = canon_model::RawRecord(record);
        GitTier::new(repo.join(".canon/ledger"))
            .write(&canon_store::tier::RawWrite(raw))
            .unwrap();
        assert_eq!(files_below(&repo.join(folder)).len(), 1, "{folder}");
    }
    ok(
        repo,
        &[
            "reviews",
            "scenario",
            "shop.cart.0001",
            "--rev",
            &sha,
            "--review-outcome",
            "signed",
            "--original-spec-ref",
            "brief",
            "--actor",
            "rev-1",
            "--session",
            "rev-1",
            "--role",
            "reviewer",
            "--project=root",
        ],
    );
    assert_eq!(
        files_below(&repo.join(".canon/ledger/kind=review/area=shop")).len(),
        1
    );
}

/// One byte of one line is another, and the line is still JSON.
#[test]
fn evidence_storage_05_a_line_changed_by_hand_is_refused_by_every_read() {
    // the second time the changed line is one that newer evidence has taken the place of
    for superseded in [false, true] {
        let dir = shop(3);
        let repo = dir.path();
        // the status counts the scenarios of a subject
        ok(
            repo,
            &[
                "subjects", "create", "--id", "cart", "--domain", "shop", "--title", "Cart",
                "--actor", "a",
            ],
        );
        let feature = std::fs::read_to_string(repo.join(FEATURE)).unwrap();
        let owned = feature.replace("  @shop", "  @subject:cart @shop");
        std::fs::write(repo.join(FEATURE), owned).unwrap();
        ok(repo, &["inventory", "sync"]);
        commit(repo, "a subject");
        attest(repo, 1..=3);
        let first = queried(repo)["shop.cart.0002"].clone();
        let file = evidence_files(repo).remove(0);
        if superseded {
            attest(repo, 2..=2);
        }
        let bound = |gate: &Value| {
            let original = &gate["data"]["alcoa"]["original"];
            original["reportBound"].as_u64().unwrap()
        };
        let mut left = queried(repo);
        let before = bound(&json_of(repo, &["gate", "check"]).1);
        let held = std::fs::read_to_string(&file).unwrap();
        let line = held
            .lines()
            .position(|line| line.contains("shop.cart.0002"))
            .unwrap()
            + 1;
        let changed: Vec<String> = held
            .lines()
            .map(|text| {
                if text.contains("shop.cart.0002") {
                    text.replacen("npm test", "npm tent", 1)
                } else {
                    text.to_string()
                }
            })
            .collect();
        let changed = changed.join("\n") + "\n";
        assert_eq!(changed.len(), held.len());
        assert_ne!(changed, held);
        std::fs::write(&file, changed).unwrap();

        let name = format!("{}:{line}", file.file_name().unwrap().to_str().unwrap());
        let (_, body) = json_of(repo, &["query", "--kind", "evidence"]);
        assert_eq!(
            body["data"]["violations"], 1,
            "superseded {superseded}: {body}"
        );
        // the newer evidence of the scenario stays, and the changed record is never answered
        if !superseded {
            left.remove("shop.cart.0002");
        }
        let found = queried(repo);
        assert_eq!(found, left, "superseded {superseded}");
        assert_ne!(found.get("shop.cart.0002"), Some(&first));
        let (_, body) = json_of(repo, &["status"]);
        let evidenced = if superseded { 3 } else { 2 };
        assert_eq!(
            body["data"]["subjects"][0]["evidenced"], evidenced,
            "superseded {superseded}: {body}"
        );
        assert!(
            body.to_string()
                .contains("1 ledger record(s) could not be read"),
            "superseded {superseded}: {body}"
        );
        let (exit, gate) = json_of(repo, &["gate", "check"]);
        assert_eq!(exit, Some(1), "{gate}");
        assert!(
            gate.to_string().contains(&name),
            "superseded {superseded}, not named {name}: {gate}"
        );
        assert_eq!(bound(&gate), before - 1, "superseded {superseded}: {gate}");
    }
}

#[test]
fn evidence_storage_06_a_record_in_two_files_counts_once() {
    let dir = shop(3);
    let repo = dir.path();
    attest(repo, 1..=3);
    let before = (queried(repo), answers(repo));
    // the same record beside another one, as two branches that were migrated apart leave it
    let records = records_in(&evidence_files(repo)[0]);
    let (path, bytes) = canon_store::evidence_files::file_of(&records[..2]).unwrap();
    let double = repo.join(".canon/ledger").join(path);
    std::fs::write(&double, bytes).unwrap();
    assert_eq!(evidence_files(repo).len(), 2);
    assert_eq!((queried(repo), answers(repo)), before);
    // `canon migrate` drops the doubles
    commit(repo, "a double");
    migrate(repo).expect("a double to drop");
    assert_eq!(digests(&repo.join(".canon")).len(), 3);
    assert_eq!((queried(repo), answers(repo)), before);
}

#[test]
fn evidence_storage_07_a_file_goes_to_the_archive_when_its_last_line_is_superseded() {
    let dir = shop(2);
    let repo = dir.path();
    attest(repo, 1..=2);
    let first = evidence_files(repo).remove(0);
    let bytes = std::fs::read(&first).unwrap();
    attest(repo, 1..=1);
    assert!(
        first.exists(),
        "it still holds the evidence of the second scenario"
    );
    assert_eq!(
        std::fs::read(&first).unwrap(),
        bytes,
        "a file is never edited"
    );
    attest(repo, 2..=2);
    let archived = repo
        .join(".canon/archive")
        .join(first.strip_prefix(repo.join(".canon/ledger")).unwrap());
    assert!(!first.exists());
    assert_eq!(std::fs::read(&archived).unwrap(), bytes);
    assert_eq!(queried(repo).len(), 2);
}

// ---------------------------------------------------------------------------------------------- F2

#[test]
fn evidence_storage_08_the_old_layout_is_refused_until_it_is_migrated() {
    let dir = old_repo();
    let repo = dir.path();
    report(repo, 1..=2);
    let before = files_below(&repo.join(".canon/ledger"));
    for args in [
        &["status"][..],
        &["gate", "check"],
        &["gate", "promote"],
        &["query", "--kind", "review"],
        &ADD_ALL,
    ] {
        let (exit, body) = json_of(repo, args);
        assert_eq!(exit, Some(2), "{args:?}: {body}");
        assert_eq!(
            body["error"]["code"], "MIGRATION_REQUIRED",
            "{args:?}: {body}"
        );
        let hint = body["error"]["hint"]["text"].as_str().unwrap();
        assert!(
            hint.contains("canon migrate")
                && hint.contains("before you merge")
                && hint.contains("both sides"),
            "{args:?}: {hint}"
        );
    }
    assert_eq!(
        files_below(&repo.join(".canon/ledger")),
        before,
        "nothing was written"
    );
}

#[test]
fn evidence_storage_09_migrating_changes_no_record_and_no_answer() {
    let dir = shop(8);
    let repo = dir.path();
    attest(repo, 1..=4);
    attest(repo, 3..=6);
    for record in [
        review("rev-1", 0),
        review("rev-2", 1),
        finding(1),
        finding(2),
    ] {
        let raw = canon_model::RawRecord(record);
        GitTier::new(repo.join(".canon/ledger"))
            .write(&canon_store::tier::RawWrite(raw))
            .unwrap();
    }
    let canon = repo.join(".canon");
    let (held, said) = (digests(&canon), (queried(repo), answers(repo)));
    take_apart(&canon, digest8);
    commit(repo, "records of canon 0.63.0");
    let count = files_below(&repo.join(EVIDENCE)).len();
    assert_eq!(count, 8, "one file for each record");

    let done = migrate(repo).expect("something to move");
    assert_eq!(done["format"], canon_model::paths::FORMAT_VERSION);
    assert_eq!(digests(&canon), held);
    // both commands are of one session at one commit within ten minutes
    assert_eq!(evidence_files(repo).len(), 1);
    assert_eq!((queried(repo), answers(repo)), said);
    for file in ["kind=review", "kind=finding"].map(|kind| repo.join(".canon/ledger").join(kind)) {
        for file in files_below(&file) {
            assert_eq!(
                std::fs::read_to_string(&file).unwrap().lines().count(),
                1,
                "{}",
                file.display()
            );
        }
    }
    commit(repo, "migrated");
    assert!(migrate(repo).is_none(), "a second run has nothing to do");
    assert_eq!(git(repo, &["status", "--porcelain"]), "");
}

/// What a side of a merge does after the branches parted, in files of canon 0.63.0.
type Side = fn(&Path);

fn nothing(_: &Path) {}

fn new_evidence(repo: &Path) {
    attest_old(repo, 2..=5);
}

fn other_evidence(repo: &Path) {
    attest_old(repo, 4..=7);
}

fn single_runs(repo: &Path) {
    for n in 1..=3 {
        attest_old(repo, n..=n);
    }
}

/// A later review of `reviewer` takes the place of the first, which goes to the archive.
fn supersede(repo: &Path, reviewer: &str, second: i64) {
    let ledger = repo.join(".canon/ledger/kind=review");
    let old = files_below(&ledger)
        .into_iter()
        .find(|file| records_in(file)[0]["reviewer"] == reviewer)
        .unwrap();
    let archived = repo
        .join(".canon/archive/kind=review")
        .join(old.file_name().unwrap());
    std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
    std::fs::rename(old, archived).unwrap();
    put_old(repo, &review(reviewer, second));
}

fn archives_one(repo: &Path) {
    supersede(repo, "rev-1", 100);
}

fn archives_another(repo: &Path) {
    supersede(repo, "rev-2", 101);
}

const MERGES: [(&str, Side, Side); 7] = [
    ("nothing new", nothing, nothing),
    ("the branch has new evidence", nothing, new_evidence),
    ("both have new evidence", other_evidence, new_evidence),
    ("single records", single_runs, single_runs),
    ("main archived a review", archives_one, new_evidence),
    ("the branch archived a review", other_evidence, archives_one),
    ("both archived a review", archives_one, archives_another),
];

/// A repository whose `main` was migrated and whose branch `side`, checked out, still has the old layout; and the digests of
/// the records of both.
fn parted(main: Side, side: Side) -> (TempDir, Vec<String>) {
    let dir = old_repo();
    let repo = dir.path();
    let canon = repo.join(".canon");
    git(repo, &["switch", "-q", "-c", "side"]);
    side(repo);
    commit(repo, "work of the branch");
    let mut all = digests(&canon);
    git(repo, &["switch", "-q", "main"]);
    main(repo);
    commit(repo, "work of main");
    all.extend(digests(&canon));
    migrate(repo).expect("main has the old layout");
    commit(repo, "main is migrated");
    git(repo, &["switch", "-q", "side"]);
    all.sort();
    all.dedup();
    (dir, all)
}

/// Every record of both sides is there once, what is superseded is no longer in the ledger, and canon reads it all.
fn whole(repo: &Path, all: &[String], case: &str) {
    let canon = repo.join(".canon");
    assert_eq!(digests(&canon), all, "{case}");
    // of what both sides recorded the older goes to the archive, as after any merge
    if let Some(done) = migrate(repo) {
        assert!(done.to_string().contains("superseded"), "{case}: {done}");
        assert!(migrate(repo).is_none(), "{case}: nothing is left to do");
    }
    let mut reviewers: Vec<String> = files_below(&canon.join("ledger/kind=review"))
        .iter()
        .map(|file| {
            records_in(file)[0]["reviewer"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    reviewers.sort();
    assert_eq!(reviewers, ["rev-1", "rev-2"], "{case}");
    assert_eq!(unreadable(repo), [""; 0], "{case}");
}

#[test]
fn evidence_storage_10_a_branch_that_migrates_first_merges_without_a_conflict() {
    for (case, main, side) in MERGES {
        let (dir, all) = parted(main, side);
        let repo = dir.path();
        migrate(repo).expect("the branch has the old layout");
        commit(repo, "the branch is migrated");
        let merge = git_out(repo, &["merge", "-q", "--no-edit", "main"]);
        assert!(
            merge.status.success(),
            "{case}: {}{}",
            text(&merge.stdout),
            text(&merge.stderr)
        );
        migrate(repo);
        whole(repo, &all, case);
    }
}

#[test]
fn evidence_storage_11_a_branch_that_merged_first_keeps_both_sides_and_migrates() {
    for (case, main, side) in MERGES {
        let (dir, all) = parted(main, side);
        let repo = dir.path();
        let merge = git_out(repo, &["merge", "-q", "--no-commit", "--no-ff", "main"]);
        if !merge.status.success() {
            // both sides' files stay
            let unmerged = git(repo, &["ls-files", "-u"]);
            for line in unmerged.lines() {
                let (facts, path) = line.split_once('\t').unwrap();
                let facts: Vec<&str> = facts.split(' ').collect();
                if facts[2] == "1"
                    || !path.starts_with(".canon/ledger/kind=")
                        && !path.starts_with(".canon/archive/kind=")
                {
                    continue;
                }
                let bytes = git_out(repo, &["cat-file", "blob", facts[1]]).stdout;
                std::fs::create_dir_all(repo.join(path).parent().unwrap()).unwrap();
                std::fs::write(repo.join(path), bytes).unwrap();
            }
        }
        // the merge is not committed yet
        migrate(repo);
        std::fs::write(
            repo.join(".canon/format"),
            format!("{}\n", canon_model::paths::FORMAT_VERSION),
        )
        .unwrap();
        commit(repo, "merged");
        whole(repo, &all, case);
    }
}

/// Every file of the repository but git's own and the migration's.
fn tree(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    files_below(&repo.join(".canon"))
        .into_iter()
        .filter(|file| !file.starts_with(repo.join(".canon/migrate")))
        .map(|file| {
            (
                file.strip_prefix(repo).unwrap().to_path_buf(),
                std::fs::read(&file).unwrap(),
            )
        })
        .collect()
}

#[test]
fn evidence_storage_12_a_migration_that_was_cut_off_is_finished_or_taken_back() {
    for stop in [
        "after_journal_planned",
        "after_first_write",
        "after_removals",
        "before_format_marker",
    ] {
        let dir = old_repo();
        let repo = dir.path();
        // a record that no commit has
        put_old(repo, &finding(3));
        let before = tree(repo);
        let held = digests(&repo.join(".canon"));
        let (_, preview) = json_of(repo, &["migrate"]);
        let plan = preview["data"]["planDigest"].as_str().unwrap().to_string();
        let commit = ["migrate", "--commit", "--plan-digest", &plan];
        let cut = || {
            let out = command(repo, &commit)
                .env("CANON_TEST_FAIL_MIGRATE_AT", stop)
                .output()
                .unwrap();
            assert!(!out.status.success(), "{stop}: {}", text(&out.stdout));
            let (exit, body) = json_of(repo, &["status"]);
            assert_eq!(exit, Some(2), "{stop}: {body}");
            assert_eq!(
                body["error"]["code"], "MIGRATION_CONFLICT",
                "{stop}: {body}"
            );
        };
        cut();
        ok(repo, &["migrate", "--abort"]);
        assert_eq!(tree(repo), before, "{stop}: taken back");
        cut();
        ok(repo, &commit);
        assert_eq!(digests(&repo.join(".canon")), held, "{stop}: finished");
        assert!(migrate(repo).is_none(), "{stop}");
        ok(repo, &["status"]);
    }
}

/// Nothing moves while a line does not read: the older evidence it took the place of could otherwise leave its place.
#[test]
fn evidence_storage_14_a_broken_line_stops_the_migration_and_every_file_stays() {
    type Break = fn(&str) -> String;
    let changed: Break = |text| text.replacen("npm test", "npm tent", 1);
    let cut_off: Break = |text| text[..text.len() / 2].to_string();
    for (case, break_it) in [("changed", changed), ("cut off", cut_off)] {
        for old_layout in [true, false] {
            let dir = old_repo();
            let repo = dir.path();
            if !old_layout {
                // a branch that has merged a migrated main: files of both layouts
                migrate(repo).expect("records to move");
                put_old(repo, &finding(3));
                attest_old(repo, 1..=2);
            }
            let (_, preview) = json_of(repo, &["migrate"]);
            let plan = preview["data"]["planDigest"].as_str().unwrap().to_string();
            let end = if old_layout { "json" } else { "jsonl" };
            let broken = evidence_files(repo)
                .into_iter()
                .find(|file| file.extension().is_some_and(|e| e == end))
                .expect("evidence in this layout");
            let whole = std::fs::read_to_string(&broken).unwrap();
            std::fs::write(&broken, break_it(&whole)).unwrap();
            commit(repo, "a broken line");
            let before = tree(repo);

            let case = format!("{case}, .{end}");
            for args in [
                &["migrate"][..],
                &["migrate", "--commit", "--plan-digest", &plan],
            ] {
                let (exit, body) = json_of(repo, args);
                assert_eq!(exit, Some(2), "{case}, {args:?}: {body}");
                let error = &body["error"];
                assert_eq!(
                    error["code"], "MIGRATION_INVALID",
                    "{case}, {args:?}: {body}"
                );
                let name = broken.file_name().unwrap().to_str().unwrap();
                assert!(
                    error["message"].as_str().unwrap().contains(name),
                    "{case}, {args:?}: {body}"
                );
                assert_eq!(tree(repo), before, "{case}, {args:?}");
            }
            // mended, it moves
            std::fs::write(&broken, whole).unwrap();
            commit(repo, "mended");
            migrate(repo).expect("records to move");
            ok(repo, &["status"]);
        }
    }
}

#[test]
fn evidence_storage_13_staged_records_are_migrated_too() {
    let dir = shop(3);
    let repo = dir.path();
    let settings = repo.join("canon.yaml");
    let yaml = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(&settings, yaml.replace("promote: auto", "promote: manual")).unwrap();
    attest(repo, 1..=3);
    let staged = repo.join(".canon/ledger/_staging/kind=evidence");
    assert_eq!(files_below(&staged).len(), 1, "one file is staged");
    take_apart(&repo.join(".canon"), digest8);
    assert_eq!(files_below(&staged).len(), 3);
    migrate(repo).expect("staged files to move");
    assert_eq!(files_below(&staged).len(), 1);
    ok(repo, &["gate", "promote"]);
    assert!(files_below(&staged).is_empty());
    assert_eq!(queried(repo).len(), 3);
    assert_eq!(evidence_files(repo).len(), 1);
}

const ATTRIBUTES: &str = ".canon/.gitattributes";

/// A git set to CRLF writes the evidence files as they are, because `canon migrate` says so in the commit that moves them.
#[test]
fn evidence_storage_17_a_clone_with_other_line_ends_reads_the_evidence() {
    let dir = old_repo();
    let repo = dir.path();
    // what canon before 0.63.1 left, and a line of the repository's own
    std::fs::write(repo.join(ATTRIBUTES), "*.md text").unwrap();
    commit(repo, "attributes of our own");
    migrate(repo).expect("records to move");
    let attributes = std::fs::read_to_string(repo.join(ATTRIBUTES)).unwrap();
    assert_eq!(attributes, "*.md text\n*.jsonl -text\n");
    commit(repo, "canon migrate");

    let clone = |name: &str| {
        let at = dir.path().join("reports").join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let from = repo.to_str().unwrap();
        let to = at.to_str().unwrap();
        let crlf = ["clone", "-q", "-c", "core.autocrlf=true", from, to];
        git(repo, &crlf);
        at
    };
    let good = clone("good");
    let format = std::fs::read(good.join(".canon/format")).unwrap();
    assert!(format.ends_with(b"\r\n"), "this clone does write CRLF");
    assert_eq!(unreadable(&good), [""; 0]);
    assert_eq!(queried(&good), queried(repo));

    // without the line the gate says what happened and what to add
    std::fs::write(repo.join(ATTRIBUTES), "*.md text\n").unwrap();
    commit(repo, "the line is gone");
    let bad = clone("bad");
    let (exit, gate) = json_of(&bad, &["gate", "check"]);
    assert_eq!(exit, Some(1), "{gate}");
    let said = gate.to_string();
    assert!(
        said.contains("*.jsonl -text") && said.contains(ATTRIBUTES),
        "{said}"
    );
    // a migrated repository without it gets it from the next run
    migrate(repo).expect("the line to add");
    let attributes = std::fs::read_to_string(repo.join(ATTRIBUTES)).unwrap();
    assert_eq!(attributes, "*.md text\n*.jsonl -text\n");
    assert!(migrate(repo).is_none());
}

/// A kill inside a write leaves a half file under a name of its own, beside the one it was to be.
#[test]
fn evidence_storage_18_a_half_written_file_does_not_stop_a_migration_from_ending() {
    let dir = old_repo();
    let repo = dir.path();
    let before = tree(repo);
    let held = digests(&repo.join(".canon"));
    let (_, preview) = json_of(repo, &["migrate"]);
    let plan = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let commit = ["migrate", "--commit", "--plan-digest", &plan];
    let cut = || {
        let out = command(repo, &commit)
            .env("CANON_TEST_FAIL_MIGRATE_AT", "after_first_write")
            .output()
            .unwrap();
        assert!(!out.status.success(), "{}", text(&out.stdout));
        let journal = std::fs::read(repo.join(".canon/migrate/journal.json")).unwrap();
        let journal: Value = serde_json::from_slice(&journal).unwrap();
        let to_write = journal["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|file| file["rel_path"].as_str())
            .find(|path| path.ends_with(".jsonl"))
            .expect("an evidence file in the plan");
        let half = repo.join(format!("{to_write}.tmp.4711.18f42a11ac46b0e5"));
        std::fs::create_dir_all(half.parent().unwrap()).unwrap();
        std::fs::write(&half, "{\"kind\":\"evi").unwrap();
        half
    };

    let half = cut();
    // a name canon's writes never leave is still a change somebody made
    let foreign = half.with_extension("bak");
    std::fs::write(&foreign, "mine").unwrap();
    let (exit, body) = json_of(repo, &["migrate", "--abort"]);
    assert_eq!(exit, Some(2), "{body}");
    assert_eq!(body["error"]["code"], "PLAN_STALE", "{body}");
    std::fs::remove_file(&foreign).unwrap();

    ok(repo, &["migrate", "--abort"]);
    assert_eq!(tree(repo), before, "taken back");
    let half = cut();
    ok(repo, &commit);
    assert!(!half.exists());
    assert_eq!(digests(&repo.join(".canon")), held, "finished");
    assert!(migrate(repo).is_none());
}

/// No way to the format of 0.63.1 leaves the line out: a repository of canon 0.58 to 0.63.0 that has no record to move takes the
/// format from its first write.
#[test]
fn evidence_storage_19_a_repository_without_records_gets_the_line_with_the_format() {
    let dir = shop(1);
    let repo = dir.path();
    let format = repo.join(".canon/format");
    std::fs::write(&format, "0.58\n").unwrap();
    std::fs::remove_file(repo.join(ATTRIBUTES)).unwrap();
    commit(repo, "a repository of canon 0.63.0 without records");
    ok(repo, &["status"]);
    assert!(!repo.join(ATTRIBUTES).exists(), "a read writes nothing");

    let subject = ["subjects", "create", "--id", "cart", "--domain", "dev"];
    ok(repo, &[&subject[..], &["--title", "Cart"]].concat());
    assert_eq!(std::fs::read_to_string(&format).unwrap(), "0.63.1\n");
    let attributes = std::fs::read_to_string(repo.join(ATTRIBUTES)).unwrap();
    assert_eq!(attributes, "*.jsonl -text\n");
    assert!(migrate(repo).is_none());

    // taken out again: the migration adds it, evidence or not
    std::fs::remove_file(repo.join(ATTRIBUTES)).unwrap();
    assert!(evidence_files(repo).is_empty());
    migrate(repo).expect("the line to add");
    let attributes = std::fs::read_to_string(repo.join(ATTRIBUTES)).unwrap();
    assert_eq!(attributes, "*.jsonl -text\n");
    assert!(migrate(repo).is_none());
}

// ---------------------------------------------------------------------------------------------- F4, F5

/// Put a summary in the place of every evidence file of the archive, as a canon server does: the originals, by their lines.
fn summed(repo: &Path) -> Vec<String> {
    let kind = repo.join(".canon/archive/kind=evidence");
    let mut originals = Vec::new();
    for file in files_below(&kind) {
        if is_summary(&file) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: String = records_in(&file)
            .iter()
            .map(|record| format!("{}\n", evidence_file::summary(record)))
            .collect();
        let place = evidence_file::summary_place(lines.as_bytes()).unwrap();
        std::fs::write(kind.join(place), lines).unwrap();
        std::fs::remove_file(&file).unwrap();
        originals.extend(text.lines().map(str::to_string));
    }
    assert!(!originals.is_empty());
    originals
}

/// Lay `records` into the archive as one file.
fn archive(repo: &Path, records: &[Value]) {
    let (path, bytes) = canon_store::evidence_files::file_of(records).unwrap();
    let path = repo.join(".canon/archive").join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// Two commands of evidence, the first of them superseded and in the archive.
fn shop_with_an_archive() -> TempDir {
    let dir = shop(3);
    attest(dir.path(), 1..=3);
    // the same report again would be the same evidence, and nothing would be written
    report(dir.path(), 1..=3);
    let path = dir.path().join("reports/junit.xml");
    let again = std::fs::read_to_string(&path).unwrap() + "\n";
    std::fs::write(path, again).unwrap();
    ok(dir.path(), &ADD_ALL);
    dir
}

#[test]
fn evidence_storage_21_the_gate_answers_from_summaries_as_it_did_from_the_originals() {
    let dir = shop_with_an_archive();
    let repo = dir.path();
    let first = records_in(&files_below(&repo.join(".canon/archive/kind=evidence"))[0]).remove(0);
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut record = first.clone();
        change(&mut record);
        let digest = canon_model::record_jcs_digest(&record).unwrap();
        record["digest"] = Value::from(digest);
        record
    };
    // verdicts of one moment that contradict each other: which one is the later is told by a digest of the whole record
    for role in ["tester", "auditor", "planner"] {
        for verdict in ["faithful", "divergent"] {
            archive(
                repo,
                &[changed(&|record| {
                    record["actor"]["role"] = Value::from(role);
                    record["verification"] = Value::from(verdict);
                    record["evidence_note"] = json!({"summary": format!("{role} {verdict}")});
                })],
            );
        }
    }
    let task = changed(&|record| record["task_id"] = Value::from("add-cart#1.1"));
    archive(repo, std::slice::from_ref(&task));
    archive(
        repo,
        &[
            json!({"schema": 1, "kind": "evidence", "at": "2026-01-02T03:04:05Z", "scenario_id": "shop.cart.0001",
            "actor": {"agent_id": "impl", "role": "implementer"}, "verdict": "faithful", "evidence_note": {"summary": "old"}}),
        ],
    );
    // a rule that asks which test an attachment came from
    std::fs::write(
        repo.join(".canon/policy.yaml"),
        "risk_routing:\n  security:\n    cel: \"record.attachments.exists(a, a.case == 'shop.cart.0002 works')\"\n",
    )
    .unwrap();

    let ask = |args: &[&str]| json_of(repo, args).1["data"].clone();
    let prune = || ask(&["artifacts", "prune", "--keep-days", "36500"])["keep"].clone();
    let gate = ask(&["gate", "check"]);
    let before = (gate.clone(), answers(repo).1, prune());
    // the advisory says which of the two verdicts is the later one
    let flips = |gate: &Value| {
        let advisories = gate["advisories"].as_array().unwrap().iter();
        advisories
            .filter(|advisory| advisory.to_string().contains("evidence-inconsistent"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(gate["alcoa"]["inconsistent"], 3, "{gate}");
    assert!(flips(&gate)[0].to_string().contains(" -> "), "{gate}");
    assert_eq!(gate["alcoa"]["original"]["noDigest"], 1, "{gate}");
    let routed = gate["violations"].as_array().unwrap();
    assert!(
        routed
            .iter()
            .any(|v| v["class"] == "uncovered-cell" && v["subject"] == "shop.cart.0002"),
        "{gate}"
    );

    summed(repo);
    let gate = ask(&["gate", "check"]);
    assert_eq!(gate["violations"], before.0["violations"]);
    assert_eq!(gate["alcoa"], before.0["alcoa"]);
    assert_eq!(flips(&gate), flips(&before.0));
    assert_eq!((answers(repo).1, prune()), (before.1, before.2));
    let held = files_below(&repo.join(".canon/archive/kind=evidence"));
    assert!(held
        .iter()
        .flat_map(|file| records_in(file))
        .any(|record| record == task));
}

#[test]
fn evidence_storage_22_a_summary_somebody_changed_is_refused() {
    let dir = shop_with_an_archive();
    let repo = dir.path();
    summed(repo);
    let file = files_below(&repo.join(".canon/archive/kind=evidence")).remove(0);
    let text = std::fs::read_to_string(&file).unwrap();
    let name = file.file_name().unwrap().to_str().unwrap().to_string();
    assert_eq!(unreadable(repo), Vec::<String>::new());
    let (_, whole) = json_of(repo, &["gate", "check"]);
    let answered = queried(repo);

    std::fs::write(&file, text.replacen("faithful", "divergent", 1)).unwrap();
    let (exit, gate) = json_of(repo, &["gate", "check"]);
    assert_eq!(exit, Some(1), "{gate}");
    let bound = |gate: &Value| {
        let original = &gate["data"]["alcoa"]["original"];
        original["reportBound"].as_u64().unwrap()
    };
    // the file is refused whole, so none of its summaries counts
    let summaries = text.lines().count() as u64;
    assert_eq!(bound(&gate), bound(&whole) - summaries, "{gate}");
    assert_eq!(queried(repo), answered);
    assert!(
        gate["data"]["violations"].to_string().contains(&name),
        "{gate}"
    );

    std::fs::write(&file, &text).unwrap();
    let in_ledger = repo
        .join(EVIDENCE)
        .join(file.parent().unwrap().file_name().unwrap());
    std::fs::copy(&file, in_ledger.join(&name)).unwrap();
    let found = unreadable(repo);
    assert!(
        found
            .iter()
            .any(|found| found.contains("in the archive alone")),
        "{found:?}"
    );
    assert_eq!(queried(repo).len(), 3);
}

#[test]
fn evidence_storage_23_a_history_without_its_originals_is_refused() {
    let dir = shop_with_an_archive();
    let repo = dir.path();
    let history = [
        "query",
        "--kind",
        "evidence",
        "--history",
        "--all",
        "--json",
    ];
    let ask = |originals: Option<&Path>| {
        let mut command = command(repo, &history);
        if let Some(path) = originals {
            command.env("CANON_MOVED_EVIDENCE", path);
        }
        let out = command.output().unwrap();
        let body: Value = serde_json::from_slice(&out.stdout).unwrap();
        (out.status.code(), body)
    };
    let (_, before) = ask(None);
    assert_eq!(before["data"]["count"], 6, "{before}");
    let latest = queried(repo);

    let originals = summed(repo);
    let file = repo.join("reports/originals.jsonl");
    let refused = |originals: Option<&Path>, why: &str| {
        let (exit, body) = ask(originals);
        assert_eq!(exit, Some(2), "{why}: {body}");
        assert_eq!(
            body["error"]["code"], "UPSTREAM_UNAVAILABLE",
            "{why}: {body}"
        );
        assert!(body["data"].is_null(), "{why}: {body}");
    };
    refused(None, "no file");
    std::fs::write(&file, originals[1..].join("\n")).unwrap();
    refused(Some(&file), "one is missing");
    let changed = originals.join("\n").replacen("npm test", "npm tent", 1);
    std::fs::write(&file, changed).unwrap();
    refused(Some(&file), "one has another text");

    // in another order, one twice, and one that git knows nothing of
    let mut more: Vec<&str> = originals.iter().rev().map(String::as_str).collect();
    more.push(&originals[0]);
    std::fs::write(&file, more.join("\n") + "\n{\"kind\":\"evidence\"}\n").unwrap();
    let (exit, after) = ask(Some(&file));
    assert_eq!(exit, Some(0), "{after}");
    assert_eq!(after["data"], before["data"]);
    assert_eq!(queried(repo), latest);
}

#[test]
fn evidence_storage_24_a_migration_leaves_summaries_alone() {
    let dir = shop_with_an_archive();
    let repo = dir.path();
    let archived = files_below(&repo.join(".canon/archive/kind=evidence")).remove(0);
    let records = records_in(&archived);
    let before = answers(repo).0;
    summed(repo);
    let summary = files_below(&repo.join(".canon/archive/kind=evidence")).remove(0);
    let bytes = std::fs::read(&summary).unwrap();
    // an old branch brings the original back, in the layout of before
    for record in &records {
        before_0631::put(&repo.join(".canon/archive"), record, digest8);
    }
    commit(repo, "an old branch");
    migrate(repo).expect("records to move");
    assert_eq!(std::fs::read(&summary).unwrap(), bytes);
    assert_eq!(answers(repo).0, before);
    let (exit, body) = json_of(repo, &["query", "--kind", "evidence", "--history", "--all"]);
    assert_eq!(exit, Some(0), "the originals are here: {body}");
    assert_eq!(body["data"]["count"], 6);
}

/// The path of `record` under the root `under`, its file with the name `stem` in place of its own when one is given.
fn path_of(repo: &Path, under: &str, record: &Value, stem: Option<&str>) -> PathBuf {
    let kind: RecordKind = serde_json::from_value(record["kind"].clone()).unwrap();
    let right = canon_store::partition::expected_relative_path(kind, record).unwrap();
    let path = repo.join(under).join(right);
    match stem {
        Some(stem) => path.with_file_name(format!("{stem}.json")),
        None => path,
    }
}

fn put_at(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// The paths below the repository that the warnings `RECORD_MISNAMED` of `canon migrate` name.
fn misnamed(repo: &Path, warnings: &Value) -> Vec<PathBuf> {
    let warnings = warnings.as_array().map_or(&[][..], Vec::as_slice);
    warnings
        .iter()
        .filter(|warning| warning["code"] == "RECORD_MISNAMED")
        .map(|warning| {
            let message = warning["message"].as_str().unwrap();
            repo.join(message.split('`').nth(1).unwrap())
        })
        .collect()
}

#[test]
fn evidence_storage_25_migrate_keeps_a_byte_equal_record_under_another_name_once() {
    let dir = shop(3);
    let repo = dir.path();
    attest(repo, 1..=3);
    let record = finding(1);
    let finding_file = path_of(repo, ".canon/ledger", &record, None);
    put_at(&finding_file, format!("{record}\n").as_bytes());
    let evidence_file = evidence_files(repo).remove(0);
    commit(repo, "records");
    let said = answers(repo);

    // a copy of each in the archive, under a name their content does not make
    let month = evidence_file.parent().unwrap().file_name().unwrap();
    let copies = [
        (
            &evidence_file,
            repo.join(".canon/archive/kind=evidence")
                .join(month)
                .join("20261012T000000000Z_00000000.jsonl"),
        ),
        (
            &finding_file,
            path_of(repo, ".canon/archive", &record, Some("finding_00000000")),
        ),
    ];
    for (original, copy) in &copies {
        put_at(copy, &std::fs::read(original).unwrap());
    }
    commit(repo, "a merge left copies");
    assert!(!unreadable(repo).is_empty(), "the gate refuses the copies");

    let done = migrate(repo).expect("copies to remove");
    let effects = done["effects"].as_array().unwrap();
    let doubled = effects
        .iter()
        .filter_map(Value::as_str)
        .find(|effect| effect.contains("doubled records"))
        .unwrap_or_else(|| panic!("{effects:?}"));
    // three records of the evidence file and one finding
    assert!(doubled.contains("4 record(s)"), "{doubled}");
    for (original, copy) in &copies {
        assert!(!copy.exists(), "{}", copy.display());
        assert!(original.exists(), "{}", original.display());
        let name = copy.strip_prefix(repo).unwrap().to_str().unwrap();
        assert!(doubled.contains(name), "{doubled}");
    }
    assert_eq!(answers(repo), said);
    commit(repo, "migrated");
    assert!(migrate(repo).is_none(), "a second run has nothing to do");
}

#[test]
fn evidence_storage_26_a_record_that_differs_or_is_the_only_one_of_its_content_stays_and_is_named()
{
    let dir = shop(2);
    let repo = dir.path();
    attest(repo, 1..=2);
    let right = finding(1);
    put_at(
        &path_of(repo, ".canon/ledger", &right, None),
        format!("{right}\n").as_bytes(),
    );
    // one record that no file of the right name has, and two copies of another, both misnamed
    let (differs, twice) = (finding(2), finding(3));
    let stay = [
        (&differs, ".canon/ledger", "finding_00000000"),
        (&twice, ".canon/ledger", "finding_11111111"),
        (&twice, ".canon/archive", "finding_22222222"),
    ]
    .map(|(record, under, stem)| {
        let path = path_of(repo, under, record, Some(stem));
        put_at(&path, format!("{record}\n").as_bytes());
        path
    });
    commit(repo, "misnamed records");
    let before = tree(repo);

    assert!(migrate(repo).is_none(), "nothing to move");
    let (_, preview) = json_of(repo, &["migrate"]);
    let mut named = misnamed(repo, &preview["meta"]["warnings"]);
    named.sort();
    let mut expected = stay.to_vec();
    expected.sort();
    assert_eq!(named, expected, "{preview}");
    assert_eq!(tree(repo), before);

    // a renamed evidence file is the only one of its records: it stays too, and stops the migration by name
    let evidence = evidence_files(repo).remove(0);
    let renamed = evidence.with_file_name("20261012T000000000Z_00000000.jsonl");
    std::fs::rename(&evidence, &renamed).unwrap();
    let (exit, refused) = json_of(repo, &["migrate"]);
    assert_eq!(exit, Some(2), "{refused}");
    assert_eq!(refused["error"]["code"], "MIGRATION_INVALID", "{refused}");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("20261012T000000000Z_00000000.jsonl"),
        "{refused}"
    );
    assert!(renamed.exists());
}

#[test]
fn evidence_storage_26_a_refused_file_where_a_record_moves_is_named() {
    let dir = shop(2);
    let repo = dir.path();
    attest(repo, 1..=2);
    let record = review("rev-1", 0);
    put_old(repo, &record);
    // another record lies under the name the first one has in its folder
    let taken = path_of(repo, ".canon/ledger", &record, None);
    put_at(&taken, format!("{}\n", review("rev-2", 1)).as_bytes());
    commit(repo, "a refused file at the place of a move");
    let before = tree(repo);
    let (exit, body) = json_of(repo, &["migrate"]);
    assert_eq!(exit, Some(2), "{body}");
    assert_eq!(body["error"]["code"], "MIGRATION_INVALID", "{body}");
    let name = taken.strip_prefix(repo).unwrap().to_str().unwrap();
    assert!(
        body["error"]["message"].as_str().unwrap().contains(name),
        "{body}"
    );
    assert_eq!(tree(repo), before);
}
