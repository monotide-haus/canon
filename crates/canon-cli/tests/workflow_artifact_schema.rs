//! Integration tests for `canon-0-62-artifact-schema`: `evidence.schema` on an `artifact` evidence, against the built
//! `canon` binary. Each test is named after its scenario id (`workflow_artifact_schema_05_…` proves
//! `workflow.artifact-schema.05`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, SessionId, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

/// Asks for `rubric.version` 1.4.0 or later.
const SCHEMA: &str = r##"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "type": "object",
  "required": ["rubric"],
  "properties": {
    "rubric": {
      "type": "object",
      "required": ["version"],
      "properties": {"version": {"$ref": "#/$defs/current"}}
    }
  },
  "$defs": {"current": {"type": "string", "pattern": "^(1\\.([4-9]|[1-9][0-9]+)|([2-9]|[1-9][0-9]+)\\.[0-9]+)\\.[0-9]+$"}}
}
"##;

const SCHEMA_PATH: &str = "schemas/receipt.schema.json";
const FILE: &str = "workflows/review/1.0.0.yaml";
const WF: &str = "review@1.0.0";
const NEW: &str = r#"{"rubric":{"version":"1.4.0"}}"#;
const OLD: &str = r#"{"rubric":{"version":"1.3.0"}}"#;

fn workflow(evidence: &str) -> String {
    format!(
        "schema: workflow/1\nid: review\nversion: 1.0.0\ntitle: Review\nsteps:\n  - id: receipt\n    title: Receipt\n    evidence: {evidence}\n    verify: {{role: checker, evidence: {{required: false, kind: artifact, schema: {SCHEMA_PATH}}}}}\n    next: []\n"
    )
}

fn with_schema() -> String {
    workflow(&format!(
        "{{required: true, kind: artifact, schema: {SCHEMA_PATH}}}"
    ))
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

fn run_as(repo: &Path, actor: &str, session: &str, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", actor)
        .env("CANON_SESSION", session)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn run(repo: &Path, args: &[&str]) -> Output {
    run_as(repo, "doer", "s-doer", args)
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn body(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    body(&out)
}

/// The exit, `error.code` and `error.reason` of a call.
fn refusal(o: &Output) -> (Option<i32>, String, String) {
    let body = body(o);
    let field = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (o.status.code(), field("code"), field("reason"))
}

fn message(o: &Output) -> String {
    body(o)["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn write(r: &Path, rel: &str, content: &str) {
    let path = r.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn lock_text(r: &Path) -> String {
    std::fs::read_to_string(r.join(".canon/workflows.lock")).unwrap_or_default()
}

/// A repository with `workflows.root`, `definition` and [`SCHEMA`], nothing locked.
fn defined(definition: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        git(r, args);
    }
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    let config = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    write(
        r,
        "canon.yaml",
        &format!("{}\nworkflows:\n  root: workflows\n", config.trim_end()),
    );
    write(r, FILE, definition);
    write(r, SCHEMA_PATH, SCHEMA);
    dir
}

/// [`defined`] locked, with the subject `s`, its change `a`, and everything committed.
fn repo_with(definition: &str) -> TempDir {
    let dir = defined(definition);
    let r = dir.path();
    ok(r, &["workflows", "lock"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "a",
            "--subject",
            "s",
            "--title",
            "A",
        ],
    );
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "fixture"]);
    dir
}

fn repo() -> TempDir {
    repo_with(&with_schema())
}

fn done(r: &Path, evidence: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "workflows",
        "done",
        "a",
        "--workflow",
        WF,
        "--step",
        "receipt",
        "--evidence",
        evidence,
    ];
    args.extend_from_slice(extra);
    run(r, &args)
}

fn verify(r: &Path, result: &str, evidence: &str) -> Output {
    run_as(
        r,
        "checker-1",
        "s-checker",
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            WF,
            "--step",
            "receipt",
            "--result",
            result,
            "--evidence",
            evidence,
            "--workflow-role",
            "checker",
        ],
    )
}

/// The `workflow_event` record files of the ledger.
fn events(r: &Path) -> usize {
    fn count(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |entries| {
            entries
                .flatten()
                .map(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        count(&path)
                    } else {
                        usize::from(
                            std::fs::read_to_string(&path)
                                .is_ok_and(|text| text.contains("\"workflow_event\"")),
                        )
                    }
                })
                .sum()
        })
    }
    count(&r.join(".canon/ledger"))
}

/// The violations of `canon gate check` about change `a`: `(class, message)`.
fn gate(r: &Path) -> Vec<(String, String)> {
    let out = run(r, &["gate", "check"]);
    body(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter(|v| {
            v["subject"]
                .as_str()
                .is_some_and(|s| s.starts_with("workflow "))
        })
        .map(|v| {
            (
                v["class"].as_str().unwrap_or_default().to_string(),
                v["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// workflow.artifact-schema.01 (F1 step 1 and 3): a version that names a schema checks and locks; the lock holds a line
/// for the version and one for each schema it names, and `show --effective` prints the name.
#[test]
fn workflow_artifact_schema_01_a_version_locks_with_its_schema() {
    let dir = repo();
    let r = dir.path();
    let checked = ok(r, &["workflows", "check"]);
    assert_eq!(checked["data"]["problems"], json!([]), "{checked}");
    let lock = lock_text(r);
    for key in [
        "review@1.0.0 sha256:",
        "review@1.0.0#/steps/0/evidence/schema sha256:",
        "review@1.0.0#/steps/0/verify/evidence/schema sha256:",
    ] {
        assert!(lock.contains(key), "no `{key}` in {lock}");
    }
    let shown = ok(r, &["workflows", "get", WF, "--effective"]);
    assert_eq!(
        shown["data"]["steps"][0]["evidence"]["schema"], SCHEMA_PATH,
        "{shown}"
    );
}

/// workflow.artifact-schema.02 (F1 step 4): one byte of the schema changed after the lock is a changed version, in
/// `check`, in `done` and in the gate, and the message names the schema file; `lock` rewrites nothing.
#[test]
fn workflow_artifact_schema_02_an_edited_schema_is_a_changed_version() {
    let dir = repo();
    let r = dir.path();
    write(r, "receipt.json", NEW);
    write(r, SCHEMA_PATH, &format!("{SCHEMA} "));
    let before = lock_text(r);
    for args in [&["workflows", "check"][..], &["workflows", "lock"]] {
        let out = run(r, args);
        assert_eq!(
            refusal(&out),
            (
                Some(2),
                "WORKFLOW_LOCK_CONFLICT".into(),
                "WORKFLOW_CHANGED".into()
            ),
            "{}",
            text(&out)
        );
        assert!(message(&out).contains(SCHEMA_PATH), "{}", message(&out));
    }
    let out = done(r, "receipt.json", &[]);
    assert_eq!(refusal(&out).2, "WORKFLOW_CHANGED", "{}", text(&out));
    assert_eq!(events(r), 0);
    assert_eq!(lock_text(r), before);
    let found = gate(r);
    assert!(
        found
            .iter()
            .any(|(_, m)| m.contains("WORKFLOW_CHANGED") && m.contains(SCHEMA_PATH)),
        "{found:?}"
    );
}

/// workflow.artifact-schema.03 (F1 step 4): a schema removed after the lock is a changed version too.
#[test]
fn workflow_artifact_schema_03_a_removed_schema_is_a_changed_version() {
    let dir = repo();
    let r = dir.path();
    write(r, "receipt.json", NEW);
    std::fs::remove_file(r.join(SCHEMA_PATH)).unwrap();
    let out = done(r, "receipt.json", &[]);
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_LOCK_CONFLICT".into(),
            "WORKFLOW_CHANGED".into()
        ),
        "{}",
        text(&out)
    );
    assert!(message(&out).contains(SCHEMA_PATH), "{}", message(&out));
    let found = gate(r);
    assert!(
        found.iter().any(|(_, m)| m.contains("WORKFLOW_CHANGED")),
        "{found:?}"
    );
}

/// workflow.artifact-schema.04 (F1 step 2): each way a name or a schema is wrong is a problem at that field, and
/// `lock` writes no line.
#[test]
fn workflow_artifact_schema_04_a_wrong_schema_is_a_problem_and_locks_nothing() {
    let named = |path: &str| format!("{{required: true, kind: artifact, schema: \"{path}\"}}");
    // (the case, the evidence of the step, the bytes of schemas/bad.json when the case writes it)
    let cases: [(&str, String, Option<&str>); 11] = [
        (
            "kind is not artifact",
            format!("{{required: true, kind: path, schema: {SCHEMA_PATH}}}"),
            None,
        ),
        ("absolute", named("/etc/hostname"), None),
        ("leaves the repository", named("../outside.json"), None),
        ("no file", named("schemas/absent.json"), None),
        (
            "not JSON",
            named("schemas/bad.json"),
            Some("type: object\n"),
        ),
        (
            "not a schema",
            named("schemas/bad.json"),
            Some(r#"{"type": "objekt"}"#),
        ),
        (
            "another dialect",
            named("schemas/bad.json"),
            Some(r#"{"$schema": "http://json-schema.org/draft-07/schema#"}"#),
        ),
        (
            "another file",
            named("schemas/bad.json"),
            Some(r#"{"$ref": "receipt.schema.json"}"#),
        ),
        (
            "a URL",
            named("schemas/bad.json"),
            Some(r#"{"$ref": "https://example.com/s.json"}"#),
        ),
        (
            "a published meta-schema",
            named("schemas/bad.json"),
            Some(r#"{"$ref": "https://json-schema.org/draft/2020-12/schema"}"#),
        ),
        (
            "a dynamic reference outside",
            named("schemas/bad.json"),
            Some(r#"{"properties": {"default": {"$dynamicRef": "other.json#node"}}}"#),
        ),
    ];
    for (case, evidence, bytes) in cases {
        let definition = format!(
            "schema: workflow/1\nid: review\nversion: 1.0.0\ntitle: Review\nsteps:\n  - id: receipt\n    title: Receipt\n    evidence: {evidence}\n    next: []\n"
        );
        let dir = defined(&definition);
        let r = dir.path();
        if let Some(bytes) = bytes {
            write(r, "schemas/bad.json", bytes);
        }
        let out = run(r, &["workflows", "check"]);
        assert_eq!(
            refusal(&out).1,
            "WORKFLOW_CHECK_FAILED",
            "{case}: {}",
            text(&out)
        );
        let problems = body(&out)["data"]["problems"].clone();
        assert!(
            problems
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["file"] == FILE && p["pointer"] == "/steps/0/evidence/schema"),
            "{case}: {problems}"
        );
        let out = run(r, &["workflows", "lock"]);
        assert_eq!(
            refusal(&out).1,
            "WORKFLOW_CHECK_FAILED",
            "{case}: {}",
            text(&out)
        );
        assert!(!lock_text(r).contains("review@"), "{case}");
    }
}

/// workflow.artifact-schema.05 (F2): a receipt that matches is recorded; one that does not is refused, names the place,
/// and leaves no record, with `--dry-run` as without.
#[test]
fn workflow_artifact_schema_05_done_refuses_a_mismatch_at_its_pointer() {
    let dir = repo();
    let r = dir.path();
    write(r, "old.json", OLD);
    write(r, "new.json", NEW);
    for extra in [&["--dry-run"][..], &[]] {
        let out = done(r, "old.json", extra);
        assert_eq!(
            refusal(&out),
            (
                Some(2),
                "WORKFLOW_EVIDENCE_INVALID".into(),
                "WORKFLOW_EVIDENCE_SCHEMA".into()
            ),
            "{}",
            text(&out)
        );
        assert!(
            message(&out).contains("/rubric/version"),
            "{}",
            message(&out)
        );
        assert_eq!(events(r), 0);
    }
    let out = done(r, "new.json", &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(events(r), 1);
}

/// workflow.artifact-schema.06 (F2): a YAML receipt is held to the same schema, and `requiredKeys` holds beside it.
#[test]
fn workflow_artifact_schema_06_a_yaml_receipt_and_required_keys_both_hold() {
    let dir = repo_with(&workflow(&format!(
        "{{required: true, kind: artifact, schema: {SCHEMA_PATH}, requiredKeys: [reviewer]}}"
    )));
    let r = dir.path();
    write(r, "old.yaml", "reviewer: a\nrubric:\n  version: 1.3.0\n");
    write(r, "nobody.yaml", "rubric:\n  version: 1.4.0\n");
    write(r, "new.yaml", "reviewer: a\nrubric:\n  version: 1.4.0\n");
    for (receipt, named) in [("old.yaml", "/rubric/version"), ("nobody.yaml", "reviewer")] {
        let out = done(r, receipt, &[]);
        assert_eq!(
            refusal(&out).2,
            "WORKFLOW_EVIDENCE_SCHEMA",
            "{}",
            text(&out)
        );
        assert!(message(&out).contains(named), "{}", message(&out));
    }
    assert_eq!(events(r), 0);
    let out = done(r, "new.yaml", &[]);
    assert!(out.status.success(), "{}", text(&out));
}

/// workflow.artifact-schema.07 (F2): `verify` checks its artifact too, with a `fail` result as with a `pass`.
#[test]
fn workflow_artifact_schema_07_verify_refuses_a_mismatch_whatever_the_result() {
    let dir = repo();
    let r = dir.path();
    write(r, "old.json", OLD);
    write(r, "new.json", NEW);
    let out = done(r, "new.json", &[]);
    assert!(out.status.success(), "{}", text(&out));
    for result in ["pass", "fail"] {
        let out = verify(r, result, "old.json");
        assert_eq!(
            refusal(&out).2,
            "WORKFLOW_EVIDENCE_SCHEMA",
            "{}",
            text(&out)
        );
        assert!(
            message(&out).contains("/rubric/version"),
            "{}",
            message(&out)
        );
    }
    assert_eq!(events(r), 1);
    let out = verify(r, "pass", "new.json");
    assert!(out.status.success(), "{}", text(&out));
}

/// workflow.artifact-schema.08 (F2 step 2): an artifact that is neither JSON nor YAML is refused with the same reason.
#[test]
fn workflow_artifact_schema_08_an_unparsable_artifact_is_refused() {
    let dir = repo();
    let r = dir.path();
    write(r, "broken.json", "{\"rubric\": ");
    let out = done(r, "broken.json", &[]);
    assert_eq!(
        refusal(&out).2,
        "WORKFLOW_EVIDENCE_SCHEMA",
        "{}",
        text(&out)
    );
    assert_eq!(events(r), 0);
}

/// workflow.artifact-schema.09 (F3): a record written by hand, with the right digest of a mismatching receipt, is
/// `malformed-evidence` at the gate, naming the change, step and place.
#[test]
fn workflow_artifact_schema_09_the_gate_reports_a_recorded_mismatch() {
    let dir = repo();
    let r = dir.path();
    write(r, "old.json", OLD);
    let mut event = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new_unattributed("doer").with_session(SessionId::parse("s-doer").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("a").unwrap(),
        1,
        WorkflowEventKind::Done,
    );
    event.workflow = Some(WF.to_string());
    event.step = Some("receipt".to_string());
    event.evidence = Some("old.json".to_string());
    event.evidence_digest = Some(format!("sha256:{:x}", Sha256::digest(OLD.as_bytes())));
    let mut value = serde_json::to_value(&event).unwrap();
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut value).unwrap();
    let sealed: WorkflowEvent = serde_json::from_value(value).unwrap();
    GitTier::new(r.join(".canon/ledger"))
        .write(&sealed)
        .unwrap();
    let found = gate(r);
    assert!(
        found
            .iter()
            .any(|(class, m)| class == "malformed-evidence" && m.contains("/rubric/version")),
        "{found:?}"
    );
    assert!(!found.iter().any(|(class, _)| class == "stale-evidence"));
}

/// workflow.artifact-schema.10 (F3 step 2): a receipt that changed after recording and still matches stays
/// `stale-evidence`.
#[test]
fn workflow_artifact_schema_10_a_changed_matching_receipt_is_stale() {
    let dir = repo();
    let r = dir.path();
    write(r, "receipt.json", NEW);
    let out = done(r, "receipt.json", &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(gate(r), Vec::<(String, String)>::new());
    write(r, "receipt.json", r#"{"rubric":{"version":"1.5.0"}}"#);
    let found = gate(r);
    assert!(
        found.iter().any(|(class, _)| class == "stale-evidence")
            && !found.iter().any(|(class, _)| class == "malformed-evidence"),
        "{found:?}"
    );
}

/// workflow.artifact-schema.11 (F3): a repository whose workflows name no schema is judged as before: one lock line per
/// version, any artifact recorded, a clean gate.
#[test]
fn workflow_artifact_schema_11_no_schema_behaves_as_before() {
    let dir = repo_with(
        "schema: workflow/1\nid: review\nversion: 1.0.0\ntitle: Review\nsteps:\n  - id: receipt\n    title: Receipt\n    evidence: {required: true, kind: artifact}\n    next: []\n",
    );
    let r = dir.path();
    let lines = lock_text(r)
        .lines()
        .filter(|line| line.starts_with("review@"))
        .count();
    assert_eq!(lines, 1);
    let shown = ok(r, &["workflows", "get", WF, "--effective"]);
    assert!(
        shown["data"]["steps"][0]["evidence"]
            .get("schema")
            .is_none(),
        "{shown}"
    );
    write(r, "note.txt", "plain text\n");
    let out = done(r, "note.txt", &[]);
    assert!(out.status.success(), "{}", text(&out));
    // The whole gate, not the workflow violations alone.
    let out = run(r, &["gate", "check"]);
    assert_eq!(body(&out)["data"]["violations"], serde_json::json!([]));
}

/// server.front.28: a served run reads no file of git's own folder for a schema a workflow names, for the receipt of a
/// recorded event, or for the condition of a step that asks for it. In a folder each of them is read.
#[test]
fn server_front_28_no_path_of_a_record_or_a_workflow_leads_into_git_s_own_folder() {
    let served = |r: &Path, args: &[&str]| {
        let out = hermetic::canon()
            .args(args)
            .arg("--json")
            .env("CANON_ACTOR", "doer")
            .env("CANON_SESSION", "s-doer")
            .env("CANON_SERVED", "1")
            .current_dir(r)
            .output()
            .expect("spawn canon binary");
        body(&out)
    };
    let mut read = Vec::new();

    let named = defined(&workflow(
        "{required: true, kind: artifact, schema: .git/receipt.schema.json}",
    ));
    let r = named.path();
    write(r, ".git/receipt.schema.json", SCHEMA);
    ok(r, &["workflows", "lock"]);
    ok(r, &["workflows", "check"]);
    let checked = served(r, &["workflows", "check"]).to_string();
    if !checked.contains("`.git/receipt.schema.json` names no readable file") {
        read.push(format!("the schema a workflow names: {checked}"));
    }

    let recorded = repo_with(
        "schema: workflow/1\nid: review\nversion: 1.0.0\ntitle: Review\nsteps:\n  - id: receipt\n    title: Receipt\n    evidence: {required: true, kind: artifact, requiredKeys: [rubric.version]}\n    next: [later]\n  - id: later\n    title: Later\n    notNeededWhen: {step: receipt, key: rubric.version, equals: 1.4.0}\n    evidence: {required: false, kind: path}\n    next: []\n",
    );
    let r = recorded.path();
    write(r, ".git/receipt.json", NEW);
    let made = done(r, ".git/receipt.json", &[]);
    assert!(made.status.success(), "{}", text(&made));
    let later = |answer: &Value| {
        answer["data"]["workflows"][0]["steps"][1]["status"]
            .as_str()
            .unwrap_or_else(|| panic!("no status of the step in {answer}"))
            .to_string()
    };
    let status = ["workflows", "status", "a"];
    assert_eq!(later(&ok(r, &status)), "not-needed");
    let left_out = later(&served(r, &status));
    if left_out == "not-needed" {
        read.push("the receipt a condition asks for".to_string());
    }
    let refused = "artifact `.git/receipt.json` is missing or escapes the repository";
    let check = ["gate", "check"];
    assert!(!body(&run(r, &check)).to_string().contains(refused));
    let gate = served(r, &check).to_string();
    if !gate.contains(refused) {
        read.push(format!("the receipt of a recorded event: {gate}"));
    }
    assert!(read.is_empty(), "{read:#?}");
}
