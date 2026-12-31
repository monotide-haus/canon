//! Advisory mode (0.62 `canon-0-62-advisory-mode`) against the built `canon` binary: the policy key `advisory`, what
//! `canon gate check` and the writes let pass while it is on, and what blocks again after it. The writes of workflows,
//! review rounds and approvals are in `workflows.rs`, `review_round_cap.rs`, `delegation.rs` and `dashboard_briefs.rs`. The
//! tests read machine fields (codes, reasons, exits, stored records, violation subjects), never the wording of a message.
//!
//! Tests are named by scenario id (`gate_advisory_09_…` proves `gate.advisory.09`).

#[path = "support/advisory.rs"]
mod advisory;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use advisory::set_mode;
use canon_model::{
    Actor, AuditResult, ChangeId, Envelope, EvidenceAudit, EvidenceRecord, EvidenceVerdict,
    Finding, FindingSeverity, ProjectId, ProvenanceRef, RawRecord, RecordActivity, RecordKind,
    Review, RoleId, ScenarioId, Subject, SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use tempfile::TempDir;

const POLICY: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
const SCENARIO: &str = "world.demo.01";

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

/// A git work tree in local mode whose policy asks for evidence and an independent review, not approved.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    std::fs::write(
        r.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    std::fs::create_dir_all(r.join(".canon")).unwrap();
    std::fs::write(
        r.join(canon_model::paths::FORMAT_FILE),
        format!("{}\n", canon_model::paths::FORMAT_VERSION),
    )
    .unwrap();
    policy::put(r, POLICY);
    dir
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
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

fn json_of(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    json_of(&out)
}

/// The exit and `error.code` of a refused call.
fn refusal(o: &Output) -> (Option<i32>, String) {
    let code = json_of(o)["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    (o.status.code(), code)
}

/// The codes of `meta.warnings`.
fn warned(body: &Value) -> Vec<&str> {
    body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w["code"].as_str())
        .collect()
}

fn ledger(repo: &Path) -> GitTier {
    GitTier::new(repo.join(".canon/ledger"))
}

fn by(kind: RecordKind, agent: &str, role: &str, activity: RecordActivity) -> Envelope {
    Envelope::current(
        kind,
        Utc::now(),
        Actor::new(agent, RoleId::parse(role).unwrap()),
    )
    .with_activity(activity)
}

/// A subject `demo-subject` at `status` owning `world.demo.01`, and the changes it adopted.
fn seed_subject(repo: &Path, status: SubjectStatus, changes: &[&str]) {
    let envelope = Envelope::current(
        RecordKind::Subject,
        Utc::now(),
        Actor::new("canon", RoleId::parse("implementer").unwrap()),
    );
    let subject = Subject::new(
        envelope,
        SubjectId::parse("demo-subject").unwrap(),
        "Demo",
        "s",
        "dev",
        status,
        RoleId::parse("implementer").unwrap(),
    )
    .with_change_ids(
        changes
            .iter()
            .map(|c| ChangeId::parse(*c).unwrap())
            .collect(),
    );
    ledger(repo).write(&subject).unwrap();
    support::declare_scenario(repo, "demo", SCENARIO, Some("demo-subject"));
    ok(repo, &["inventory", "sync", "--json"]);
}

fn evidence(verdict: EvidenceVerdict) -> EvidenceRecord {
    EvidenceRecord::new(
        by(
            RecordKind::Evidence,
            "impl-agent",
            "implementer",
            RecordActivity::Verification,
        ),
        None,
        Some(ScenarioId::parse(SCENARIO).unwrap()),
        None,
        verdict,
    )
    .with_project_id(ProjectId::parse("demo").unwrap())
}

/// A `verifying` subject with evidence and no review: one process problem and nothing else.
fn unreviewed() -> TempDir {
    let dir = repo();
    seed_subject(dir.path(), SubjectStatus::Verifying, &[]);
    ledger(dir.path())
        .write(&evidence(EvidenceVerdict::Faithful))
        .unwrap();
    dir
}

/// An independent review of the scenario as it is now.
fn seed_review(repo: &Path) {
    let mut review = Review::new(
        by(
            RecordKind::Review,
            "reviewer-2",
            "reviewer",
            RecordActivity::ScenarioReview,
        ),
        ProjectId::parse("demo").unwrap(),
        ScenarioId::parse(SCENARIO).unwrap(),
        "reviewer-2",
        "pin-reviewer-2",
        ProvenanceRef::OriginalSpecRef("specs/demo.feature".into()),
    );
    let ctx = canon_gate::GateContext::load(
        canon_gate::GateCtx::from_repo(repo),
        &canon_policy::SchemaRegistry::load(),
        Utc::now(),
    )
    .unwrap();
    let scenario = canon_gate::spec_coverage::latest_scenarios(&ctx)
        .into_iter()
        .find(|s| s.scenario_id.as_str() == SCENARIO)
        .expect("the scenario is indexed");
    review.pins = Some(canon_gate::freshness::current_pins(&ctx, scenario));
    ledger(repo).write(&review).unwrap();
}

/// `canon gate check --json`: its exit and its document.
fn gate(repo: &Path) -> (Option<i32>, Value) {
    let out = run(repo, &["gate", "check", "--json"]);
    (out.status.code(), json_of(&out))
}

/// The subjects of `data.<list>`.
fn subjects(body: &Value, list: &str) -> Vec<String> {
    body["data"][list]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v["subject"].as_str().unwrap().to_string())
        .collect()
}

fn advisory_kinds(body: &Value) -> Vec<&str> {
    body["data"]["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["kind"].as_str())
        .collect()
}

/// Every file of the ledger (staging included) and the archive, with its bytes.
fn store(repo: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![repo.join(".canon/ledger"), repo.join(".canon/archive")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(path.display().to_string(), std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

/// The stored records of `kind`.
fn records(repo: &Path, kind: &str) -> Vec<Value> {
    ["ledger", "archive"]
        .iter()
        .flat_map(|side| records::records_below(&repo.join(".canon").join(side)))
        .filter(|body| body["kind"] == kind)
        .collect()
}

/// The records of `kind` that carry the note.
fn marked(repo: &Path, kind: &str) -> Vec<Value> {
    records(repo, kind)
        .into_iter()
        .filter(|body| body.get("advisory").is_some())
        .collect()
}

fn move_to(repo: &Path, status: &str, extra: &[&str]) -> Output {
    let mut args = vec!["subjects", "move", "demo-subject", "--to", status, "--json"];
    args.extend_from_slice(extra);
    run(repo, &args)
}

fn write_policy(repo: &Path, extra: &str) {
    policy::put(repo, format!("{POLICY}{extra}"));
}

fn in_days(days: i64) -> String {
    (Utc::now() + Duration::days(days)).date_naive().to_string()
}

/// gate.advisory.01 (F1): a person's `canon policy approve` of a policy with the key switches the mode on; `canon status` and
/// `canon gate check` say until when and why.
#[test]
fn gate_advisory_01_an_approved_policy_switches_the_mode_on() {
    let dir = unreviewed();
    let r = dir.path();
    let until = in_days(30);
    write_policy(
        r,
        &format!("advisory: {{ until: {until}, reason: record only }}\n"),
    );
    ok(r, &["policy", "approve", "--approver", "Ana", "--json"]);
    let status = ok(r, &["status", "--json"]);
    assert_eq!(
        status["data"]["advisoryMode"],
        json!({"on": true, "until": until, "reason": "record only"})
    );
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(0), "{body}");
    assert_eq!(
        body["data"]["advisoryMode"],
        json!({"until": until, "reason": "record only", "warned": 1})
    );
}

/// gate.advisory.02 (F1, failure path): without the key, and with it unapproved, changed since the approval or under an approval that does
/// not read, checks and writes answer as without the mode, and the gate check says why it is off.
#[test]
fn gate_advisory_02_without_a_standing_approval_everything_blocks() {
    let dir = unreviewed();
    let r = dir.path();
    let before = store(r);
    let refused = move_to(r, "shipped", &[]);
    assert_eq!(
        refusal(&refused),
        (Some(2), "SUBJECT_APPROVAL_REQUIRED".into()),
        "{}",
        text(&refused)
    );
    let error = json_of(&refused)["error"].clone();
    let (exit, without) = gate(r);
    assert_eq!(exit, Some(1), "{without}");
    assert_eq!(subjects(&without, "violations"), [SCENARIO], "{without}");
    for absent in ["warnings", "advisoryMode"] {
        assert!(without["data"].get(absent).is_none(), "{without}");
    }
    assert!(!advisory_kinds(&without).contains(&"advisory_off"));

    // Never approved: the very refusal. The rules nobody approved judge no earlier record, so the gate has nothing to warn of.
    write_unapproved(
        r,
        &format!("advisory: {{ until: {}, reason: why }}\n", in_days(5)),
    );
    assert_eq!(json_of(&move_to(r, "shipped", &[]))["error"], error);
    let (_, body) = gate(r);
    assert!(body["data"].get("warnings").is_none(), "{body}");
    assert!(advisory_kinds(&body).contains(&"advisory_off"), "{body}");

    let stands_off = |what: &str| {
        let (exit, body) = gate(r);
        assert_eq!(exit, Some(1), "{what}: {body}");
        assert!(
            subjects(&body, "violations").contains(&SCENARIO.to_string()),
            "{what}: {body}"
        );
        assert!(body["data"].get("warnings").is_none(), "{what}: {body}");
        assert!(advisory_kinds(&body).contains(&"advisory_off"), "{what}");
        assert_eq!(
            move_to(r, "shipped", &[]).status.code(),
            Some(2),
            "{what}: the move is refused"
        );
    };
    // Edited after the approval.
    set_mode(r, 5, 0);
    let approved = std::fs::read_to_string(r.join(".canon/policy.yaml")).unwrap();
    std::fs::write(
        r.join(".canon/policy.yaml"),
        format!("{approved}# edited\n"),
    )
    .unwrap();
    stands_off("changed");
    // An approval that does not read.
    set_mode(r, 5, 0);
    std::fs::write(r.join(".canon/policy.approval.json"), "{").unwrap();
    stands_off("unreadable approval");
    assert_eq!(store(r), before, "nothing was written");
}

/// gate.advisory.03 (F5, failure path): the day after `until` the mode is off by itself.
#[test]
fn gate_advisory_03_past_its_date_the_mode_is_off() {
    let dir = unreviewed();
    let r = dir.path();
    set_mode(r, -1, -10);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(subjects(&body, "violations"), [SCENARIO], "{body}");
    assert!(advisory_kinds(&body).contains(&"advisory_off"), "{body}");
    assert_eq!(
        refusal(&move_to(r, "shipped", &[])),
        (Some(2), "SUBJECT_APPROVAL_REQUIRED".into())
    );
    assert_eq!(
        ok(r, &["status", "--json"])["data"]["advisoryMode"]["on"],
        false
    );
}

/// gate.advisory.04 (F1, failure path): a malformed section fails the gate check and cannot be approved: the schema refuses a missing
/// or unknown key (`POLICY_INVALID`), the section's own rules a blank reason or a text that is no date (`CONFIG_INVALID`).
#[test]
fn gate_advisory_04_a_malformed_section_fails_the_check_and_is_not_approved() {
    let dir = unreviewed();
    let r = dir.path();
    for (section, code) in [
        ("advisory:\n".to_string(), "CONFIG_INVALID"),
        (
            format!("advisory: {{ until: {} }}\n", in_days(5)),
            "POLICY_INVALID",
        ),
        (
            format!("advisory: {{ until: {}, reason: \" \" }}\n", in_days(5)),
            "CONFIG_INVALID",
        ),
        (
            "advisory: { until: soon, reason: why }\n".to_string(),
            "CONFIG_INVALID",
        ),
        (
            format!(
                "advisory: {{ until: {}, reason: why, level: low }}\n",
                in_days(5)
            ),
            "POLICY_INVALID",
        ),
        // A key written twice elsewhere: the section reads well, the file does not.
        (
            format!(
                "advisory: {{ until: {}, reason: why }}\nrisk_routing:\n  low: false\n  low: false\n",
                in_days(5)
            ),
            "CONFIG_INVALID",
        ),
    ] {
        write_unapproved(r, &section);
        let (exit, body) = gate(r);
        assert_eq!(exit, Some(1), "{section}: {body}");
        assert!(
            subjects(&body, "violations").contains(&"advisory".to_string()),
            "{section}: {body}"
        );
        let out = run(r, &["policy", "approve", "--approver", "Ana", "--json"]);
        assert_eq!(
            refusal(&out),
            (Some(2), code.to_string()),
            "{section}: {}",
            text(&out)
        );
        assert!(!r.join(".canon/policy.approval.json").exists(), "{section}");
    }
}

/// gate.advisory.05 (F1, failure path): a date more than 30 days after the approval cannot be approved, and an approval file that says
/// otherwise leaves the mode off.
#[test]
fn gate_advisory_05_a_date_past_thirty_days_is_not_approved_and_has_no_effect() {
    let dir = unreviewed();
    let r = dir.path();
    write_policy(
        r,
        &format!("advisory: {{ until: {}, reason: why }}\n", in_days(32)),
    );
    let out = run(r, &["policy", "approve", "--approver", "Ana", "--json"]);
    assert_eq!(refusal(&out), (Some(2), "CONFIG_INVALID".into()));
    set_mode(r, 31, 0);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(subjects(&body, "violations"), [SCENARIO], "{body}");
    // Approved earlier, the same distance from today is too far as well.
    set_mode(r, 25, -6);
    assert_eq!(gate(r).0, Some(1));
    set_mode(r, 24, -6);
    assert_eq!(gate(r).0, Some(0));
}

/// gate.advisory.09 (F2): a missing review is a warning and a corrupt record still fails, each counted apart; repaired,
/// the check passes with the warning.
#[test]
fn gate_advisory_09_a_corrupt_record_fails_beside_a_warning() {
    let dir = unreviewed();
    let r = dir.path();
    let finding = Finding::new(
        by(
            RecordKind::Finding,
            "reviewer-2",
            "reviewer",
            RecordActivity::FindingRaised,
        ),
        ChangeId::parse("c-demo").unwrap(),
        1,
        1,
        FindingSeverity::Note,
        "reviewer-2",
        "a note",
    );
    let written = ledger(r).write(&finding).unwrap();
    let path = r.join(".canon/ledger").join(written.location);
    let sound = std::fs::read_to_string(&path).unwrap();
    set_mode(r, 10, 0);
    std::fs::write(&path, sound.replace("a note", "another note")).unwrap();
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(body["data"]["clean"], false);
    assert_eq!(subjects(&body, "violations").len(), 1, "{body}");
    assert_eq!(subjects(&body, "warnings"), [SCENARIO], "{body}");
    assert_eq!(body["data"]["advisoryMode"]["warned"], 1);

    std::fs::write(&path, sound).unwrap();
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(0), "{body}");
    assert_eq!(body["data"]["clean"], true);
    assert_eq!(subjects(&body, "violations"), [""; 0], "{body}");
    let warning = &body["data"]["warnings"][0];
    assert_eq!(warning["subject"], SCENARIO);
    for member in ["class", "message", "line"] {
        assert!(warning[member].is_string(), "{member}: {warning}");
    }
}

/// gate.advisory.10 (F2, failure path): a check that examined nothing does not pass under the mode.
#[test]
fn gate_advisory_10_a_check_that_examined_nothing_still_does_not_pass() {
    let dir = repo();
    set_mode(dir.path(), 10, 0);
    let out = run(dir.path(), &["gate", "check", "--json"]);
    assert_eq!(refusal(&out), (Some(1), "UNVERIFIABLE".into()));
}

/// [`briefed_at`] a subject in `building`.
fn briefed() -> TempDir {
    briefed_at(SubjectStatus::Building)
}

/// A subject at `status` whose change `c-demo` has a draft brief and one open task.
fn briefed_at(status: SubjectStatus) -> TempDir {
    let dir = repo();
    let r = dir.path();
    seed_subject(r, status, &["c-demo"]);
    let change = r.join(".canon/changes/c-demo");
    std::fs::create_dir_all(&change).unwrap();
    std::fs::write(
        change.join("brief.md"),
        "## Why\n\nSeeded brief.\n\nStatus: draft, awaiting the human.\n",
    )
    .unwrap();
    std::fs::write(
        change.join("tasks.md"),
        "## 1. Build\n\n- [ ] 1.1 Build the demo\n",
    )
    .unwrap();
    dir
}

fn attest(repo: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "evidence",
        "add",
        "--project",
        "demo",
        "--scenario",
        SCENARIO,
        "--class",
        "test-run",
        "--ref",
        "cargo test",
        "--role",
        "implementer",
        "--actor",
        "impl-agent",
        "--promote",
        "--json",
    ];
    args.extend_from_slice(extra);
    run(repo, &args)
}

/// gate.advisory.11 (F3): evidence for an unapproved brief is written, warns the refusal's code and carries the note; a repeat is
/// the same record.
#[test]
fn gate_advisory_11_evidence_for_an_unapproved_brief_is_written_and_says_so() {
    let dir = briefed();
    let r = dir.path();
    let before = store(r);
    assert_eq!(
        refusal(&attest(r, &[])),
        (Some(2), "BRIEF_APPROVAL_REQUIRED".into())
    );
    assert_eq!(store(r), before);

    set_mode(r, 10, 0);
    let out = attest(r, &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(warned(&json_of(&out)), ["BRIEF_APPROVAL_REQUIRED"]);
    let written = records(r, "evidence");
    assert_eq!(written.len(), 1);
    let policy = std::fs::read(r.join(".canon/policy.yaml")).unwrap();
    assert_eq!(
        written[0]["advisory"],
        json!({
            "until": in_days(10),
            "policy": canon_cli::policy_approval::policy_digest(&policy),
            "passed": [{"code": "BRIEF_APPROVAL_REQUIRED", "subject": "demo-subject"}]
        })
    );
    let after = store(r);
    let again = attest(r, &[]);
    assert_eq!(
        json_of(&again)["data"]["unchanged"],
        true,
        "{}",
        text(&again)
    );
    assert_eq!(store(r), after);
}

/// gate.advisory.12 (F3): a batch records the scenario an unanswered brief would skip; only that record carries the note.
#[test]
fn gate_advisory_12_a_batch_marks_only_the_record_that_was_let_through() {
    let dir = briefed();
    let r = dir.path();
    support::declare_scenario(r, "demo", "world.free.01", None);
    ok(r, &["inventory", "sync", "--json"]);
    std::fs::write(
        r.join("report.xml"),
        r#"<testsuite><testcase classname="w" name="world.demo.01 works"/><testcase classname="w" name="world.free.01 works"/></testsuite>"#,
    )
    .unwrap();
    set_mode(r, 10, 0);
    let body = ok(
        r,
        &[
            "evidence",
            "add-all",
            "--project",
            "demo",
            "--report",
            "junit:report.xml",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--promote",
            "--json",
        ],
    );
    assert_eq!(body["data"]["briefSkipped"], json!([]), "{body}");
    assert!(warned(&body).contains(&"BRIEF_APPROVAL_REQUIRED"), "{body}");
    assert_eq!(records(r, "evidence").len(), 2);
    let marked = marked(r, "evidence");
    assert_eq!(marked.len(), 1, "{marked:?}");
    assert_eq!(marked[0]["scenario_id"], SCENARIO);
}

/// gate.advisory.15 (F3): the last failure scenario of a surface is retired, warns and carries the note.
#[test]
fn gate_advisory_15_the_last_failure_scenario_is_retired_under_the_mode() {
    let dir = repo();
    let r = dir.path();
    for (id, case) in [("world.shop.01", "happy"), ("world.shop.02", "failure")] {
        support::declare_scenario_tagged(r, "demo", id, &[format!("@case:{case}")]);
    }
    ok(r, &["inventory", "sync", "--json"]);
    let retire = |r: &Path| {
        run(
            r,
            &[
                "scenarios",
                "retire",
                "world.shop.02",
                "--reason",
                "gone",
                "--approver",
                "Ana",
                "--json",
            ],
        )
    };
    assert_eq!(refusal(&retire(r)), (Some(2), "SCENARIO_CONFLICT".into()));
    set_mode(r, 10, 0);
    let out = retire(r);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(warned(&json_of(&out)), ["SCENARIO_CONFLICT"]);
    let stored = marked(r, "scenario_state");
    assert_eq!(
        stored[0]["advisory"]["passed"],
        json!([{"code": "SCENARIO_CONFLICT", "reason": "MISSING_REQUIRED_CASE", "subject": "world.shop.02"}])
    );
}

/// gate.advisory.16 (F3): a task with no evidence is checked, and its line says the mode let it through.
#[test]
fn gate_advisory_16_a_task_checked_without_evidence_says_so_on_its_line() {
    let dir = briefed();
    let r = dir.path();
    let tasks = r.join(".canon/changes/c-demo/tasks.md");
    let done = |r: &Path| run(r, &["tasks", "done", "1.1", "--parent", "c-demo", "--json"]);
    let before = std::fs::read_to_string(&tasks).unwrap();
    assert_eq!(refusal(&done(r)).1, "TASK_EVIDENCE_REQUIRED");
    assert_eq!(std::fs::read_to_string(&tasks).unwrap(), before);
    set_mode(r, 10, 0);
    let out = done(r);
    assert!(out.status.success(), "{}", text(&out));
    assert!(warned(&json_of(&out)).contains(&"TASK_EVIDENCE_REQUIRED"));
    let line = std::fs::read_to_string(&tasks)
        .unwrap()
        .lines()
        .find(|l| l.contains("1.1"))
        .unwrap()
        .to_string();
    assert!(line.starts_with("- [x]"), "{line}");
    assert!(
        line.contains(&format!("advisory mode until {}", in_days(10))),
        "{line}"
    );
}

/// gate.advisory.17 (F3, failure path): what `--override-reason` waives is an override, not a second time the mode's.
#[test]
fn gate_advisory_17_an_override_is_recorded_as_an_override_only() {
    let dir = briefed();
    let r = dir.path();
    set_mode(r, 10, 0);
    let out = attest(r, &["--override-reason", "the human said go"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!warned(&json_of(&out)).contains(&"BRIEF_APPROVAL_REQUIRED"));
    let written = records(r, "evidence");
    assert_eq!(written[0]["brief_override"]["reason"], "the human said go");
    assert!(written[0].get("advisory").is_none(), "{}", written[0]);

    let dir = unreviewed();
    let r = dir.path();
    set_mode(r, 10, 0);
    let out = move_to(
        r,
        "shipped",
        &["--override-reason", "reviewer out", "--actor", "lead"],
    );
    assert!(out.status.success(), "{}", text(&out));
    let shipped = shipped(r);
    assert_eq!(shipped["status_override"]["reason"], "reviewer out");
    assert!(shipped.get("advisory").is_none(), "{shipped}");
}

/// The stored `shipped` version of the subject.
fn shipped(repo: &Path) -> Value {
    records(repo, "subject")
        .into_iter()
        .find(|s| s["status"] == "shipped")
        .expect("a shipped version")
}

/// gate.advisory.18 (F4): a subject with a missing review moves to `shipped`; the move warns and its record names what was let through.
#[test]
fn gate_advisory_18_a_subject_with_a_missing_review_ships_and_says_so() {
    let dir = unreviewed();
    let r = dir.path();
    set_mode(r, 10, 0);
    let out = move_to(r, "shipped", &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(warned(&json_of(&out)).contains(&"SUBJECT_APPROVAL_REQUIRED"));
    let shipped = shipped(r);
    assert_eq!(
        shipped["advisory"]["passed"][0]["subject"], SCENARIO,
        "{shipped}"
    );
    assert_eq!(
        shipped["advisory"]["passed"][0]["code"],
        "SUBJECT_APPROVAL_REQUIRED"
    );
}

/// gate.advisory.18 (F4): a shipped subject whose brief is not approved is reopened, and its record says so.
#[test]
fn gate_advisory_18_a_reopen_without_an_approved_brief_is_made_and_says_so() {
    let dir = briefed_at(SubjectStatus::Shipped);
    let r = dir.path();
    let extra = ["--reason", "follow-up", "--actor", "impl-agent"];
    let before = store(r);
    assert_eq!(
        refusal(&move_to(r, "verifying", &extra)),
        (Some(2), "SUBJECT_APPROVAL_REQUIRED".into())
    );
    assert_eq!(store(r), before);
    set_mode(r, 10, 0);
    let out = move_to(r, "verifying", &extra);
    assert!(out.status.success(), "{}", text(&out));
    assert!(warned(&json_of(&out)).contains(&"SUBJECT_APPROVAL_REQUIRED"));
    let marked = marked(r, "subject");
    assert_eq!(marked.len(), 1, "{marked:?}");
    assert_eq!(marked[0]["status"], "verifying");
}

/// gate.advisory.19 (F4, failure path): a refuted audit beside the missing review, a move the status chain does not allow and a changed
/// policy refuse the move, and nothing is written.
#[test]
fn gate_advisory_19_one_reason_of_another_kind_refuses_the_move() {
    let dir = unreviewed();
    let r = dir.path();
    let audit = evidence(EvidenceVerdict::Divergent).with_audit(EvidenceAudit {
        evaluator_id: "auditor".into(),
        evaluator_version: "1".into(),
        evaluator_digest: "a".repeat(64),
        result: AuditResult::Refuted,
    });
    ledger(r).write(&audit).unwrap();
    set_mode(r, 10, 0);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(1), "{body}");
    assert!(
        body["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "false-success")
    );
    assert!(!subjects(&body, "warnings").is_empty(), "{body}");
    let before = store(r);
    let out = move_to(r, "shipped", &[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(store(r), before);

    let dir = repo();
    let r = dir.path();
    seed_subject(r, SubjectStatus::Proposed, &[]);
    set_mode(r, 10, 0);
    let before = store(r);
    assert_eq!(move_to(r, "shipped", &[]).status.code(), Some(2));
    assert_eq!(store(r), before);

    let dir = unreviewed();
    let r = dir.path();
    set_mode(r, 10, 0);
    let policy = std::fs::read_to_string(r.join(".canon/policy.yaml")).unwrap();
    std::fs::write(r.join(".canon/policy.yaml"), format!("{policy}# edited\n")).unwrap();
    let before = store(r);
    assert_eq!(
        refusal(&move_to(r, "shipped", &[])),
        (Some(2), "POLICY_APPROVAL_STALE".into())
    );
    assert_eq!(store(r), before);
}

/// gate.advisory.20 (F5, failure path): after the end the check fails on a subject shipped under the mode until the missing review exists; no
/// record is rewritten, and the marked record is still counted.
#[test]
fn gate_advisory_20_after_the_end_a_subject_shipped_under_the_mode_is_asked_again() {
    let dir = unreviewed();
    let r = dir.path();
    set_mode(r, 10, 0);
    assert!(move_to(r, "shipped", &[]).status.success());
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(0), "{body}");
    assert!(
        subjects(&body, "warnings").contains(&SCENARIO.to_string()),
        "{body}"
    );
    let shipped = store(r);

    set_mode(r, -1, -10);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(1), "{body}");
    assert!(
        subjects(&body, "violations").contains(&SCENARIO.to_string()),
        "{body}"
    );
    assert_eq!(store(r), shipped, "no record file changed");

    seed_review(r);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(0), "{body}");
    assert!(advisory_kinds(&body).contains(&"advisory_records"));
}

/// gate.advisory.21 (F5, failure path): what only the ship guard asks for, a subject with no scenario, is asked for again too.
#[test]
fn gate_advisory_21_what_only_the_ship_guard_asks_is_asked_after_the_end() {
    let dir = repo();
    let r = dir.path();
    let envelope = Envelope::current(
        RecordKind::Subject,
        Utc::now(),
        Actor::new("canon", RoleId::parse("implementer").unwrap()),
    );
    let subject = Subject::new(
        envelope,
        SubjectId::parse("demo-subject").unwrap(),
        "Demo",
        "s",
        "dev",
        SubjectStatus::Verifying,
        RoleId::parse("implementer").unwrap(),
    );
    ledger(r).write(&subject).unwrap();
    set_mode(r, 10, 0);
    assert!(move_to(r, "shipped", &[]).status.success());
    set_mode(r, -1, -10);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(subjects(&body, "violations"), ["demo-subject"], "{body}");
}

/// gate.advisory.23: an older canon reads a marked record as a normal one: the generation is the one it knows, and a member of
/// the envelope it does not know is accepted, as the digest covers whatever the record holds.
#[test]
fn gate_advisory_23_a_marked_record_keeps_its_generation_and_unknown_members_are_read() {
    let dir = briefed();
    let r = dir.path();
    set_mode(r, 10, 0);
    assert!(attest(r, &[]).status.success());
    let mut record = marked(r, "evidence").pop().expect("a marked record");
    assert_eq!(record["schema"], RecordKind::Evidence.schema_version());
    // The note under a name no canon knows is what the note is to an older canon.
    let object = record.as_object_mut().unwrap();
    let note = object.remove("advisory").unwrap();
    object.insert("a_later_member".into(), note);
    canon_store::seal_record(RecordKind::Evidence, &mut record).unwrap();
    canon_store::validate_record(RecordKind::Evidence, &RawRecord(record.clone())).unwrap();
    serde_json::from_value::<EvidenceRecord>(record).unwrap();
}

/// gate.advisory.24 (F5): from seven days before the end the gate check and the status say what blocks from the day after it.
#[test]
fn gate_advisory_24_the_last_days_list_what_blocks_after_the_end() {
    let dir = unreviewed();
    let r = dir.path();
    set_mode(r, 9, 0);
    assert!(gate(r).1["data"]["advisoryMode"].get("ending").is_none());
    let mode = |r: &Path| ok(r, &["status", "--json"])["data"]["advisoryMode"].clone();
    assert!(mode(r).get("ending").is_none());

    set_mode(r, 5, 0);
    let (exit, body) = gate(r);
    assert_eq!(exit, Some(0), "{body}");
    let ending = &body["data"]["advisoryMode"]["ending"];
    assert_eq!(ending["from"], in_days(6), "{body}");
    assert_eq!(ending["count"], 1);
    assert_eq!(ending["items"][0], body["data"]["warnings"][0]["line"]);
    assert_eq!(&mode(r)["ending"], ending);
    for command in [&["gate", "check"][..], &["status"]] {
        let said = text(&run(r, command));
        assert!(
            said.contains(SCENARIO) && said.contains(&in_days(6)),
            "{said}"
        );
    }

    seed_review(r);
    assert_eq!(mode(r)["ending"]["count"], 0);
}

/// The policy with `extra`, which nobody approved.
fn write_unapproved(repo: &Path, extra: &str) {
    write_policy(repo, extra);
    std::fs::remove_file(repo.join(".canon/policy.approval.json")).unwrap();
}

/// A server words a finding only after `canon gate check` has compared the ship guard's with its own: a subject shipped under
/// the mode has the same violations listed there as in its folder, none of them twice.
#[test]
fn a_server_lists_a_shipped_subject_s_violation_once() {
    let dir = unreviewed();
    let r = dir.path();
    write_policy(r, "    proof-level: error\n");
    set_mode(r, 10, 0);
    let out = move_to(r, "shipped", &[]);
    assert!(out.status.success(), "{}", text(&out));

    // Mistyped after the ship, so that both the check and the ship guard find it, in a sentence a server words anew. The
    // mode would not have let the move pass it.
    let feature = r.join("specs-demo/kind=feature/area=world/demo.feature");
    let written = std::fs::read_to_string(&feature).unwrap();
    let tag = "  @world.demo.01\n";
    std::fs::write(
        &feature,
        written.replace(tag, &format!("  @proof:lvie\n{tag}")),
    )
    .unwrap();
    ok(r, &["inventory", "sync", "--json"]);
    set_mode(r, -1, -10);

    let here = gate(r).1;
    let served = hermetic::canon()
        .args(["gate", "check", "--json"])
        .env("CANON_SERVED", "1")
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    let there = json_of(&served);
    assert!(
        there
            .to_string()
            .contains("fix the tag in its feature text"),
        "{there}"
    );
    assert_eq!(
        subjects(&there, "violations"),
        subjects(&here, "violations"),
        "{there}"
    );
}
