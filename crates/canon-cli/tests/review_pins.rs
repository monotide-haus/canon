//! review.add.28 (0.15 D1) through the real binary: `canon inventory sync`
//! records each scenario's own digest, and `canon review scenario` pins it, so
//! a review goes stale when its scenario, or the context the scenario
//! inherits, changes — never because a sibling scenario in the same
//! `.feature` file did.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::Path;
use std::process::{Command, Output};

const FEATURE: &str = ".canon/specs/kind=feature/area=cart/add.feature";

const BASE: &str = r#"Feature: cart add
  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}

  Background:
    Given an empty cart

  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}
  @cart.add.01
  Scenario: Adding an item puts it in the cart
    When the shopper adds an item
    Then the cart holds that item

  # canon: {"schema":1,"at":"2026-10-09T00:00:00Z","actor":{"agent_id":"canon"}}
  @cart.add.02
  Scenario: Adding the same item twice counts it twice
    When the shopper adds an item twice
    Then the cart holds two of that item
"#;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> String {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    text(&out)
}

fn write_feature(repo: &Path, text: &str) {
    let path = repo.join(FEATURE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    ok(repo, &["inventory", "sync"]);
}

/// The gate's output, asserting its exit code.
fn gate(repo: &Path, exit: i32) -> String {
    let out = canon(repo, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(exit), "{}", text(&out));
    text(&out)
}

/// A repo with `require_review` over every scenario, both scenarios
/// attested by `impl-agent` and reviewed (pinned) by `reviewer-2`.
fn reviewed_repo() -> tempfile::TempDir {
    reviewed_repo_of(BASE, None)
}

/// [`reviewed_repo`] over `feature`, with the subject `subject` made first when it is given one.
fn reviewed_repo_of(feature: &str, subject: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(repo)
            .status()
            .unwrap()
            .success()
    );
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    commit_all(repo);
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    review-missing: { level: error, options: { scope: all } }\n    open-blocker: { level: error, options: { scope: all } }\n    blocker-unverified: { level: error, options: { scope: all } }\n",
    );
    if let Some(id) = subject {
        ok(
            repo,
            &[
                "subjects", "create", "--id", id, "--domain", "dev", "--title", id,
            ],
        );
    }
    write_feature(repo, feature);
    for id in ["cart.add.01", "cart.add.02"] {
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                id,
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                "npm test",
                "--role",
                "implementer",
                "--actor",
                "impl-agent",
            ],
        );
    }
    ok(repo, &["gate", "promote"]);
    assert!(
        gate(repo, 1).contains("unreviewed-promotion cart.add.01"),
        "require_review covers these scenarios"
    );
    for id in ["cart.add.01", "cart.add.02"] {
        ok(
            repo,
            &[
                "reviews",
                "scenario",
                id,
                "--project",
                "root",
                "--original-spec-ref",
                FEATURE,
                "--actor",
                "reviewer-2",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
            ],
        );
    }
    gate(repo, 0);
    dir
}

fn stale_line(id: &str) -> String {
    format!("unreviewed-promotion {id}")
}

#[test]
fn appending_a_scenario_leaves_its_siblings_reviews_current() {
    let dir = reviewed_repo();
    let repo = dir.path();
    write_feature(
        repo,
        &format!(
            "{BASE}\n  # canon: {{\"schema\":1,\"at\":\"2026-10-11T00:00:00Z\",\"actor\":{{\"agent_id\":\"canon\"}}}}\n  @cart.add.03\n  Scenario: Removing an item empties the cart\n    When the shopper removes the item\n    Then the cart is empty\n"
        ),
    );
    let out = gate(repo, 1);
    assert!(out.contains("unreviewed-promotion cart.add.03"), "{out}");
    assert!(
        !out.contains("cart.add.01") && !out.contains("cart.add.02"),
        "the siblings' reviews stay current: {out}"
    );
}

#[test]
fn editing_a_scenarios_steps_stales_only_that_scenario() {
    let dir = reviewed_repo();
    let repo = dir.path();
    write_feature(
        repo,
        &BASE.replace(
            "Then the cart holds two of that item",
            "Then the cart holds one of that item with quantity two",
        ),
    );
    let out = gate(repo, 1);
    let stale = out
        .lines()
        .find(|line| line.contains(&stale_line("cart.add.02")))
        .unwrap_or_else(|| panic!("cart.add.02 is reported: {out}"));
    assert!(
        stale.contains("its spec changed (the scenario's digest is not the pinned one)"),
        "{stale}"
    );
    assert!(!out.contains("cart.add.01"), "{out}");
}

/// review.add.22: a pinned review lets its subject enter verifying with the gate clean; once the scenario's text changes
/// and `canon inventory sync` records it, the gate says the review is stale because the spec changed.
#[test]
fn review_add_22_an_edited_scenario_turns_its_pinned_review_stale() {
    let feature = BASE.replace("@cart.add.", "@subject:cart\n  @cart.add.");
    let dir = reviewed_repo_of(&feature, Some("cart"));
    let repo = dir.path();
    for state in ["specced", "building", "verifying"] {
        ok(repo, &["subjects", "move", "cart", "--to", state]);
    }
    gate(repo, 0);
    write_feature(
        repo,
        &feature.replace(
            "Then the cart holds that item",
            "Then the cart holds that item exactly once",
        ),
    );
    let out = gate(repo, 1);
    let stale = out
        .lines()
        .find(|line| line.contains(&stale_line("cart.add.01")))
        .unwrap_or_else(|| panic!("cart.add.01 is reported: {out}"));
    assert!(stale.contains("stale review by `reviewer-2`"), "{stale}");
    assert!(stale.contains("its spec changed"), "{stale}");
}

/// review.add.106: a scenario without a review, or with one that is no longer current, is cleared by a review of that scenario
/// alone, so the gate names no review of a whole change.
#[test]
fn review_add_106_the_gate_names_only_the_review_that_clears_a_scenario() {
    let dir = reviewed_repo();
    let repo = dir.path();
    let changed = BASE.replace(
        "Then the cart holds two of that item",
        "Then the cart holds one of that item with quantity two",
    );
    write_feature(
        repo,
        &format!(
            "{changed}\n  # canon: {{\"schema\":1,\"at\":\"2026-10-11T00:00:00Z\",\"actor\":{{\"agent_id\":\"canon\"}}}}\n  @cart.add.03\n  Scenario: Removing an item empties the cart\n    When the shopper removes the item\n    Then the cart is empty\n"
        ),
    );
    let out = gate(repo, 1);
    for (id, said) in [
        ("cart.add.02", "stale review by"),
        ("cart.add.03", "no review record for this scenario"),
    ] {
        let line = out
            .lines()
            .find(|line| line.contains(&stale_line(id)))
            .unwrap_or_else(|| panic!("{id} is reported: {out}"));
        assert!(line.contains(said), "{line}");
        assert!(line.contains("`canon reviews scenario`"), "{line}");
        assert!(!line.contains("canon reviews change"), "{line}");
    }

    ok(
        repo,
        &[
            "reviews",
            "scenario",
            "cart.add.02",
            "--project",
            "root",
            "--original-spec-ref",
            FEATURE,
            "--actor",
            "reviewer-3",
            "--role",
            "reviewer",
            "--session",
            "sess-review-3",
        ],
    );
    let out = gate(repo, 1);
    assert!(
        !out.contains(&stale_line("cart.add.02")),
        "the review it named clears the line: {out}"
    );
}

/// review.add.03: a review that names both provenance refs is refused, and the refusal names the two as ones that exclude
/// each other.
#[test]
fn review_add_03_both_provenance_refs_are_refused_as_mutually_exclusive() {
    let dir = reviewed_repo();
    let repo = dir.path();
    let held = || {
        let listed = ok(repo, &["query", "--kind", "review", "--json"]);
        listed.matches("\"reviewer\"").count()
    };
    let before = held();
    assert!(before > 0, "the fixture's reviews are listed");
    let out = canon(
        repo,
        &[
            "reviews",
            "scenario",
            "cart.add.01",
            "--project",
            "root",
            "--upstream-ref",
            "routes/cart",
            "--original-spec-ref",
            FEATURE,
            "--actor",
            "reviewer-3",
            "--role",
            "reviewer",
            "--session",
            "sess-review-3",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let refused: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("JSON: {}", text(&out)));
    assert_eq!(refused["error"]["code"], "INPUT_INVALID", "{refused}");
    assert_eq!(refused["error"]["reason"], "CONSTRAINT", "{refused}");
    assert_eq!(
        refused["error"]["message"], "give only one of upstreamRef, originalSpecRef",
        "{refused}"
    );
    assert_eq!(held(), before, "nothing was written");
}

#[test]
fn editing_the_background_stales_every_scenario_that_inherits_it() {
    let dir = reviewed_repo();
    let repo = dir.path();
    write_feature(
        repo,
        &BASE.replace("Given an empty cart", "Given a cart holding one item"),
    );
    let out = gate(repo, 1);
    assert!(
        out.contains(&stale_line("cart.add.01")) && out.contains(&stale_line("cart.add.02")),
        "{out}"
    );
}

// ── 0.23 D5: a review pins what the evidence says, not which record it is ──

const REPORT: &str = r#"<testsuite><testcase name="cart.add.01 adds"/><testcase name="cart.add.02 counts"/></testsuite>"#;

fn record_suite(repo: &Path, report: &str) {
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(repo.join("reports/junit.xml"), report).unwrap();
    ok(
        repo,
        &[
            "evidence",
            "add-all",
            "--project",
            "root",
            "--report",
            "junit:reports/junit.xml",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
        ],
    );
    ok(repo, &["gate", "promote"]);
}

/// Every evidence record ever written: the ledger holds the latest per key
/// and the archive the ones it superseded (0.23 D2).
fn evidence_records(repo: &Path) -> usize {
    [
        ".canon/ledger/kind=evidence",
        ".canon/archive/kind=evidence",
    ]
    .iter()
    .map(|dir| std::fs::read_dir(repo.join(dir)).map_or(0, std::iter::Iterator::count))
    .sum()
}

/// A repo whose evidence is the suite's report and whose scenarios are both
/// reviewed against it.
fn reviewed_against_a_report() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(repo)
            .status()
            .unwrap()
            .success()
    );
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    commit_all(repo);
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(
        repo,
        "lint:\n  rules:\n    review-missing: { level: error, options: { scope: all } }\n    open-blocker: { level: error, options: { scope: all } }\n    blocker-unverified: { level: error, options: { scope: all } }\n",
    );
    write_feature(repo, BASE);
    record_suite(repo, REPORT);
    for id in ["cart.add.01", "cart.add.02"] {
        ok(
            repo,
            &[
                "reviews",
                "scenario",
                id,
                "--project",
                "root",
                "--original-spec-ref",
                FEATURE,
                "--actor",
                "reviewer-2",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
            ],
        );
    }
    gate(repo, 0);
    dir
}

/// review.add.30: recording the suite again with the same verdicts from the
/// same cases is new evidence that says the same thing, so every review
/// stays current and no review is owed.
#[test]
fn review_add_30_re_recording_the_suite_with_the_same_verdicts_keeps_every_review_current() {
    let dir = reviewed_against_a_report();
    let repo = dir.path();
    let before = evidence_records(repo);
    record_suite(repo, REPORT);
    assert!(
        evidence_records(repo) > before,
        "the suite was recorded again"
    );
    let out = gate(repo, 0);
    assert!(!out.contains("unreviewed-promotion"), "{out}");
}

/// review.add.31: a case that appears (or disappears) changes what the
/// evidence names, so the review of that scenario is stale and its sibling's
/// is not.
#[test]
fn review_add_31_a_changed_case_set_stales_only_that_scenarios_review() {
    let dir = reviewed_against_a_report();
    let repo = dir.path();
    record_suite(
        repo,
        r#"<testsuite><testcase name="cart.add.01 adds"/><testcase name="cart.add.01 adds twice"/><testcase name="cart.add.02 counts"/></testsuite>"#,
    );
    let out = gate(repo, 1);
    assert!(out.contains("unreviewed-promotion cart.add.01"), "{out}");
    assert!(!out.contains("cart.add.02"), "{out}");
}

/// review.add.32: a different verdict stales the review of that scenario.
#[test]
fn review_add_32_a_changed_verdict_stales_the_review() {
    let dir = reviewed_against_a_report();
    let repo = dir.path();
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "cart.add.02",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--verification",
            "divergent",
            "--summary",
            "the count is off by one",
        ],
    );
    ok(repo, &["gate", "promote"]);
    let out = gate(repo, 1);
    assert!(out.contains("unreviewed-promotion cart.add.02"), "{out}");
    assert!(!out.contains("unreviewed-promotion cart.add.01"), "{out}");
}

/// Commit the fixture so revision-taking commands have a commit to bind.
fn commit_all(repo: &std::path::Path) {
    for args in [
        &["config", "user.name", "t"][..],
        &["config", "user.email", "t@example.com"],
        &["add", "-A"],
        &["commit", "-q", "-m", "x"],
    ] {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(repo)
                .status()
                .unwrap()
                .success()
        );
    }
}
