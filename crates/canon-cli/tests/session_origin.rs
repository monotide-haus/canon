//! `canon-0-69-session-origin`: a record says whether a harness gave its session id or the caller only declared it.
//! Each test is named after its scenario id (`workflow_verify_06_…` proves `workflow.verify.06`).

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::process::Output;

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, SessionId, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

/// One step a reviewer verifies, independent of whoever recorded it done.
const CHECKED: &str = "schema: workflow/1
id: checked
version: 1.0.0
title: Checked
steps:
  - {id: draft, title: Draft, evidence: {required: false, kind: command}, verify: {role: reviewer}, next: []}
";

/// No harness variable: every session below is what the caller says.
const BARE: &[(&str, &str)] = &[];

struct Repo {
    dir: TempDir,
    home: TempDir,
}

impl Repo {
    fn new() -> Repo {
        let home = TempDir::new().unwrap();
        let dir = harness::fixture(home.path());
        let workflow = dir.path().join("workflows/checked/1.0.0.yaml");
        std::fs::create_dir_all(workflow.parent().unwrap()).unwrap();
        std::fs::write(workflow, CHECKED).unwrap();
        harness::ok(dir.path(), home.path(), &["workflows", "lock"]);
        Repo { dir, home }
    }

    fn run(&self, envs: &[(&str, &str)], args: &[&str]) -> Output {
        harness::canon_in(
            self.dir.path(),
            self.home.path(),
            &harness::strs(args),
            envs,
        )
    }

    fn ok(&self, envs: &[(&str, &str)], args: &[&str]) -> Output {
        let out = self.run(envs, args);
        assert!(
            out.status.success(),
            "canon {args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    /// `workflows done` of the checked step; the event's actor as written.
    fn done(&self, envs: &[(&str, &str)], who: &[&str]) -> Value {
        let mut args = vec![
            "workflows",
            "done",
            "add-login",
            "--workflow",
            "checked@1.0.0",
            "--step",
            "draft",
            "--json",
        ];
        args.extend_from_slice(who);
        harness::document(&self.ok(envs, &args))["data"]["event"]["actor"].clone()
    }

    /// A passing `workflows verify` of the checked step; the event's actor as written.
    fn verify(&self, envs: &[(&str, &str)], who: &[&str]) -> Value {
        let mut args = vec![
            "workflows",
            "verify",
            "add-login",
            "--workflow",
            "checked@1.0.0",
            "--step",
            "draft",
            "--result",
            "pass",
            "--workflow-role",
            "reviewer",
            "--json",
        ];
        args.extend_from_slice(who);
        harness::document(&self.ok(envs, &args))["data"]["event"]["actor"].clone()
    }

    /// The line `workflows status` prints for the checked step.
    fn status_line(&self) -> String {
        let out = self.ok(BARE, &["workflows", "status", "add-login"]);
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines()
            .find(|line| line.trim_start().starts_with("draft "))
            .unwrap_or_else(|| panic!("no line for `draft`: {text}"))
            .to_string()
    }

    /// `session_origin` of each record of `kind` in the session `session`.
    fn origins(&self, kind: &str, session: &str) -> Vec<Value> {
        let ledger = self.dir.path().join(".canon/ledger");
        records::records_below(&ledger)
            .into_iter()
            .filter(|record| record["kind"] == kind && record["actor"]["session_id"] == session)
            .map(|record| record["actor"]["session_origin"].clone())
            .collect()
    }
}

#[test]
fn workflow_verify_06_names_the_caller_declares_pass_and_read_as_declared() {
    let repo = Repo::new();
    let done = repo.done(BARE, &["--actor", "w1", "--session", "s-w"]);
    // the reproduction of #379: the same shell, two new names
    let verify = repo.verify(BARE, &["--actor", "fake", "--session", "s-fake"]);
    assert_eq!(done["session_origin"], "declared", "{done}");
    assert_eq!(verify["session_origin"], "declared", "{verify}");
    let line = repo.status_line();
    assert!(
        line.contains("done") && line.contains("session declared, verified declared"),
        "{line}"
    );
}

#[test]
fn workflow_verify_07_a_session_the_harness_names_reads_as_harness() {
    let repo = Repo::new();
    let done = repo.done(&[("PI_SESSION_ID", "s-w")], &["--actor", "w1"]);
    // the harness's id, given again by the caller, is still the harness's
    let verify = repo.verify(
        &[("PI_SESSION_ID", "s-r")],
        &["--actor", "r1", "--session", "s-r"],
    );
    assert_eq!(
        (&done["session_origin"], &verify["session_origin"]),
        (&Value::from("harness"), &Value::from("harness")),
    );
    let line = repo.status_line();
    assert!(line.contains("session harness, verified harness"), "{line}");
}

#[test]
fn workflow_verify_08_a_record_written_before_reads_as_unknown_and_is_verified_as_before() {
    let repo = Repo::new();
    // a `done` as 0.68 wrote it: a session and nothing on how it was known
    let mut done = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new_unattributed("w1").with_session(SessionId::parse("s-w").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("add-login").unwrap(),
        100,
        WorkflowEventKind::Done,
    );
    done.workflow = Some("checked@1.0.0".to_string());
    done.step = Some("draft".to_string());
    let mut value = serde_json::to_value(&done).unwrap();
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut value).unwrap();
    let sealed: WorkflowEvent = serde_json::from_value(value).unwrap();
    GitTier::new(repo.dir.path().join(".canon/ledger"))
        .write(&sealed)
        .unwrap();
    assert!(repo.status_line().contains("session unknown"));
    let verify = repo.verify(BARE, &["--actor", "r1", "--session", "s-r"]);
    assert_eq!(verify["session_origin"], "declared", "{verify}");
    let line = repo.status_line();
    assert!(
        line.contains("done") && line.contains("session unknown, verified declared"),
        "{line}"
    );
    let status = harness::document(&repo.ok(BARE, &["workflows", "status", "add-login", "--json"]));
    let old = status["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["actor"]["agent_id"] == "w1")
        .expect("the old event is read");
    assert_eq!(old["actor"].get("session_origin"), None, "{old}");
}

/// `reviews scenario` of the fixture's scenario by `rev` in `session`.
const REVIEW: &[&str] = &[
    "reviews",
    "scenario",
    "auth.login.01",
    "--actor",
    "rev",
    "--role",
    "reviewer",
    "--original-spec-ref",
    "docs/prd.md",
    "--json",
];

#[test]
fn review_add_107_reviews_and_evidence_say_how_their_session_was_known() {
    let repo = Repo::new();
    // the fixture's `evidence add --session s1`, with no harness variable
    assert_eq!(repo.origins("evidence", "s1"), [Value::from("declared")]);
    std::fs::write(
        repo.dir.path().join("junit.xml"),
        r#"<testsuite><testcase classname="t" name="auth.login.01: signs in"/></testsuite>"#,
    )
    .unwrap();
    repo.ok(
        &[("PI_SESSION_ID", "s-run")],
        &[
            "evidence",
            "add-all",
            "--project",
            "root",
            "--report",
            "junit:junit.xml",
            "--class",
            "test-run",
            "--ref",
            "npm test again",
            "--role",
            "implementer",
            "--actor",
            "impl",
        ],
    );
    assert_eq!(repo.origins("evidence", "s-run"), [Value::from("harness")]);
    repo.ok(&[("CLAUDE_SESSION_ID", "s-rev")], REVIEW);
    assert_eq!(repo.origins("review", "s-rev"), [Value::from("harness")]);
    let brief = repo.dir.path().join(".canon/changes/add-login/brief.md");
    std::fs::write(&brief, harness::clean_brief()).unwrap();
    repo.ok(
        BARE,
        &[
            "briefs",
            "attribute",
            "add-login",
            "--actor",
            "planner",
            "--session",
            "s-author",
        ],
    );
    let reader = &[("CANON_SESSION", "s-plan")];
    repo.ok(reader, &["briefs", "get", "add-login", "--body"]);
    repo.ok(
        reader,
        &[
            "reviews",
            "brief",
            "add-login",
            "--actor",
            "planner-2",
            "--round",
            "1",
            "--verdict",
            "approve",
        ],
    );
    assert_eq!(repo.origins("review", "s-plan"), [Value::from("declared")]);
    // and a reader of the change sees it on the records
    let change = harness::document(&repo.ok(BARE, &["changes", "get", "add-login", "--json"]));
    let origins: Vec<&Value> = change["data"]["reviews"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["record"]["actor"]["session_origin"])
        .collect();
    assert_eq!(origins, [&Value::from("declared")], "{change}");
}

#[test]
fn review_add_108_a_review_written_before_is_not_written_again() {
    let repo = Repo::new();
    let session = &["--session", "s-rev"];
    let review = [REVIEW, session].concat();
    repo.ok(BARE, &review);
    let dir = repo.dir.path().join(".canon/ledger/kind=review");
    let files = records::record_files(&dir);
    let [written] = files.as_slice() else {
        panic!("one review");
    };
    // as 0.68 wrote it: without the member, under its own digest
    let mut old = records::records_in(written).remove(0);
    old["actor"]
        .as_object_mut()
        .unwrap()
        .remove("session_origin")
        .expect("the member was written");
    old.as_object_mut().unwrap().remove("digest");
    canon_store::seal_record(RecordKind::Review, &mut old).unwrap();
    std::fs::write(written, serde_json::to_vec(&old).unwrap()).unwrap();
    let again = harness::document(&repo.ok(BARE, &review));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    assert_eq!(records::record_files(&dir).len(), 1);
}
