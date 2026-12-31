//! A brief review settles the blockers a brief review raised (0.61.4 `canon-0-61-4-brief-findings`, #369), against the built `canon`
//! binary: what `canon gate check`, `canon status` and a refused `canon subjects move` report for a blocker closed `fixed`, and what
//! clears it. The tests read machine fields (violation classes and subjects, reasons, exit values, step operations) and the commands a
//! message names, never the wording around them.
//!
//! The subject `s` shipped with two evidenced and reviewed scenarios and then got the draft change `b`, whose brief a review sends back.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};

use canon_store::git_tier::{FileStamp, reads_under};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use clap::Parser as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const POLICY: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
const SCENARIOS: [&str; 2] = ["shop.cart.01", "shop.cart.02"];
/// The blocker most tests close: change `b`, round 1, seq 1, as the gate names it.
const FINDING: &str = "b#1.1";

fn git(repo: &Path, args: &[&str]) {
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

/// A complete brief whose last section says `scope`.
fn brief(scope: &str) -> String {
    format!(
        "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\n{scope}\n"
    )
}

fn change_file(repo: &Path, name: &str) -> PathBuf {
    repo.join(".canon/changes/b").join(name)
}

/// The planner writes the brief of `b`, without recording it.
fn write_brief(repo: &Path, scope: &str) {
    std::fs::write(change_file(repo, "brief.md"), brief(scope)).unwrap();
}

/// The planner records the brief as it is now.
fn attribute(repo: &Path) {
    ok(
        repo,
        &[
            "briefs",
            "attribute",
            "b",
            "--actor",
            "author",
            "--session",
            "author-session",
        ],
    );
}

fn edit_brief(repo: &Path, scope: &str) {
    write_brief(repo, scope);
    attribute(repo);
}

fn create_change(repo: &Path, id: &str) {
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
            id,
            "--subject",
            "s",
            "--title",
            id,
        ],
    );
    std::fs::write(
        repo.join(format!(".canon/changes/{id}/brief.md")),
        brief("Social sign-in."),
    )
    .unwrap();
}

/// The owner's own approval of `id`.
fn owner_approves(repo: &Path, id: &str) {
    ok(
        repo,
        &["briefs", "approve", id, "--approver", "Ana", "--note", "Go"],
    );
}

/// New evidence for `scenario`, from the run named `reference`.
fn evidence(repo: &Path, scenario: &str, reference: &str) {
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
            "impl",
            "--promote",
        ],
    );
}

struct Fixture {
    dir: TempDir,
    /// The id of a scenario review of the subject.
    scenario_review: String,
}

impl Fixture {
    fn repo(&self) -> &Path {
        self.dir.path()
    }
}

/// The subject `s`, shipped through the CLI with the approved change `a` and [`SCENARIOS`] evidenced and reviewed, then given the
/// draft change `b`, written and attributed by `author`.
fn shipped_with_draft() -> Fixture {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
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
    create_change(repo, "a");
    owner_approves(repo, "a");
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
        let feature = repo.join(".canon/specs/kind=feature/area=shop/cart.feature");
        let spec = std::fs::read_to_string(&feature).unwrap();
        std::fs::write(
            &feature,
            spec.replace(&format!("  @{id}\n"), &format!("  @flow:a.F1\n  @{id}\n")),
        )
        .unwrap();
    }
    let mut scenario_review = String::new();
    for id in SCENARIOS {
        evidence(repo, id, "first run");
        let out = ok(
            repo,
            &[
                "reviews",
                "scenario",
                id,
                "--project",
                "root",
                "--original-spec-ref",
                "specs/cart.feature",
                "--actor",
                "scenario-reviewer",
                "--role",
                "reviewer",
                "--session",
                "s-scenario-reviewer",
                "--json",
            ],
        );
        scenario_review = json_of(&out)["data"]["reviews"][0]["reviewId"]
            .as_str()
            .unwrap_or_else(|| panic!("no reviewId: {}", text(&out)))
            .to_string();
    }
    ok(repo, &["subjects", "move", "s", "--to", "shipped"]);
    set_policy(repo, POLICY);
    create_change(repo, "b");
    attribute(repo);
    Fixture {
        dir,
        scenario_review,
    }
}

fn set_policy(repo: &Path, policy: &str) {
    policy::put(repo, policy);
}

/// `canon reviews brief b` of the brief as it is now, by `actor` in session `s-<actor>`; the review's id.
fn review(repo: &Path, actor: &str, round: u32, verdict: &str) -> String {
    review_in(repo, actor, &format!("s-{actor}"), round, verdict)
}

fn review_in(repo: &Path, actor: &str, session: &str, round: u32, verdict: &str) -> String {
    let shown = json_of(&ok(repo, &["briefs", "get", "b", "--body", "--json"]));
    let bound = format!("b={}", shown["data"]["digest"].as_str().unwrap());
    let out = ok(
        repo,
        &[
            "reviews",
            "brief",
            "b",
            "--as",
            "reviewer",
            "--actor",
            actor,
            "--session",
            session,
            "--round",
            &round.to_string(),
            "--verdict",
            verdict,
            "--digest",
            &bound,
            "--json",
        ],
    );
    json_of(&out)["data"]["reviewId"]
        .as_str()
        .unwrap_or_else(|| panic!("no reviewId: {}", text(&out)))
        .to_string()
}

/// A blocker of round 1 on `b` by `r1`, with `extra` arguments (`--review`, `--scenario`).
fn raise(repo: &Path, seq: u32, extra: &[&str]) {
    let seq = seq.to_string();
    let mut args = vec![
        "findings",
        "create",
        "--change",
        "b",
        "--round",
        "1",
        "--seq",
        &seq,
        "--severity",
        "blocker",
        "--introduced-unknown",
        "--actor",
        "r1",
        "--summary",
        "the brief names no failure",
    ];
    args.extend_from_slice(extra);
    ok(repo, &args);
}

fn close(repo: &Path, seq: u32) {
    ok(
        repo,
        &[
            "findings",
            "close",
            &format!("b_1_{seq}"),
            "--disposition",
            "fixed",
        ],
    );
}

/// [`shipped_with_draft`], where `r1`'s round 1 `revise` raised [`FINDING`] naming the review, and the planner fixed and attributed
/// the brief and closed the finding `fixed`. Also the review's id.
fn fixed_brief_blocker() -> (Fixture, String) {
    let fixture = shipped_with_draft();
    let repo = fixture.repo();
    let raised_in = review(repo, "r1", 1, "revise");
    raise(repo, 1, &["--review", &raised_in]);
    edit_brief(repo, "Social sign-in and passkeys.");
    close(repo, 1);
    (fixture, raised_in)
}

/// The `open-blocker` violations of `canon gate check` as `(subject, message)`; the check fails when there is one.
fn open_blockers(repo: &Path) -> Vec<(String, String)> {
    let out = run(repo, &["gate", "check", "--json"]);
    let found: Vec<(String, String)> = json_of(&out)["data"]["violations"]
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
        .collect();
    if !found.is_empty() {
        assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    }
    found
}

fn assert_settled(repo: &Path, when: &str) {
    let found = open_blockers(repo);
    assert!(found.is_empty(), "{when}: {found:?}");
}

/// That `message` asks for a brief review of round `round`, and for no evidence.
fn assert_asks_review(message: &str, round: u32) {
    assert!(
        message.contains("canon reviews brief b ")
            && message.contains(&format!("--round {round} ")),
        "round {round}: {message}"
    );
    assert!(
        !message.contains("canon evidence")
            && !message.contains("--scenario")
            && SCENARIOS.iter().all(|id| !message.contains(id)),
        "no scenario and no evidence command: {message}"
    );
}

/// The one `open-blocker` of the gate, [`FINDING`], waiting for a brief review of round `round`; its message.
fn waits_for_review(repo: &Path, round: u32) -> String {
    let mut found = open_blockers(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    let (subject, message) = found.remove(0);
    assert_eq!(subject, FINDING, "{message}");
    assert_asks_review(&message, round);
    message
}

/// The one `open-blocker` of the gate, [`FINDING`], waiting for new evidence of exactly `scenarios`.
fn waits_for_evidence(repo: &Path, scenarios: &[&str]) {
    let found = open_blockers(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    let (subject, message) = &found[0];
    assert_eq!(subject, FINDING, "{message}");
    assert!(
        message.contains("canon evidence") && !message.contains("canon reviews brief"),
        "{message}"
    );
    for id in SCENARIOS {
        assert_eq!(
            message.contains(id),
            scenarios.contains(&id),
            "{id}: {message}"
        );
    }
}

/// The one `open-blocker` of the gate, [`FINDING`], evidenced again and waiting for a look at its fix alone.
fn waits_for_a_look(repo: &Path) {
    let found = open_blockers(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    let (subject, message) = &found[0];
    assert_eq!(subject, FINDING, "{message}");
    assert!(
        message.contains("canon reviews scenario ") && !message.contains("canon evidence"),
        "{message}"
    );
}

/// The one look at a fix (0.68): a scenario review by a reviewer who recorded no evidence and closed nothing.
fn look(repo: &Path) {
    ok(
        repo,
        &[
            "reviews",
            "scenario",
            SCENARIOS[0],
            "--project",
            "root",
            "--original-spec-ref",
            "specs/cart.feature",
            "--actor",
            "scenario-reviewer",
            "--role",
            "reviewer",
            "--session",
            "s-scenario-reviewer",
        ],
    );
}

/// The steps of `canon status --json`, each its operation and its reason.
fn status_steps(repo: &Path) -> Vec<(String, String)> {
    let status = json_of(&ok(repo, &["status", "--json"]));
    status["meta"]["next"]
        .as_array()
        .unwrap_or_else(|| panic!("no steps: {status}"))
        .iter()
        .map(|step| {
            let field = |name: &str| step[name].as_str().unwrap_or_default().to_string();
            (field("operation"), field("reason"))
        })
        .collect()
}

/// The one step of `canon status` that names [`FINDING`]: its operation and its reason.
fn finding_step(repo: &Path) -> (String, String) {
    let steps = status_steps(repo);
    let mut naming: Vec<(String, String)> = steps
        .iter()
        .filter(|(_, reason)| reason.contains(FINDING))
        .cloned()
        .collect();
    assert_eq!(naming.len(), 1, "{steps:?}");
    naming.remove(0)
}

fn assert_attribute_first(message: &str) {
    let attribute = message.find("canon briefs attribute b");
    let review = message.find("canon reviews brief b ");
    assert!(
        attribute.is_some() && attribute < review,
        "the attribution comes before the review: {message}"
    );
}

/// One more version of the subject `s` at `at`, as `canon subjects move` writes it, holding both changes.
fn plant_status(repo: &Path, status: &str, at: DateTime<Utc>) {
    let dir = repo.join(".canon/ledger/kind=subject");
    let mut version = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap()
        })
        .max_by_key(|version| {
            version["at"]
                .as_str()
                .unwrap()
                .parse::<DateTime<Utc>>()
                .unwrap()
        })
        .expect("the subject has a version");
    version["status"] = json!(status);
    version["at"] = json!(at.to_rfc3339_opts(SecondsFormat::Micros, true));
    version["change_ids"] = json!(["a", "b"]);
    canon_model::envelope_check::seal_record(canon_model::RecordKind::Subject, &mut version)
        .unwrap();
    let digest: String = Sha256::digest(serde_json::to_vec(&version).unwrap())
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(
        dir.join(format!("s_{digest}.json")),
        serde_json::to_string_pretty(&version).unwrap(),
    )
    .unwrap();
}

/// The ledger file of the review `id`.
fn review_file(repo: &Path, id: &str) -> PathBuf {
    let mut stack = vec![repo.join(".canon/ledger/kind=review")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if std::fs::read_to_string(&path).unwrap().contains(id) {
                return path;
            }
        }
    }
    panic!("no ledger file holds review {id}")
}

// ── F1 The wait names the brief review ──

/// F1: the closed blocker is one `open-blocker` that names `canon reviews brief` and round 2 and no scenario or evidence command;
/// `canon status` and a refused `canon subjects move` name the same step.
#[test]
fn gate_brief_findings_01_the_gate_status_and_a_refused_move_name_the_brief_review() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    let message = waits_for_review(repo, 2);
    assert!(!message.contains("canon briefs attribute"), "{message}");
    assert!(!message.contains("--escalation"), "{message}");

    let (operation, reason) = finding_step(repo);
    assert_eq!(operation, "briefs.get", "{reason}");
    assert!(reason.contains(FINDING), "{reason}");
    assert_asks_review(&reason, 2);

    ok(
        repo,
        &[
            "subjects",
            "move",
            "s",
            "--to",
            "verifying",
            "--reason",
            "fix the cart",
        ],
    );
    let (operation, reason) = finding_step(repo);
    assert_eq!(operation, "briefs.get", "{reason}");
    assert_asks_review(&reason, 2);
    let message = waits_for_review(repo, 2);
    let refused = run(
        repo,
        &["subjects", "move", "s", "--to", "shipped", "--json"],
    );
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    let error = &json_of(&refused)["error"];
    assert_eq!(error["reason"], "OPEN_BLOCKER", "{error}");
    assert!(
        error["message"].as_str().unwrap().ends_with(&message),
        "the refusal gives the gate's message: {error}"
    );
    assert!(!error.to_string().contains("canon evidence"), "{error}");
}

/// The record files under `dir`, each given the age it has in a repository in use: a file written in the last seconds
/// ([`FileStamp::SETTLE`]) is read again each time, whoever asks.
fn settled_records(dir: &Path) -> usize {
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            if path.is_dir() {
                return settled_records(&path);
            }
            if path.extension().is_none_or(|extension| extension != "json") {
                return 0;
            }
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(written)
                .unwrap();
            1
        })
        .sum()
}

/// Scenario `ledger.unread.06`: a brief review is asked after the ledger is judged, and a release check judges the archived
/// text too; neither opens an archived record a second time. No round cap is declared, so only the blocker asks.
#[test]
fn ledger_unread_06_the_gate_opens_each_archived_record_once_when_a_brief_review_is_asked() {
    // A fixture each: what one check read, this process would not open again for the other.
    for more in [&[][..], &["--release"]] {
        let (fixture, _) = fixed_brief_blocker();
        let repo = fixture.repo();
        // A second review of the scenario moves the first to the archive.
        ok(
            repo,
            &[
                "reviews",
                "scenario",
                SCENARIOS[0],
                "--project",
                "root",
                "--original-spec-ref",
                "docs/design.md",
                "--actor",
                "scenario-reviewer",
                "--role",
                "reviewer",
                "--session",
                "s-scenario-reviewer",
            ],
        );
        waits_for_review(repo, 2);
        let archive = repo.join(".canon/archive");
        assert!(
            archive.join("kind=review").is_dir(),
            "an archived review is there to be asked for"
        );
        let records = settled_records(&archive);
        let line = ["canon", "gate", "check", "--json", "--repo"]
            .into_iter()
            .chain([repo.to_str().unwrap()])
            .chain(more.iter().copied());
        let before = reads_under(&archive).files;
        let code = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
        assert_eq!(code, ExitCode::FAILURE, "the blocker is open: {more:?}");
        assert_eq!(reads_under(&archive).files - before, records, "{more:?}");
    }
}

/// F1, failure: while no author record carries the fixed brief, the gate and status name `canon briefs attribute` before the review.
#[test]
fn gate_brief_findings_02_an_unattributed_brief_is_attributed_first() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    write_brief(repo, "Social sign-in, passkeys and magic links.");

    assert_attribute_first(&waits_for_review(repo, 2));
    let (operation, reason) = finding_step(repo);
    assert_eq!(operation, "briefs.get", "{reason}");
    assert_attribute_first(&reason);
    assert_asks_review(&reason, 2);
}

/// F1, failure: past a review round cap of one, the message says round 2 needs `--escalation`.
#[test]
fn gate_brief_findings_03_past_the_round_cap_the_message_names_the_escalation() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    set_policy(
        repo,
        &format!("{POLICY}    review-rounds: {{ level: error, options: {{ max_rounds: 1 }} }}\n"),
    );

    let message = waits_for_review(repo, 2);
    assert!(message.contains("--round 2 --escalation "), "{message}");
}

// ── F2 An approving review settles the blocker ──

/// F2: one independent round 2 approve of the brief as it stands settles every brief-review blocker of the change, with no new evidence.
#[test]
fn gate_brief_findings_04_an_independent_approve_settles_every_blocker_of_the_change() {
    let (fixture, raised_in) = fixed_brief_blocker();
    let repo = fixture.repo();
    raise(repo, 2, &["--review", &raised_in]);
    close(repo, 2);
    let mut waiting: Vec<String> = open_blockers(repo).into_iter().map(|(id, _)| id).collect();
    waiting.sort();
    assert_eq!(waiting, [FINDING, "b#1.2"]);

    review(repo, "r2", 2, "approve");
    assert_settled(repo, "after the round 2 approve");
}

/// F2: an approve recorded before the close settles the finding as well.
#[test]
fn gate_brief_findings_05_an_approve_recorded_before_the_close_settles_it() {
    let fixture = shipped_with_draft();
    let repo = fixture.repo();
    let raised_in = review(repo, "r1", 1, "revise");
    raise(repo, 1, &["--review", &raised_in]);
    edit_brief(repo, "Social sign-in and passkeys.");
    review(repo, "r2", 2, "approve");
    close(repo, 1);
    assert_settled(repo, "closed after the approve");
}

/// F2: a brief with no author record excludes no reviewer.
#[test]
fn gate_brief_findings_06_an_approve_settles_it_on_a_brief_with_no_author_record() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    std::fs::remove_file(change_file(repo, "authors.jsonl")).unwrap();
    assert_settled(repo, "with no author record");
}

/// F2: new evidence for every evidenced scenario settles it with no approve, once somebody else looked at the fix (0.68).
#[test]
fn gate_brief_findings_07_new_evidence_and_a_look_settle_it_without_an_approve() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    evidence(repo, SCENARIOS[0], "second run");
    waits_for_review(repo, 2);
    evidence(repo, SCENARIOS[1], "second run");
    waits_for_review(repo, 2);
    look(repo);
    assert_settled(repo, "both scenarios evidenced again, and a look");
}

/// F2: once the change shipped, neither a brief edit nor a later `revise` brings the report back.
#[test]
fn gate_brief_findings_08_after_the_ship_an_edit_or_a_revise_reopens_nothing() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    owner_approves(repo, "b");
    let now = Utc::now();
    plant_status(repo, "verifying", now);
    plant_status(repo, "shipped", now + Duration::milliseconds(1));
    assert_settled(repo, "as shipped");

    edit_brief(repo, "Social sign-in, passkeys and magic links.");
    assert_settled(repo, "after a brief edit");
    review(repo, "r3", 3, "revise");
    assert_settled(repo, "after a later revise");
}

/// F2, failure: an approve from the author's own session settles nothing, even under another actor id; a distinct
/// non-empty session under the author's actor id (subagent cross-review) settles it.
#[test]
fn gate_brief_findings_09_an_authors_approve_does_not_settle_it() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review_in(repo, "author", "author-session", 2, "approve");
    waits_for_review(repo, 3);
    review_in(repo, "r2", "author-session", 3, "approve");
    waits_for_review(repo, 4);
    review(repo, "author", 4, "approve");
    assert_settled(repo, "distinct session under the author's actor id");
}

/// F2, failure: an approve of the finding's own round settles nothing.
#[test]
fn gate_brief_findings_10_an_approve_of_the_findings_own_round_does_not_settle_it() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 1, "approve");
    waits_for_review(repo, 2);
}

/// F2, failure: a later `revise` of the same text opens the finding again.
#[test]
fn gate_brief_findings_11_a_later_revise_reopens_it() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    assert_settled(repo, "after the approve");
    review(repo, "r3", 3, "revise");
    waits_for_review(repo, 4);
}

/// F2, failure: the owner's approval alone settles nothing.
#[test]
fn gate_brief_findings_12_the_owners_approval_alone_does_not_settle_it() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    owner_approves(repo, "b");
    waits_for_review(repo, 2);
}

/// F2, failure: before the ship, a brief edit after the approve brings the report back for round 3, the owner's approval
/// notwithstanding, and a round 3 approve of the new text clears it.
#[test]
fn gate_brief_findings_13_an_edit_before_the_ship_reopens_it_until_a_round_3_approve() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    owner_approves(repo, "b");
    assert_settled(repo, "approved by the reviewer and the owner");

    edit_brief(repo, "Social sign-in, passkeys and magic links.");
    waits_for_review(repo, 3);
    review(repo, "r2", 3, "approve");
    assert_settled(repo, "after the round 3 approve");
}

/// F2 step 5, failure: a corrupt author record, an approving review that does not read, or a brief that does not read stops the
/// review from settling; new evidence with a look at the fix still does.
#[test]
fn gate_brief_findings_14_what_cannot_be_read_settles_nothing_and_new_evidence_still_does() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    let approve = review(repo, "r2", 2, "approve");
    assert_settled(repo, "everything reads");

    let broken = |path: &Path, bytes: &[u8]| {
        let kept = std::fs::read(path).unwrap();
        std::fs::write(path, bytes).unwrap();
        let found = open_blockers(repo);
        assert_eq!(found.len(), 1, "{}: {found:?}", path.display());
        assert_eq!(found[0].0, FINDING, "{}", path.display());
        std::fs::write(path, kept).unwrap();
        assert_settled(repo, "restored");
    };
    let authors = change_file(repo, "authors.jsonl");
    let mut conflicted = std::fs::read(&authors).unwrap();
    conflicted.extend_from_slice(b"<<<<<<< HEAD\n");
    broken(&authors, &conflicted);
    broken(&authors, b"\xff\xfe\n");
    broken(&review_file(repo, &approve), b"{");
    broken(&change_file(repo, "brief.md"), b"\xff\xfe\n");

    std::fs::write(&authors, &conflicted).unwrap();
    for id in SCENARIOS {
        evidence(repo, id, "second run");
    }
    assert_eq!(open_blockers(repo).len(), 1, "nobody else looked yet");
    look(repo);
    assert_settled(repo, "new evidence, with a corrupt author record");
}

// ── F3 Other blockers keep the evidence rule ──

/// F3: a blocker naming no review stays reported after an approving brief review, until new evidence.
#[test]
fn gate_brief_findings_15_a_blocker_naming_no_review_waits_for_new_evidence() {
    let fixture = shipped_with_draft();
    let repo = fixture.repo();
    review(repo, "r1", 1, "revise");
    raise(repo, 1, &[]);
    assert_only_evidence_settles(repo);
}

/// F3: a blocker naming a scenario review stays reported after an approving brief review, until new evidence.
#[test]
fn gate_brief_findings_16_a_blocker_naming_a_scenario_review_waits_for_new_evidence() {
    let fixture = shipped_with_draft();
    let repo = fixture.repo();
    review(repo, "r1", 1, "revise");
    raise(repo, 1, &["--review", &fixture.scenario_review]);
    assert_only_evidence_settles(repo);
}

/// Closes [`FINDING`] on a fixed brief: an approving brief review leaves it waiting for both scenarios, whose evidence settles it with a
/// look at the fix (0.68).
fn assert_only_evidence_settles(repo: &Path) {
    edit_brief(repo, "Social sign-in and passkeys.");
    close(repo, 1);
    waits_for_evidence(repo, &SCENARIOS);
    review(repo, "r2", 2, "approve");
    waits_for_evidence(repo, &SCENARIOS);
    for id in SCENARIOS {
        evidence(repo, id, "second run");
    }
    waits_for_a_look(repo);
    look(repo);
    assert_settled(repo, "both scenarios evidenced again, and a look");
}

/// F3: a brief-review blocker naming evidenced scenario A asks evidence for A alone, with an approving brief review or without.
#[test]
fn gate_brief_findings_17_a_brief_review_blocker_naming_a_scenario_asks_its_evidence_alone() {
    let fixture = shipped_with_draft();
    let repo = fixture.repo();
    let raised_in = review(repo, "r1", 1, "revise");
    raise(
        repo,
        1,
        &["--review", &raised_in, "--scenario", SCENARIOS[0]],
    );
    edit_brief(repo, "Social sign-in and passkeys.");
    close(repo, 1);
    waits_for_evidence(repo, &SCENARIOS[..1]);
    review(repo, "r2", 2, "approve");
    waits_for_evidence(repo, &SCENARIOS[..1]);
    evidence(repo, SCENARIOS[0], "second run");
    waits_for_a_look(repo);
    look(repo);
    assert_settled(repo, "A evidenced again, and a look");
}

/// F3 step 1, failure: when the review the blocker names cannot be read, no brief review settles it.
#[test]
fn gate_brief_findings_18_a_blocker_whose_review_does_not_read_waits_for_new_evidence() {
    let (fixture, raised_in) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    assert_settled(repo, "the named review reads");
    std::fs::write(review_file(repo, &raised_in), "{").unwrap();
    waits_for_evidence(repo, &SCENARIOS);
}

/// Release: a finding the evidence rule had settled before the upgrade is reported by nothing the brief reviews say, or fail to say.
#[test]
fn gate_brief_findings_19_a_finding_evidence_settled_is_never_reported_again() {
    let (fixture, raised_in) = fixed_brief_blocker();
    let repo = fixture.repo();
    for id in SCENARIOS {
        evidence(repo, id, "second run");
    }
    look(repo);
    assert_settled(repo, "settled by evidence and a look");
    review(repo, "r3", 2, "revise");
    assert_settled(repo, "after a revise");
    write_brief(repo, "Social sign-in, passkeys and magic links.");
    assert_settled(repo, "after an unattributed edit");
    std::fs::write(change_file(repo, "authors.jsonl"), "not a record\n").unwrap();
    std::fs::write(review_file(repo, &raised_in), "{").unwrap();
    assert_settled(repo, "with a corrupt author record and review");
}

/// 0.62: what keeps a plan review and an approval valid keeps the finding settled. After an approve settled it, an edit
/// outside the contract sections leaves it settled and the brief approved; an edit of one reopens both.
#[test]
fn gate_brief_findings_20_only_a_contract_edit_reopens_a_settled_finding_and_the_approval() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    owner_approves(repo, "b");
    assert_settled(repo, "approved by the reviewer and the owner");
    let shown = || json_of(&ok(repo, &["briefs", "get", "b", "--json"]))["data"].clone();

    let path = change_file(repo, "brief.md");
    let approved = std::fs::read_to_string(&path).unwrap();
    // The title and `## Materials` are outside the contract: nothing is attributed, reviewed or approved again.
    let outside = approved.replace("# Change\n", "# Change of the cart\n")
        + "\n## Materials\n\n- the cart research\n";
    std::fs::write(&path, &outside).unwrap();
    assert_settled(repo, "after an edit outside the contract");
    assert_eq!(shown()["state"], "approved");

    std::fs::write(&path, outside.replace("and passkeys", "and magic links")).unwrap();
    waits_for_review(repo, 3);
    let changed = shown();
    assert_eq!(changed["state"], "changed-since-approval", "{changed}");
    assert_eq!(
        changed["changedContract"]["sections"],
        json!(["Out of scope"]),
        "{changed}"
    );

    std::fs::write(&path, &outside).unwrap();
    assert_settled(repo, "restored");
    assert_eq!(shown()["state"], "approved");
}

/// Makes the repository read as a shallow clone: git then holds its history incomplete.
fn make_shallow(repo: &Path) {
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("spawn git");
    std::fs::write(repo.join(".git/shallow"), head.stdout).unwrap();
}

/// The `reason` of each `open-blocker` of `canon gate check --json`.
fn blocker_reasons(repo: &Path) -> Vec<Value> {
    json_of(&run(repo, &["gate", "check", "--json"]))["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["class"] == "open-blocker")
        .map(|v| v["reason"].clone())
        .collect()
}

/// gate.brief-findings.21 (0.61.6 F1): where the ship is proven, an approval of an older text settles the blocker, in a
/// shallow clone too.
#[test]
fn gate_brief_findings_21_a_proven_ship_settles_by_an_approval_of_an_older_text() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    owner_approves(repo, "b");
    let now = Utc::now();
    plant_status(repo, "verifying", now);
    plant_status(repo, "shipped", now + Duration::milliseconds(1));
    edit_brief(repo, "Social sign-in, passkeys and magic links.");
    assert_settled(repo, "with the whole history");
    make_shallow(repo);
    assert_settled(
        repo,
        "in a shallow clone that holds an approval older than the ship",
    );
}

/// gate.brief-findings.22 (0.61.6 F1, failure path): the subject moved to `shipped` before the oldest approval a shallow
/// clone holds. The ship cannot be told, so the older approval settles nothing: the report names why and the command that
/// could tell, and an approval of the current text clears it.
#[test]
fn gate_brief_findings_22_a_ship_that_cannot_be_told_waits_for_an_approval_of_the_current_text() {
    let (fixture, _) = fixed_brief_blocker();
    let repo = fixture.repo();
    review(repo, "r2", 2, "approve");
    edit_brief(repo, "Social sign-in, passkeys and magic links.");
    let now = Utc::now();
    plant_status(repo, "verifying", now);
    plant_status(repo, "shipped", now + Duration::milliseconds(1));
    owner_approves(repo, "b");

    waits_for_review(repo, 3);
    assert_eq!(blocker_reasons(repo), [Value::Null], "proven not shipped");

    make_shallow(repo);
    let message = waits_for_review(repo, 3);
    assert_eq!(blocker_reasons(repo), [json!("ship_unproven")]);
    assert!(message.contains("`git fetch --unshallow`"), "{message}");

    review(repo, "r3", 3, "approve");
    assert_settled(repo, "after an approve of the current text");
}

// ── 0.68: a review that holds through later edits (#431) ──

const LATER_EDITS: &str = "\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n    review_holds: later-edits\n";

/// The planner writes and records the brief of `b` that touches nothing, whose last section says `scope`.
fn edit_untouching(repo: &Path, scope: &str) {
    std::fs::write(
        change_file(repo, "brief.md"),
        format!("---\ntouches: []\n---\n\n{}", brief(scope)),
    )
    .unwrap();
    attribute(repo);
}

/// The blocker of round 1, closed `fixed` and settled by the approving review of round 2, under `policy` as a person approved it.
fn settled_under(policy: &str) -> Fixture {
    let fixture = shipped_with_draft();
    let repo = fixture.repo();
    set_policy(repo, policy);
    ok(
        repo,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let raised_in = review(repo, "r1", 1, "revise");
    raise(repo, 1, &["--review", &raised_in]);
    edit_untouching(repo, "Social sign-in and passkeys.");
    close(repo, 1);
    review(repo, "r2", 2, "approve");
    assert_settled(repo, "the approving review");
    fixture
}

/// gate.review-holds.11 (F4): the approving review keeps the blocker settled through an edit that adds no risk.
#[test]
fn gate_review_holds_11_a_settled_blocker_stays_settled_through_later_edits() {
    let fixture = settled_under(&format!("{POLICY}{LATER_EDITS}"));
    let repo = fixture.repo();
    edit_untouching(repo, "Social sign-in, passkeys and one-time codes.");
    assert_settled(repo, "the edit");
}

/// gate.review-holds.12 (F4, failure path): without the setting, without the policy's approval, and when the edit adds a risk (a line, or a
/// value of `touches` alone), the gate asks for the next round.
#[test]
fn gate_review_holds_12_the_gate_asks_again_without_the_setting_and_for_a_new_risk() {
    let fixture = settled_under(POLICY);
    let repo = fixture.repo();
    edit_untouching(repo, "Social sign-in, passkeys and one-time codes.");
    waits_for_review(repo, 3);

    let later = format!("{POLICY}{LATER_EDITS}");
    let fixture = settled_under(&later);
    let repo = fixture.repo();
    edit_untouching(repo, "Deleting the account.");
    assert_settled(repo, "prose edit without new touches risk");

    // The value alone: the contract is the one the review read.
    let text = std::fs::read_to_string(change_file(repo, "brief.md")).unwrap();
    std::fs::write(
        change_file(repo, "brief.md"),
        text.replace("touches: []", "touches: [money]")
            .replace("Deleting the account.", "Social sign-in and passkeys."),
    )
    .unwrap();
    waits_for_review(repo, 3);

    edit_untouching(repo, "Social sign-in, passkeys and one-time codes.");
    assert_settled(repo, "the edit without the risk");
    std::fs::write(
        repo.join(".canon/policy.yaml"),
        format!("{later}# edited\n"),
    )
    .unwrap();
    waits_for_review(repo, 3);
}

/// A reviewer new to the change starts at round 1: its `revise`, recorded last, is the last word on the brief.
#[test]
fn a_later_revise_of_a_lower_round_reopens_a_settled_blocker() {
    let fixture = settled_under(&format!("{POLICY}{LATER_EDITS}"));
    let repo = fixture.repo();
    edit_untouching(repo, "Social sign-in, passkeys and one-time codes.");
    review(repo, "r3", 1, "revise");
    edit_untouching(repo, "Social sign-in, passkeys and magic links.");
    waits_for_review(repo, 3);
}

/// The entry says for which briefs a review holds: a feature is not one of an entry for chores.
#[test]
fn a_review_holds_only_for_the_briefs_its_entry_takes() {
    let fixture = settled_under(&format!("{POLICY}{LATER_EDITS}    kinds: [chore]\n"));
    let repo = fixture.repo();
    edit_untouching(repo, "Social sign-in, passkeys and one-time codes.");
    waits_for_review(repo, 3);
}
