//! Evidence knows the steps it was recorded for (`canon-0-68-seen-before-shipping`, F2), through the real binary. A test
//! named `evidence_steps_NN_…` proves the scenario `evidence.steps.NN`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;

use std::path::Path;
use std::process::{Command, Output};

use canon_model::{
    Actor, Envelope, EvidenceRecord, EvidenceVerdict, ProjectId, RecordKind, RoleId, ScenarioId,
    Subject, SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::{Tier, TierQuery};
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

const SCENARIO: &str = "cart.add.01";
const FEATURE: &str = ".canon/specs/kind=feature/area=cart/add.feature";
const TEXT: &str = r#"Feature: cart add
  # canon: {"schema":1,"at":"2026-12-01T00:00:00Z","actor":{"agent_id":"plan"}}

  Background:
    Given a signed-in shopper

  # canon: {"schema":1,"at":"2026-12-01T00:00:00Z","actor":{"agent_id":"plan"}}
  @subject:cart
  @case:happy
  @cart.add.01
  Scenario Outline: Add items
    A shopper adds to the cart.
    Given these goods
      | name | price |
      | tea  | 3     |
    And the note
      """
      gift wrap
      """
    When <count> items are added
    Then the cart holds <count>

    Examples:
      | count |
      | 1     |
"#;
const POLICY: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
/// One change of each thing that is a step: a sentence, the Background, a table cell, a doc string and an example.
const STEP_EDITS: [(&str, &str); 5] = [
    ("Then the cart holds <count>", "Then the cart shows <count>"),
    ("Given a signed-in shopper", "Given a guest"),
    ("| tea  | 3     |", "| tea  | 4     |"),
    ("gift wrap", "plain paper"),
    ("| 1     |", "| 2     |"),
];

fn write(repo: &Path, relative: &str, text: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git must be on PATH");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    let answer = body(&out);
    assert!(out.status.success(), "{args:?}: {answer}");
    answer
}

fn codes(answer: &Value) -> Vec<&str> {
    answer["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|warning| warning["code"].as_str())
        .collect()
}

/// A committed repository with the scenario of [`TEXT`], whose subject `cart` is verifying.
fn project() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write(
        repo,
        "canon.yaml",
        "storage:\n  mode: local\n  attachments: git\nwrite:\n  promote: auto\n",
    );
    write(
        repo,
        canon_model::paths::FORMAT_FILE,
        &format!("{}\n", canon_model::paths::FORMAT_VERSION),
    );
    policy::put(repo, POLICY);
    write(repo, FEATURE, TEXT);
    let subject = Subject::new(
        Envelope::current(
            RecordKind::Subject,
            Utc::now(),
            Actor::new("canon", RoleId::parse("implementer").unwrap()),
        ),
        SubjectId::parse("cart").unwrap(),
        "Cart",
        "s",
        "dev",
        SubjectStatus::Verifying,
        RoleId::parse("implementer").unwrap(),
    );
    GitTier::new(repo.join(".canon/ledger"))
        .write(&subject)
        .unwrap();
    ok(repo, &["inventory", "sync"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "project"]);
    dir
}

fn add_evidence(repo: &Path, extra: &[&str]) {
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        SCENARIO,
        "--project",
        "root",
        "--class",
        "test-run",
        "--ref",
        "cargo test",
        "--role",
        "implementer",
        "--actor",
        "impl",
        "--session",
        "impl-session",
        "--verification",
        "faithful",
    ];
    args.extend_from_slice(extra);
    ok(repo, &args);
}

fn review(repo: &Path) -> Value {
    ok(
        repo,
        &[
            "reviews",
            "scenario",
            SCENARIO,
            "--project",
            "root",
            "--actor",
            "rev",
            "--session",
            "rev-session",
            "--role",
            "reviewer",
            "--original-spec-ref",
            "docs/design.md",
        ],
    )
}

fn edit(repo: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(repo.join(FEATURE)).unwrap();
    assert!(text.contains(from), "{from:?} is not in {text}");
    write(repo, FEATURE, &text.replace(from, to));
}

/// The `stale-evidence` violations of `canon gate check`, which exits 1 when there is one.
fn stale(repo: &Path) -> Vec<Value> {
    let answer = body(&run(repo, &["gate", "check"]));
    let violations = answer["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations in {answer}"));
    violations
        .iter()
        .filter(|violation| violation["class"] == "stale-evidence")
        .cloned()
        .collect()
}

fn ship(repo: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "subjects", "move", "cart", "--to", "shipped", "--actor", "orch",
    ];
    args.extend_from_slice(extra);
    run(repo, &args)
}

#[test]
fn evidence_steps_01_a_new_title_tag_or_layout_leaves_the_evidence_valid() {
    let dir = project();
    let repo = dir.path();
    add_evidence(repo, &[]);
    let records = GitTier::new(repo.join(".canon/ledger"))
        .read(&TierQuery::kind(RecordKind::Evidence))
        .unwrap()
        .records;
    assert!(records[0].0["steps_digest"].is_string(), "{:?}", records[0]);

    edit(
        repo,
        "Scenario Outline: Add items",
        "Scenario Outline: Put items in",
    );
    edit(
        repo,
        "A shopper adds to the cart.",
        "Another word about it.\n    # a comment",
    );
    edit(repo, "@case:happy", "@case:happy @p1");
    edit(repo, "| tea  | 3     |", "|tea|3|");
    edit(repo, "Given these goods", "Given   these goods");
    let text = std::fs::read_to_string(repo.join(FEATURE)).unwrap();
    write(
        repo,
        FEATURE,
        &text
            .lines()
            .map(|line| format!("  {line}"))
            .collect::<Vec<_>>()
            .join("\r\n"),
    );
    assert_eq!(stale(repo), Vec::<Value>::new());
}

#[test]
fn evidence_steps_02_a_changed_step_is_stale_and_a_new_review_does_not_clear_it() {
    let dir = project();
    let repo = dir.path();
    add_evidence(repo, &[]);
    for (from, to) in STEP_EDITS {
        edit(repo, from, to);
        assert_eq!(stale(repo).len(), 1, "{to}");
        edit(repo, to, from);
    }

    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    let reviewed = review(repo);
    assert!(codes(&reviewed).contains(&"EVIDENCE_STALE"), "{reviewed}");

    let found = stale(repo);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["subject"], SCENARIO);
    assert_eq!(found[0]["reason"], "steps_changed");
    let detail = found[0]["message"].as_str().unwrap();
    assert!(detail.contains("recorded 20"), "{detail}");
    assert!(
        detail.contains("canon evidence add --scenario cart.add.01 --project root"),
        "{detail}"
    );
    for extra in [&[][..], &["--override-reason", "we ran it"][..]] {
        let refused = ship(repo, extra);
        assert_eq!(refused.status.code(), Some(2));
        assert_eq!(body(&refused)["error"]["code"], "EVIDENCE_STALE");
    }
}

#[test]
fn evidence_steps_03_evidence_of_the_new_steps_ships_without_another_review() {
    let dir = project();
    let repo = dir.path();
    add_evidence(repo, &[]);
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    review(repo);
    assert_eq!(ship(repo, &[]).status.code(), Some(2));

    add_evidence(repo, &[]);
    assert_eq!(stale(repo), Vec::<Value>::new());
    let shipped = ship(repo, &[]);
    assert!(shipped.status.success(), "{}", body(&shipped));
}

#[test]
fn evidence_steps_04_steps_set_back_make_the_evidence_hold_again() {
    let dir = project();
    let repo = dir.path();
    add_evidence(repo, &[]);
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    assert_eq!(stale(repo).len(), 1);
    edit(repo, STEP_EDITS[0].1, STEP_EDITS[0].0);
    assert_eq!(stale(repo), Vec::<Value>::new());
}

#[test]
fn evidence_steps_05_staleness_off_does_not_switch_it_off() {
    let dir = project();
    let repo = dir.path();
    policy::put(repo, format!("{POLICY}    evidence-stale: off\n"));
    add_evidence(repo, &[]);
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    assert_eq!(stale(repo).len(), 1);
}

#[test]
fn evidence_steps_06_evidence_without_a_digest_is_judged_as_before() {
    let dir = project();
    let repo = dir.path();
    let record = EvidenceRecord::new(
        Envelope::current(
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("impl", RoleId::parse("implementer").unwrap()),
        ),
        None,
        Some(ScenarioId::parse(SCENARIO).unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse("root").unwrap());
    GitTier::new(repo.join(".canon/ledger"))
        .write(&record)
        .unwrap();
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    assert_eq!(stale(repo), Vec::<Value>::new());
}

#[test]
fn evidence_steps_07_evidence_about_a_named_commit_holds_the_steps_of_that_commit() {
    let dir = project();
    let repo = dir.path();
    let commit = git(repo, &["rev-parse", "HEAD"]);
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    add_evidence(repo, &["--rev", &commit]);
    assert_eq!(stale(repo).len(), 1);
    edit(repo, STEP_EDITS[0].1, STEP_EDITS[0].0);
    assert_eq!(stale(repo), Vec::<Value>::new());
}

#[test]
fn evidence_steps_08_status_names_the_evidence_and_not_the_ship_command() {
    let dir = project();
    let repo = dir.path();
    add_evidence(repo, &[]);
    review(repo);
    // a command with a value only the caller knows is in the text answer alone
    let status = || {
        let out = hermetic::canon()
            .arg("status")
            .current_dir(repo)
            .output()
            .expect("spawn canon");
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let before = status();
    assert!(before.contains("--to shipped"), "{before}");

    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    review(repo);
    let after = status();
    assert!(
        after.contains("canon evidence add --scenario cart.add.01 --project root"),
        "{after}"
    );
    assert!(!after.contains("--to shipped"), "{after}");
}

#[test]
fn evidence_steps_09_only_a_scenario_evidence_is_required_of_turns_the_gate_red() {
    let dir = project();
    let repo = dir.path();
    add_evidence(repo, &[]);
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    edit(repo, "@case:happy", "@case:happy @lane:visual");
    let scope = |status: &str| {
        let scope = format!("scope: [{status}]");
        let steps = format!("    evidence-steps: {{ level: error, options: {{ {scope} }} }}\n");
        POLICY.replace("scope: all", &scope) + &steps
    };
    let without =
        |lane: &str| POLICY.replace("lint:\n", &format!("lint:\n  exclude_lanes: [{lane}]\n"));
    for (more, red) in [
        (scope("verifying"), 1),
        (scope("building"), 0),
        (without("process"), 1),
        (without("visual"), 0),
    ] {
        policy::put(repo, &more);
        assert_eq!(stale(repo).len(), red, "{more}");
        let refused = body(&ship(repo, &[])).to_string();
        assert!(refused.contains("is of other steps"), "{more}: {refused}");
    }
}

#[test]
fn evidence_steps_10_evidence_about_a_commit_without_the_scenario_is_of_the_text_as_it_stands() {
    let dir = project();
    let repo = dir.path();
    let before = git(repo, &["rev-parse", "HEAD"]);
    let scenario = "cart.add.02";
    write(
        repo,
        FEATURE,
        &format!(
            "{TEXT}\n  # canon: {{\"schema\":1,\"at\":\"2026-12-01T00:00:00Z\",\"actor\":{{\"agent_id\":\"plan\"}}}}\n  @subject:cart\n  @case:failure\n  @{scenario}\n  Scenario: Refuse\n    Given no goods\n    When none are added\n    Then the cart is empty\n"
        ),
    );
    let good = std::fs::read(repo.join(FEATURE)).unwrap();
    let mut latin = b"# caf\xe9\n".to_vec();
    latin.extend_from_slice(&good);
    std::fs::write(repo.join(FEATURE), latin).unwrap();
    git(repo, &["commit", "-qam", "latin"]);
    let unreadable = git(repo, &["rev-parse", "HEAD"]);
    std::fs::write(repo.join(FEATURE), good).unwrap();
    git(repo, &["commit", "-qam", "readable"]);
    ok(repo, &["inventory", "sync"]);
    write(
        repo,
        "junit.xml",
        &format!(
            "<testsuite name=\"s\" tests=\"1\"><testcase classname=\"c\" name=\"{scenario} refuses\"/></testsuite>"
        ),
    );
    let one = [
        "--scenario",
        scenario,
        "--class",
        "test-run",
        "--ref",
        "cargo test",
    ];
    let all = ["--report", "junit:junit.xml"];
    let add = |command: &str, of: &[&str], rev: Option<&str>| {
        let mut args = vec!["evidence", command, "--project", "root"];
        args.extend([
            "--role",
            "implementer",
            "--actor",
            "impl",
            "--session",
            "impl-session",
        ]);
        args.extend(of);
        args.extend(rev.into_iter().flat_map(|rev| ["--rev", rev]));
        run(repo, &args)
    };
    for (command, of) in [("add", &one[..]), ("add-all", &all[..])] {
        for rev in [&before, &unreadable] {
            let recorded = add(command, of, Some(rev));
            assert!(recorded.status.success(), "{}", body(&recorded));
            assert_eq!(stale(repo), Vec::<Value>::new(), "{command}");
            edit(repo, "Then the cart is empty", "Then the cart stays empty");
            assert_eq!(stale(repo).len(), 1, "{command}");
            edit(repo, "Then the cart stays empty", "Then the cart is empty");
        }
    }
}

#[test]
fn evidence_steps_11_a_server_takes_the_steps_from_its_records() {
    let dir = project();
    let repo = dir.path();
    let commit = git(repo, &["rev-parse", "HEAD"]);
    edit(repo, STEP_EDITS[0].0, STEP_EDITS[0].1);
    let added = hermetic::canon()
        .args([
            "evidence",
            "add",
            "--scenario",
            SCENARIO,
            "--project",
            "root",
        ])
        .args([
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--rev",
            &commit,
        ])
        .args([
            "--role",
            "implementer",
            "--actor",
            "impl",
            "--session",
            "s",
            "--json",
        ])
        .env("CANON_SERVED", "1")
        .current_dir(repo)
        .output()
        .expect("spawn canon");
    assert!(added.status.success(), "{}", body(&added));
    assert_eq!(stale(repo), Vec::<Value>::new());
}
