//! Which records `canon gate check` judges by a lint rule that was turned on or tightened after they were written, through the
//! built `canon` binary. The times of the records and of the approvals are the test's.

#[path = "support/lint_repo.rs"]
mod lint_repo;

use std::path::Path;

use canon_model::{EvidenceRecord, FindingSeverity, RecordKind, Sha, SubjectStatus};
use canon_store::tier::{Tier, TierQuery};
use lint_repo::{
    BY, CHANGE, PAID, REFUSED, SUBJECT, approve_at, canon, commit, drop_evidence, gate, git,
    ledger, of_rule, ok, passed_over, plant_evidence, plant_finding, plant_subject, repo,
    subjects_of, text, time, write,
};

/// When the policy of a test is approved after the records of the repository, and what is recorded later.
const TIGHTENED: &str = "2026-11-01T00:00:00Z";
const AFTER: &str = "2026-11-15T00:00:00Z";
const LAST: &str = "2026-12-01T00:00:00Z";

/// policy.lint.01, the gate: the rounds recorded before the cap was approved are passed over, and one line says how many.
#[test]
fn policy_lint_01_the_gate_passes_over_the_rounds_before_the_cap() {
    let dir = repo();
    let repo = dir.path();
    for round in 1..=5 {
        let at = format!("2026-10-2{round}T00:00:00Z");
        plant_finding(repo, (CHANGE, round), FindingSeverity::Note, &at, None);
    }
    approve_at(
        repo,
        "lint: { rules: { review-rounds: { level: error, options: { max_rounds: 3 } } } }\n",
        TIGHTENED,
    );
    let (exit, data) = gate(repo);
    assert_eq!(exit, Some(0), "{data}");
    assert_eq!(passed_over(&data, "review-rounds"), 2, "{data}");
    let said = text(&canon(repo, &["gate", "check"]));
    assert!(
        said.contains("\nearlier records judged by the policy of their time: review-rounds 2\n"),
        "{said}"
    );
}

/// The commits `behind` HEAD of a history long enough, one for each.
fn behind(repo: &Path, longest: usize, behind: &[usize]) -> Vec<Sha> {
    for _ in 0..=longest {
        git(repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
    }
    behind
        .iter()
        .map(|n| Sha::parse(git(repo, &["rev-parse", &format!("HEAD~{n}")])).unwrap())
        .collect()
}

fn stale_policy(limit: u32, rest: &str) -> String {
    format!(
        "lint: {{ rules: {{ evidence-stale: {{ level: error, options: {{ max_commits_behind: {limit} }} }}{rest} }} }}\n"
    )
}

/// policy.lint.02: a limit that is tightened keeps what stood by the wider one and adds no earlier record, also after the
/// policy is approved again for another rule.
#[test]
fn policy_lint_02_a_tightened_limit_judges_earlier_evidence_by_the_wider_one() {
    let dir = repo();
    let repo = dir.path();
    let shas = behind(repo, 31, &[31, 25, 21]);
    drop_evidence(repo);
    plant_evidence(repo, PAID, "2026-10-09T00:00:00Z", Some(&shas[0]));
    plant_evidence(repo, REFUSED, "2026-10-09T00:00:00Z", Some(&shas[1]));
    approve_at(repo, &stale_policy(30, ""), "2026-10-01T00:00:00Z");
    assert_eq!(
        subjects_of(&gate(repo).1, "violations", "evidence-stale"),
        [PAID]
    );
    for policy in [
        stale_policy(20, ""),
        stale_policy(20, ", test-missing: off"),
    ] {
        approve_at(repo, &policy, TIGHTENED);
        let (exit, data) = gate(repo);
        assert_eq!(exit, Some(1), "{data}");
        assert_eq!(
            subjects_of(&data, "violations", "evidence-stale"),
            [PAID],
            "{data}"
        );
        assert_eq!(passed_over(&data, "evidence-stale"), 1, "{data}");
    }
    // The later evidence replaces the one that was passed over.
    plant_evidence(repo, REFUSED, AFTER, Some(&shas[2]));
    let (_, data) = gate(repo);
    assert_eq!(
        subjects_of(&data, "violations", "evidence-stale"),
        [PAID, REFUSED],
        "{data}"
    );
}

/// policy.lint.04: what is loosened is loose at once, for every record.
#[test]
fn policy_lint_04_a_loosened_rule_is_loose_for_earlier_records() {
    let dir = repo();
    let repo = dir.path();
    let shas = behind(repo, 25, &[25]);
    drop_evidence(repo);
    plant_evidence(repo, PAID, "2026-10-09T00:00:00Z", Some(&shas[0]));
    let missing = |level: &str| {
        format!(", evidence-missing: {{ level: {level}, options: {{ scope: [verifying] }} }}")
    };
    approve_at(
        repo,
        &stale_policy(20, &missing("error")),
        "2026-10-01T00:00:00Z",
    );
    let (_, data) = gate(repo);
    assert_eq!(
        (
            subjects_of(&data, "violations", "evidence-stale"),
            subjects_of(&data, "violations", "evidence-missing")
        ),
        (vec![PAID.to_string()], vec![REFUSED.to_string()]),
        "{data}"
    );

    approve_at(repo, &stale_policy(30, &missing("warn")), LAST);
    let (exit, data) = gate(repo);
    assert_eq!(exit, Some(0), "{data}");
    assert_eq!(
        subjects_of(&data, "warnings", "evidence-missing"),
        [REFUSED],
        "{data}"
    );
    for list in ["violations", "warnings"] {
        assert!(of_rule(&data, list, "evidence-stale").is_empty(), "{data}");
    }
}

/// Records evidence of `scenario` with the case `name` of a report of `cargo nextest`, dated `at`.
fn record_test(repo: &Path, scenario: &str, name: &str, at: &str) {
    write(
        repo,
        "junit.xml",
        &format!(
            "<testsuites name=\"nextest-run\"><testsuite name=\"demo\"><testcase classname=\"demo\" name=\"{name}\"/></testsuite></testsuites>"
        ),
    );
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            scenario,
            "--report",
            "junit:junit.xml",
            "--role",
            "implementer",
            "--actor",
            "impl",
            "--session",
            "s-impl",
            "--promote",
        ],
    );
    let read = ledger(repo)
        .read(&TierQuery::kind(RecordKind::Evidence))
        .unwrap();
    let mut record = read
        .records
        .into_iter()
        .map(|raw| serde_json::from_value::<EvidenceRecord>(raw.0).unwrap())
        .find(|record| {
            record
                .scenario_id
                .as_ref()
                .is_some_and(|id| id.as_str() == scenario)
        })
        .unwrap();
    record.envelope.at = time(at);
    record.envelope.digest = None;
    drop_evidence(repo);
    ledger(repo).write(&record).unwrap();
}

/// policy.lint.06: a state is judged by when it was claimed, and evidence by when it was recorded, on any machine: the index of
/// the scenarios built again changes nothing.
#[test]
fn policy_lint_06_a_state_is_judged_by_the_record_that_made_it() {
    let dir = repo();
    let repo = dir.path();
    write(
        repo,
        "specs/kind=feature/area=refund/add.feature",
        &format!(
            "Feature: refund\n{BY}\n{BY}  @subject:refund\n  @case:failure\n  @refund.pay.01\n  Scenario: Refused\n    Given a cart\n"
        ),
    );
    plant_subject(
        repo,
        "refund",
        SubjectStatus::Building,
        &[],
        "2026-10-12T00:00:00Z",
    );
    plant_subject(repo, "refund", SubjectStatus::Verifying, &[], AFTER);
    drop_evidence(repo);
    approve_at(
        repo,
        "lint: { rules: { evidence-missing: { level: error, options: { scope: [verifying] } } } }\n",
        TIGHTENED,
    );
    for _ in 0..2 {
        let (_, data) = gate(repo);
        assert_eq!(
            subjects_of(&data, "violations", "evidence-missing"),
            ["refund.pay.01"],
            "{data}"
        );
        assert_eq!(passed_over(&data, "evidence-missing"), 2, "{data}");
        let _ = std::fs::remove_dir_all(repo.join(".canon/ledger/kind=scenario"));
        ok(repo, &["inventory", "sync"]);
    }
    // Another change is another claim.
    plant_subject(
        repo,
        SUBJECT,
        SubjectStatus::Verifying,
        &[CHANGE, "c-more"],
        LAST,
    );
    let (_, data) = gate(repo);
    assert_eq!(
        subjects_of(&data, "violations", "evidence-missing"),
        [PAID, REFUSED, "refund.pay.01"],
        "{data}"
    );
}

/// policy.lint.06, the tests that are gone: the evidence says when.
#[test]
fn policy_lint_06_a_lost_test_is_judged_by_when_its_evidence_was_recorded() {
    let dir = repo();
    let repo = dir.path();
    drop_evidence(repo);
    write(
        repo,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    );
    let lib = "#[test]\nfn checkout_pay_01_pays() {}\n";
    write(repo, "src/lib.rs", lib);
    commit(repo);
    for (at, blocks) in [("2026-10-20T00:00:00Z", false), (AFTER, true)] {
        let _ = std::fs::remove_file(repo.join(canon_model::paths::POLICY_APPROVAL_FILE));
        write(repo, "src/lib.rs", lib);
        record_test(repo, PAID, "checkout_pay_01_pays", at);
        write(repo, "src/lib.rs", "");
        approve_at(
            repo,
            "lint: { rules: { test-missing: error } }\n",
            TIGHTENED,
        );
        let (exit, data) = gate(repo);
        let expected: &[&str] = if blocks { &[PAID] } else { &[] };
        assert_eq!(
            subjects_of(&data, "violations", "test-missing"),
            expected,
            "{at}: {data}"
        );
        assert_eq!(exit, Some(i32::from(blocks)), "{at}: {data}");
        // Before the rule was raised, it warned.
        assert_eq!(
            subjects_of(&data, "warnings", "test-missing").len(),
            usize::from(!blocks),
            "{at}: {data}"
        );
    }
}

/// policy.lint.08: a lane that is asked about and a risk that is routed later reach no earlier record.
#[test]
fn policy_lint_08_more_lanes_and_more_risks_reach_no_earlier_record() {
    let dir = repo();
    let repo = dir.path();
    let laned = |id: &str, at: &str| {
        write(
            repo,
            &format!("specs/kind=feature/area=lane/{id}.feature"),
            &format!(
                "Feature: {id}\n{BY}\n  # canon: {{\"schema\":1,\"at\":\"{at}\",\"actor\":{{\"agent_id\":\"canon\"}}}}\n  @subject:checkout\n  @lane:process\n  @case:failure\n  @lane.{id}.01\n  Scenario: {id}\n    Given a cart\n"
            ),
        );
    };
    laned("early", "2026-10-09T00:00:00Z");
    let policy = |lanes: &str, routing: &str| {
        format!(
            "risk_routing: {{ {routing} }}\nlint: {{ exclude_lanes: [{lanes}], rules: {{ evidence-missing: {{ level: error, options: {{ scope: [verifying] }} }} }} }}\n"
        )
    };
    approve_at(repo, &policy("process", ""), "2026-10-01T00:00:00Z");
    let (exit, data) = gate(repo);
    assert_eq!(exit, Some(0), "{data}");

    approve_at(repo, &policy("", "auditor: true"), TIGHTENED);
    let (exit, data) = gate(repo);
    assert_eq!(exit, Some(0), "{data}");
    assert_eq!(passed_over(&data, "evidence-missing"), 1, "{data}");
    assert_eq!(passed_over(&data, "evidence-role"), 2, "{data}");

    laned("late", AFTER);
    plant_evidence(repo, PAID, AFTER, None);
    let (exit, data) = gate(repo);
    assert_eq!(exit, Some(1), "{data}");
    assert_eq!(
        subjects_of(&data, "violations", "evidence-missing"),
        ["lane.late.01"],
        "{data}"
    );
    assert_eq!(
        subjects_of(&data, "violations", "evidence-role"),
        [PAID],
        "{data}"
    );
}
