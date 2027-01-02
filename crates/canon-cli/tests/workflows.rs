//! Workflows (0.58 `canon-0-58-workflow-step`): the `workflow/1` and `scale/1` formats, `canon workflows
//! check|lock|show|status|done|skip|judge|verify`, the `workflow_event` record and the `--workflow`/`--step` tags of the
//! record writers, against the built `canon` binary. The tests read machine fields only (codes, reasons, exits,
//! pointers, stored fields, bytes), never the wording of a message.
//!
//! Tests are named by scenario id (`workflow_define_02_…` proves `workflow.define.02`).

#[path = "support/advisory.rs"]
mod advisory;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(String, Vec<u8>)>;

const DELIVERY: &str = "schema: workflow/1
id: delivery
version: 1.0.0
title: Delivery
steps:
  - id: plan
    title: Plan
    evidence: {required: false, kind: path}
    next: [build]
  - id: build
    title: Build
    evidence: {required: true, kind: command}
    next: [check]
  - id: check
    title: Check
    skippable: true
    evidence: {required: false, kind: path}
    next: [plan, ship]
  - id: ship
    title: Ship
    evidence: {required: false, kind: path}
    next: []
";

const WF: &str = "delivery@1.0.0";

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

fn run(repo: &Path, args: &[&str]) -> Output {
    run_as(repo, "impl-1", "s-impl", args)
}

/// `canon <args> --json` as `actor` in `session` (CANON_ACTOR, CANON_SESSION).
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

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    json(&out)
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

/// The exit, `error.code` and `error.reason` of a refused call.
fn refusal(o: &Output) -> (Option<i32>, String, String) {
    let body = json(o);
    let field = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (o.status.code(), field("code"), field("reason"))
}

fn tree(dir: &Path) -> Files {
    fn walk(dir: &Path, out: &mut Files) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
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

/// What a refused write leaves alone: the ledger (staged records included), the changes and the lock.
fn state(r: &Path) -> (Files, Files, Vec<u8>) {
    (
        tree(&r.join(".canon/ledger")),
        tree(&r.join(".canon/changes")),
        std::fs::read(r.join(".canon/workflows.lock")).unwrap_or_default(),
    )
}

/// Every record body under `.canon/ledger` and `.canon/archive` (the superseded versions).
fn records(r: &Path) -> Vec<Value> {
    ["ledger", "archive"]
        .iter()
        .flat_map(|side| records::records_below(&r.join(".canon").join(side)))
        .filter(|body| body.get("kind").is_some())
        .collect()
}

fn of_kind(r: &Path, kind: &str) -> Vec<Value> {
    records(r)
        .into_iter()
        .filter(|b| b["kind"] == kind)
        .collect()
}

fn write(r: &Path, rel: &str, body: &str) {
    let path = r.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn append_config(r: &Path, extra: &str) {
    let path = r.join("canon.yaml");
    let current = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, format!("{}\n{extra}", current.trim_end())).unwrap();
}

fn brief(frontmatter: &str) -> String {
    format!(
        "{frontmatter}# Change\n\n\
## Intent\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
    )
}

/// A bare git work tree set up by `canon init`, with the subject `s`; no workflows configured.
fn bare() -> TempDir {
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
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    dir
}

/// [`bare`] with `workflows.root: workflows` (and `extra` lines of the section), `delivery@1.0.0` and `files` written
/// and locked, the change `a` with its brief, the scenario `cart.add.01` (no flow) indexed and a JUnit report of it in
/// `reports/junit.xml`; everything committed.
fn repo_files(extra: &str, files: &[(&str, &str)]) -> TempDir {
    let dir = bare();
    let r = dir.path();
    append_config(r, &format!("workflows:\n  root: workflows\n{extra}"));
    write(r, "workflows/delivery/1.0.0.yaml", DELIVERY);
    for (rel, body) in files {
        write(r, rel, body);
    }
    write(r, "reports/junit.xml", JUNIT);
    ok(r, &["workflows", "lock"]);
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
    write(r, ".canon/changes/a/brief.md", &brief(""));
    ok(r, &["briefs", "attribute", "a"]);
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.01",
            "--title",
            "An out-of-stock item is refused",
            "--case",
            "failure",
        ],
    );
    ok(r, &["inventory", "sync"]);
    commit(r);
    dir
}

fn repo_with(extra: &str) -> TempDir {
    repo_files(extra, &[])
}

fn repo() -> TempDir {
    repo_with("")
}

const JUNIT: &str = r#"<testsuite><testcase classname="cart" name="cart.add.01 refuses an out-of-stock item"/></testsuite>"#;

fn commit(r: &Path) {
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
}

fn done(r: &Path, step: &str, extra: &[&str]) -> Output {
    let mut args = vec!["workflows", "done", "a", "--workflow", WF, "--step", step];
    args.extend_from_slice(extra);
    run(r, &args)
}

fn skip(r: &Path, step: &str, rationale: &str) -> Output {
    run(
        r,
        &[
            "workflows",
            "skip",
            "a",
            "--workflow",
            WF,
            "--step",
            step,
            "--rationale",
            rationale,
        ],
    )
}

fn assert_ok(out: &Output) -> Value {
    assert!(out.status.success(), "{}", text(out));
    json(out)
}

/// Each step's status in `canon workflows status a`, for `workflow`.
fn statuses(r: &Path, workflow: &str) -> Vec<(String, String)> {
    let body = ok(r, &["workflows", "status", "a"]);
    body["data"]["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["workflow"] == workflow)
        .unwrap_or_else(|| panic!("no {workflow} in {body}"))["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["step"].as_str().unwrap().to_string(),
                s["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn status_of(r: &Path, step: &str) -> String {
    statuses(r, WF)
        .into_iter()
        .find(|(s, _)| s == step)
        .map_or_default(|(_, status)| status)
}

/// `canon workflows check` of a repository whose only definition is `body` at `rel`: exit 1 with
/// `WORKFLOW_CHECK_FAILED`, and the problems as (file, pointer).
fn check_problems(rel: &str, body: &str, extra_config: &str) -> Vec<(String, String)> {
    let dir = bare();
    let r = dir.path();
    append_config(r, &format!("workflows:\n  root: workflows\n{extra_config}"));
    write(r, rel, body);
    let out = run(r, &["workflows", "check"]);
    let (exit, code, _) = refusal(&out);
    assert_eq!(
        (exit, code.as_str()),
        (Some(1), "WORKFLOW_CHECK_FAILED"),
        "{}",
        text(&out)
    );
    json(&out)["data"]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["file"].as_str().unwrap().to_string(),
                p["pointer"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn has_problem(problems: &[(String, String)], file: &str, pointer: &str) -> bool {
    problems.iter().any(|(f, p)| f == file && p == pointer)
}

const FILE: &str = "workflows/delivery/1.0.0.yaml";

// ------------------------------------------------------------------------------------------------ F1 the format

/// workflow.define.01 (F1): a well-formed, locked workflow passes `workflows check` with its counts; a repository with
/// no `workflows.root` is not configured and passes too.
#[test]
fn workflow_define_01_a_well_formed_locked_workflow_passes_and_no_root_is_not_configured() {
    let dir = repo();
    let body = ok(dir.path(), &["workflows", "check"]);
    assert_eq!(body["data"]["workflows"], 1, "{body}");
    assert_eq!(body["data"]["steps"], 4, "{body}");
    assert_eq!(body["data"]["problems"].as_array().map(Vec::len), Some(0));
    assert_eq!(body["data"]["versions"][0]["lock"], "locked", "{body}");

    let plain = bare();
    let body = ok(plain.path(), &["workflows", "check"]);
    assert_eq!(body["data"]["configured"], false, "{body}");
}

/// workflow.define.02 (F1, failure path): a field the schema does not know, and a value it does not allow, fail with
/// their pointer.
#[test]
fn workflow_define_02_a_schema_violation_fails_with_its_pointer() {
    let unknown = DELIVERY.replace("    title: Plan\n", "    title: Plan\n    owner: ana\n");
    let problems = check_problems(FILE, &unknown, "");
    assert!(
        has_problem(&problems, FILE, "/steps/0/owner"),
        "{problems:?}"
    );
    let bad_kind = DELIVERY.replace("schema: workflow/1", "schema: workflow/2");
    let problems = check_problems(FILE, &bad_kind, "");
    assert!(has_problem(&problems, FILE, "/schema"), "{problems:?}");
}

/// workflow.define.03 (F1, failure path): an id that is not the directory name, and a version that is not the file name.
#[test]
fn workflow_define_03_an_id_or_version_that_does_not_match_its_path_fails() {
    let problems = check_problems(FILE, &DELIVERY.replace("id: delivery", "id: shipping"), "");
    assert!(has_problem(&problems, FILE, "/id"), "{problems:?}");
    let problems = check_problems(
        FILE,
        &DELIVERY.replace("version: 1.0.0", "version: 1.0.1"),
        "",
    );
    assert!(has_problem(&problems, FILE, "/version"), "{problems:?}");
}

/// workflow.define.04 (F1, failure path): two steps with one id.
#[test]
fn workflow_define_04_a_duplicate_step_id_fails() {
    let body = DELIVERY.replace("  - id: check\n", "  - id: build\n");
    let problems = check_problems(FILE, &body, "");
    assert!(has_problem(&problems, FILE, "/steps/2/id"), "{problems:?}");
}

/// workflow.define.05 (F1, failure path): a `next` and a `requires` naming no step.
#[test]
fn workflow_define_05_a_next_or_requires_naming_no_step_fails() {
    let body = DELIVERY.replace("next: [check]", "next: [chekc]");
    let problems = check_problems(FILE, &body, "");
    assert!(
        has_problem(&problems, FILE, "/steps/1/next"),
        "{problems:?}"
    );
    let body = DELIVERY.replace(
        "    title: Ship\n",
        "    title: Ship\n    requires: [deploy]\n",
    );
    let problems = check_problems(FILE, &body, "");
    assert!(
        has_problem(&problems, FILE, "/steps/3/requires"),
        "{problems:?}"
    );
}

/// workflow.define.06 (F1, failure path): a step whose `next` names itself.
#[test]
fn workflow_define_06_a_self_loop_fails() {
    let body = DELIVERY.replace("next: [check]", "next: [build, check]");
    let problems = check_problems(FILE, &body, "");
    assert!(
        has_problem(&problems, FILE, "/steps/1/next"),
        "{problems:?}"
    );
}

/// workflow.define.07 (F1, failure path): a step no `next` path from the first step reaches.
#[test]
fn workflow_define_07_an_unreachable_step_fails() {
    let body = DELIVERY
        .replace("next: [plan, ship]", "next: [ship]")
        .replace(
            "  - id: ship\n",
            "  - id: orphan\n    title: Orphan\n    requires: []\n    next: [ship]\n  - id: ship\n",
        );
    let problems = check_problems(FILE, &body, "");
    assert!(has_problem(&problems, FILE, "/steps/3"), "{problems:?}");
}

/// workflow.define.08 (F1, failure path): steps from which no terminal step can be reached.
#[test]
fn workflow_define_08_a_step_with_no_terminal_reachable_fails() {
    let body = DELIVERY.replace("next: [plan, ship]", "next: [plan]");
    let problems = check_problems(FILE, &body, "");
    for step in 0..3 {
        assert!(
            has_problem(&problems, FILE, &format!("/steps/{step}/next")),
            "{problems:?}"
        );
    }
}

/// workflow.define.09 (F1, failure path): an evidence kind that is not canon's and that `workflows.patterns` does not
/// declare; declared, the same file passes.
#[test]
fn workflow_define_09_an_evidence_kind_with_no_pattern_fails() {
    let body = DELIVERY.replace(
        "evidence: {required: false, kind: path}\n    next: [build]",
        "evidence: {required: false, kind: ticket}\n    next: [build]",
    );
    let problems = check_problems(FILE, &body, "");
    assert!(
        has_problem(&problems, FILE, "/steps/0/evidence/kind"),
        "{problems:?}"
    );

    let dir = bare();
    let r = dir.path();
    append_config(
        r,
        "workflows:\n  root: workflows\n  patterns:\n    ticket: \"^[A-Z]+-[0-9]+$\"\n",
    );
    write(r, FILE, &body);
    ok(r, &["workflows", "lock"]);
    ok(r, &["workflows", "check"]);
}

/// workflow.define.10 (F1): `canon schema workflow|scale --json` print the schemas committed in canon-model, the ones
/// the skills reference page is generated from (`tests/docs_generated.rs` keeps the page equal to them).
#[test]
fn workflow_define_10_schema_workflow_prints_the_committed_schema() {
    let dir = bare();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../canon-model/schemas");
    for (name, format, file) in [
        ("workflow", "Workflow", "workflow.schema.json"),
        ("scale", "Scale", "scale.schema.json"),
    ] {
        let body = ok(dir.path(), &["schema", name]);
        let committed: Value =
            serde_json::from_slice(&std::fs::read(root.join(file)).unwrap()).unwrap();
        assert_eq!(body["data"]["kind"], "schemas", "{name}");
        assert_eq!(body["data"]["schemas"][format], committed, "{name}");
    }
}

// ------------------------------------------------------------------------------------------------ F2 the lock

/// workflow.lock.01 (F2): `workflows lock` appends one line per version, never rewrites one, and `workflows check`
/// writes nothing.
#[test]
fn workflow_lock_01_lock_appends_once_and_check_writes_nothing() {
    let dir = repo();
    let r = dir.path();
    let first = std::fs::read_to_string(r.join(".canon/workflows.lock")).unwrap();
    let line = first
        .lines()
        .find(|l| l.starts_with("delivery@1.0.0 sha256:"))
        .unwrap()
        .to_string();
    ok(r, &["workflows", "lock"]);
    assert_eq!(
        std::fs::read_to_string(r.join(".canon/workflows.lock")).unwrap(),
        first
    );
    write(
        r,
        "workflows/delivery/1.1.0.yaml",
        &DELIVERY.replace("version: 1.0.0", "version: 1.1.0"),
    );
    ok(r, &["workflows", "lock"]);
    let second = std::fs::read_to_string(r.join(".canon/workflows.lock")).unwrap();
    assert!(second.starts_with(&first), "{second}");
    assert!(second.contains(&line));
    assert_eq!(
        second
            .lines()
            .filter(|l| l.starts_with("delivery@1.1.0 sha256:"))
            .count(),
        1
    );

    let before = state(r);
    ok(r, &["workflows", "check"]);
    assert_eq!(state(r), before);
}

/// workflow.lock.02 (F2, failure path): a version with no lock line is refused by `workflows check` and by a command
/// naming it, and nothing is written.
#[test]
fn workflow_lock_02_an_unlocked_version_is_refused() {
    let dir = repo();
    let r = dir.path();
    write(
        r,
        "workflows/delivery/1.1.0.yaml",
        &DELIVERY.replace("version: 1.0.0", "version: 1.1.0"),
    );
    let out = run(r, &["workflows", "check"]);
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_LOCK_REQUIRED".into(),
            "WORKFLOW_UNLOCKED".into()
        ),
        "{}",
        text(&out)
    );
    let before = state(r);
    let out = run(
        r,
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            "delivery@1.1.0",
            "--step",
            "plan",
        ],
    );
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_LOCK_REQUIRED".into(),
            "WORKFLOW_UNLOCKED".into()
        ),
        "{}",
        text(&out)
    );
    let out = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "should-fix",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "x",
            "--workflow",
            "delivery@1.1.0",
            "--step",
            "plan",
        ],
    );
    assert_eq!(refusal(&out).1, "WORKFLOW_LOCK_REQUIRED", "{}", text(&out));
    assert_eq!(state(r), before);
}

/// workflow.lock.03 (F2, failure path): a locked version edited in place is refused, naming both digests, by `workflows
/// check` and by a command naming it.
#[test]
fn workflow_lock_03_an_edited_locked_version_is_refused_with_both_digests() {
    let dir = repo();
    let r = dir.path();
    let locked = std::fs::read_to_string(r.join(".canon/workflows.lock"))
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("delivery@1.0.0 ").map(str::to_string))
        .unwrap();
    write(r, FILE, &DELIVERY.replace("title: Ship", "title: Release"));
    let out = run(r, &["workflows", "check"]);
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
    assert!(text(&out).contains(&locked), "{}", text(&out));
    let before = state(r);
    let out = done(r, "plan", &[]);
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
    assert_eq!(state(r), before);
}

/// workflow.lock.04 (F2, failure path): `gate check` fails once a recorded event names a version whose lock line is gone,
/// or whose file is gone.
#[test]
fn workflow_lock_04_gate_check_fails_when_a_named_version_leaves_the_lock_or_the_tree() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    ok(r, &["gate", "promote"]);
    let named = |out: &Output| text(out).contains("workflow delivery@1.0.0");
    let clean = run(r, &["gate", "check"]);
    assert!(!named(&clean), "{}", text(&clean));

    let lock = std::fs::read(r.join(".canon/workflows.lock")).unwrap();
    let kept: String = String::from_utf8(lock.clone())
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("delivery@1.0.0 "))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(r.join(".canon/workflows.lock"), kept).unwrap();
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(named(&out), "{}", text(&out));

    std::fs::write(r.join(".canon/workflows.lock"), lock).unwrap();
    std::fs::remove_file(r.join(FILE)).unwrap();
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(named(&out), "{}", text(&out));
}

// ------------------------------------------------------------------------------------------------ F3 events and tags

/// One call of a tagged command: who runs it (actor, session) and its arguments without `--workflow`/`--step`.
struct TaggedCall {
    actor: &'static str,
    session: &'static str,
    args: Vec<String>,
}

/// Every command that takes a `--workflow`/`--step` tag (F3), ready to run in a [`repo_with`] repository: `evidence
/// add`, `evidence add-all`, `findings create`, `findings close` (of the finding `a_1_9` this writes, tagged, and
/// promotes), `reviews brief` (bound to the brief's digest, by another session than the author's), `reviews scenario`
/// and `reviews change` (of the chore change `c` this creates).
fn tagged_calls(r: &Path) -> Vec<TaggedCall> {
    let finding = |seq: &str| -> Vec<String> {
        [
            "findings",
            "create",
            "--change",
            "a",
            "--round",
            "1",
            "--seq",
            seq,
            "--severity",
            "should-fix",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "x",
        ]
        .map(str::to_string)
        .to_vec()
    };
    let mut setup = finding("9");
    setup.extend(["--workflow", WF, "--step", "plan"].map(str::to_string));
    let refs: Vec<&str> = setup.iter().map(String::as_str).collect();
    ok(r, &refs);
    ok(r, &["gate", "promote"]);
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "c",
            "--subject",
            "s",
            "--title",
            "C",
            "--change-kind",
            "chore",
        ],
    );
    let digest = ok(r, &["briefs", "get", "a", "--body"])["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string();
    let words = |args: &[&str]| -> Vec<String> {
        args.iter().map(std::string::ToString::to_string).collect()
    };
    let by = |actor, session, args| TaggedCall {
        actor,
        session,
        args,
    };
    vec![
        by(
            "impl-1",
            "s-impl",
            words(&[
                "evidence",
                "add",
                "--scenario",
                "cart.add.01",
                "--class",
                "test-run",
                "--ref",
                "cargo test",
                "--role",
                "implementer",
            ]),
        ),
        by(
            "impl-1",
            "s-impl",
            words(&[
                "evidence",
                "add-all",
                "--report",
                "junit:reports/junit.xml",
                "--role",
                "implementer",
            ]),
        ),
        by("rev-1", "s-rev", finding("1")),
        by(
            "rev-1",
            "s-rev",
            words(&[
                "findings",
                "close",
                "a_1_9",
                "--disposition",
                "rejected",
                "--reason",
                "by design",
                "--as",
                "reviewer",
                "--actor",
                "rev-1",
            ]),
        ),
        by(
            "rev-1",
            "s-rev",
            words(&[
                "reviews",
                "brief",
                "a",
                "--as",
                "reviewer",
                "--actor",
                "rev-1",
                "--round",
                "1",
                "--verdict",
                "approve",
                "--digest",
                &format!("a={digest}"),
            ]),
        ),
        by(
            "rev-1",
            "s-rev",
            words(&[
                "reviews",
                "scenario",
                "cart.add.01",
                "--actor",
                "rev-1",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                "docs/prd.md",
            ]),
        ),
        by(
            "rev-1",
            "s-rev",
            words(&[
                "reviews",
                "change",
                "c",
                "--actor",
                "rev-1",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                "docs/prd.md",
            ]),
        ),
    ]
}

/// Run `call` with `extra` arguments after its own.
fn run_tagged(r: &Path, call: &TaggedCall, extra: &[&str]) -> Output {
    let mut args: Vec<&str> = call.args.iter().map(String::as_str).collect();
    args.extend_from_slice(extra);
    run_as(r, call.actor, call.session, &args)
}

/// workflow.event.01 (F3): `workflows done` and `skip` write `workflow_event` records with the change, version, step,
/// event, actor, session and a per-change sequence.
#[test]
fn workflow_event_01_done_and_skip_write_events_in_sequence() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&done(r, "build", &["--evidence", "cargo test -p cart"]));
    assert_ok(&skip(r, "check", "no reviewer today"));
    let mut events = of_kind(r, "workflow_event");
    events.sort_by_key(|e| e["seq"].as_u64());
    let seen: Vec<(u64, &str, &str)> = events
        .iter()
        .map(|e| {
            (
                e["seq"].as_u64().unwrap(),
                e["step"].as_str().unwrap(),
                e["event"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            (1, "plan", "done"),
            (2, "build", "done"),
            (3, "check", "skip")
        ]
    );
    for event in &events {
        assert_eq!(event["change_id"], "a");
        assert_eq!(event["workflow"], WF);
        assert_eq!(event["actor"]["agent_id"], "impl-1");
        assert_eq!(event["actor"]["session_id"], "s-impl");
        assert_eq!(event["event_id"].as_str().map(str::len), Some(26));
    }
    assert_eq!(events[1]["evidence"], "cargo test -p cart");
    assert_eq!(events[2]["rationale"], "no reviewer today");
}

/// workflow.event.02 (F3): the tagged commands store their tag, and a tag never settles a step.
#[test]
fn workflow_event_02_tagged_commands_store_the_tag_and_a_tag_settles_nothing() {
    let dir = repo();
    let r = dir.path();
    let tag = ["--workflow", WF, "--step", "plan"];
    let with = |args: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = args.iter().map(std::string::ToString::to_string).collect();
        v.extend(tag.iter().map(std::string::ToString::to_string));
        v
    };
    let call = |args: Vec<String>| {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run(r, &refs);
        assert!(out.status.success(), "{refs:?}: {}", text(&out));
    };
    call(with(&[
        "evidence",
        "add-all",
        "--report",
        "junit:reports/junit.xml",
        "--role",
        "implementer",
    ]));
    call(with(&[
        "evidence",
        "add",
        "--scenario",
        "cart.add.01",
        "--class",
        "test-run",
        "--ref",
        "cargo test -p cart",
        "--role",
        "implementer",
    ]));
    call(with(&[
        "findings",
        "create",
        "--change",
        "a",
        "--round",
        "1",
        "--seq",
        "1",
        "--severity",
        "should-fix",
        "--introduced-unknown",
        "--actor",
        "rev-1",
        "--summary",
        "x",
    ]));
    ok(r, &["gate", "promote"]);
    call(with(&[
        "findings",
        "close",
        "a_1_1",
        "--disposition",
        "rejected",
        "--reason",
        "by design",
        "--as",
        "reviewer",
        "--actor",
        "rev-1",
    ]));
    let digest = ok(r, &["briefs", "get", "a", "--body"])["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string();
    let bound = format!("a={digest}");
    let out = run_as(
        r,
        "rev-1",
        "s-rev",
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &bound,
            "--workflow",
            WF,
            "--step",
            "plan",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    call(with(&[
        "reviews",
        "scenario",
        "cart.add.01",
        "--actor",
        "rev-1",
        "--role",
        "reviewer",
        "--session",
        "sess-review",
        "--original-spec-ref",
        "docs/prd.md",
    ]));
    ok(r, &["gate", "promote"]);

    let tagged: Vec<String> = records(r)
        .into_iter()
        .filter(|b| b["workflow"] == WF && b["step"] == "plan")
        .map(|b| b["kind"].as_str().unwrap().to_string())
        .collect();
    for kind in ["evidence", "finding", "review"] {
        assert!(tagged.iter().any(|k| k == kind), "{kind}: {tagged:?}");
    }
    // the finding's create and its close, the plan review and the scenario review, two evidence records
    assert!(
        tagged.iter().filter(|k| *k == "finding").count() >= 2,
        "{tagged:?}"
    );
    assert!(
        tagged.iter().filter(|k| *k == "review").count() >= 2,
        "{tagged:?}"
    );
    assert!(
        tagged.iter().filter(|k| *k == "evidence").count() >= 2,
        "{tagged:?}"
    );
    assert!(of_kind(r, "workflow_event").is_empty());
    assert_eq!(status_of(r, "plan"), "pending");
}

/// workflow.event.03 (F3, failure path): an unknown version and an unknown step are refused by each event writer and
/// each tagged command (`evidence add`, `evidence add-all`, `findings create`, `findings close`, `reviews brief`,
/// `reviews scenario`, `reviews change`), with nothing written.
#[test]
fn workflow_event_03_an_unknown_workflow_or_step_is_refused_by_each_command() {
    let dir = repo();
    let r = dir.path();
    let events = ["done", "skip", "verify"].map(|event| {
        let mut args = vec!["workflows".to_string(), event.to_string(), "a".to_string()];
        match event {
            "skip" => args.extend(["--rationale", "r"].map(str::to_string)),
            "verify" => args.extend(["--result", "pass"].map(str::to_string)),
            _ => {}
        }
        TaggedCall {
            actor: "impl-1",
            session: "s-impl",
            args,
        }
    });
    let calls: Vec<TaggedCall> = events.into_iter().chain(tagged_calls(r)).collect();
    let before = state(r);
    for call in &calls {
        for (workflow, step, code, reason) in [
            (
                "delivery@9.9.9",
                "plan",
                "WORKFLOW_NOT_FOUND",
                "WORKFLOW_UNKNOWN",
            ),
            (
                "nowhere@1.0.0",
                "plan",
                "WORKFLOW_NOT_FOUND",
                "WORKFLOW_UNKNOWN",
            ),
            (
                WF,
                "deploy",
                "WORKFLOW_STEP_NOT_FOUND",
                "WORKFLOW_STEP_UNKNOWN",
            ),
        ] {
            let out = run_tagged(r, call, &["--workflow", workflow, "--step", step]);
            assert_eq!(
                refusal(&out),
                (Some(2), code.to_string(), reason.to_string()),
                "{:?} {workflow} {step}: {}",
                call.args,
                text(&out)
            );
        }
    }
    assert_eq!(state(r), before);
}

/// workflow.event.04 (F3): two events of one change carrying one sequence number (two checkouts) are both read and fail
/// nothing; the one that does not count is named.
#[test]
fn workflow_event_04_two_events_with_one_sequence_are_both_read() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    ok(r, &["gate", "promote"]);
    assert_eq!(gate_on(r, "workflow"), (vec![], 0));

    // A second checkout recorded its own first event of `a`; both land after a merge.
    let other = repo();
    assert_ok(&done(other.path(), "plan", &[]));
    ok(other.path(), &["gate", "promote"]);
    let theirs: Vec<(String, Vec<u8>)> = tree(&other.path().join(".canon/ledger"))
        .into_iter()
        .filter(|(p, _)| p.contains("kind=workflow_event"))
        .collect();
    assert_eq!(theirs.len(), 1);
    let (path, bytes) = &theirs[0];
    let name = Path::new(path).file_name().unwrap();
    let ours = r.join(".canon/ledger/kind=workflow_event");
    assert!(!ours.join(name).exists());
    std::fs::write(ours.join(name), bytes).unwrap();
    assert_eq!(gate_on(r, "workflow"), (vec![], 1));
    // the later one counts
    let mut events = of_kind(r, "workflow_event");
    events.sort_by_key(|e| (e["at"].to_string(), e["event_id"].to_string()));
    let [other, counted] = [0, 1].map(|n| events[n]["event_id"].as_str().unwrap());
    let gate = json(&run(r, &["gate", "check"]));
    let advised = gate["data"]["advisories"].as_array().unwrap();
    let named = advised
        .iter()
        .find(|a| a["kind"] == "concurrent_events")
        .unwrap()["items"][0]
        .as_str()
        .unwrap();
    assert!(
        named.contains(&format!("(event {counted}) counts")),
        "{named}"
    );
    assert!(
        named.contains(&format!("(event {other}) does not")),
        "{named}"
    );
    assert_eq!(status_of(r, "plan"), "done");
}

/// workflow.event.05 (F3, failure path): a brief's `workflow:`/`step:` keys are checked by `briefs check`; an unknown
/// step is refused, a defined one passes.
#[test]
fn workflow_event_05_briefs_check_checks_the_brief_tag() {
    let dir = repo();
    let r = dir.path();
    write(
        r,
        ".canon/changes/a/brief.md",
        &brief("---\nworkflow: delivery@1.0.0\nstep: deploy\n---\n"),
    );
    let out = run(r, &["briefs", "check", "a"]);
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_STEP_NOT_FOUND".into(),
            "WORKFLOW_STEP_UNKNOWN".into()
        ),
        "{}",
        text(&out)
    );
    // #385: the hint names the command by its new name.
    assert!(
        text(&out).contains("canon workflows get") && !text(&out).contains("workflows show"),
        "{}",
        text(&out)
    );
    write(
        r,
        ".canon/changes/a/brief.md",
        &brief("---\nworkflow: delivery@9.0.0\nstep: plan\n---\n"),
    );
    let out = run(r, &["briefs", "check", "a"]);
    assert_eq!(refusal(&out).1, "WORKFLOW_NOT_FOUND", "{}", text(&out));
    write(
        r,
        ".canon/changes/a/brief.md",
        &brief("---\nworkflow: delivery@1.0.0\nstep: plan\n---\n"),
    );
    let out = run(r, &["briefs", "check", "a"]);
    assert!(out.status.success(), "{}", text(&out));
}

/// workflow.event.06 (F3): `canon status`, `canon subjects get` and `canon workflows status` show a change's events and
/// tags.
#[test]
fn workflow_event_06_status_readers_print_events_and_tags() {
    let dir = repo();
    let r = dir.path();
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    assert_ok(&done(r, "plan", &[]));
    let out = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "should-fix",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "x",
            "--workflow",
            WF,
            "--step",
            "build",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    ok(r, &["gate", "promote"]);

    let status = ok(r, &["workflows", "status", "a"]);
    assert_eq!(status["data"]["events"].as_array().map(Vec::len), Some(1));
    assert_eq!(status["data"]["tags"][0]["record"], "a_1_1", "{status}");
    assert_eq!(status["data"]["tags"][0]["step"], "build");
    assert_eq!(status_of(r, "plan"), "done");

    // `canon status` and `canon subjects get` carry the same summary: each followed workflow's steps, and the counts.
    let steps_of = |summary: &Value| -> Vec<(String, String)> {
        summary["workflows"][0]["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("no steps in {summary}"))
            .iter()
            .map(|s| {
                (
                    s["step"].as_str().unwrap().to_string(),
                    s["status"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let expected: Vec<(String, String)> = [
        ("plan", "done"),
        ("build", "pending"),
        ("check", "pending"),
        ("ship", "pending"),
    ]
    .map(|(s, t)| (s.to_string(), t.to_string()))
    .to_vec();
    let status = ok(r, &["status"]);
    let brief = status["data"]["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["briefs"].as_array().cloned().unwrap_or_default())
        .find(|b| b["change"] == "a")
        .unwrap_or_else(|| panic!("no brief of `a` in {status}"));
    let summary = &brief["workflow"];
    assert_eq!(summary["change"], "a", "{brief}");
    assert_eq!(summary["workflows"][0]["workflow"], WF, "{brief}");
    assert_eq!(steps_of(summary), expected);
    assert_eq!(
        (&summary["events"], &summary["tags"]),
        (&Value::from(1), &Value::from(1))
    );
    let get = ok(r, &["subjects", "get", "s"]);
    let summary = &get["data"]["workflows"][0];
    assert_eq!(summary["change"], "a", "{get}");
    assert_eq!(steps_of(summary), expected);
    assert_eq!(
        (&summary["events"], &summary["tags"]),
        (&Value::from(1), &Value::from(1))
    );
}

// ------------------------------------------------------------------------------------------------ F4 order

/// workflow.order.01 (F4, failure path): a `done`, a `skip` and a tag for a step whose required step is pending are
/// refused, naming the pending step, with nothing written.
#[test]
fn workflow_order_01_a_step_before_its_required_step_is_refused() {
    let dir = repo();
    let r = dir.path();
    let before = state(r);
    for out in [
        done(r, "build", &["--evidence", "cargo test"]),
        skip(r, "check", "later"),
        run(
            r,
            &[
                "findings",
                "create",
                "--change",
                "a",
                "--round",
                "1",
                "--seq",
                "1",
                "--severity",
                "should-fix",
                "--introduced-unknown",
                "--actor",
                "rev-1",
                "--summary",
                "x",
                "--workflow",
                WF,
                "--step",
                "ship",
            ],
        ),
    ] {
        assert_eq!(
            refusal(&out),
            (
                Some(2),
                "WORKFLOW_STEP_CONFLICT".into(),
                "WORKFLOW_STEP_OUT_OF_ORDER".into()
            ),
            "{}",
            text(&out)
        );
    }
    let out = done(r, "build", &["--evidence", "cargo test"]);
    assert!(
        json(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("`plan`")
    );
    assert_eq!(state(r), before);
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
}

/// workflow.order.02 (F4): a `done` of an earlier step along a `next` edge back reopens every later step settled before
/// it, until they are settled again.
#[test]
fn workflow_order_02_a_revise_loop_reopens_the_later_steps() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    assert_ok(&skip(r, "check", "trivial"));
    assert_ok(&done(r, "plan", &[]));
    assert_eq!(
        statuses(r, WF),
        vec![
            ("plan".into(), "done".into()),
            ("build".into(), "reopened".into()),
            ("check".into(), "reopened".into()),
            ("ship".into(), "pending".into()),
        ]
    );
    // A reopened step is pending for `requires`: `check` waits for `build` again.
    let out = skip(r, "check", "trivial");
    assert_eq!(
        refusal(&out).2,
        "WORKFLOW_STEP_OUT_OF_ORDER",
        "{}",
        text(&out)
    );
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    assert_eq!(status_of(r, "build"), "done");
    assert_eq!(status_of(r, "check"), "reopened");
}

const SCALE: &str = "schema: scale/1
version: 1.0.0
levels:
  - id: quick
    title: Quick
    criteria:
      - {id: touches-users, text: Does the change touch what users see?, no: true}
    steps: [plan, build, ship]
  - id: full
    title: Full
    criteria:
      - {id: touches-users, text: Does the change touch what users see?, yes: true}
    steps: all
";

/// workflow.order.03 (F4, F8): a step the change's scale level does not select satisfies `requires` without a skip.
#[test]
fn workflow_order_03_a_step_the_level_does_not_select_satisfies_requires() {
    let dir = repo_files(
        "  scale: scale/1.0.0.yaml\n",
        &[("scale/1.0.0.yaml", SCALE)],
    );
    let r = dir.path();
    ok(
        r,
        &[
            "workflows",
            "judge",
            "a",
            "--level",
            "quick",
            "--answer",
            "touches-users=no",
        ],
    );
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    assert_eq!(status_of(r, "check"), "not-selected");
    assert_ok(&done(r, "ship", &[]));
    assert!(
        of_kind(r, "workflow_event")
            .iter()
            .all(|e| e["event"] != "skip")
    );
}

// ------------------------------------------------------------------------------------------------ F5 skips and evidence

/// workflow.skip.01 (F5): a skippable step is skipped with its rationale and `workflows status` shows it skipped.
#[test]
fn workflow_skip_01_a_skippable_step_is_skipped_with_its_rationale() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    let body = assert_ok(&skip(r, "check", "no UI in this change"));
    assert_eq!(body["data"]["event"]["rationale"], "no UI in this change");
    assert_eq!(status_of(r, "check"), "skipped");
    assert_ok(&done(r, "ship", &[]));
}

/// workflow.skip.02 (F5, failure path): a skip of a selected step that is not skippable is refused, and an empty
/// rationale is `INPUT_INVALID`; nothing is written.
#[test]
fn workflow_skip_02_a_non_skippable_step_or_an_empty_rationale_is_refused() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    let before = state(r);
    let out = skip(r, "build", "not needed");
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_STEP_CONFLICT".into(),
            "WORKFLOW_STEP_NOT_SKIPPABLE".into()
        ),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    let before = state(r);
    let out = skip(r, "check", "  ");
    assert_eq!(refusal(&out).1, "INPUT_INVALID", "{}", text(&out));
    assert_eq!(state(r), before);
}

const KINDS: &str = "schema: workflow/1
id: kinds
version: 1.0.0
title: Kinds
steps:
  - {id: p, title: P, requires: [], evidence: {required: true, kind: path}, next: [c]}
  - {id: c, title: C, requires: [], evidence: {required: true, kind: command}, next: [r]}
  - {id: r, title: R, requires: [], evidence: {required: true, kind: review}, next: [d]}
  - {id: d, title: D, requires: [], evidence: {required: true, kind: record}, next: [t]}
  - {id: t, title: T, requires: [], evidence: {required: true, kind: ticket}, next: []}
";

fn kinds_repo() -> TempDir {
    let dir = repo_with("  patterns:\n    ticket: \"^[A-Z]+-[0-9]+$\"\n");
    let r = dir.path();
    write(r, "workflows/kinds/1.0.0.yaml", KINDS);
    ok(r, &["workflows", "lock"]);
    dir
}

fn done_kind(r: &Path, step: &str, evidence: Option<&str>) -> Output {
    let mut args = vec![
        "workflows",
        "done",
        "a",
        "--workflow",
        "kinds@1.0.0",
        "--step",
        step,
    ];
    if let Some(value) = evidence {
        args.extend(["--evidence", value]);
    }
    run(r, &args)
}

fn evidence_refused(out: &Output) {
    assert_eq!(
        refusal(out),
        (
            Some(2),
            "WORKFLOW_EVIDENCE_INVALID".into(),
            "WORKFLOW_EVIDENCE_PATTERN".into()
        ),
        "{}",
        text(out)
    );
}

/// workflow.skip.03 (F5, failure path): a `done` without required evidence, or with a value that does not fit the
/// step's kind (`path`, `command`, `review`, `record`), is refused; a fitting value is accepted.
#[test]
fn workflow_skip_03_evidence_that_does_not_fit_its_kind_is_refused() {
    let dir = kinds_repo();
    let r = dir.path();
    let before = state(r);
    evidence_refused(&done_kind(r, "p", None));
    for (step, bad) in [
        ("p", "../secrets.txt"),
        ("p", "/etc/passwd"),
        ("c", "   "),
        ("r", "not-a-review"),
        ("d", "two words"),
    ] {
        evidence_refused(&done_kind(r, step, Some(bad)));
    }
    assert_eq!(state(r), before);
    for (step, good) in [
        ("p", "docs/plan.md"),
        ("c", "cargo test -p cart"),
        ("r", "01M9ZZN98KG7C8RR2WP9J5VPK8"),
        ("d", "a_1_1"),
        ("d", "cart.add.01"),
    ] {
        assert_ok(&done_kind(r, step, Some(good)));
    }
}

/// workflow.skip.04 (F5, failure path): a kind `canon.yaml` declares under `workflows.patterns` accepts a matching value
/// and refuses another.
#[test]
fn workflow_skip_04_a_declared_kind_takes_its_pattern_from_canon_yaml() {
    let dir = kinds_repo();
    let r = dir.path();
    evidence_refused(&done_kind(r, "t", Some("cart-12")));
    assert_ok(&done_kind(r, "t", Some("CART-12")));
}

// ------------------------------------------------------------------------------------------------ F6 required mode

/// workflow.required.01 (F6, failure path): with `workflows.required: true`, every tagged command without a tag
/// (`evidence add`, `evidence add-all`, `findings create`, `findings close`, `reviews brief`, `reviews scenario`,
/// `reviews change`) and an unapproved brief without one are refused with `WORKFLOW_REQUIRED`, and nothing is written.
#[test]
fn workflow_required_01_an_untagged_record_is_refused_in_required_mode() {
    let dir = repo_with("  required: true\n");
    let r = dir.path();
    let calls = tagged_calls(r);
    let before = state(r);
    for call in &calls {
        let out = run_tagged(r, call, &[]);
        assert_eq!(
            refusal(&out),
            (Some(2), "WORKFLOW_REQUIRED".into(), String::new()),
            "{:?}: {}",
            call.args,
            text(&out)
        );
    }
    let out = run(r, &["briefs", "check", "a"]);
    assert_eq!(
        refusal(&out),
        (Some(2), "WORKFLOW_REQUIRED".into(), String::new()),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
    // Tagged, the same evidence is written.
    let out = run_tagged(r, &calls[0], &["--workflow", WF, "--step", "plan"]);
    assert!(out.status.success(), "{}", text(&out));
}

/// workflow.required.02 (F6): without `workflows.required`, an untagged record is written as in 0.57, with no tag keys.
#[test]
fn workflow_required_02_without_required_mode_an_untagged_record_is_written() {
    let dir = repo();
    let r = dir.path();
    let out = run(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "cart.add.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let evidence = of_kind(r, "evidence");
    assert_eq!(evidence.len(), 1);
    assert!(evidence[0].get("workflow").is_none() && evidence[0].get("step").is_none());
    ok(r, &["briefs", "check", "a"]);
}

/// workflow.required.03 (F6, failure path): a key the `workflows` section does not have is `CONFIG_INVALID`.
#[test]
fn workflow_required_03_an_unknown_workflows_key_is_config_invalid() {
    let dir = bare();
    let r = dir.path();
    append_config(r, "workflows:\n  root: workflows\n  requried: true\n");
    let out = run(r, &["status"]);
    assert_eq!(refusal(&out).1, "CONFIG_INVALID", "{}", text(&out));
    let out = run(r, &["workflows", "check"]);
    assert_eq!(refusal(&out).1, "CONFIG_INVALID", "{}", text(&out));
}

// ------------------------------------------------------------------------------------------------ F7 composition

const ORG: &str = "schema: workflow/1
id: org
version: 1.0.0
title: Organization
labels: {scope: org}
steps:
  - {id: intake, title: Intake, evidence: {required: false, kind: path}, next: [design]}
  - {id: design, title: Design, skippable: true, evidence: {required: false, kind: path}, next: [build]}
  - {id: build, title: Build, evidence: {required: false, kind: path}, next: [release]}
  - {id: release, title: Release, evidence: {required: false, kind: path}, next: []}
";

const HOUSE: &str = "schema: workflow/1
id: house
version: 1.0.0
title: House
extends: org@1.0.0
labels: {scope: house}
steps:
  - {id: review, title: Review, after: build, requires: [build], next: [release], evidence: {required: false, kind: path}}
  - {id: build, override: true, next: [review]}
  - {id: release, override: true, requires: [review]}
";

const ROLE: &str = "schema: workflow/1
id: role
version: 1.0.0
title: Role
extends: house@1.0.0
steps:
  - {id: design, remove: true}
  - {id: intake, override: true, next: [build]}
  - {id: build, override: true, requires: [intake], title: Implement}
  - {id: sign, title: Sign, before: release, requires: [review], next: [release], evidence: {required: false, kind: path}}
  - {id: review, override: true, next: [sign]}
  - {id: release, override: true, requires: [sign]}
";

/// `canon workflows check` of a repository whose definitions are `files`: the problems as (file, pointer, message), or
/// none when it passes.
fn problems_of(files: &[(&str, &str)], extra_config: &str) -> Vec<(String, String, String)> {
    let dir = bare();
    let r = dir.path();
    append_config(r, &format!("workflows:\n  root: workflows\n{extra_config}"));
    for (rel, body) in files {
        write(r, rel, body);
    }
    let out = run(r, &["workflows", "check"]);
    let body = json(&out);
    if out.status.success() {
        return Vec::new();
    }
    assert_eq!(refusal(&out).1, "WORKFLOW_CHECK_FAILED", "{}", text(&out));
    body["data"]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["file"].as_str().unwrap().to_string(),
                p["pointer"].as_str().unwrap().to_string(),
                p["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn names(problems: &[(String, String, String)], file: &str, pointer: &str) -> bool {
    problems.iter().any(|(f, p, _)| f == file && p == pointer)
}

/// workflow.compose.01 (F7): a role workflow extends a house workflow that extends the organization's; the effective
/// steps apply each layer's inserts, overrides and removals in order.
#[test]
fn workflow_compose_01_a_three_layer_chain_resolves_to_its_effective_steps() {
    let dir = repo_files(
        "",
        &[
            ("workflows/org/1.0.0.yaml", ORG),
            ("workflows/house/1.0.0.yaml", HOUSE),
            ("workflows/role/1.0.0.yaml", ROLE),
        ],
    );
    let r = dir.path();
    ok(r, &["workflows", "check"]);
    let body = ok(r, &["workflows", "get", "role@1.0.0", "--effective"]);
    let steps: Vec<(String, String, Vec<String>, Vec<String>)> = body["data"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let list = |key: &str| -> Vec<String> {
                s[key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_string())
                    .collect()
            };
            (
                s["id"].as_str().unwrap().to_string(),
                s["title"].as_str().unwrap().to_string(),
                list("requires"),
                list("next"),
            )
        })
        .collect();
    let v = |items: &[&str]| {
        items
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        steps,
        vec![
            ("intake".into(), "Intake".into(), v(&[]), v(&["build"])),
            (
                "build".into(),
                "Implement".into(),
                v(&["intake"]),
                v(&["review"])
            ),
            (
                "review".into(),
                "Review".into(),
                v(&["build"]),
                v(&["sign"])
            ),
            (
                "sign".into(),
                "Sign".into(),
                v(&["review"]),
                v(&["release"])
            ),
            ("release".into(), "Release".into(), v(&["sign"]), v(&[])),
        ]
    );
    assert_eq!(
        body["data"]["chain"],
        serde_json::json!(["org@1.0.0", "house@1.0.0", "role@1.0.0"])
    );
}

/// workflow.compose.02 (F7, failure path): two workflows that extend each other fail with the cycle printed.
#[test]
fn workflow_compose_02_an_extends_cycle_fails_with_the_cycle() {
    let a = "schema: workflow/1\nid: a\nversion: 1.0.0\ntitle: A\nextends: b@1.0.0\nsteps:\n  - {id: x, override: true, title: X}\n";
    let b = "schema: workflow/1\nid: b\nversion: 1.0.0\ntitle: B\nextends: a@1.0.0\nsteps:\n  - {id: x, override: true, title: X}\n";
    let problems = problems_of(
        &[("workflows/a/1.0.0.yaml", a), ("workflows/b/1.0.0.yaml", b)],
        "",
    );
    assert!(
        problems.iter().any(|(_, p, m)| p == "/extends"
            && m.contains("a@1.0.0")
            && m.contains("b@1.0.0")
            && m.contains('→')),
        "{problems:?}"
    );
}

/// workflow.compose.03 (F7, failure path): a duplicate id without `override`, an anchor or an override naming no step,
/// and a `remove` of a step the parent requires each fail.
#[test]
fn workflow_compose_03_bad_composition_entries_fail() {
    let child = |entry: &str| {
        format!(
            "schema: workflow/1\nid: child\nversion: 1.0.0\ntitle: Child\nextends: org@1.0.0\nsteps:\n  - {entry}\n"
        )
    };
    const CHILD: &str = "workflows/child/1.0.0.yaml";
    for (entry, pointer) in [
        (
            "{id: build, title: Build, requires: [design], next: [release], evidence: {required: false, kind: path}}",
            "/steps/0/id",
        ),
        (
            "{id: qa, title: QA, after: nowhere, requires: [build], next: [release], evidence: {required: false, kind: path}}",
            "/steps/0/after",
        ),
        (
            "{id: qa, title: QA, before: nowhere, requires: [build], next: [release], evidence: {required: false, kind: path}}",
            "/steps/0/before",
        ),
        (
            "{id: nowhere, override: true, title: Nowhere}",
            "/steps/0/id",
        ),
        ("{id: build, remove: true}", "/steps/0/remove"),
    ] {
        let body = child(entry);
        let problems = problems_of(&[("workflows/org/1.0.0.yaml", ORG), (CHILD, &body)], "");
        assert!(names(&problems, CHILD, pointer), "{entry}: {problems:?}");
    }
}

/// workflow.compose.04 (F7, failure path): in a workflow that extends another, an added step must state `requires` and
/// `next`; the default previous step does not apply.
#[test]
fn workflow_compose_04_an_added_step_without_explicit_edges_fails() {
    const CHILD: &str = "workflows/child/1.0.0.yaml";
    let body = "schema: workflow/1\nid: child\nversion: 1.0.0\ntitle: Child\nextends: org@1.0.0\nsteps:\n  - {id: qa, title: QA, after: build, next: [release], evidence: {required: false, kind: path}}\n  - {id: build, override: true, next: [qa]}\n";
    let problems = problems_of(&[("workflows/org/1.0.0.yaml", ORG), (CHILD, body)], "");
    assert!(names(&problems, CHILD, "/steps/0"), "{problems:?}");
}

// ------------------------------------------------------------------------------------------------ F8 scale

fn scale_repo(extra: &str) -> TempDir {
    repo_files(
        &format!("  scale: scale/1.0.0.yaml\n{extra}"),
        &[("scale/1.0.0.yaml", SCALE)],
    )
}

fn judge(r: &Path, level: &str, answers: &[&str]) -> Output {
    let mut args = vec!["workflows", "judge", "a", "--level", level];
    for answer in answers {
        args.extend(["--answer", answer]);
    }
    run(r, &args)
}

/// workflow.scale.01 (F8): a judgement at or above the forced level is recorded with its answers, and `workflows
/// status` shows the level, the answers and who judged.
#[test]
fn workflow_scale_01_a_judgement_is_recorded_and_shown() {
    let dir = scale_repo("");
    let r = dir.path();
    let body = assert_ok(&judge(r, "full", &["touches-users=yes"]));
    assert_eq!(body["data"]["event"]["event"], "judge");
    assert_eq!(body["data"]["event"]["level"], "full");
    assert_eq!(body["data"]["event"]["answers"]["touches-users"], "yes");
    let status = ok(r, &["workflows", "status", "a"]);
    let judgement = &status["data"]["judgement"];
    assert_eq!(judgement["level"], "full", "{status}");
    assert_eq!(judgement["answers"]["touches-users"], "yes");
    assert_eq!(judgement["actor"], "impl-1");
    // A heavier level than the answers force is a judgement too.
    assert_ok(&judge(r, "full", &["touches-users=no"]));
}

/// workflow.scale.02 (F8, failure path): a level below the one the answers force is refused, naming the criterion.
#[test]
fn workflow_scale_02_a_level_below_the_forced_one_is_refused() {
    let dir = scale_repo("");
    let r = dir.path();
    let before = state(r);
    let out = judge(r, "quick", &["touches-users=yes"]);
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_SCALE_INVALID".into(),
            "WORKFLOW_SCALE_TOO_LOW".into()
        ),
        "{}",
        text(&out)
    );
    assert!(
        json(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("touches-users")
    );
    assert_eq!(state(r), before);
}

/// workflow.scale.03 (F8, failure path): a judgement that leaves a criterion unanswered is refused.
#[test]
fn workflow_scale_03_a_missing_answer_is_refused() {
    let dir = scale_repo("");
    let r = dir.path();
    let before = state(r);
    let out = judge(r, "full", &[]);
    assert_eq!(refusal(&out).1, "WORKFLOW_SCALE_INVALID", "{}", text(&out));
    assert!(
        json(&out)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("touches-users")
    );
    assert_eq!(state(r), before);
}

/// workflow.scale.04 (F8): raising the level makes the steps it newly selects pending.
#[test]
fn workflow_scale_04_raising_the_level_makes_new_steps_pending() {
    let dir = scale_repo("");
    let r = dir.path();
    assert_ok(&judge(r, "quick", &["touches-users=no"]));
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    assert_eq!(status_of(r, "check"), "not-selected");
    assert_ok(&judge(r, "full", &["touches-users=yes"]));
    assert_eq!(status_of(r, "check"), "pending");
    let out = done(r, "ship", &[]);
    assert_eq!(
        refusal(&out).2,
        "WORKFLOW_STEP_OUT_OF_ORDER",
        "{}",
        text(&out)
    );
}

/// workflow.scale.05 (F8, failure path): with required mode and a scale file, a change's first event or tag before its
/// judgement is refused; an untagged record is `WORKFLOW_REQUIRED` first.
#[test]
fn workflow_scale_05_required_mode_needs_a_judgement_first() {
    let dir = scale_repo("  required: true\n");
    let r = dir.path();
    let before = state(r);
    let finding = |tag: bool| {
        let mut args = vec![
            "findings",
            "create",
            "--change",
            "a",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "should-fix",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "x",
        ];
        if tag {
            args.extend(["--workflow", WF, "--step", "plan"]);
        }
        run(r, &args)
    };
    for out in [done(r, "plan", &[]), finding(true)] {
        assert_eq!(
            refusal(&out),
            (Some(2), "WORKFLOW_SCALE_REQUIRED".into(), String::new()),
            "{}",
            text(&out)
        );
    }
    assert_eq!(refusal(&finding(false)).1, "WORKFLOW_REQUIRED");
    assert_eq!(state(r), before);
    assert_ok(&judge(r, "quick", &["touches-users=no"]));
    assert_ok(&done(r, "plan", &[]));
    assert_ok(&finding(true));
}

/// workflow.scale.06 (F8, failure path): a criterion that changes its text or answer type between levels, or a numeric
/// threshold that decreases, fails `workflows check`.
#[test]
fn workflow_scale_06_inconsistent_criteria_fail_the_check() {
    const FILE_SCALE: &str = "scale/1.0.0.yaml";
    let config = "  scale: scale/1.0.0.yaml\n";
    let text_changed = SCALE.replace(
        "      - {id: touches-users, text: Does the change touch what users see?, yes: true}",
        "      - {id: touches-users, text: Do users see it?, yes: true}",
    );
    let problems = problems_of(&[(FILE, DELIVERY), (FILE_SCALE, &text_changed)], config);
    assert!(
        names(&problems, FILE_SCALE, "/levels/1/criteria/0/text"),
        "{problems:?}"
    );
    let type_changed = SCALE.replace(
        "      - {id: touches-users, text: Does the change touch what users see?, yes: true}",
        "      - {id: touches-users, text: Does the change touch what users see?, atLeast: 2}",
    );
    let problems = problems_of(&[(FILE, DELIVERY), (FILE_SCALE, &type_changed)], config);
    assert!(
        names(&problems, FILE_SCALE, "/levels/1/criteria/0"),
        "{problems:?}"
    );
    let decreasing = "schema: scale/1
version: 1.0.0
levels:
  - id: quick
    title: Quick
    criteria:
      - {id: files, text: How many files change?, atLeast: 10}
  - id: full
    title: Full
    criteria:
      - {id: files, text: How many files change?, atLeast: 5}
";
    let problems = problems_of(&[(FILE, DELIVERY), (FILE_SCALE, decreasing)], config);
    assert!(
        names(&problems, FILE_SCALE, "/levels/1/criteria/0/atLeast"),
        "{problems:?}"
    );
}

/// workflow.scale.07 (F2, F8, failure path): the scale file is locked like a workflow version: edited in place it is
/// `WORKFLOW_CHANGED`, and a new version that `workflows.scale` names before it is locked is `WORKFLOW_UNLOCKED`, both
/// for `workflows check` and `workflows judge`; a refused judgement writes nothing.
#[test]
fn workflow_scale_07_an_unlocked_or_edited_scale_file_is_refused() {
    let dir = scale_repo("");
    let r = dir.path();
    let refused = |out: &Output, code: &str, reason: &str| {
        assert_eq!(
            refusal(out),
            (Some(2), code.to_string(), reason.to_string()),
            "{}",
            text(out)
        );
    };
    write(
        r,
        "scale/1.0.0.yaml",
        &SCALE.replace("title: Full", "title: Everything"),
    );
    refused(
        &run(r, &["workflows", "check"]),
        "WORKFLOW_LOCK_CONFLICT",
        "WORKFLOW_CHANGED",
    );
    let before = state(r);
    refused(
        &judge(r, "full", &["touches-users=yes"]),
        "WORKFLOW_LOCK_CONFLICT",
        "WORKFLOW_CHANGED",
    );
    assert_eq!(state(r), before);

    write(r, "scale/1.0.0.yaml", SCALE);
    write(
        r,
        "scale/1.1.0.yaml",
        &SCALE.replace("version: 1.0.0", "version: 1.1.0"),
    );
    let config = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    write(
        r,
        "canon.yaml",
        &config.replace("scale: scale/1.0.0.yaml", "scale: scale/1.1.0.yaml"),
    );
    refused(
        &run(r, &["workflows", "check"]),
        "WORKFLOW_LOCK_REQUIRED",
        "WORKFLOW_UNLOCKED",
    );
    let before = state(r);
    refused(
        &judge(r, "full", &["touches-users=yes"]),
        "WORKFLOW_LOCK_REQUIRED",
        "WORKFLOW_UNLOCKED",
    );
    assert_eq!(state(r), before);
    ok(r, &["workflows", "lock"]);
    assert_ok(&judge(r, "full", &["touches-users=yes"]));
}

// ------------------------------------------------------------------------------------------------ F9 verification

const REVIEWED: &str = "schema: workflow/1
id: reviewed
version: 1.0.0
title: Reviewed
steps:
  - id: write
    title: Write
    role: writer
    verify: {role: [reviewer, lead], independent: true}
    evidence: {required: false, kind: path}
    next: [publish]
  - id: publish
    title: Publish
    evidence: {required: false, kind: path}
    next: []
";

const RW: &str = "reviewed@1.0.0";

fn verify_repo() -> TempDir {
    repo_files("", &[("workflows/reviewed/1.0.0.yaml", REVIEWED)])
}

fn do_write(r: &Path, role: Option<&str>) -> Output {
    let mut args = vec![
        "workflows",
        "done",
        "a",
        "--workflow",
        RW,
        "--step",
        "write",
    ];
    if let Some(role) = role {
        args.extend(["--workflow-role", role]);
    }
    run(r, &args)
}

fn verify(r: &Path, actor: &str, session: &str, role: &str, verdict: &str) -> Output {
    run_as(
        r,
        actor,
        session,
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            RW,
            "--step",
            "write",
            "--result",
            verdict,
            "--workflow-role",
            role,
        ],
    )
}

fn rw_status(r: &Path, step: &str) -> String {
    statuses(r, RW)
        .into_iter()
        .find(|(s, _)| s == step)
        .map_or_default(|(_, status)| status)
}

/// workflow.verify.01 (F9): a passing verification from another session and actor with the verifier role settles the
/// step.
#[test]
fn workflow_verify_01_an_independent_verification_settles_the_step() {
    let dir = verify_repo();
    let r = dir.path();
    assert_ok(&do_write(r, Some("writer")));
    let body = assert_ok(&verify(r, "rev-1", "s-rev", "reviewer", "pass"));
    assert_eq!(body["data"]["event"]["verdict"], "pass");
    assert_eq!(body["data"]["event"]["workflow_role"], "reviewer");
    assert_eq!(rw_status(r, "write"), "done");
}

/// workflow.verify.02 (F9, failure path): a workflow role outside the step's list, or none, is refused on `done` and on
/// `verify`.
#[test]
fn workflow_verify_02_a_workflow_role_outside_the_list_is_refused() {
    let dir = verify_repo();
    let r = dir.path();
    let before = state(r);
    for out in [do_write(r, Some("reviewer")), do_write(r, None)] {
        assert_eq!(
            refusal(&out),
            (
                Some(2),
                "WORKFLOW_ROLE_DENIED".into(),
                "WORKFLOW_ROLE_MISMATCH".into()
            ),
            "{}",
            text(&out)
        );
    }
    assert_eq!(state(r), before);
    assert_ok(&do_write(r, Some("writer")));
    let out = verify(r, "rev-1", "s-rev", "writer", "pass");
    assert_eq!(refusal(&out).2, "WORKFLOW_ROLE_MISMATCH", "{}", text(&out));
}

/// workflow.verify.03 (F9, failure path): a verification from the doer's session is refused regardless of actor, while
/// a distinct non-empty session under the same actor id (subagent cross-review) is allowed.
#[test]
fn workflow_verify_03_a_self_verification_is_refused() {
    let dir = verify_repo();
    let r = dir.path();
    assert_ok(&do_write(r, Some("writer")));
    let before = state(r);
    for out in [
        verify(r, "rev-1", "s-impl", "reviewer", "pass"),
        verify(r, "impl-1", "s-impl", "lead", "pass"),
    ] {
        assert_eq!(
            refusal(&out),
            (
                Some(2),
                "WORKFLOW_ROLE_DENIED".into(),
                "WORKFLOW_SELF_VERIFY".into()
            ),
            "{}",
            text(&out)
        );
    }
    assert_eq!(state(r), before);
    // Distinct non-empty session under the same actor id (subagent) passes verification.
    assert_ok(&verify(r, "impl-1", "s-other", "lead", "pass"));
}

/// workflow.verify.04 (F9): a step with `verify` waits for a passing verification; a failing one reopens it.
#[test]
fn workflow_verify_04_a_step_waits_for_its_verification_and_a_failure_reopens_it() {
    let dir = verify_repo();
    let r = dir.path();
    let publish = |r: &Path| {
        run(
            r,
            &[
                "workflows",
                "done",
                "a",
                "--workflow",
                RW,
                "--step",
                "publish",
            ],
        )
    };
    assert_ok(&do_write(r, Some("writer")));
    assert_eq!(rw_status(r, "write"), "awaiting-verification");
    assert_eq!(refusal(&publish(r)).2, "WORKFLOW_STEP_OUT_OF_ORDER");
    assert_ok(&verify(r, "rev-1", "s-rev", "reviewer", "fail"));
    assert_eq!(rw_status(r, "write"), "reopened");
    assert_eq!(refusal(&publish(r)).2, "WORKFLOW_STEP_OUT_OF_ORDER");
    assert_ok(&do_write(r, Some("writer")));
    assert_ok(&verify(r, "rev-1", "s-rev", "reviewer", "pass"));
    assert_eq!(rw_status(r, "write"), "done");
    assert_ok(&publish(r));
}

/// workflow.verify.05 (0.61.6 F6, failure path): after one verifier failed a round, the other reads that nothing more is
/// needed, keeps today's code and reason, is not told to record the step done, and writes nothing.
#[test]
fn workflow_verify_05_a_second_verdict_of_a_failed_round_says_nothing_more_is_needed() {
    let dir = verify_repo();
    let r = dir.path();
    assert_ok(&do_write(r, Some("writer")));
    assert_ok(&verify(r, "rev-1", "s-rev", "reviewer", "fail"));
    let before = state(r);
    for verdict in ["pass", "fail"] {
        let out = verify(r, "rev-2", "s-lead", "lead", verdict);
        assert_eq!(
            refusal(&out),
            (
                Some(2),
                "WORKFLOW_STEP_CONFLICT".into(),
                "WORKFLOW_STEP_OUT_OF_ORDER".into()
            ),
            "{}",
            text(&out)
        );
        let error = &json(&out)["error"];
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("already ended in a fail") && message.contains("nothing more"),
            "{message}"
        );
        let hint = error["hint"]["text"].as_str().unwrap_or_default();
        assert!(!hint.contains("canon workflows done"), "{hint}");
    }
    assert_eq!(state(r), before);
}

/// The `unjudged_workflows` advisory of `canon gate check` with `extra` arguments, and the exit status and violations.
fn gate_unjudged(r: &Path, extra: &[&str]) -> (Option<Value>, Option<i32>, Value) {
    let mut args = vec!["gate", "check", "--json"];
    args.extend_from_slice(extra);
    let out = run(r, &args);
    let body = json(&out);
    let advisory = body["data"]["advisories"]
        .as_array()
        .and_then(|all| all.iter().find(|a| a["kind"] == "unjudged_workflows"))
        .cloned();
    (
        advisory,
        out.status.code(),
        body["data"]["violations"].clone(),
    )
}

/// workflow.unjudged.01 (0.61.6 F7): the workflow guide names the three kinds of judged change.
#[test]
fn workflow_unjudged_01_the_guide_names_the_judged_changes() {
    let dir = bare();
    let out = run(dir.path(), &["skills", "get", "canon-workflows"]);
    assert!(out.status.success(), "{}", text(&out));
    let guide = String::from_utf8_lossy(&out.stdout);
    for named in [
        "given with `--change`",
        "governing changes of shipped subjects",
        "in the `--diff` range",
    ] {
        assert!(guide.contains(named), "{named}");
    }
}

/// [`verify_repo`] without its scenario, so that a plain gate check has nothing else to report.
fn unjudged_repo() -> TempDir {
    let dir = verify_repo();
    let r = dir.path();
    std::fs::remove_dir_all(r.join(".canon/specs/kind=feature/area=cart")).unwrap();
    ok(r, &["inventory", "sync"]);
    commit(r);
    dir
}

/// workflow.unjudged.02 (0.61.6 F7): a plain gate check names an open change with an unsettled step in one advisory line,
/// in the text and in JSON, and the line changes neither the violations nor the exit status.
#[test]
fn workflow_unjudged_02_a_plain_gate_check_names_the_open_change_it_did_not_judge() {
    let dir = unjudged_repo();
    let r = dir.path();
    let before = gate_unjudged(r, &[]);
    assert_eq!(
        before,
        (None, Some(0), serde_json::json!([])),
        "no step is recorded yet"
    );
    assert_ok(&do_write(r, Some("writer")));
    let (advisory, status, violations) = gate_unjudged(r, &[]);
    let advisory = advisory.expect("the advisory");
    assert_eq!(advisory["items"], serde_json::json!(["a"]), "{advisory}");
    assert_eq!((status, violations), (Some(0), serde_json::json!([])));
    let printed = run(r, &["gate", "check"]);
    assert!(
        text(&printed).contains("were not judged (a)"),
        "{}",
        text(&printed)
    );
}

/// workflow.unjudged.03 (0.61.6 F7, failure path): no line under `--change`, which judges the change, nor once every step
/// is settled.
#[test]
fn workflow_unjudged_03_there_is_no_line_with_change_or_with_every_step_settled() {
    let dir = unjudged_repo();
    let r = dir.path();
    assert_ok(&do_write(r, Some("writer")));
    let (advisory, status, _) = gate_unjudged(r, &["--change", "a"]);
    assert_eq!((advisory, status), (None, Some(1)));
    assert_ok(&verify(r, "rev-1", "s-rev", "reviewer", "pass"));
    assert_ok(&run(
        r,
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            RW,
            "--step",
            "publish",
        ],
    ));
    let settled = gate_unjudged(r, &[]);
    assert_eq!((settled.0, settled.1), (None, Some(0)));
}

// ------------------------------------------------------------------------------------------------ F10 handoffs

const RESEARCH: &str = "schema: workflow/1
id: research
version: 1.0.0
title: Research
steps:
  - id: find
    title: Find
    outputs: [report]
    handsTo: [{workflow: build@1.0.0, step: take, output: report}]
    evidence: {required: false, kind: path}
    next: [note]
  - id: note
    title: Note
    evidence: {required: false, kind: path}
    next: []
";

const BUILD: &str = "schema: workflow/1
id: build
version: 1.0.0
title: Build
steps:
  - {id: take, title: Take, inputs: [report], evidence: {required: false, kind: path}, next: []}
";

/// The repository with `research@1.0.0` handing `find`'s report to `build@1.0.0`'s `take`, and a second change `b`.
fn handoff_repo() -> TempDir {
    let dir = repo_files(
        "",
        &[
            ("workflows/research/1.0.0.yaml", RESEARCH),
            ("workflows/build/1.0.0.yaml", BUILD),
        ],
    );
    let r = dir.path();
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "b",
            "--subject",
            "s",
            "--title",
            "B",
        ],
    );
    write(r, ".canon/changes/b/brief.md", &brief(""));
    dir
}

/// `canon workflows done <change> --workflow <workflow> --step <step> [--from <from>]`, and the event id it wrote.
fn done_in(r: &Path, change: &str, workflow: &str, step: &str, from: Option<&str>) -> Output {
    let mut args = vec![
        "workflows",
        "done",
        change,
        "--workflow",
        workflow,
        "--step",
        step,
    ];
    if let Some(from) = from {
        args.extend(["--from", from]);
    }
    run(r, &args)
}

fn event_id(out: &Output) -> String {
    assert_ok(out)["data"]["event"]["event_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// workflow.handoff.01 (F10): the receiving step's first `done` carrying the handing step's current `done` is accepted.
#[test]
fn workflow_handoff_01_a_receiving_done_with_the_current_handing_event_is_accepted() {
    let dir = handoff_repo();
    let r = dir.path();
    let handed = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    let body = assert_ok(&done_in(r, "b", "build@1.0.0", "take", Some(&handed)));
    assert_eq!(body["data"]["event"]["from"], handed.as_str());
}

/// workflow.handoff.02 (F10, failure path): the receiving step's first `done` without `--from` is refused in a change
/// that follows the handing workflow.
#[test]
fn workflow_handoff_02_a_receiving_done_without_from_is_refused() {
    let dir = handoff_repo();
    let r = dir.path();
    let _ = event_id(&done_in(r, "b", "research@1.0.0", "find", None));
    let before = state(r);
    let out = done_in(r, "b", "build@1.0.0", "take", None);
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_HANDOFF_REQUIRED".into(),
            "WORKFLOW_HANDOFF_MISSING".into()
        ),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
}

/// workflow.handoff.03 (F10, failure path): `--from` naming an event of a step that does not hand to the receiving step
/// is refused.
#[test]
fn workflow_handoff_03_a_from_of_the_wrong_step_is_refused() {
    let dir = handoff_repo();
    let r = dir.path();
    let _ = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    let note = event_id(&done_in(r, "a", "research@1.0.0", "note", None));
    let before = state(r);
    let out = done_in(r, "b", "build@1.0.0", "take", Some(&note));
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "WORKFLOW_HANDOFF_INVALID".into(),
            "WORKFLOW_HANDOFF_WRONG_SOURCE".into()
        ),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
}

/// `research@1.0.0` with a `scope` step before `find` (a second `done` of `scope` reopens `find`) and an independent
/// verification of `find` by the workflow role `rev`.
const RESEARCH_REVISED: &str = "schema: workflow/1
id: research
version: 1.0.0
title: Research
steps:
  - {id: scope, title: Scope, evidence: {required: false, kind: path}, next: [find]}
  - id: find
    title: Find
    outputs: [report]
    handsTo: [{workflow: build@1.0.0, step: take, output: report}]
    verify: {role: rev}
    evidence: {required: false, kind: path}
    next: [note]
  - {id: note, title: Note, evidence: {required: false, kind: path}, next: []}
";

/// The receiving step's first `done` with `--from <stale>` is refused as stale, and writes nothing.
fn assert_stale(r: &Path, stale: &str) {
    let before = state(r);
    let out = done_in(r, "b", "build@1.0.0", "take", Some(stale));
    assert_eq!(
        refusal(&out),
        (Some(2), "WORKFLOW_HANDOFF_STALE".into(), String::new()),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
}

/// workflow.handoff.04 (F10, failure path): `--from` naming a handing `done` that was since reopened, superseded by a
/// later `done` of the same step, or failed its verification is stale.
#[test]
fn workflow_handoff_04_a_reopened_superseded_or_failed_handing_event_is_stale() {
    // superseded
    let dir = handoff_repo();
    let r = dir.path();
    let first = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    let second = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    assert_stale(r, &first);
    assert_ok(&done_in(r, "b", "build@1.0.0", "take", Some(&second)));

    let dir = repo_files(
        "",
        &[
            ("workflows/research/1.0.0.yaml", RESEARCH_REVISED),
            ("workflows/build/1.0.0.yaml", BUILD),
        ],
    );
    let r = dir.path();
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "b",
            "--subject",
            "s",
            "--title",
            "B",
        ],
    );
    write(r, ".canon/changes/b/brief.md", &brief(""));
    // reopened: a second `done` of `scope` reopens `find`, which no later `done` settles
    assert_ok(&done_in(r, "a", "research@1.0.0", "scope", None));
    let reopened = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    assert_ok(&done_in(r, "a", "research@1.0.0", "scope", None));
    assert_eq!(
        statuses(r, "research@1.0.0")
            .into_iter()
            .find(|(step, _)| step == "find")
            .map(|(_, status)| status),
        Some("reopened".to_string())
    );
    assert_stale(r, &reopened);
    // failed verification: `find` done again, then verified `fail` by the reviewer
    let failed = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    assert_ok(&run_as(
        r,
        "rev-1",
        "s-rev",
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            "research@1.0.0",
            "--step",
            "find",
            "--result",
            "fail",
            "--workflow-role",
            "rev",
        ],
    ));
    assert_stale(r, &failed);
}

/// workflow.handoff.05 (F10, failure path): `workflows check` refuses a `handsTo` naming a missing workflow, step or
/// output, and a cycle of `handsTo` edges.
#[test]
fn workflow_handoff_05_bad_or_cyclic_hands_to_fail_the_check() {
    const RES: &str = "workflows/research/1.0.0.yaml";
    const BLD: &str = "workflows/build/1.0.0.yaml";
    for (from, to, pointer) in [
        (
            "workflow: build@1.0.0",
            "workflow: build@2.0.0",
            "/steps/0/handsTo/0/workflow",
        ),
        ("step: take", "step: give", "/steps/0/handsTo/0/step"),
        (
            "output: report}",
            "output: summary}",
            "/steps/0/handsTo/0/output",
        ),
    ] {
        let research = RESEARCH.replace(from, to);
        let problems = problems_of(&[(RES, &research), (BLD, BUILD)], "");
        assert!(names(&problems, RES, pointer), "{to}: {problems:?}");
    }
    let back = BUILD.replace(
        "inputs: [report],",
        "inputs: [report], outputs: [plan], handsTo: [{workflow: research@1.0.0, step: find, output: plan}],",
    );
    let problems = problems_of(&[(RES, RESEARCH), (BLD, &back)], "");
    assert!(
        problems
            .iter()
            .any(|(_, p, m)| p.ends_with("/handsTo") && m.contains('→')),
        "{problems:?}"
    );
}

/// Helper: prepare a repo with a subject `s` in `verifying`, approved brief on change `a`, happy+failure scenarios
/// with passing evidence and distinct-actor reviews so the ONLY thing left to test on `subjects move s --to shipped`
/// is the workflow completion guard.
fn ready_to_ship_repo(extra_config: &str, files: &[(&str, &str)], brief_fm: &str) -> TempDir {
    let dir = bare();
    let r = dir.path();
    append_config(r, &format!("workflows:\n  root: workflows\n{extra_config}"));
    write(r, "workflows/delivery/1.0.0.yaml", DELIVERY);
    for (rel, body) in files {
        write(r, rel, body);
    }
    ok(r, &["workflows", "lock"]);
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
    write(r, ".canon/changes/a/brief.md", &brief(brief_fm));
    if !brief_fm.is_empty() {
        // Brief carries workflow/step frontmatter; settle prerequisite if needed when required mode checks it.
    }
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.01",
            "--title",
            "Valid sign-in opens catalog",
            "--subject",
            "s",
            "--flow",
            "F1",
            "--case",
            "happy",
        ],
    );
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.02",
            "--title",
            "Invalid sign-in refused",
            "--subject",
            "s",
            "--flow",
            "F1",
            "--case",
            "failure",
        ],
    );
    ok(r, &["inventory", "sync"]);
    write(
        r,
        "reports/junit.xml",
        r#"<testsuite>
  <testcase classname="cart" name="cart.add.01 valid sign in"/>
  <testcase classname="cart" name="cart.add.02 invalid sign in"/>
</testsuite>"#,
    );
    commit(r);
    // Approve brief directly (as human approver)
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Owner",
            "--note",
            "approved",
        ],
    );
    // Move subject proposed -> specced -> building (verifying comes after evidence+reviews)
    for st in ["specced", "building"] {
        ok(r, &["subjects", "move", "s", "--to", st]);
    }
    commit(r);
    dir
}

#[test]
fn workflow_gate_01_gate_check_fails_on_unlocked_or_broken_definition_even_with_zero_records() {
    let dir = repo();
    let r = dir.path();
    // Zero workflow events exist yet; add a new unlocked workflow file and verify gate check fails closed.
    write(
        r,
        "workflows/delivery/1.1.0.yaml",
        &DELIVERY.replace("version: 1.0.0", "version: 1.1.0"),
    );
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("WORKFLOW_UNLOCKED") && text(&out).contains("delivery@1.1.0"),
        "{}",
        text(&out)
    );

    // Locking removes the workflow violation (only fixture's uncovered cart.add.01 remains).
    ok(r, &["workflows", "lock"]);
    let clean = run(r, &["gate", "check"]);
    assert!(
        !text(&clean).contains("WORKFLOW_UNLOCKED") && !text(&clean).contains("delivery@1.1.0"),
        "{}",
        text(&clean)
    );
}

#[test]
fn workflow_gate_02_subjects_move_to_shipped_refuses_incomplete_unverified_reopened_steps_unwaivably()
 {
    const VERIFY_WF: &str = "schema: workflow/1
id: gated
version: 1.0.0
title: Gated Delivery
steps:
  - id: plan
    title: Plan
    evidence: {required: false, kind: path}
    next: [writing]
  - id: writing
    title: UX Writing
    evidence: {required: true, kind: command}
    role: [writer]
    verify: {role: reviewer, independent: true}
    next: [ship]
  - id: ship
    title: Ship
    evidence: {required: false, kind: path}
    next: []
";
    let dir = ready_to_ship_repo(
        "  required: true\n",
        &[("workflows/gated/1.0.0.yaml", VERIFY_WF)],
        "---\nworkflow: gated@1.0.0\nstep: plan\n---\n",
    );
    let r = dir.path();
    // Add evidence & reviews tagged at plan (requires: []) so evidence/review guards are satisfied.
    for sid in ["cart.add.01", "cart.add.02"] {
        ok(
            r,
            &[
                "evidence",
                "add",
                "--scenario",
                sid,
                "--role",
                "implementer",
                "--report",
                "junit:reports/junit.xml",
                "--workflow",
                "gated@1.0.0",
                "--step",
                "plan",
            ],
        );
        ok(r, &["gate", "promote"]);
        let rev = run_as(
            r,
            "rev-1",
            "s-rev",
            &[
                "reviews",
                "scenario",
                sid,
                "--actor",
                "rev-1",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                ".canon/changes/a/brief.md",
                "--workflow",
                "gated@1.0.0",
                "--step",
                "plan",
            ],
        );
        assert!(rev.status.success(), "{}", text(&rev));
    }
    ok(r, &["gate", "promote"]);
    ok(r, &["subjects", "move", "s", "--to", "verifying"]);

    // 1. Only plan done — writing & ship pending -> subjects move --to shipped MUST refuse, even with --override-reason!
    assert_ok(&run_as(
        r,
        "impl-1",
        "s-impl",
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            "gated@1.0.0",
            "--step",
            "plan",
        ],
    ));
    ok(r, &["gate", "promote"]);
    let refused = run(
        r,
        &[
            "subjects",
            "move",
            "s",
            "--to",
            "shipped",
            "--override-reason",
            "trying to waive workflow",
        ],
    );
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert!(
        text(&refused).contains("writing") && text(&refused).contains("ship"),
        "{}",
        text(&refused)
    );

    // 2. writing done but NOT verified (awaiting verification) -> still refused!
    assert_ok(&run_as(
        r,
        "impl-1",
        "s-impl",
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            "gated@1.0.0",
            "--step",
            "writing",
            "--evidence",
            "echo copy-ok",
            "--workflow-role",
            "writer",
        ],
    ));
    ok(r, &["gate", "promote"]);
    let unverified = run(r, &["subjects", "move", "s", "--to", "shipped"]);
    assert_eq!(unverified.status.code(), Some(2), "{}", text(&unverified));
    assert!(
        text(&unverified).contains("awaiting verification"),
        "{}",
        text(&unverified)
    );

    // 3. Independent verify pass + ship done -> subjects move --to shipped SUCCEEDS and gate check is clean!
    assert_ok(&run_as(
        r,
        "rev-1",
        "s-rev",
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            "gated@1.0.0",
            "--step",
            "writing",
            "--result",
            "pass",
            "--workflow-role",
            "reviewer",
        ],
    ));
    assert_ok(&run_as(
        r,
        "impl-1",
        "s-impl",
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            "gated@1.0.0",
            "--step",
            "ship",
        ],
    ));
    ok(r, &["gate", "promote"]);
    let shipped = run(r, &["subjects", "move", "s", "--to", "shipped"]);
    assert!(shipped.status.success(), "{}", text(&shipped));
    let clean = run(r, &["gate", "check"]);
    assert_eq!(clean.status.code(), Some(0), "{}", text(&clean));

    // 4. Failing verify after shipping reopens writing -> canon gate check MUST fail on the shipped subject!
    assert_ok(&run_as(
        r,
        "rev-1",
        "s-rev",
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            "gated@1.0.0",
            "--step",
            "writing",
            "--result",
            "fail",
            "--workflow-role",
            "reviewer",
        ],
    ));
    ok(r, &["gate", "promote"]);
    let regressed = run(r, &["gate", "check"]);
    assert_eq!(regressed.status.code(), Some(1), "{}", text(&regressed));
    assert!(
        text(&regressed).contains("reopened") && text(&regressed).contains("writing"),
        "{}",
        text(&regressed)
    );
}

#[test]
fn workflow_gate_03_gate_check_catches_tampered_unapproved_skip_and_self_verify_in_ledger() {
    let dir = repo();
    let r = dir.path();
    assert_ok(&done(r, "plan", &[]));
    ok(r, &["gate", "promote"]);
    // Forge a workflow_event directly in the ledger skipping non-skippable `build`!
    let wf_dir = r.join(".canon/ledger/kind=workflow_event");
    let existing: Vec<PathBuf> = std::fs::read_dir(&wf_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(existing.len(), 1);
    let mut body: Value = serde_json::from_slice(&std::fs::read(&existing[0]).unwrap()).unwrap();
    body["event_id"] = Value::String("01MA2FYRCGRZ6CCZC833SK8JZZ".into());
    body["seq"] = Value::from(2);
    body["step"] = Value::String("build".into());
    body["event"] = Value::String("skip".into());
    body["rationale"] = Value::String("forged skip".into());
    canon_store::seal_record(canon_model::RecordKind::WorkflowEvent, &mut body)
        .expect("seal forged workflow_event");
    let name = canon_store::partition::resolve_name(canon_model::RecordKind::WorkflowEvent, &body)
        .expect("canonical name");
    let forged_path = r
        .join(".canon/ledger")
        .join(name.relative_path("workflow_event", "json"));
    std::fs::write(&forged_path, serde_json::to_vec_pretty(&body).unwrap()).unwrap();
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("WORKFLOW_STEP_NOT_SKIPPABLE"),
        "{}",
        text(&out)
    );
}

#[test]
fn workflow_gate_04_subjects_move_requires_scale_judgement_and_legacy_shipped_stays_clean() {
    const SCALE: &str = "schema: scale/1
version: 1.0.0
levels:
  - id: full
    title: Full
    criteria:
      - id: ui
        text: Touches UI?
        yes: true
    always: [delivery@1.0.0]
    steps: all
";
    // First ship a legacy subject BEFORE workflows are enabled.
    let dir = bare();
    let r = dir.path();
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "legacy",
            "--subject",
            "s",
            "--title",
            "Legacy",
        ],
    );
    write(r, ".canon/changes/legacy/brief.md", &brief(""));
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.01",
            "--title",
            "Valid sign-in",
            "--subject",
            "s",
            "--flow",
            "F1",
            "--case",
            "happy",
        ],
    );
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.02",
            "--title",
            "Invalid sign-in",
            "--subject",
            "s",
            "--flow",
            "F1",
            "--case",
            "failure",
        ],
    );
    ok(r, &["inventory", "sync"]);
    write(
        r,
        "reports/junit.xml",
        r#"<testsuite>
  <testcase classname="cart" name="cart.add.01 valid"/>
  <testcase classname="cart" name="cart.add.02 invalid"/>
</testsuite>"#,
    );
    commit(r);
    ok(
        r,
        &[
            "briefs",
            "approve",
            "legacy",
            "--approver",
            "Owner",
            "--note",
            "ok",
        ],
    );
    for sid in ["cart.add.01", "cart.add.02"] {
        ok(
            r,
            &[
                "evidence",
                "add",
                "--scenario",
                sid,
                "--role",
                "implementer",
                "--report",
                "junit:reports/junit.xml",
            ],
        );
        ok(r, &["gate", "promote"]);
        let rev = run_as(
            r,
            "rev-1",
            "s-rev",
            &[
                "reviews",
                "scenario",
                sid,
                "--actor",
                "rev-1",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                ".canon/changes/legacy/brief.md",
            ],
        );
        assert!(rev.status.success(), "{}", text(&rev));
    }
    ok(r, &["gate", "promote"]);
    for st in ["specced", "building", "verifying", "shipped"] {
        ok(r, &["subjects", "move", "s", "--to", st]);
    }

    // Now turn on workflows.required: true + scale — historical shipped subject `s` stays clean in `gate check`!
    append_config(
        r,
        "workflows:\n  root: workflows\n  scale: scale.yaml\n  required: true\n",
    );
    write(r, "workflows/delivery/1.0.0.yaml", DELIVERY);
    write(r, "scale.yaml", SCALE);
    ok(r, &["workflows", "lock"]);
    let clean = run(r, &["gate", "check"]);
    assert_eq!(clean.status.code(), Some(0), "{}", text(&clean));

    // A NEW subject `s2` with no scale judgement MUST be refused on `subjects move s2 --to shipped`!
    ok(
        r,
        &[
            "subjects", "create", "--id", "s2", "--domain", "dev", "--title", "S2",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "new-chg",
            "--subject",
            "s2",
            "--title",
            "New",
        ],
    );
    write(r, ".canon/changes/new-chg/brief.md", &brief(""));
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.new.01",
            "--title",
            "New happy",
            "--subject",
            "s2",
            "--flow",
            "F1",
            "--case",
            "happy",
        ],
    );
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.new.02",
            "--title",
            "New fail",
            "--subject",
            "s2",
            "--flow",
            "F1",
            "--case",
            "failure",
        ],
    );
    ok(r, &["inventory", "sync"]);
    write(
        r,
        "reports/junit2.xml",
        r#"<testsuite>
  <testcase classname="cart" name="cart.new.01 happy"/>
  <testcase classname="cart" name="cart.new.02 fail"/>
</testsuite>"#,
    );
    commit(r);
    // Approve brief directly (temporarily turning off required to test unconditional ship guard even with 0 workflow records)
    // Actually brief approval checks workflow tag under required:true, so judge + done plan to prove missing remaining steps, OR test zero workflow records when scale is absent.
    // Here we test missing scale judgement directly on `subjects move s2 --to shipped` after moving through verifying:
    ok(r, &["subjects", "move", "s2", "--to", "specced"]);
    ok(r, &["subjects", "move", "s2", "--to", "building"]);
    ok(
        r,
        &[
            "subjects",
            "move",
            "s2",
            "--to",
            "verifying",
            "--override-reason",
            "pre-ship review waiver",
        ],
    );
    let refused = run(r, &["subjects", "move", "s2", "--to", "shipped"]);
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert!(
        text(&refused).contains("WORKFLOW_SCALE_REQUIRED"),
        "{}",
        text(&refused)
    );
}

// ------------------------------------------------------------------------------------------------ required branches

/// `split@1.0.0`: `plan` splits into the branch `web`, `publish` and the branch `cli`, every step required.
const SPLIT: &str = "schema: workflow/1
id: split
version: 1.0.0
title: Split
steps:
  - {id: plan, title: Plan, evidence: {required: false, kind: path}, next: [web, cli]}
  - {id: web, title: Web, evidence: {required: false, kind: path}, next: [publish]}
  - {id: publish, title: Publish, evidence: {required: false, kind: path}, next: []}
  - {id: cli, title: Command, evidence: {required: false, kind: path}, next: []}
";

const SPLIT_FILE: &str = "workflows/split/1.0.0.yaml";

/// `fork`: its branch `web` can lead back to it and also has an end of its own.
const WAY_BACK: &str = "schema: workflow/1
id: split
version: 1.0.0
title: Split
steps:
  - {id: start, title: Start, evidence: {required: false, kind: path}, next: [fork]}
  - {id: fork, title: Fork, evidence: {required: false, kind: path}, next: [web, cli]}
  - {id: web, title: Web, evidence: {required: false, kind: path}, next: [review]}
  - {id: review, title: Review, evidence: {required: false, kind: path}, next: [fork, publish]}
  - {id: publish, title: Publish, evidence: {required: false, kind: path}, next: []}
  - {id: cli, title: Command, evidence: {required: false, kind: path}, next: []}
";

/// `fork`: both branches can return to `start`, a step every path to `fork` passes.
const BOTH_BACK: &str = "schema: workflow/1
id: split
version: 1.0.0
title: Split
steps:
  - {id: start, title: Start, evidence: {required: false, kind: path}, next: [fork]}
  - {id: fork, title: Fork, evidence: {required: false, kind: path}, next: [web, cli]}
  - {id: web, title: Web, evidence: {required: false, kind: path}, next: [start, publish]}
  - {id: publish, title: Publish, evidence: {required: false, kind: path}, next: []}
  - {id: cli, title: Command, evidence: {required: false, kind: path}, next: [start, release]}
  - {id: release, title: Release, evidence: {required: false, kind: path}, next: []}
";

/// `check` can return to `draft`, send the work to `fix`, which only leads back, or end at `ship`.
const REPAIR: &str = "schema: workflow/1
id: split
version: 1.0.0
title: Split
steps:
  - {id: draft, title: Draft, evidence: {required: false, kind: path}, next: [check]}
  - {id: check, title: Check, evidence: {required: false, kind: path}, next: [draft, fix, ship]}
  - {id: fix, title: Fix, evidence: {required: false, kind: path}, next: [check]}
  - {id: ship, title: Ship, evidence: {required: false, kind: path}, next: []}
";

/// The two branches of `plan` meet at `merge`.
const JOINED: &str = "schema: workflow/1
id: split
version: 1.0.0
title: Split
steps:
  - {id: plan, title: Plan, evidence: {required: false, kind: path}, next: [web, cli]}
  - {id: web, title: Web, evidence: {required: false, kind: path}, next: [merge]}
  - {id: cli, title: Command, evidence: {required: false, kind: path}, next: [merge]}
  - {id: merge, title: Merge, evidence: {required: false, kind: path}, next: [ship]}
  - {id: ship, title: Ship, evidence: {required: false, kind: path}, next: []}
";

/// [`SPLIT`] with the branch `web` wholly skippable.
fn web_skippable() -> String {
    SPLIT
        .replace("title: Web,", "title: Web, skippable: true,")
        .replace("title: Publish,", "title: Publish, skippable: true,")
}

/// `split@1.0.0` of `body` is refused for one thing, at `pointer`, in a message that names every step of `ids`.
fn assert_branches_refused(body: &str, pointer: &str, ids: &[&str]) {
    let problems = problems_of(&[(SPLIT_FILE, body)], "");
    let [(file, at, message)] = problems.as_slice() else {
        panic!("one problem expected: {problems:?}")
    };
    assert_eq!(
        (file.as_str(), at.as_str()),
        (SPLIT_FILE, pointer),
        "{message}"
    );
    for id in ids {
        assert!(message.contains(&format!("`{id}`")), "{id}: {message}");
    }
}

/// `split@1.0.0` of `body` is locked by `workflows lock`, and `workflows check` then reports nothing.
fn assert_locks_clean(body: &str) {
    let dir = repo();
    let r = dir.path();
    write(r, SPLIT_FILE, body);
    ok(r, &["workflows", "lock"]);
    let checked = ok(r, &["workflows", "check"]);
    assert_eq!(checked["data"]["problems"], serde_json::json!([]));
    assert_eq!(checked["data"]["warnings"], serde_json::json!([]));
}

/// The (file, pointer) of each problem `workflows check` refuses `r` with; `workflows lock` then changes nothing.
fn refused_and_not_locked(r: &Path) -> Vec<(String, String)> {
    let out = run(r, &["workflows", "check"]);
    assert_eq!(
        (out.status.code(), refusal(&out).1.as_str()),
        (Some(1), "WORKFLOW_CHECK_FAILED"),
        "{}",
        text(&out)
    );
    let problems = json(&out)["data"]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["file"].as_str().unwrap().to_string(),
                p["pointer"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let before = state(r);
    let out = run(r, &["workflows", "lock"]);
    assert_eq!(
        (out.status.code(), refusal(&out).1.as_str()),
        (Some(1), "WORKFLOW_CHECK_FAILED"),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
    problems
}

/// Lock `split@1.0.0` of `r` as it stands, as a canon without the branch rule did: `workflows lock` refuses to, so its
/// line takes the digest `workflows check` reports.
fn lock_as_it_stands(r: &Path) {
    let checked = json(&run(r, &["workflows", "check"]));
    let digest = checked["data"]["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["workflow"] == "split@1.0.0")
        .unwrap_or_else(|| panic!("no split@1.0.0 in {checked}"))["digest"]
        .as_str()
        .unwrap();
    let path = r.join(".canon/workflows.lock");
    let mut lock = std::fs::read_to_string(&path).unwrap();
    lock.push_str(&format!("split@1.0.0 {digest}\n"));
    std::fs::write(path, lock).unwrap();
}

/// The one warning `workflows check` of `r` passes with, as (file, pointer, message).
fn one_branch_warning(r: &Path) -> (String, String, String) {
    let checked = ok(r, &["workflows", "check"]);
    assert_eq!(checked["data"]["problems"], serde_json::json!([]));
    assert_eq!(
        checked["meta"]["warnings"][0]["code"], "WORKFLOW_BRANCHES_REQUIRED",
        "{checked}"
    );
    let warnings = checked["data"]["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{checked}");
    let field = |key: &str| warnings[0][key].as_str().unwrap().to_string();
    (field("file"), field("pointer"), field("message"))
}

/// workflow.branches.01 (F1, failure path): two separate branches that each hold a required step are refused, the
/// splitting step, the branches and their required steps named, and `workflows lock` locks nothing.
#[test]
fn workflow_branches_01_two_required_branches_are_refused_and_nothing_is_locked() {
    assert_branches_refused(SPLIT, "/steps/0/next", &["plan", "web", "publish", "cli"]);
    let dir = repo();
    let r = dir.path();
    write(r, SPLIT_FILE, SPLIT);
    assert_eq!(
        refused_and_not_locked(r),
        vec![(SPLIT_FILE.to_string(), "/steps/0/next".to_string())]
    );
}

/// workflow.branches.02 (F1, failure path): a way back does not make a branch a loop when it can also end, and two
/// branches that return to the same earlier step stay separate.
#[test]
fn workflow_branches_02_a_way_back_does_not_excuse_a_branch_that_can_end() {
    assert_branches_refused(
        WAY_BACK,
        "/steps/1/next",
        &["fork", "web", "review", "publish", "cli"],
    );
    assert_branches_refused(
        BOTH_BACK,
        "/steps/1/next",
        &["fork", "web", "publish", "cli", "release"],
    );
}

/// workflow.branches.03 (F1): one branch wholly skippable passes and locks; one required step left in it is refused.
#[test]
fn workflow_branches_03_a_wholly_skippable_branch_passes_and_locks() {
    assert_locks_clean(&web_skippable());
    assert_branches_refused(
        &SPLIT.replace("title: Web,", "title: Web, skippable: true,"),
        "/steps/0/next",
        &["plan", "web", "publish", "cli"],
    );
}

/// workflow.branches.04 (F1): a way to an earlier step and a required repair step that only leads back are loops and
/// pass; the repair step given an end of its own is a second branch and is refused.
#[test]
fn workflow_branches_04_a_loop_and_a_repair_step_that_only_leads_back_pass() {
    assert_locks_clean(REPAIR);
    let ended = REPAIR.replace(
        "next: [check]}\n  - {id: ship",
        "next: [check, drop]}\n  - {id: drop, title: Drop, evidence: {required: false, kind: path}, next: []}\n  - {id: ship",
    );
    assert_branches_refused(&ended, "/steps/1/next", &["check", "fix", "drop", "ship"]);
}

/// workflow.branches.05 (F1): required branches that join later are a parallel split and pass; the same branches ending
/// apart are refused.
#[test]
fn workflow_branches_05_required_branches_that_join_later_pass() {
    assert_locks_clean(JOINED);
    let apart = JOINED.replace(
        "title: Command, evidence: {required: false, kind: path}, next: [merge]}",
        "title: Command, evidence: {required: false, kind: path}, next: [report]}\n  - {id: report, title: Report, evidence: {required: false, kind: path}, next: []}",
    );
    assert_branches_refused(
        &apart,
        "/steps/0/next",
        &["plan", "web", "merge", "ship", "cli", "report"],
    );
}

/// workflow.branches.06 (F1, failure path): an extending workflow that creates the shape is refused, whether it adds
/// the branch or only makes a step of an inherited one required.
#[test]
fn workflow_branches_06_an_extending_workflow_that_creates_the_shape_is_refused() {
    const CHILD: &str = "workflows/child/1.0.0.yaml";
    let added = repo_files("", &[("workflows/org/1.0.0.yaml", ORG)]);
    let r = added.path();
    write(
        r,
        CHILD,
        "schema: workflow/1\nid: child\nversion: 1.0.0\ntitle: Child\nextends: org@1.0.0\nsteps:\n  - {id: docs, title: Docs, after: release, requires: [intake], next: [], evidence: {required: false, kind: path}}\n  - {id: intake, override: true, next: [design, docs]}\n",
    );
    assert_eq!(
        refused_and_not_locked(r),
        vec![(CHILD.to_string(), "/steps/1/next".to_string())]
    );

    let skippable = web_skippable();
    let required = repo_files("", &[(SPLIT_FILE, &skippable)]);
    let r = required.path();
    write(
        r,
        CHILD,
        "schema: workflow/1\nid: child\nversion: 1.0.0\ntitle: Child\nextends: split@1.0.0\nsteps:\n  - {id: publish, override: true, skippable: false}\n",
    );
    assert_eq!(
        refused_and_not_locked(r),
        vec![(CHILD.to_string(), "/steps".to_string())]
    );
}

/// workflow.branches.07 (F1): an extending workflow that makes its parent's branch skippable passes and locks; only the
/// locked parent is still reported.
#[test]
fn workflow_branches_07_an_extending_workflow_that_makes_a_branch_skippable_passes() {
    let dir = repo();
    let r = dir.path();
    write(r, SPLIT_FILE, SPLIT);
    lock_as_it_stands(r);
    write(
        r,
        "workflows/child/1.0.0.yaml",
        "schema: workflow/1\nid: child\nversion: 1.0.0\ntitle: Child\nextends: split@1.0.0\nsteps:\n  - {id: web, override: true, skippable: true}\n  - {id: publish, override: true, skippable: true}\n",
    );
    ok(r, &["workflows", "lock"]);
    let (file, pointer, _) = one_branch_warning(r);
    assert_eq!(
        (file.as_str(), pointer.as_str()),
        (SPLIT_FILE, "/steps/0/next")
    );
}

/// workflow.branches.08 (F1): a version already locked in the shape is warned about, naming the same steps, and stays in
/// use: the check exits 0, a step is recorded, and a corrected new version locks.
#[test]
fn workflow_branches_08_a_locked_version_is_warned_about_and_stays_in_use() {
    let dir = repo();
    let r = dir.path();
    write(r, SPLIT_FILE, SPLIT);
    lock_as_it_stands(r);

    let (file, pointer, message) = one_branch_warning(r);
    assert_eq!(
        (file.as_str(), pointer.as_str()),
        (SPLIT_FILE, "/steps/0/next")
    );
    for id in ["plan", "web", "publish", "cli"] {
        assert!(message.contains(&format!("`{id}`")), "{id}: {message}");
    }
    assert_ok(&run(
        r,
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            "split@1.0.0",
            "--step",
            "plan",
        ],
    ));
    assert_eq!(
        statuses(r, "split@1.0.0")[0],
        ("plan".to_string(), "done".to_string())
    );

    write(
        r,
        "workflows/split/1.1.0.yaml",
        &web_skippable().replace("version: 1.0.0", "version: 1.1.0"),
    );
    ok(r, &["workflows", "lock"]);
    let lock = std::fs::read_to_string(r.join(".canon/workflows.lock")).unwrap();
    assert!(lock.contains("\nsplit@1.1.0 sha256:"), "{lock}");
    assert_eq!(one_branch_warning(r).0, SPLIT_FILE);
}

// ------------------------------------------------------------------------------------------------ advisory mode (0.62)

/// The codes of `meta.warnings`.
fn warned(body: &Value) -> Vec<&str> {
    body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w["code"].as_str())
        .collect()
}

/// How often `canon gate check` names a step of change `a` in `data.<list>`.
fn step_problems(r: &Path, list: &str, step: &str) -> usize {
    let subject = format!("workflow a:{WF}:{step}");
    json(&run(r, &["gate", "check"]))["data"][list]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["subject"] == subject.as_str())
        .count()
}

/// The reasons the record of `step` was let past.
fn passed(r: &Path, step: &str) -> Vec<String> {
    of_kind(r, "workflow_event")
        .iter()
        .filter(|e| e["step"] == step)
        .flat_map(|e| e["advisory"]["passed"].as_array().into_iter().flatten())
        .map(|p| p["reason"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// gate.advisory.13 (F3): a step done before the one it requires is written, warns and carries the note; once the first step is done
/// nothing is left to ask. The first step, which passed nothing, carries no note.
#[test]
fn gate_advisory_13_a_step_done_out_of_order_is_written_and_says_so() {
    let dir = repo();
    let r = dir.path();
    let before = state(r);
    let out = done(r, "build", &["--evidence", "cargo test"]);
    assert_eq!(refusal(&out).2, "WORKFLOW_STEP_OUT_OF_ORDER");
    assert_eq!(state(r), before);

    advisory::set_mode(r, 10, 0);
    let body = assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
    // `plan` leads to `build`, so taking `build` up first is said of as that too
    assert_eq!(
        warned(&body),
        ["WORKFLOW_STEP_CONFLICT", "WORKFLOW_BUILD_EARLY"],
        "{body}"
    );
    assert_eq!(passed(r, "build"), ["WORKFLOW_STEP_OUT_OF_ORDER"]);
    assert_ok(&done(r, "plan", &[]));
    assert!(
        of_kind(r, "workflow_event")
            .iter()
            .all(|e| (e["step"] == "build") == e.get("advisory").is_some())
    );
    advisory::set_mode(r, -1, -10);
    assert_eq!(step_problems(r, "violations", "build"), 0);
}

/// gate.advisory.13 (F3): a record without the tag required mode asks for is written by every tagged command, with the note; checking a brief
/// is no write and answers as before.
#[test]
fn gate_advisory_13_untagged_records_are_written_in_required_mode() {
    let dir = repo_with("  required: true\n");
    let r = dir.path();
    let calls = tagged_calls(r);
    advisory::set_mode(r, 10, 0);
    let marked = |r: &Path| {
        records(r)
            .iter()
            .filter(|body| body.get("advisory").is_some())
            .count()
    };
    for call in &calls {
        let before = marked(r);
        let out = run_tagged(r, call, &[]);
        assert!(out.status.success(), "{:?}: {}", call.args, text(&out));
        assert!(
            warned(&json(&out)).contains(&"WORKFLOW_REQUIRED"),
            "{:?}",
            call.args
        );
        assert!(marked(r) > before, "{:?}", call.args);
    }
    assert_eq!(
        refusal(&run(r, &["briefs", "check", "a"])).1,
        "WORKFLOW_REQUIRED"
    );
}

/// gate.advisory.07 (F3, failure path): a self-verification and a wrong role are refused under the mode as without it, and nothing is
/// written.
#[test]
fn gate_advisory_07_who_may_act_is_never_softened() {
    let dir = verify_repo();
    let r = dir.path();
    advisory::set_mode(r, 10, 0);
    let before = state(r);
    assert_eq!(
        refusal(&do_write(r, Some("reviewer"))).2,
        "WORKFLOW_ROLE_MISMATCH"
    );
    assert_eq!(state(r), before);
    assert_ok(&do_write(r, Some("writer")));
    let before = state(r);
    assert_eq!(
        refusal(&verify(r, "impl-1", "s-impl", "reviewer", "pass")),
        (
            Some(2),
            "WORKFLOW_ROLE_DENIED".into(),
            "WORKFLOW_SELF_VERIFY".into()
        )
    );
    assert_eq!(state(r), before);
}

/// gate.advisory.22 (F5, failure path): a step skipped against its definition, or done without its evidence, under the mode is a warning while the
/// mode is on and a violation after it, as long as that is the step's latest record.
#[test]
fn gate_advisory_22_a_skipped_or_unevidenced_step_blocks_again_until_it_is_done() {
    for (reason, code) in [
        ("WORKFLOW_STEP_NOT_SKIPPABLE", "WORKFLOW_STEP_CONFLICT"),
        ("WORKFLOW_EVIDENCE_PATTERN", "WORKFLOW_EVIDENCE_INVALID"),
    ] {
        let dir = repo();
        let r = dir.path();
        assert_ok(&done(r, "plan", &[]));
        advisory::set_mode(r, 10, 0);
        let out = if code == "WORKFLOW_STEP_CONFLICT" {
            skip(r, "build", "later")
        } else {
            done(r, "build", &[])
        };
        assert_eq!(warned(&assert_ok(&out)), [code]);
        assert_eq!(passed(r, "build"), [reason]);
        assert!(step_problems(r, "warnings", "build") > 0, "{code}");
        assert_eq!(step_problems(r, "violations", "build"), 0, "{code}");
        advisory::set_mode(r, -1, -10);
        assert!(step_problems(r, "violations", "build") > 0, "{code}");
        assert_ok(&done(r, "build", &["--evidence", "cargo test"]));
        assert_eq!(step_problems(r, "violations", "build"), 0, "{code}");
    }
}

// ------------------------------------------------------------------------------------------------ demands (0.62.3)

const UI: &str = "schema: workflow/1
id: ui
version: 1.0.0
title: UI
steps:
  - {id: shoot, title: Shoot, evidence: {required: false, kind: path}, next: [read]}
  - {id: read, title: Read, requires: [], evidence: {required: false, kind: path}, next: []}
";
const NOTE: &str = "schema: workflow/1
id: note
version: 1.0.0
title: Note
steps:
  - {id: jot, title: Jot, evidence: {required: false, kind: path}, next: []}
";

/// `apps/**` requires `ui@1.0.0`, which the workflow role `lead` may waive.
const UI_TRIGGER: &str = "  triggers:
    - id: ui
      paths: [\"apps/**\"]
      require_workflows: [\"ui@1.0.0\"]
      waive_roles: [lead]
";

/// A committed repository with `delivery@1.0.0`, `ui@1.0.0` and its trigger, and no change.
fn ui_repo(extra: &str) -> TempDir {
    let dir = bare();
    let r = dir.path();
    append_config(
        r,
        &format!("workflows:\n  root: workflows\n{extra}{UI_TRIGGER}"),
    );
    write(r, "workflows/delivery/1.0.0.yaml", DELIVERY);
    write(r, "workflows/ui/1.0.0.yaml", UI);
    ok(r, &["workflows", "lock"]);
    commit(r);
    dir
}

fn create_change(r: &Path, id: &str) {
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            id,
            "--subject",
            "s",
            "--title",
            id,
        ],
    );
}

/// Write the brief of `id`, listing `touches`.
fn write_brief(r: &Path, id: &str, touches: &str) {
    let frontmatter = format!("---\ntouches: [{touches}]\n---\n");
    write(
        r,
        &format!(".canon/changes/{id}/brief.md"),
        &brief(&frontmatter),
    );
}

fn new_change(r: &Path, id: &str) {
    create_change(r, id);
    write_brief(r, id, "");
}

/// Edit the brief of `id`, so that the next range holds it.
fn edit_brief(r: &Path, id: &str) {
    let path = r.join(format!(".canon/changes/{id}/brief.md"));
    let body = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, format!("{body}\nNothing else.\n")).unwrap();
}

fn head(r: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(r)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Record `refs/remotes/origin/<HEAD → main>` at the commit checked out.
fn record_default_branch(r: &Path) {
    git(r, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(
        r,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
}

fn waive(r: &Path, change: &str, trigger: &str, role: &str) -> Output {
    run(
        r,
        &[
            "workflows",
            "waive",
            change,
            "--trigger",
            trigger,
            "--workflow-role",
            role,
            "--rationale",
            "copy only",
        ],
    )
}

fn waive_ui(r: &Path, change: &str) {
    assert_ok(&waive(r, change, "ui", "lead"));
}

/// Commit, then `canon gate check --diff <base>..HEAD`.
fn pr_check(r: &Path, base: &str) -> Output {
    commit(r);
    run(r, &["gate", "check", "--diff", &format!("{base}..HEAD")])
}

/// The workflow violations of a check: (subject, message).
fn demands(out: &Output) -> Vec<(String, String)> {
    json(out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("{}", text(out)))
        .iter()
        .filter_map(|v| {
            let subject = v["subject"].as_str().unwrap();
            subject.starts_with("workflow ").then(|| {
                (
                    subject.to_string(),
                    v["message"].as_str().unwrap().to_string(),
                )
            })
        })
        .collect()
}

fn subjects(found: &[(String, String)]) -> Vec<&str> {
    found.iter().map(|(subject, _)| subject.as_str()).collect()
}

fn all_say(found: &[(String, String)], needle: &str) -> bool {
    !found.is_empty() && found.iter().all(|(_, message)| message.contains(needle))
}

/// The changes whose waivers a check names.
fn waivers_named(out: &Output) -> Vec<String> {
    json(out)["data"]["waivedRequirements"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| w["change"].as_str().unwrap().to_string())
        .collect()
}

const UI_STEPS_B: [&str; 2] = ["workflow b:ui@1.0.0:shoot", "workflow b:ui@1.0.0:read"];
const UI_STEPS_C: [&str; 2] = ["workflow c:ui@1.0.0:shoot", "workflow c:ui@1.0.0:read"];

/// workflow.diff-gate.03 (F1, #381): one waiver, or every step on one change, answers a trigger for the whole pull
/// request, and the passing answer names the waiver.
#[test]
fn workflow_diff_gate_03_one_answer_serves_the_pull_request_and_a_waiver_is_named() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "b");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(
        json(&out)["data"]["waivedRequirements"],
        serde_json::json!([{"trigger": "ui", "change": "b", "role": "lead", "rationale": "copy only"}])
    );
    let plain = hermetic::canon()
        .args(["gate", "check", "--diff", &format!("{base}..HEAD")])
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    assert!(
        text(&plain).contains("ui: waived on `b` by lead — copy only"),
        "{}",
        text(&plain)
    );

    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "b", "ui@1.0.0", step, None));
    }
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(waivers_named(&out), [""; 0]);
}

/// workflow.diff-gate.04 (F1, failure path): no answer, or steps split between two changes, is reported.
#[test]
fn workflow_diff_gate_04_no_answer_or_a_split_answer_is_reported() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    let out = pr_check(r, &base);
    let found = demands(&out);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(subjects(&found), [UI_STEPS_B, UI_STEPS_C].concat());
    assert!(
        all_say(
            &found,
            "one change of this pull request with these steps, or a waiver, answers trigger `ui`"
        ),
        "{found:?}"
    );

    assert_ok(&done_in(r, "b", "ui@1.0.0", "shoot", None));
    assert_ok(&done_in(r, "c", "ui@1.0.0", "read", None));
    let out = pr_check(r, &base);
    assert_eq!(
        subjects(&demands(&out)),
        ["workflow b:ui@1.0.0:read", "workflow c:ui@1.0.0:shoot"],
        "{}",
        text(&out)
    );
}

/// workflow.diff-gate.05 (F1, failure path): the invariant's failure case. A waiver from an earlier slice covers no new
/// change, and a change whose brief lists the file answers for itself.
#[test]
fn workflow_diff_gate_05_an_earlier_waiver_and_a_listed_file_release_nothing() {
    let dir = ui_repo("");
    let r = dir.path();
    new_change(r, "b");
    waive_ui(r, "b");
    commit(r);
    let base = head(r);
    edit_brief(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    let out = pr_check(r, &base);
    let found = demands(&out);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(subjects(&found), UI_STEPS_C);
    assert!(
        all_say(
            &found,
            "the waiver on `b` was recorded before this pull request and covers `b` alone"
        ),
        "{found:?}"
    );

    waive_ui(r, "c");
    create_change(r, "d");
    write_brief(r, "d", "apps/view.txt");
    let out = pr_check(r, &base);
    assert_eq!(
        subjects(&demands(&out)),
        ["workflow d:ui@1.0.0:shoot", "workflow d:ui@1.0.0:read"],
        "{}",
        text(&out)
    );
}

/// workflow.diff-gate.06 (F2): a change that started nothing and lists no required file owes nothing once another change
/// answered.
#[test]
fn workflow_diff_gate_06_an_idle_change_owes_nothing_after_an_answer() {
    let dir = ui_repo("  required: true\n");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "b");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

/// workflow.diff-gate.07 (F2, failure path): a change's own unfinished workflow is still reported.
#[test]
fn workflow_diff_gate_07_started_work_stays_reported_after_an_answer() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    assert_ok(&done_in(r, "c", WF, "plan", None));
    waive_ui(r, "b");
    let out = pr_check(r, &base);
    let found = demands(&out);
    assert_eq!(
        subjects(&found),
        ["build", "check", "ship"].map(|step| format!("workflow c:{WF}:{step}")),
        "{}",
        text(&out)
    );
    assert!(
        found.iter().all(|(_, m)| !m.contains("answers trigger")),
        "{found:?}"
    );
}

/// workflow.diff-gate.08 (F3): what a merge of the default branch brought in is neither reported nor counted.
#[test]
fn workflow_diff_gate_08_a_merged_default_branch_is_no_part_of_the_pull_request() {
    let dir = ui_repo("");
    let r = dir.path();
    git(r, &["remote", "add", "origin", "../origin"]);
    create_change(r, "b");
    create_change(r, "m");
    commit(r);
    let base = head(r);
    record_default_branch(r);
    git(r, &["checkout", "-q", "-b", "pr"]);
    write_brief(r, "b", "");
    write(r, "apps/view.txt", "view\n");
    commit(r);
    git(r, &["checkout", "-q", "main"]);
    write_brief(r, "m", "");
    write(r, "apps/other.txt", "other\n");
    waive_ui(r, "m");
    commit(r);
    record_default_branch(r);
    git(r, &["checkout", "-q", "pr"]);
    git(r, &["merge", "-q", "--no-edit", "main"]);

    // The waiver the merge brought in answers nothing here.
    let out = pr_check(r, &base);
    assert_eq!(subjects(&demands(&out)), UI_STEPS_B, "{}", text(&out));

    waive_ui(r, "b");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(waivers_named(&out), ["b"]);
}

/// workflow.diff-gate.09 (F3, failure path): a finished change is not asked again; a trigger only finished changes could
/// answer is reported once.
#[test]
fn workflow_diff_gate_09_a_finished_change_is_not_reopened() {
    let dir = ui_repo("");
    let r = dir.path();
    new_change(r, "b");
    for step in ["plan", "build", "check", "ship"] {
        assert_ok(&run(
            r,
            &[
                "workflows",
                "done",
                "b",
                "--workflow",
                WF,
                "--step",
                step,
                "--evidence",
                "cargo test",
            ],
        ));
    }
    commit(r);
    let base = head(r);
    edit_brief(r, "b");
    write(r, "apps/view.txt", "view\n");
    let out = pr_check(r, &base);
    let found = demands(&out);
    assert_eq!(subjects(&found), ["workflow trigger:ui"], "{}", text(&out));
    assert!(
        all_say(&found, "finished before it and not asked again: `b`"),
        "{found:?}"
    );

    waive_ui(r, "b");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

/// workflow.diff-gate.10 (F3, failure path): with an `origin` whose default branch the clone does not record, one waiver
/// covers no other change.
#[test]
fn workflow_diff_gate_10_without_a_recorded_default_branch_each_change_answers() {
    let dir = ui_repo("");
    let r = dir.path();
    git(r, &["remote", "add", "origin", "../origin"]);
    let base = head(r);
    record_default_branch(r);
    git(r, &["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"]);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "b");
    let out = pr_check(r, &base);
    let found = demands(&out);
    assert_eq!(subjects(&found), UI_STEPS_C, "{}", text(&out));
    assert!(
        all_say(&found, "git remote set-head origin --auto"),
        "{found:?}"
    );

    git(
        r,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

/// The subject `s` shipped with its change `a`, under the `ui` trigger (and `extra` lines of `workflows`, with `files`).
fn shipped_ui_repo(extra: &str, files: &[(&str, &str)]) -> TempDir {
    let mut all = vec![("workflows/ui/1.0.0.yaml", UI)];
    all.extend_from_slice(files);
    let dir = ready_to_ship_repo(&format!("{extra}{UI_TRIGGER}"), &all, "");
    ship(dir.path());
    dir
}

/// Evidence and review of both scenarios of a [`ready_to_ship_repo`], then `s` moved to `shipped` and committed.
fn ship(r: &Path) {
    for sid in ["cart.add.01", "cart.add.02"] {
        ok(
            r,
            &[
                "evidence",
                "add",
                "--scenario",
                sid,
                "--role",
                "implementer",
                "--report",
                "junit:reports/junit.xml",
            ],
        );
        ok(r, &["gate", "promote"]);
        assert_ok(&run_as(
            r,
            "rev-1",
            "s-rev",
            &[
                "reviews",
                "scenario",
                sid,
                "--actor",
                "rev-1",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                ".canon/changes/a/brief.md",
            ],
        ));
    }
    ok(r, &["gate", "promote"]);
    for st in ["verifying", "shipped"] {
        ok(r, &["subjects", "move", "s", "--to", st]);
    }
    commit(r);
}

/// workflow.diff-gate.11 (F4): a new change under the shipped subject, or the reopened subject, gives a clean check.
#[test]
fn workflow_diff_gate_11_a_new_change_or_a_reopened_subject_counts() {
    let dir = shipped_ui_repo("", &[]);
    let r = dir.path();
    let base = head(r);
    new_change(r, "n");
    ok(r, &["gate", "promote"]);
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "n");
    let out = pr_check(r, &base);
    assert!(demands(&out).is_empty(), "{}", text(&out));
    assert_eq!(waivers_named(&out), ["n"]);

    let dir = shipped_ui_repo("", &[]);
    let r = dir.path();
    let base = head(r);
    ok(
        r,
        &[
            "subjects",
            "move",
            "s",
            "--to",
            "verifying",
            "--reason",
            "a later slice",
        ],
    );
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "a");
    let out = pr_check(r, &base);
    assert!(demands(&out).is_empty(), "{}", text(&out));
    assert_eq!(waivers_named(&out), ["a"]);
}

/// workflow.diff-gate.12 (F4, failure path, #347): a waiver on a change of a shipped subject leaves the trigger
/// reported, and the report names the change.
#[test]
fn workflow_diff_gate_12_a_shipped_subjects_change_is_named_as_not_counted() {
    let dir = shipped_ui_repo("", &[]);
    let r = dir.path();
    let base = head(r);
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "a");
    let out = pr_check(r, &base);
    let found = demands(&out);
    assert_eq!(subjects(&found), ["workflow trigger:ui"], "{}", text(&out));
    assert!(
        all_say(
            &found,
            "`a` is not counted because its subject `s` is shipped"
        ) && all_say(&found, "canon subjects move s --to verifying")
            && all_say(&found, "canon changes create"),
        "{found:?}"
    );
}

/// workflow.event.07 (F5): a waiver or a scale judgement says at once what it will not do.
#[test]
fn workflow_event_07_a_waiver_and_a_judgement_say_what_they_will_not_do() {
    let dir = shipped_ui_repo(
        "  scale: scale/1.0.0.yaml\n",
        &[("scale/1.0.0.yaml", SCALE)],
    );
    let r = dir.path();
    assert_ok(&done_in(r, "a", "ui@1.0.0", "shoot", None));
    let waived = assert_ok(&waive(r, "a", "ui", "lead"));
    assert_eq!(
        warned(&waived),
        [
            "WORKFLOW_SUBJECT_SHIPPED",
            "WORKFLOW_WAIVER_COVERS_PULL_REQUEST",
            "WORKFLOW_WAIVER_KEEPS_STEPS"
        ]
    );
    let judged = assert_ok(&judge(r, "full", &["touches-users=yes"]));
    assert_eq!(warned(&judged), ["WORKFLOW_SUBJECT_SHIPPED"]);
}

/// workflow.event.08 (F5, failure path): a refused waiver writes and warns nothing, and a change of an unshipped subject
/// gets no shipped-subject warning.
#[test]
fn workflow_event_08_a_refused_waiver_writes_and_warns_nothing() {
    let dir = ui_repo("");
    let r = dir.path();
    new_change(r, "b");
    let before = state(r);
    let refused = waive(r, "b", "ui", "intern");
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert_eq!(warned(&json(&refused)), [""; 0]);
    assert_eq!(state(r), before);
    let waived = assert_ok(&waive(r, "b", "ui", "lead"));
    assert_eq!(warned(&waived), ["WORKFLOW_WAIVER_COVERS_PULL_REQUEST"]);
}

/// workflow.handoff.06 (F6, #334): a change outside every handing workflow records the receiving step without `--from`.
#[test]
fn workflow_handoff_06_a_change_outside_the_handing_workflow_needs_no_from() {
    let dir = handoff_repo();
    let r = dir.path();
    let body = assert_ok(&done_in(r, "b", "build@1.0.0", "take", None));
    assert!(body["data"]["event"]["from"].is_null(), "{body}");
}

/// workflow.handoff.07 (F6, failure path): a change its brief puts in the handing workflow is refused without `--from`,
/// or with a wrong or outdated one.
#[test]
fn workflow_handoff_07_a_following_change_needs_a_current_from() {
    let dir = handoff_repo();
    let r = dir.path();
    write(
        r,
        ".canon/changes/b/brief.md",
        &brief("---\nworkflow: research@1.0.0\nstep: find\n---\n"),
    );
    let before = state(r);
    let out = done_in(r, "b", "build@1.0.0", "take", None);
    assert_eq!(
        refusal(&out).2,
        "WORKFLOW_HANDOFF_MISSING",
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before);
    let first = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    let second = event_id(&done_in(r, "a", "research@1.0.0", "find", None));
    assert_stale(r, &first);
    let note = event_id(&done_in(r, "a", "research@1.0.0", "note", None));
    let out = done_in(r, "b", "build@1.0.0", "take", Some(&note));
    assert_eq!(
        refusal(&out).2,
        "WORKFLOW_HANDOFF_WRONG_SOURCE",
        "{}",
        text(&out)
    );
    assert_ok(&done_in(r, "b", "build@1.0.0", "take", Some(&second)));
}

/// `apps/**` requires the workflows `required`, which `lead` may waive.
fn trigger_r(required: &str) -> String {
    format!(
        "  triggers:\n    - id: r\n      paths: [\"apps/**\"]\n      require_workflows: [{required}]\n      waive_roles: [lead]\n"
    )
}

/// Two workflows whose last step hands to the first step of the other.
fn mutual(id: &str, other: &str) -> String {
    format!(
        "schema: workflow/1\nid: {id}\nversion: 1.0.0\ntitle: {id}\nsteps:\n  - {{id: intake, title: Intake, inputs: [report], evidence: {{required: false, kind: path}}, next: [out]}}\n  - {{id: out, title: Out, outputs: [report], handsTo: [{{workflow: {other}@1.0.0, step: intake, output: report}}], evidence: {{required: false, kind: path}}, next: []}}\n"
    )
}

/// workflow.handoff.08 (F7, #326): a waived handing workflow asks for no `--from` and none of its steps, also when
/// another followed workflow hands to the step or two hand to each other.
#[test]
fn workflow_handoff_08_a_waived_handing_workflow_asks_for_nothing() {
    let survey = RESEARCH.replace("id: research", "id: survey");
    let dir = repo_files(
        &trigger_r("\"research@1.0.0\""),
        &[
            ("workflows/research/1.0.0.yaml", RESEARCH),
            ("workflows/survey/1.0.0.yaml", &survey),
            ("workflows/build/1.0.0.yaml", BUILD),
        ],
    );
    let r = dir.path();
    new_change(r, "b");
    assert_ok(&done_in(r, "b", "survey@1.0.0", "find", None));
    assert_ok(&waive(r, "b", "r", "lead"));
    assert_ok(&done_in(r, "b", "build@1.0.0", "take", None));
    let out = run(r, &["gate", "check", "--change", "b"]);
    assert!(
        demands(&out)
            .iter()
            .all(|(subject, _)| !subject.contains("research@1.0.0")),
        "{}",
        text(&out)
    );

    let (east, west) = (mutual("east", "west"), mutual("west", "east"));
    let dir = repo_files(
        &trigger_r("\"east@1.0.0\", \"west@1.0.0\""),
        &[
            ("workflows/east/1.0.0.yaml", &east),
            ("workflows/west/1.0.0.yaml", &west),
        ],
    );
    let r = dir.path();
    create_change(r, "b");
    write_brief(r, "b", "apps/view.txt");
    for workflow in ["east@1.0.0", "west@1.0.0"] {
        let out = done_in(r, "b", workflow, "intake", None);
        assert_eq!(
            refusal(&out).2,
            "WORKFLOW_HANDOFF_MISSING",
            "{}",
            text(&out)
        );
    }
    assert_ok(&waive(r, "b", "r", "lead"));
    for workflow in ["east@1.0.0", "west@1.0.0"] {
        assert_ok(&done_in(r, "b", workflow, "intake", None));
    }
}

/// workflow.handoff.09 (F7, failure path): a waiver discards no record, and a scale level that also asks for the
/// workflow keeps `--from` required.
#[test]
fn workflow_handoff_09_a_waiver_discards_no_record_and_overrides_no_scale_level() {
    let scale = SCALE.replace(
        "    steps: all\n",
        "    steps: all\n    always: [research@1.0.0]\n",
    );
    let trigger = trigger_r("\"research@1.0.0\"");
    let dir = repo_files(
        &format!("  scale: scale/1.0.0.yaml\n{trigger}"),
        &[
            ("scale/1.0.0.yaml", &scale),
            ("workflows/research/1.0.0.yaml", RESEARCH),
            ("workflows/build/1.0.0.yaml", BUILD),
        ],
    );
    let r = dir.path();
    new_change(r, "b");
    assert_ok(&run(
        r,
        &[
            "workflows",
            "judge",
            "b",
            "--level",
            "full",
            "--answer",
            "touches-users=yes",
        ],
    ));
    assert_ok(&waive(r, "b", "r", "lead"));
    let out = done_in(r, "b", "build@1.0.0", "take", None);
    assert_eq!(
        refusal(&out).2,
        "WORKFLOW_HANDOFF_MISSING",
        "{}",
        text(&out)
    );

    let dir = repo_files(
        &trigger,
        &[
            ("workflows/research/1.0.0.yaml", RESEARCH),
            ("workflows/build/1.0.0.yaml", BUILD),
        ],
    );
    let r = dir.path();
    new_change(r, "b");
    assert_ok(&done_in(r, "b", "research@1.0.0", "find", None));
    assert_ok(&waive(r, "b", "r", "lead"));
    let out = run(r, &["gate", "check", "--change", "b"]);
    let found: Vec<(String, String)> = demands(&out)
        .into_iter()
        .filter(|(subject, _)| subject.contains("research@1.0.0"))
        .collect();
    assert_eq!(
        subjects(&found),
        ["workflow b:research@1.0.0:note"],
        "{}",
        text(&out)
    );
    assert!(all_say(&found, "a waiver discards no record"), "{found:?}");
}

// ------------------------------------------------------------------------------------- 0.63.1 two writers

/// A second writer's clone of `r` as it stands.
fn clone_of(r: &Path) -> TempDir {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["clone", "-q", &r.display().to_string(), "."]);
    git(dir.path(), &["config", "user.name", "u"]);
    git(dir.path(), &["config", "user.email", "u@example.com"]);
    dir
}

/// Records `args` in `repo` as `actor` in `session`, moves it into the ledger and commits: the event's id.
fn record(repo: &Path, actor: &str, session: &str, args: &[&str]) -> String {
    let body = assert_ok(&run_as(repo, actor, session, args));
    ok(repo, &["gate", "promote"]);
    commit(repo);
    body["data"]["event"]["event_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// `ours` takes what `theirs` committed, as a pull does.
fn merge(ours: &Path, theirs: &Path) {
    let theirs = theirs.display().to_string();
    git(
        ours,
        &["pull", "-q", "--no-rebase", "--no-edit", &theirs, "main"],
    );
}

fn done_args<'a>(step: &'a str, evidence: &'a str) -> [&'a str; 9] {
    [
        "workflows",
        "done",
        "a",
        "--workflow",
        WF,
        "--step",
        step,
        "--evidence",
        evidence,
    ]
}

const SKIP_CHECK: [&str; 9] = [
    "workflows",
    "skip",
    "a",
    "--workflow",
    "delivery@1.0.0",
    "--step",
    "check",
    "--rationale",
    "nothing to check",
];

/// gate.pull-request.07: records written at once on a change that is not linked are told by the plain check alone.
#[test]
fn gate_pull_request_07_records_written_at_once_on_a_change_not_linked_are_not_told() {
    let recorded = || {
        let dir = repo();
        assert_ok(&done(dir.path(), "plan", &[]));
        ok(dir.path(), &["gate", "promote"]);
        dir
    };
    let (dir, other) = (recorded(), recorded());
    let r = dir.path();
    let events = |r: &Path| tree(&r.join(".canon/ledger/kind=workflow_event"));
    for (path, bytes) in events(other.path()) {
        let name = Path::new(&path).file_name().unwrap();
        std::fs::write(
            r.join(".canon/ledger/kind=workflow_event").join(name),
            bytes,
        )
        .unwrap();
    }
    assert_eq!(events(r).len(), 2);
    let create = [
        "changes",
        "create",
        "--id",
        "b",
        "--subject",
        "s",
        "--title",
        "B",
    ];
    ok(r, &create);
    write(r, ".canon/changes/b/brief.md", &brief(""));
    for (change, number) in [("a", 1), ("b", 2)] {
        let url = format!("https://github.com/acme/shop/pull/{number}");
        ok(r, &["changes", "link", change, "--url", &url]);
    }
    let told = |args: &[&str]| {
        let args: Vec<&str> = ["gate", "check"].iter().chain(args).copied().collect();
        let answer = json(&run(r, &args));
        assert!(answer["data"].is_object(), "{answer}");
        answer["data"]["advisories"]
            .to_string()
            .contains("concurrent_events")
    };
    assert_eq!(
        [&[][..], &["--pull-request", "1"], &["--pull-request", "2"]].map(told),
        [true, true, false]
    );
}

const WRITE: [&str; 9] = [
    "workflows",
    "done",
    "a",
    "--workflow",
    RW,
    "--step",
    "write",
    "--workflow-role",
    "writer",
];

fn verify_args<'a>(role: &'a str, verdict: &'a str) -> [&'a str; 11] {
    [
        "workflows",
        "verify",
        "a",
        "--workflow",
        RW,
        "--step",
        "write",
        "--result",
        verdict,
        "--workflow-role",
        role,
    ]
}

/// What `workflows status a` lists as recorded by writers who did not see each other.
fn concurrent(r: &Path) -> Vec<String> {
    ok(r, &["workflows", "status", "a"])["data"]["concurrent"]
        .as_array()
        .map_or_default(|notes| {
            notes
                .iter()
                .map(|note| note.as_str().unwrap().to_string())
                .collect()
        })
}

/// The violations of `gate check` on the subject prefix `subject`, and the items of its `concurrent_events` advisory.
fn gate_on(r: &Path, subject: &str) -> (Vec<String>, usize) {
    let body = json(&run(r, &["gate", "check"]));
    let violations = body["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["subject"].as_str().unwrap().starts_with(subject))
        .map(|v| v["message"].as_str().unwrap().to_string())
        .collect();
    let advised = body["data"]["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "concurrent_events")
        .map_or(0, |a| a["items"].as_array().unwrap().len());
    (violations, advised)
}

/// Rewrites the ledger's one `workflow_event` of kind `event` as `change` leaves it, under the name of its new content.
fn rewrite(r: &Path, event: &str, change: impl FnOnce(&mut serde_json::Map<String, Value>)) {
    let (path, mut body) = tree(&r.join(".canon/ledger/kind=workflow_event"))
        .into_iter()
        .map(|(path, bytes)| (path, serde_json::from_slice::<Value>(&bytes).unwrap()))
        .find(|(_, body)| body["event"] == event)
        .unwrap();
    change(body.as_object_mut().unwrap());
    let kind = canon_model::RecordKind::WorkflowEvent;
    canon_store::seal_record(kind, &mut body).expect("seal the rewritten event");
    let name = canon_store::partition::resolve_name(kind, &body).expect("canonical name");
    std::fs::remove_file(path).unwrap();
    let written = r
        .join(".canon/ledger")
        .join(name.relative_path("workflow_event", "json"));
    std::fs::write(written, serde_json::to_vec_pretty(&body).unwrap()).unwrap();
}

/// workflow.merge.01 (F1): two clones each record a step and merge: both read the same status, and the gate says nothing
/// about the number the two events share.
#[test]
fn workflow_merge_01_two_clones_read_the_same_after_a_merge() {
    let dir = repo_files("", &[("workflows/art/1.0.0.yaml", ART)]);
    let r = dir.path();
    record(r, "impl-1", "s-impl", &done_args("plan", "plan.md"));
    let other = clone_of(r);
    record(r, "impl-1", "s-impl", &done_args("build", "make test"));
    let draft = [
        "workflows",
        "done",
        "a",
        "--workflow",
        "art@1.0.0",
        "--step",
        "draft",
    ];
    record(other.path(), "impl-2", "s-2", &draft);
    merge(r, other.path());
    merge(other.path(), r);
    for workflow in [WF, "art@1.0.0"] {
        assert_eq!(statuses(r, workflow), statuses(other.path(), workflow));
    }
    assert_eq!(status_of(r, "build"), "done");
    assert_eq!(statuses(r, "art@1.0.0")[0].1, "done");
    assert_eq!(gate_on(r, "workflow"), (vec![], 0));
}

/// workflow.merge.02 (F1, failure path): a skip and a done of one step with one number leave it done, though the skip was
/// written later.
#[test]
fn workflow_merge_02_a_done_beside_a_skip_is_not_skipped() {
    let dir = repo();
    let r = dir.path();
    record(r, "impl-1", "s-impl", &done_args("plan", "plan.md"));
    record(r, "impl-1", "s-impl", &done_args("build", "make test"));
    let other = clone_of(r);
    record(other.path(), "impl-2", "s-2", &done_args("check", "out.md"));
    record(r, "impl-1", "s-impl", &SKIP_CHECK);
    merge(r, other.path());
    assert_eq!(status_of(r, "check"), "done");
}

/// workflow.merge.03 (F2): one step recorded done in two clones: status names both and the call that records the other,
/// and the gate says it without failing.
#[test]
fn workflow_merge_03_a_step_done_twice_is_named_with_its_call() {
    let dir = repo();
    let r = dir.path();
    record(r, "impl-1", "s-impl", &done_args("plan", "plan.md"));
    let other = clone_of(r);
    let first = record(r, "impl-1", "s-impl", &done_args("build", "make test"));
    let second = record(
        other.path(),
        "impl-2",
        "s-2",
        &done_args("build", "make all"),
    );
    merge(r, other.path());
    let notes = concurrent(r);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains(&first) && notes[0].contains(&second),
        "{notes:?}"
    );
    assert!(notes[0].contains("canon workflows done a "), "{notes:?}");
    assert!(notes[0].contains("'make test'"), "{notes:?}");
    assert_eq!(gate_on(r, "workflow"), (vec![], 1));
}

/// workflow.merge.04 (F2, failure path): events of different steps with one number are named by nobody, and what was
/// recorded beside a new round of an earlier step is reopened by it.
#[test]
fn workflow_merge_04_different_steps_are_not_named() {
    let dir = repo();
    let r = dir.path();
    record(r, "impl-1", "s-impl", &done_args("plan", "plan.md"));
    let other = clone_of(r);
    record(r, "impl-1", "s-impl", &done_args("build", "make test"));
    record(
        other.path(),
        "impl-2",
        "s-2",
        &done_args("plan", "plan-2.md"),
    );
    merge(r, other.path());
    assert_eq!(concurrent(r), Vec::<String>::new());
    assert_eq!(status_of(r, "build"), "reopened");
}

/// workflow.merge.05 (F3): a verification counts for the `done` its writer read: merged under another `done` that was
/// written later, the step waits for its own.
#[test]
fn workflow_merge_05_a_verification_counts_for_the_done_it_read() {
    let dir = verify_repo();
    let r = dir.path();
    let other = clone_of(r);
    record(other.path(), "impl-2", "s-2", &WRITE);
    let pass = record(
        other.path(),
        "rev-1",
        "s-rev",
        &verify_args("reviewer", "pass"),
    );
    record(r, "impl-1", "s-impl", &WRITE);
    merge(r, other.path());
    assert_eq!(
        statuses(r, RW)[0],
        ("write".into(), "awaiting-verification".into())
    );
    let notes = concurrent(r);
    assert!(
        notes
            .iter()
            .any(|note| note.contains(&pass) && note.contains("canon workflows verify a ")),
        "{notes:?}"
    );
}

/// workflow.merge.06 (F3, failure path): a verification written before this release names no `done`, and counts as it
/// did.
#[test]
fn workflow_merge_06_a_verification_that_names_no_done_still_counts() {
    let dir = verify_repo();
    let r = dir.path();
    record(r, "impl-1", "s-impl", &WRITE);
    record(r, "rev-1", "s-rev", &verify_args("reviewer", "pass"));
    rewrite(r, "verify", |body| {
        assert!(body.remove("verifies").is_some());
    });
    assert_eq!(statuses(r, RW)[0], ("write".into(), "done".into()));
}

const ART: &str = "schema: workflow/1
id: art
version: 1.0.0
title: Art
steps:
  - id: draft
    title: Draft
    evidence: {required: false, kind: path}
    next: [build]
  - id: build
    title: Build
    evidence: {required: true, kind: artifact}
    next: [draft, ship]
  - id: ship
    title: Ship
    evidence: {required: false, kind: path}
    next: []
";

/// workflow.merge.07 (F4): the gate judges the events progress counts: a `done` a new round reopened has no artifact to
/// verify any more.
#[test]
fn workflow_merge_07_a_reopened_done_is_not_judged() {
    let dir = repo_files("", &[("workflows/art/1.0.0.yaml", ART)]);
    let r = dir.path();
    write(r, "out/report.json", "{\"ok\": true}\n");
    let call = |step: &str, extra: &[&str]| {
        let mut args = vec![
            "workflows",
            "done",
            "a",
            "--workflow",
            "art@1.0.0",
            "--step",
            step,
        ];
        args.extend_from_slice(extra);
        record(r, "impl-1", "s-impl", &args);
    };
    call("draft", &[]);
    call("build", &["--evidence", "out/report.json"]);
    write(r, "out/report.json", "{\"ok\": false}\n");
    let subject = "workflow a:art@1.0.0:build";
    assert_eq!(gate_on(r, subject).0.len(), 1);
    call("draft", &[]);
    assert_eq!(gate_on(r, subject).0, Vec::<String>::new());
}

/// workflow.merge.08 (F4, failure path): a counted verification by the writer of its `done` still fails the gate.
#[test]
fn workflow_merge_08_a_counted_self_verification_still_fails_the_gate() {
    let dir = verify_repo();
    let r = dir.path();
    record(r, "impl-1", "s-impl", &WRITE);
    record(r, "rev-1", "s-rev", &verify_args("reviewer", "pass"));
    rewrite(r, "verify", |body| {
        body["actor"]["agent_id"] = Value::String("impl-1".into());
        body["actor"]["session_id"] = Value::String("s-impl".into());
    });
    let (violations, _) = gate_on(r, "workflow a:reviewed@1.0.0:write");
    assert!(
        violations
            .iter()
            .any(|v| v.contains("WORKFLOW_SELF_VERIFY")),
        "{violations:?}"
    );
}

/// workflow.merge.09 (F1, failure path): a fail and a pass of one `done` with one number leave the step reopened,
/// whichever was written first.
#[test]
fn workflow_merge_09_a_fail_beside_a_pass_reopens_the_step_in_either_order() {
    for (first, second) in [("pass", "fail"), ("fail", "pass")] {
        let dir = verify_repo();
        let r = dir.path();
        record(r, "impl-1", "s-impl", &WRITE);
        let other = clone_of(r);
        record(r, "rev-1", "s-rev", &verify_args("reviewer", first));
        record(
            other.path(),
            "lead-1",
            "s-lead",
            &verify_args("lead", second),
        );
        merge(r, other.path());
        assert_eq!(
            statuses(r, RW)[0],
            ("write".into(), "reopened".into()),
            "{first} then {second}"
        );
    }
}

/// workflow.merge.10 (F2): two steps that depend on each other, both done again with one number, are named: the time
/// written decides which was read first.
#[test]
fn workflow_merge_10_two_new_rounds_of_dependent_steps_are_named() {
    let dir = repo();
    let r = dir.path();
    record(r, "impl-1", "s-impl", &done_args("plan", "plan.md"));
    record(r, "impl-1", "s-impl", &done_args("build", "make test"));
    let other = clone_of(r);
    let plan = record(r, "impl-1", "s-impl", &done_args("plan", "plan-2.md"));
    let build = record(
        other.path(),
        "impl-2",
        "s-2",
        &done_args("build", "make all"),
    );
    merge(r, other.path());
    let notes = concurrent(r);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains(&plan) && notes[0].contains(&build),
        "{notes:?}"
    );
}

/// workflow.merge.11 (F2): of two scale judgements with one number the heavier level counts, though it was written first,
/// and both are named.
#[test]
fn workflow_merge_11_the_heavier_of_two_judgements_counts() {
    let dir = scale_repo("");
    let r = dir.path();
    let other = clone_of(r);
    let judge = |level: &'static str, answer: &'static str| {
        [
            "workflows",
            "judge",
            "a",
            "--level",
            level,
            "--answer",
            answer,
        ]
    };
    let full = record(r, "impl-1", "s-impl", &judge("full", "touches-users=yes"));
    let quick = record(
        other.path(),
        "impl-2",
        "s-2",
        &judge("quick", "touches-users=no"),
    );
    merge(r, other.path());
    let status = ok(r, &["workflows", "status", "a"]);
    assert_eq!(status["data"]["judgement"]["level"], "full", "{status}");
    let notes = concurrent(r);
    assert!(
        notes[0].contains(&full) && notes[0].contains(&quick),
        "{notes:?}"
    );
}

/// Two paths: `screen` and `polish` are done, or `none` is done in their place.
const PATHS: &str = "schema: workflow/1
id: paths
version: 1.0.0
title: Paths
steps:
  - id: intake
    title: Intake
    evidence: {required: false, kind: path}
    next: [screen, none]
  - id: screen
    title: Screen
    notNeededWhen: {step: none}
    evidence: {required: false, kind: path}
    next: [polish]
  - id: polish
    title: Polish
    notNeededWhen: {step: none}
    evidence: {required: false, kind: path}
    next: []
  - id: none
    title: No screen change
    requires: [intake]
    evidence: {required: false, kind: path}
    next: []
";

const PW: &str = "paths@1.0.0";

/// `ui-check` is needed unless every receipt of `review`, one from each role, says `ui.verdict: none`.
const RECEIPTS: &str = "schema: workflow/1
id: receipts
version: 1.0.0
title: Receipts
steps:
  - id: review
    title: Review
    verify:
      role: [reviewer, lead]
      mode: all
      evidence: {required: true, kind: artifact, requiredKeys: [ui.verdict]}
    evidence: {required: false, kind: path}
    next: [ui-check]
  - id: ui-check
    title: UI check
    notNeededWhen: {step: review, key: ui.verdict, equals: none}
    evidence: {required: false, kind: path}
    next: []
";

const RC: &str = "receipts@1.0.0";

fn paths_repo() -> TempDir {
    repo_files("", &[("workflows/paths/1.0.0.yaml", PATHS)])
}

fn receipts_repo() -> TempDir {
    repo_files("", &[("workflows/receipts/1.0.0.yaml", RECEIPTS)])
}

/// Change `a`'s `done` of `step`, its event id.
fn take(r: &Path, workflow: &str, step: &str) -> String {
    let body = assert_ok(&done_in(r, "a", workflow, step, None));
    body["data"]["event"]["event_id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn skip_in(r: &Path, workflow: &str, step: &str) -> Output {
    run(
        r,
        &[
            "workflows",
            "skip",
            "a",
            "--workflow",
            workflow,
            "--step",
            step,
            "--rationale",
            "not this time",
        ],
    )
}

/// Each step's status of change `a` in `workflow`, in step order.
fn states(r: &Path, workflow: &str) -> Vec<String> {
    statuses(r, workflow)
        .into_iter()
        .map(|(_, status)| status)
        .collect()
}

/// The deciding event of each step of `workflow`, `""` for a step that has none.
fn deciders(r: &Path, workflow: &str) -> Vec<String> {
    let body = ok(r, &["workflows", "status", "a"]);
    body["data"]["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["workflow"] == workflow)
        .unwrap_or_else(|| panic!("no {workflow} in {body}"))["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["decidedBy"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The subjects `canon gate check --change a` names among the workflow violations.
fn asked(r: &Path) -> Vec<String> {
    demands(&run(r, &["gate", "check", "--change", "a"]))
        .into_iter()
        .map(|(subject, _)| subject)
        .collect()
}

/// A passing verification of `review` for `role`, with a receipt that says `verdict`; its event id.
fn receipt_of(r: &Path, role: &str, verdict: &str) -> String {
    let path = format!("receipts/{role}.json");
    write(
        r,
        &path,
        &format!("{{\"ui\": {{\"verdict\": \"{verdict}\"}}}}\n"),
    );
    let session = format!("s-{role}");
    let body = assert_ok(&run_as(
        r,
        role,
        &session,
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            RC,
            "--step",
            "review",
            "--result",
            "pass",
            "--workflow-role",
            role,
            "--evidence",
            &path,
        ],
    ));
    body["data"]["event"]["event_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// workflow.condition.01 (F1): the replacing step is done, and the replaced steps are settled with nothing to record.
#[test]
fn workflow_condition_01_the_replacing_step_settles_the_replaced_ones() {
    let dir = paths_repo();
    let r = dir.path();
    take(r, PW, "intake");
    take(r, PW, "none");
    assert_eq!(states(r, PW), ["done", "not-needed", "not-needed", "done"]);
    assert_eq!(asked(r), [""; 0]);
    assert_eq!(of_kind(r, "workflow_event").len(), 2);
}

/// workflow.condition.02 (F1, failure path): with both paths recorded, in either order, the whole path is asked.
#[test]
fn workflow_condition_02_both_paths_recorded_ask_the_whole_path() {
    for (first, second) in [("screen", "none"), ("none", "screen")] {
        let dir = paths_repo();
        let r = dir.path();
        take(r, PW, "intake");
        take(r, PW, first);
        let body = assert_ok(&done_in(r, "a", PW, second, None));
        assert_eq!(warned(&body), ["WORKFLOW_BOTH_PATHS"], "{first} first");
        assert_eq!(states(r, PW), ["done", "done", "pending", "done"]);
        assert_eq!(asked(r), ["workflow a:paths@1.0.0:polish"]);
    }
}

/// workflow.condition.03 (F2): every receipt says so and the step is not asked; a redone review that says otherwise
/// asks for it again.
#[test]
fn workflow_condition_03_every_receipt_leaves_the_step_out_until_the_review_is_redone() {
    let dir = receipts_repo();
    let r = dir.path();
    take(r, RC, "review");
    receipt_of(r, "reviewer", "none");
    assert_eq!(states(r, RC), ["awaiting-verification", "pending"]);
    receipt_of(r, "lead", "none");
    assert_eq!(states(r, RC), ["done", "not-needed"]);
    assert_eq!(asked(r), [""; 0]);
    take(r, RC, "review");
    assert_eq!(states(r, RC), ["awaiting-verification", "pending"]);
    receipt_of(r, "reviewer", "interactive");
    receipt_of(r, "lead", "none");
    assert_eq!(states(r, RC), ["done", "pending"]);
}

/// workflow.condition.04 (F2, failure path): one receipt differs: the skip is refused and names it, and the check asks
/// for the step. A skip written while a step was not needed settles nothing once it is needed again.
#[test]
fn workflow_condition_04_a_differing_receipt_refuses_the_skip() {
    let dir = receipts_repo();
    let r = dir.path();
    take(r, RC, "review");
    receipt_of(r, "reviewer", "none");
    let differing = receipt_of(r, "lead", "interactive");
    let before = state(r);
    let refused = skip_in(r, RC, "ui-check");
    assert_eq!(
        refusal(&refused),
        (
            Some(2),
            "WORKFLOW_STEP_CONFLICT".into(),
            "WORKFLOW_STEP_NOT_SKIPPABLE".into()
        )
    );
    assert!(text(&refused).contains(&differing), "{}", text(&refused));
    assert_eq!(state(r), before);
    assert_eq!(asked(r), ["workflow a:receipts@1.0.0:ui-check"]);

    let dir = paths_repo();
    let r = dir.path();
    take(r, PW, "intake");
    take(r, PW, "none");
    assert_ok(&skip_in(r, PW, "screen"));
    assert_eq!(states(r, PW)[1], "not-needed");
    take(r, PW, "polish");
    assert_eq!(states(r, PW)[1], "pending");
}

/// workflow.condition.05 (F3): a condition over a step with a role is warned about, and the check passes.
#[test]
fn workflow_condition_05_a_condition_over_a_role_is_warned_and_passes() {
    let guarded = PATHS.replace(
        "    title: Screen\n",
        "    title: Screen\n    role: designer\n",
    );
    let dir = repo_files("", &[("workflows/paths/1.0.0.yaml", &guarded)]);
    let body = ok(dir.path(), &["workflows", "check"]);
    assert_eq!(warned(&body), ["WORKFLOW_CONDITION_UNCHECKED"]);
    assert_eq!(
        body["data"]["warnings"][0]["pointer"],
        "/steps/1/notNeededWhen"
    );
}

/// workflow.condition.06 (F3, failure path): an unknown step, a named step with a condition of its own, a key without a
/// value and a key no receipt must hold are each reported at their pointer.
#[test]
fn workflow_condition_06_a_condition_that_cannot_be_answered_is_reported() {
    let at = |from: &str, to: &str| {
        let body = PATHS.replace(from, to);
        check_problems("workflows/paths/1.0.0.yaml", &body, "")
            .into_iter()
            .map(|(_, pointer)| pointer)
            .collect::<Vec<_>>()
    };
    let screen = "title: Screen\n    notNeededWhen: {step: none}";
    assert_eq!(
        at(screen, "title: Screen\n    notNeededWhen: {step: nowhere}"),
        ["/steps/1/notNeededWhen/step"]
    );
    let none = "title: No screen change";
    assert_eq!(
        at(
            none,
            "title: No screen change\n    notNeededWhen: {step: intake}"
        ),
        ["/steps/1/notNeededWhen/step", "/steps/2/notNeededWhen/step"]
    );
    assert_eq!(
        at(
            screen,
            "title: Screen\n    notNeededWhen: {step: none, key: a}"
        ),
        [
            "/steps/1/notNeededWhen",
            "/steps/1/notNeededWhen/step",
            "/steps/1/notNeededWhen/key"
        ]
    );
    let body = RECEIPTS.replace("key: ui.verdict", "key: ui.other");
    let found = check_problems("workflows/receipts/1.0.0.yaml", &body, "");
    assert_eq!(found[0].1, "/steps/1/notNeededWhen/key", "{found:?}");
}

/// workflow.condition.07 (F4): status names the deciding event of each step not needed.
#[test]
fn workflow_condition_07_status_names_the_deciding_event() {
    let dir = paths_repo();
    let r = dir.path();
    take(r, PW, "intake");
    let none = take(r, PW, "none");
    assert_eq!(deciders(r, PW), ["", &none, &none, ""]);

    let dir = paths_repo();
    let r = dir.path();
    take(r, PW, "intake");
    let screen = take(r, PW, "screen");
    assert_eq!(deciders(r, PW), ["", "", "", &screen]);
}

/// workflow.condition.08 (F4, failure path): a step not needed has no event of its own and is never counted as done:
/// there is nothing to verify.
#[test]
fn workflow_condition_08_a_step_not_needed_is_not_done() {
    let dir = paths_repo();
    let r = dir.path();
    take(r, PW, "intake");
    take(r, PW, "screen");
    let body = ok(r, &["workflows", "status", "a"]);
    let none = body["data"]["workflows"][0]["steps"][3].clone();
    assert_eq!(none["status"], "not-needed", "{body}");
    assert!(none["event"].is_null(), "{body}");
}

fn waive_ui_once(r: &Path, change: &str) -> Value {
    assert_ok(&run(
        r,
        &[
            "workflows",
            "waive",
            change,
            "--trigger",
            "ui",
            "--workflow-role",
            "lead",
            "--rationale",
            "this slice moves no screen",
            "--one-pr",
        ],
    ))
}

/// workflow.condition.09 (F5): the pull request that adds a one-pull-request waiver passes, and a later one that edits
/// none of the requirement's files is not asked.
#[test]
fn workflow_condition_09_a_limited_waiver_serves_its_pull_request() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    write(r, "apps/view.txt", "view\n");
    let body = waive_ui_once(r, "b");
    assert_eq!(body["data"]["event"]["waived_once"], "ui", "{body}");
    assert!(body["data"]["event"]["waived_trigger"].is_null(), "{body}");
    let out = pr_check(r, &base);
    assert_eq!(demands(&out), Vec::<(String, String)>::new());
    assert_eq!(waivers_named(&out), ["b"]);
    let next = head(r);
    edit_brief(r, "b");
    write(r, "docs/notes.txt", "notes\n");
    assert_eq!(demands(&pr_check(r, &next)), Vec::<(String, String)>::new());
}

/// workflow.condition.10 (F5, failure path): the next pull request that edits those files is asked again, and the report
/// says which waiver no longer answers.
#[test]
fn workflow_condition_10_a_limited_waiver_answers_no_later_pull_request() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    write(r, "apps/view.txt", "view\n");
    waive_ui_once(r, "b");
    assert_eq!(demands(&pr_check(r, &base)), Vec::<(String, String)>::new());
    let next = head(r);
    edit_brief(r, "b");
    write(r, "apps/view.txt", "another view\n");
    let found = demands(&pr_check(r, &next));
    assert_eq!(subjects(&found), UI_STEPS_B);
    assert!(
        all_say(&found, "covered only the pull request that added it"),
        "{found:?}"
    );
}

/// A subject `s` in `verifying` whose change `a` has nothing left but the steps of `definition` (`gated@1.0.0`), of which `plan` is
/// recorded done.
fn only_steps_left(definition: &str) -> TempDir {
    let dir = ready_to_ship_repo(
        "",
        &[("workflows/gated/1.0.0.yaml", definition)],
        "---\nworkflow: gated@1.0.0\nstep: plan\n---\n",
    );
    let r = dir.path();
    let tag = ["--workflow", "gated@1.0.0", "--step", "plan"];
    for sid in ["cart.add.01", "cart.add.02"] {
        let evidence = [
            "evidence",
            "add",
            "--scenario",
            sid,
            "--role",
            "implementer",
        ];
        ok(
            r,
            &[
                &evidence[..],
                &["--report", "junit:reports/junit.xml"],
                &tag,
            ]
            .concat(),
        );
        ok(r, &["gate", "promote"]);
        let review = [
            "reviews", "scenario", sid, "--actor", "rev-1", "--role", "reviewer",
        ];
        let seen = [
            "--session",
            "s-rev",
            "--original-spec-ref",
            ".canon/changes/a/brief.md",
        ];
        assert_ok(&run_as(
            r,
            "rev-1",
            "s-rev",
            &[&review[..], &seen, &tag].concat(),
        ));
    }
    ok(r, &["gate", "promote"]);
    ok(r, &["subjects", "move", "s", "--to", "verifying"]);
    assert_ok(&settle_step(r, "plan", &[]));
    ok(r, &["gate", "promote"]);
    dir
}

/// `canon workflows done a` of a step of `gated@1.0.0`.
fn settle_step(repo: &Path, step: &str, more: &[&str]) -> Output {
    let done = [
        "workflows",
        "done",
        "a",
        "--workflow",
        "gated@1.0.0",
        "--step",
        step,
    ];
    run_as(repo, "impl-1", "s-impl", &[&done[..], more].concat())
}

/// `canon status` as a person reads it: a step with a value only its taker knows is there alone.
fn status_text(repo: &Path) -> String {
    let out = hermetic::canon()
        .arg("status")
        .current_dir(repo)
        .output()
        .expect("spawn canon");
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

const SHIP: &str = "canon subjects move s --to shipped --actor";

const TWO_STEPS: &str = "schema: workflow/1
id: gated
version: 1.0.0
title: Gated Delivery
steps:
  - id: plan
    title: Plan
    evidence: {required: false, kind: path}
    next: [announce]
  - id: announce
    title: Announce
    evidence: {required: true, kind: command}
    role: [writer]
    next: []
";

#[test]
fn context_status_89_the_pending_step_is_named_until_the_move_would_be_made() {
    let dir = only_steps_left(TWO_STEPS);
    let r = dir.path();
    let before = status_text(r);
    assert!(
        before.contains(
            "canon workflows done a --workflow gated@1.0.0 --step announce --evidence <command> --workflow-role writer"
        ),
        "{before}"
    );
    assert!(!before.contains(SHIP), "{before}");
    let refused = run(r, &["subjects", "move", "s", "--to", "shipped"]);
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));

    let told = ["--evidence", "make announce", "--workflow-role", "writer"];
    assert_ok(&settle_step(r, "announce", &told));
    ok(r, &["gate", "promote"]);
    let after = status_text(r);
    assert!(after.contains(SHIP), "{after}");
    assert!(!after.contains("canon workflows done"), "{after}");
    ok(r, &["subjects", "move", "s", "--to", "shipped"]);
}

#[test]
fn context_status_90_an_unverified_step_is_named_after_a_write_too() {
    let dir = only_steps_left(&TWO_STEPS.replace(
        "    role: [writer]\n",
        "    verify: {role: reviewer, independent: true}\n",
    ));
    let r = dir.path();
    assert_ok(&settle_step(
        r,
        "announce",
        &["--evidence", "make announce"],
    ));
    ok(r, &["gate", "promote"]);
    let verify = "canon workflows verify a --workflow gated@1.0.0 --step announce --result <pass|fail> --workflow-role reviewer";
    let status = status_text(r);
    assert!(status.contains(verify), "{status}");
    assert!(!status.contains(SHIP), "{status}");
    let mine = hermetic::canon()
        .args(["status", "--as", "reviewer"])
        .current_dir(r)
        .output()
        .expect("spawn canon");
    let mine = text(&mine);
    assert!(mine.contains(verify), "it is the reviewer's step: {mine}");
    let write = hermetic::canon()
        .args([
            "findings", "create", "--change", "a", "--round", "1", "--seq", "1",
        ])
        .args([
            "--severity",
            "note",
            "--actor",
            "rev-1",
            "--summary",
            "a note",
            "--promote",
        ])
        .current_dir(r)
        .output()
        .expect("spawn canon");
    let said = text(&write);
    assert!(write.status.success(), "{said}");
    assert!(said.contains(&format!("next: {verify}")), "{said}");
    assert!(!said.contains(SHIP), "{said}");
}

#[test]
fn context_status_91_an_unreadable_workflow_definition_withholds_the_move() {
    let dir = only_steps_left(TWO_STEPS);
    let r = dir.path();
    let file = "workflows/gated/1.0.0.yaml";
    write(r, file, "schema: [workflow/1\n");
    let status = status_text(r);
    assert!(!status.contains(SHIP), "{status}");
    assert!(
        status.contains("canon gate check")
            && status.contains(file)
            && status.contains("(WORKFLOW_CHECK_FAILED)"),
        "{status}"
    );
    let refused = run(r, &["subjects", "move", "s", "--to", "shipped"]);
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
}

#[cfg(unix)]
#[test]
fn context_status_94_an_approval_that_cannot_be_read_is_not_asked_for_again() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = only_steps_left(TWO_STEPS);
    let r = dir.path();
    ok(r, &["policy", "approve", "--approver", "Ana"]);
    let file = r.join(canon_model::paths::POLICY_APPROVAL_FILE);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        return; // a user every file is open to
    }
    let status = status_text(r);
    assert!(
        status.contains("human: give this user read permission on .canon/policy.approval.json"),
        "{status}"
    );
    assert!(!status.contains("human: canon policy approve"), "{status}");
    assert!(!status.contains(SHIP), "{status}");
}

#[test]
fn context_status_92_the_first_reason_is_named_and_the_rest_counted() {
    let dir = only_steps_left(&TWO_STEPS.replace(
        "    role: [writer]\n    next: []\n",
        "    next: [close]\n  - id: close\n    title: Close\n    evidence: {required: false, kind: path}\n    next: []\n",
    ));
    let r = dir.path();
    let status = status_text(r);
    assert!(
        status.contains("--step announce --evidence <command>") && status.contains("(and 1 more)"),
        "{status}"
    );
    assert!(!status.contains(SHIP), "{status}");
    advisory::set_mode(r, 30, 0);
    let status = status_text(r);
    assert!(status.contains(SHIP), "{status}");
    ok(r, &["subjects", "move", "s", "--to", "shipped"]);
}

// ------------------------------------------------------------------------------------------------ waivers (0.70)

/// The `ui` trigger naming the reasons a waiver of it stands on.
fn declare_reasons(r: &Path, reasons: &str) {
    let path = r.join("canon.yaml");
    let config = std::fs::read_to_string(&path).unwrap();
    let kept: Vec<&str> = config
        .lines()
        .filter(|line| !line.contains("waive_reasons:"))
        .collect();
    let declared = kept.join("\n").replacen(
        "waive_roles: [lead]",
        &format!("waive_roles: [lead]\n      waive_reasons: {reasons}"),
        1,
    );
    std::fs::write(path, format!("{declared}\n")).unwrap();
}

/// `canon workflows waive <change> --trigger <trigger>` by the role `lead`, with `more`.
fn waive_with(r: &Path, change: &str, trigger: &str, more: &[&str]) -> Output {
    let args = [
        "workflows",
        "waive",
        change,
        "--trigger",
        trigger,
        "--workflow-role",
        "lead",
        "--rationale",
        "copy only",
    ];
    run(r, &[&args[..], more].concat())
}

fn unwaive(r: &Path, change: &str, trigger: &str, more: &[&str]) -> Output {
    let args = [
        "workflows",
        "unwaive",
        change,
        "--trigger",
        trigger,
        "--rationale",
        "recorded by mistake",
    ];
    run(r, &[&args[..], more].concat())
}

/// The record files of the `workflow_event`s, path and bytes.
fn event_files(r: &Path) -> Files {
    tree(&r.join(".canon/ledger"))
        .into_iter()
        .filter(|(path, _)| path.contains("kind=workflow_event"))
        .collect()
}

/// `canon <args>` without `--json`: the exit and what a person reads.
fn read_text(r: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = hermetic::canon()
        .args(args)
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    (out.status.code(), text(&out))
}

/// [`ui_repo`] with the reasons `copy-only` and `revert`, a commit to check a pull request from, the change `b` and a
/// file the trigger covers.
fn reasons_repo() -> (TempDir, String) {
    let dir = ui_repo("");
    let r = dir.path();
    declare_reasons(r, "[copy-only, revert]");
    commit(r);
    let base = head(r);
    new_change(r, "b");
    write(r, "apps/view.txt", "view\n");
    (dir, base)
}

/// workflow.trigger.03 (F1): a trigger may name the reasons a waiver of it stands on.
#[test]
fn workflow_trigger_03_declared_waive_reasons_pass_the_check() {
    let dir = ui_repo("");
    let r = dir.path();
    declare_reasons(r, "[copy-only, revert]");
    let checked = ok(r, &["workflows", "check"]);
    assert_eq!(checked["data"]["problems"], serde_json::json!([]));
}

/// workflow.trigger.04 (F1, failure path): a repeated or misshapen reason is a configuration error, and an empty list
/// asks for no reason.
#[test]
fn workflow_trigger_04_a_repeated_or_misshapen_reason_is_a_configuration_error() {
    let dir = ui_repo("");
    let r = dir.path();
    for (reasons, entry) in [
        ("[copy-only, copy-only]", "waive_reasons/1"),
        ("[revert, Copy Only]", "waive_reasons/1"),
        ("['']", "waive_reasons/0"),
    ] {
        declare_reasons(r, reasons);
        let out = run(r, &["workflows", "check"]);
        let (exit, code, _) = refusal(&out);
        assert_eq!(
            (exit, code.as_str()),
            (Some(2), "CONFIG_INVALID"),
            "{reasons}"
        );
        assert!(
            json(&out)["error"]["message"]
                .as_str()
                .unwrap()
                .contains(entry),
            "{reasons}: {}",
            text(&out)
        );
    }
    declare_reasons(r, "[]");
    ok(r, &["workflows", "check"]);
    new_change(r, "b");
    let waived = assert_ok(&waive_with(r, "b", "ui", &[]));
    assert!(
        waived["data"]["event"].get("waive_reason").is_none(),
        "{waived}"
    );
}

/// workflow.trigger.05 (F2): a waiver names one of the reasons, and `status` and a `--diff` check show it.
#[test]
fn workflow_trigger_05_a_waiver_names_a_reason_and_status_and_the_check_show_it() {
    let (dir, base) = reasons_repo();
    let r = dir.path();
    new_change(r, "c");
    let before = state(r);
    assert_ok(&waive_with(
        r,
        "b",
        "ui",
        &["--waive-reason", "copy-only", "--dry-run"],
    ));
    assert_eq!(state(r), before, "a dry run writes nothing");

    let waived = assert_ok(&waive_with(r, "b", "ui", &["--waive-reason", "copy-only"]));
    assert_eq!(
        waived["data"]["event"]["waive_reason"], "copy-only",
        "{waived}"
    );
    write(
        r,
        "waivers.json",
        r#"[{"change": "c", "trigger": "ui", "workflowRole": "lead", "waiveReason": "revert", "rationale": "reverts b"}]"#,
    );
    ok(r, &["workflows", "waive", "--input", "waivers.json"]);
    std::fs::remove_file(r.join("waivers.json")).unwrap();
    let status = ok(r, &["workflows", "status", "c"]);
    assert_eq!(status["data"]["waivers"][0]["reason"], "revert", "{status}");
    let (_, said) = read_text(r, &["workflows", "status", "b"]);
    assert!(said.contains("reason copy-only"), "{said}");

    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let named = &json(&out)["data"]["waivedRequirements"];
    assert_eq!(named[0]["reason"], "copy-only", "{named}");
    assert_eq!(named[1]["reason"], "revert", "{named}");
    let (exit, said) = read_text(r, &["gate", "check", "--diff", &format!("{base}..HEAD")]);
    assert_eq!(exit, Some(0), "{said}");
    assert!(
        said.contains("ui: waived on `b` by lead, reason copy-only — copy only"),
        "{said}"
    );
}

/// workflow.trigger.06 (F2, failure path): a missing, unlisted or unasked reason is refused with nothing written.
#[test]
fn workflow_trigger_06_a_missing_unlisted_or_unasked_reason_is_refused() {
    let dir = ui_repo("");
    let r = dir.path();
    declare_reasons(r, "[copy-only, revert]");
    append_config(
        r,
        "    - id: docs\n      paths: [\"docs/**\"]\n      require_workflows: [\"ui@1.0.0\"]\n      waive_roles: [lead]\n",
    );
    new_change(r, "b");
    let before = state(r);
    let asked = "trigger `ui` names the reasons a waiver stands on: pass --waive-reason with one of copy-only, revert";
    for (trigger, more, reason, says) in [
        ("ui", &[][..], "MISSING_ARGUMENT", asked),
        (
            "ui",
            &["--waive-reason", "typo"][..],
            "INVALID_VALUE",
            "copy-only, revert",
        ),
        (
            "docs",
            &["--waive-reason", "copy-only"][..],
            "INVALID_VALUE",
            "trigger `docs` declares no `waive_reasons`",
        ),
    ] {
        for dry in [&[][..], &["--dry-run"][..]] {
            let out = waive_with(r, "b", trigger, &[more, dry].concat());
            let (exit, code, given) = refusal(&out);
            assert_eq!(
                (exit, code.as_str(), given.as_str()),
                (Some(2), "INPUT_INVALID", reason),
                "{trigger} {more:?} {dry:?}: {}",
                text(&out)
            );
            let error = &json(&out)["error"];
            assert_eq!(error["field"], "/waiveReason", "{error}");
            assert!(error["message"].as_str().unwrap().contains(says), "{error}");
            assert_eq!(state(r), before, "a refused call writes nothing");
        }
    }
    let waived = assert_ok(&waive_with(r, "b", "docs", &[]));
    assert!(
        waived["data"]["event"].get("waive_reason").is_none(),
        "{waived}"
    );
}

/// workflow.trigger.07 (F2, edge): a waiver from before the declaration still answers, and is said to name no reason.
#[test]
fn workflow_trigger_07_an_older_waiver_still_answers_as_reason_not_named() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "b");
    let (_, said) = read_text(r, &["workflows", "status", "b"]);
    assert!(!said.contains("reason"), "{said}");

    declare_reasons(r, "[copy-only, revert]");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(demands(&out).is_empty(), "{}", text(&out));
    assert_eq!(waivers_named(&out), ["b"]);
    assert!(
        json(&out)["data"]["waivedRequirements"][0]
            .get("reason")
            .is_none(),
        "{}",
        text(&out)
    );
    let (_, said) = read_text(r, &["gate", "check", "--diff", &format!("{base}..HEAD")]);
    assert!(
        said.contains("ui: waived on `b` by lead, reason not named — copy only"),
        "{said}"
    );
    let (_, said) = read_text(r, &["workflows", "status", "b"]);
    assert!(said.contains("reason not named"), "{said}");
}

/// workflow.trigger.08 (F3): a withdrawn waiver answers nothing, for the whole pull request and for a shipped subject,
/// its record stays as written, and a new waiver answers again.
#[test]
fn workflow_trigger_08_a_withdrawn_waiver_is_counted_by_no_check() {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    new_change(r, "b");
    new_change(r, "c");
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "b");
    assert_ok(&waive_with(r, "b", "ui", &["--one-pr"]));
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(waivers_named(&out), ["b"]);

    let written = event_files(r);
    let waivers: Vec<Value> = of_kind(r, "workflow_event")
        .iter()
        .map(|e| e["event_id"].clone())
        .collect();
    let before = state(r);
    assert_ok(&unwaive(r, "b", "ui", &["--dry-run"]));
    assert_eq!(state(r), before, "a dry run writes nothing");
    let withdrawn = assert_ok(&unwaive(r, "b", "ui", &[]));
    let mut ids = withdrawn["data"]["withdrawn"].as_array().unwrap().clone();
    ids.sort_by_key(|id| id.as_str().unwrap().to_string());
    let mut waivers = waivers;
    waivers.sort_by_key(|id| id.as_str().unwrap().to_string());
    assert_eq!(ids, waivers, "{withdrawn}");
    assert_eq!(withdrawn["data"]["event"]["event"], "skip", "{withdrawn}");
    let after = event_files(r);
    assert_eq!(after.len(), written.len() + 1);
    for file in &written {
        assert!(after.contains(file), "a waiver record changed: {}", file.0);
    }

    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let found = demands(&out);
    let asked = subjects(&found);
    for step in UI_STEPS_B.iter().chain(&UI_STEPS_C) {
        assert!(asked.contains(step), "{step}: {asked:?}");
    }
    assert!(waivers_named(&out).is_empty(), "{}", text(&out));
    waive_ui(r, "b");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));

    // A shipped subject, without a range.
    let dir = ready_to_ship_repo(
        UI_TRIGGER,
        &[("workflows/ui/1.0.0.yaml", UI)],
        "---\ntouches: [apps/view.txt]\n---\n",
    );
    let r = dir.path();
    write(r, "apps/view.txt", "view\n");
    waive_ui(r, "a");
    ship(r);
    assert_eq!(run(r, &["gate", "check"]).status.code(), Some(0));
    let asked = "workflow a:ui@1.0.0:shoot";
    let said = status_text(r);
    assert!(!said.contains(asked), "{said}");
    assert_ok(&unwaive(r, "a", "ui", &[]));
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(subjects(&demands(&out)).contains(&asked), "{}", text(&out));
    let said = status_text(r);
    assert!(said.contains(asked), "{said}");

    // A past change with no record, under a shipped subject, before a scale judgement came to be required: a waiver
    // recorded by mistake and withdrawn leaves it as it was.
    let dir = ready_to_ship_repo(UI_TRIGGER, &[("workflows/ui/1.0.0.yaml", UI)], "");
    let r = dir.path();
    ship(r);
    let config = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    let required = config.replacen(
        "  root: workflows\n",
        "  root: workflows\n  required: true\n  scale: scale/1.0.0.yaml\n",
        1,
    );
    std::fs::write(r.join("canon.yaml"), required).unwrap();
    write(r, "scale/1.0.0.yaml", SCALE);
    ok(r, &["workflows", "lock"]);
    new_change(r, "n");
    let before = gate_unjudged(r, &[]);
    assert_eq!(before.1, Some(0), "{before:?}");
    waive_ui(r, "a");
    waive_ui(r, "n");
    let (advisory, exit, violations) = gate_unjudged(r, &[]);
    assert_eq!(exit, Some(1), "a standing waiver counts: {violations}");
    assert!(advisory.is_some(), "a standing waiver counts: {violations}");
    assert_ok(&unwaive(r, "a", "ui", &[]));
    assert_ok(&unwaive(r, "n", "ui", &[]));
    assert_eq!(gate_unjudged(r, &[]), before);
}

/// workflow.trigger.09 (F3): a waiver the gate fails on, of a renamed trigger or by a role no longer permitted, is
/// withdrawn and the failure goes with it.
#[test]
fn workflow_trigger_09_withdrawing_an_invalid_waiver_clears_the_gate() {
    let dir = ui_repo("");
    let r = dir.path();
    append_config(
        r,
        "    - id: docs\n      paths: [\"docs/**\"]\n      require_workflows: [\"ui@1.0.0\"]\n      waive_roles: [lead]\n",
    );
    new_change(r, "b");
    new_change(r, "c");
    assert_ok(&waive_with(r, "b", "docs", &[]));
    waive_ui(r, "c");
    assert_eq!(run(r, &["gate", "check"]).status.code(), Some(0));

    let path = r.join("canon.yaml");
    let config = std::fs::read_to_string(&path).unwrap();
    let changed = config.replace("id: docs", "id: prose").replacen(
        "waive_roles: [lead]",
        "waive_roles: [owner]",
        1,
    );
    std::fs::write(path, changed).unwrap();
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let found = demands(&out);
    for reason in ["WORKFLOW_TRIGGER_UNKNOWN", "WORKFLOW_ROLE_MISMATCH"] {
        assert!(
            found.iter().any(|(_, message)| message.contains(reason)),
            "{reason}: {found:?}"
        );
    }

    let written = event_files(r);
    assert_ok(&unwaive(r, "b", "docs", &[]));
    assert_ok(&unwaive(r, "c", "ui", &[]));
    let out = run(r, &["gate", "check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let after = event_files(r);
    assert!(written.iter().all(|file| after.contains(file)));
}

/// workflow.trigger.10 (F3, failure path): where no waiver stands nothing is written; an unknown trigger or change and
/// a blank rationale are refused.
#[test]
fn workflow_trigger_10_nothing_to_withdraw_writes_nothing_and_unknown_names_are_refused() {
    let dir = ui_repo("");
    let r = dir.path();
    new_change(r, "b");
    let nothing = |r: &Path| {
        let before = state(r);
        let out = assert_ok(&unwaive(r, "b", "ui", &[]));
        assert_eq!(out["data"]["withdrawn"], serde_json::json!([]), "{out}");
        assert!(out["data"].get("event").is_none(), "{out}");
        assert_eq!(state(r), before, "nothing to withdraw writes nothing");
    };
    nothing(r);
    waive_ui(r, "b");
    assert_ok(&unwaive(r, "b", "ui", &[]));
    nothing(r);

    let before = state(r);
    for (change, trigger, code, reason) in [
        (
            "b",
            "no-such",
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_TRIGGER_UNKNOWN",
        ),
        ("no-such", "ui", "CHANGE_NOT_FOUND", ""),
    ] {
        let out = unwaive(r, change, trigger, &[]);
        let (exit, got, why) = refusal(&out);
        assert_eq!((exit, got.as_str()), (Some(2), code), "{}", text(&out));
        if !reason.is_empty() {
            assert_eq!(why, reason);
        }
    }
    let blank = run(
        r,
        &[
            "workflows",
            "unwaive",
            "b",
            "--trigger",
            "ui",
            "--rationale",
            " ",
        ],
    );
    assert_eq!(refusal(&blank).0, Some(2), "{}", text(&blank));
    assert_eq!(state(r), before, "a refused call writes nothing");
}

/// workflow.trigger.11 (F4): `workflows status` says which waiver stands on which reason and what was withdrawn.
#[test]
fn workflow_trigger_11_status_lists_each_waiver_and_its_withdrawal() {
    let (dir, _) = reasons_repo();
    let r = dir.path();
    new_change(r, "c");
    assert_ok(&waive_with(r, "b", "ui", &["--waive-reason", "copy-only"]));
    let withdrawal = assert_ok(&unwaive(r, "b", "ui", &[]));
    assert_ok(&waive_with(
        r,
        "b",
        "ui",
        &["--waive-reason", "revert", "--one-pr"],
    ));
    assert_ok(&waive_with(r, "b", "ui", &["--waive-reason", "copy-only"]));

    let status = ok(r, &["workflows", "status", "b"]);
    let waivers = status["data"]["waivers"].as_array().unwrap();
    assert_eq!(waivers.len(), 3, "{status}");
    let gone = &waivers[0];
    assert_eq!(
        (
            &gone["trigger"],
            &gone["role"],
            &gone["reason"],
            &gone["rationale"]
        ),
        (
            &Value::from("ui"),
            &Value::from("lead"),
            &Value::from("copy-only"),
            &Value::from("copy only")
        )
    );
    assert_eq!(gone["onePr"], false);
    assert_eq!(gone["withdrawn"]["actor"], "impl-1");
    assert_eq!(gone["withdrawn"]["rationale"], "recorded by mistake");
    assert_eq!(
        gone["withdrawn"]["event"],
        withdrawal["data"]["event"]["event_id"]
    );
    let at = gone["withdrawn"]["at"].as_str().unwrap();
    assert_eq!(waivers[1]["onePr"], true);
    assert!(waivers[1].get("withdrawn").is_none() && waivers[2].get("withdrawn").is_none());

    let (_, said) = read_text(r, &["workflows", "status", "b"]);
    let lines: Vec<&str> = said
        .lines()
        .skip_while(|line| line.trim() != "waivers:")
        .skip(1)
        .take(3)
        .collect();
    assert_eq!(lines.len(), 3, "{said}");
    for line in &lines {
        assert!(line.trim().starts_with("ui by lead, reason "), "{line}");
        assert!(line.contains("copy only"), "{line}");
    }
    assert!(
        lines[0].contains(&format!("withdrawn by impl-1 at {at}: recorded by mistake")),
        "{said}"
    );
    assert!(lines[1].contains("reason revert") && lines[1].contains("for one pull request"));
    assert!(
        !lines[2].contains("withdrawn") && !lines[2].contains("pull request"),
        "{said}"
    );

    let none = ok(r, &["workflows", "status", "c"]);
    assert!(none["data"].get("waivers").is_none(), "{none}");
    let (_, said) = read_text(r, &["workflows", "status", "c"]);
    assert!(!said.contains("waivers:"), "{said}");
}

/// workflow.trigger.12 (F4, failure path): the gate's verdict does not read the reason, and a withdrawn waiver is not
/// among those it names.
#[test]
fn workflow_trigger_12_the_verdict_does_not_read_the_reason() {
    let (dir, base) = reasons_repo();
    let r = dir.path();
    new_change(r, "c");
    assert_ok(&waive_with(r, "b", "ui", &["--waive-reason", "revert"]));
    assert_ok(&waive_with(r, "c", "ui", &["--waive-reason", "copy-only"]));
    assert_ok(&unwaive(r, "c", "ui", &[]));
    declare_reasons(r, "[copy-only]");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(demands(&out).is_empty(), "{}", text(&out));
    assert_eq!(waivers_named(&out), ["b"]);
    assert_eq!(
        json(&out)["data"]["waivedRequirements"][0]["reason"],
        "revert"
    );
    let (exit, said) = read_text(r, &["gate", "check", "--diff", &format!("{base}..HEAD")]);
    assert_eq!(exit, Some(0), "{said}");
    assert!(
        said.contains("ui: waived on `b` by lead, reason revert — copy only"),
        "{said}"
    );
}

/// A workflow of `build` and `review`; `review` is what else the entry of the second says.
fn screen(review: &str) -> String {
    format!(
        "schema: workflow/1
id: screen
version: 1.0.0
title: Screen
steps:
  - id: build
    title: Build
    evidence: {{required: false, kind: path}}
    next: [review]
  - id: review
    title: Review
    evidence: {{required: false, kind: path}}
{review}    next: []
"
    )
}

/// workflow.skip.05 (F2, failure path): a step that somebody else verifies and anyone may skip is warned of once, also
/// where another workflow inherits it, and neither the exit status nor a lock state changes.
#[test]
fn workflow_skip_05_a_skippable_step_with_an_independent_verify_is_warned_of() {
    let skippable = screen("    skippable: true\n    verify: {role: reviewer}\n");
    let dir = repo_files("", &[("workflows/screen/1.0.0.yaml", &skippable)]);
    let r = dir.path();
    let body = ok(r, &["workflows", "check"]);
    assert_eq!(warned(&body), ["WORKFLOW_SKIP_UNCHECKED"]);
    let warning = &body["data"]["warnings"][0];
    assert_eq!(warning["file"], "workflows/screen/1.0.0.yaml");
    assert_eq!(warning["pointer"], "/steps/1");
    let said = warning["message"].as_str().unwrap();
    for named in ["`review`", "skippable: false", "notNeededWhen"] {
        assert!(said.contains(named), "{said}");
    }

    let child = "schema: workflow/1
id: screen
version: 1.1.0
title: Screen
extends: screen@1.0.0
steps:
  - id: build
    override: true
    title: Build again
";
    write(r, "workflows/screen/1.1.0.yaml", child);
    let out = run(r, &["workflows", "check"]);
    let (exit, _, reason) = refusal(&out);
    assert_eq!((exit, reason.as_str()), (Some(2), "WORKFLOW_UNLOCKED"));
    assert_eq!(warned(&json(&out)), ["WORKFLOW_SKIP_UNCHECKED"]);
    ok(r, &["workflows", "lock"]);
    let body = ok(r, &["workflows", "check"]);
    assert_eq!(warned(&body), ["WORKFLOW_SKIP_UNCHECKED"]);
    let states: Vec<&Value> = body["data"]["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|version| &version["lock"])
        .collect();
    assert_eq!(states, ["locked"; 3]);
}

/// workflow.skip.06 (F2): a step that cannot be skipped by hand, has no `verify` or one that need not be independent is
/// not warned of, beside one that is.
#[test]
fn workflow_skip_06_a_step_that_loses_no_independent_verify_is_not_warned_of() {
    // the entry of `review` ends the file, so further steps follow it
    let steps = "    skippable: true
    verify: {role: reviewer}
    next: [required]
  - id: required
    title: Required
    evidence: {required: false, kind: path}
    skippable: false
    verify: {role: reviewer}
    next: [unverified]
  - id: unverified
    title: Unverified
    evidence: {required: false, kind: path}
    skippable: true
    next: [own]
  - id: own
    title: Own
    evidence: {required: false, kind: path}
    skippable: true
    verify: {role: reviewer, independent: false}
    next: [by-default]
  - id: by-default
    title: By default
    evidence: {required: false, kind: path}
    verify: {role: reviewer}
";
    let dir = repo_files("", &[("workflows/screen/1.0.0.yaml", &screen(steps))]);
    let body = ok(dir.path(), &["workflows", "check"]);
    let warned_of: Vec<&Value> = body["data"]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|warning| &warning["pointer"])
        .collect();
    assert_eq!(warned_of, ["/steps/1"], "{body}");
}

// ------------------------------------------------------------------------------------------------ claims (0.73)

/// [`ui_repo`] with the change of each of `briefs` (id, `touches`), in a range that begins before them.
fn claims_repo(briefs: &[(&str, &str)]) -> (TempDir, String) {
    let dir = ui_repo("");
    let r = dir.path();
    let base = head(r);
    for (id, touches) in briefs {
        create_change(r, id);
        write_brief(r, id, touches);
    }
    (dir, base)
}

/// The open steps of `ui@1.0.0` a check holds against `changes`, as subjects.
fn ui_steps(changes: &[&str]) -> Vec<String> {
    changes
        .iter()
        .flat_map(|change| {
            ["shoot", "read"].map(|step| format!("workflow {change}:ui@1.0.0:{step}"))
        })
        .collect()
}

/// `triggerClaims` of a check: null when every change was asked.
fn claims(out: &Output) -> Value {
    json(out)["data"]["triggerClaims"].clone()
}

/// The claims of trigger `ui` that asked `asked` and not `not_asked`.
fn ui_claims(asked: &[&str], not_asked: &[&str]) -> Value {
    serde_json::json!([{"trigger": "ui", "asked": asked, "notAsked": not_asked}])
}

/// gate.claims.02 (F1, failure path): a file no change lists is asked of every change.
#[test]
fn gate_claims_02_a_file_that_no_change_lists_is_asked_of_every_change() {
    let (dir, base) = claims_repo(&[("a", "\"**/a.txt\""), ("b", "\"**/b.txt\"")]);
    let r = dir.path();
    write(r, "apps/a.txt", "a\n");
    write(r, "apps/shared.txt", "shared\n");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let found = demands(&out);
    assert_eq!(subjects(&found), ui_steps(&["a", "b"]), "{}", text(&out));
    assert!(
        all_say(
            &found,
            "`apps/shared.txt` is in the `touches:` of no open change"
        ),
        "{found:?}"
    );
    assert!(claims(&out).is_null(), "{}", text(&out));
}

/// gate.claims.03 (F1): a change that lists no path is left out when the others list every file, and only then.
#[test]
fn gate_claims_03_a_change_that_lists_no_path_is_left_out_only_when_others_list_every_file() {
    let (dir, base) = claims_repo(&[("a", "\"**/a.txt\""), ("c", "")]);
    let r = dir.path();
    write(r, "apps/a.txt", "a\n");
    let out = pr_check(r, &base);
    assert_eq!(subjects(&demands(&out)), ui_steps(&["a"]), "{}", text(&out));
    assert!(
        all_say(&demands(&out), "asked of `a`, whose brief's `touches:`"),
        "{}",
        text(&out)
    );
    assert_eq!(claims(&out), ui_claims(&["a"], &["c"]), "{}", text(&out));
    let range = format!("{base}..HEAD");
    let (_, said) = read_text(r, &["gate", "check", "--diff", &range]);
    assert!(
        said.contains("ui: asked of `a`; not of `c`, whose `touches` names none"),
        "{said}"
    );
    let alone = run(r, &["gate", "check", "--change", "c", "--diff", &range]);
    assert_eq!(
        subjects(&demands(&alone)),
        ui_steps(&["c"]),
        "{}",
        text(&alone)
    );
    assert!(claims(&alone).is_null(), "{}", text(&alone));

    write(r, "apps/other.txt", "other\n");
    let out = pr_check(r, &base);
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["a", "c"]),
        "{}",
        text(&out)
    );
    assert!(claims(&out).is_null(), "{}", text(&out));
}

/// gate.claims.04 (F1, failure path): a wide `touches` takes nothing from a change that lists the file, and whoever it
/// takes the file from nobody is asked in its place.
#[test]
fn gate_claims_04_a_wide_touches_takes_nothing_from_a_change_that_lists_the_file() {
    let briefs = [("a", "\"**/*.txt\""), ("b", "\"**/b.txt\""), ("c", "")];
    let (dir, base) = claims_repo(&briefs);
    let r = dir.path();
    write(r, "apps/b.txt", "b\n");
    let out = pr_check(r, &base);
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["a", "b"]),
        "{}",
        text(&out)
    );
    assert_eq!(
        claims(&out),
        ui_claims(&["a", "b"], &["c"]),
        "{}",
        text(&out)
    );

    let (dir, base) = claims_repo(&briefs);
    let r = dir.path();
    write(r, "apps/other.txt", "other\n");
    let out = pr_check(r, &base);
    assert_eq!(subjects(&demands(&out)), ui_steps(&["a"]), "{}", text(&out));
    assert_eq!(
        claims(&out),
        ui_claims(&["a"], &["b", "c"]),
        "{}",
        text(&out)
    );
}

/// gate.claims.05 (F1): a change that started the workflow, or whose own `touches` holds it to the trigger, stays asked.
#[test]
fn gate_claims_05_a_change_that_started_the_workflow_keeps_being_asked_for_it() {
    let (dir, base) = claims_repo(&[
        ("a", "\"**/a.txt\""),
        ("b", "\"server/**\""),
        ("d", "\"apps/d.txt\""),
    ]);
    let r = dir.path();
    assert_ok(&done_in(r, "b", "ui@1.0.0", "shoot", None));
    write(r, "apps/a.txt", "a\n");
    let out = pr_check(r, &base);
    let mut expected = ui_steps(&["a"]);
    expected.push("workflow b:ui@1.0.0:read".to_string());
    expected.extend(ui_steps(&["d"]));
    let found = demands(&out);
    let mut held = subjects(&found);
    held.sort_unstable();
    expected.sort_unstable();
    assert_eq!(held, expected, "{}", text(&out));
    assert_eq!(claims(&out), ui_claims(&["a"], &["b"]), "{}", text(&out));

    // A waiver for one pull request, however old, still releases `e` from what its own brief lists: it is left out.
    let dir = ui_repo("");
    let r = dir.path();
    create_change(r, "e");
    write_brief(r, "e", "\"apps/e.txt\"");
    assert_ok(&waive_with(r, "e", "ui", &["--one-pr"]));
    commit(r);
    let base = head(r);
    edit_brief(r, "e");
    new_change(r, "a");
    write_brief(r, "a", "\"**/a.txt\"");
    write(r, "apps/a.txt", "a\n");
    let out = pr_check(r, &base);
    assert_eq!(subjects(&demands(&out)), ui_steps(&["a"]), "{}", text(&out));
    assert_eq!(claims(&out), ui_claims(&["a"], &["e"]), "{}", text(&out));
}

/// gate.claims.06 (F1, failure path): what a dropped or a finished change lists takes no file from the open ones.
#[test]
fn gate_claims_06_a_closed_or_finished_change_takes_no_file_from_the_others() {
    let (dir, base) = claims_repo(&[("a", "\"**/a.txt\""), ("c", ""), ("gone", "\"**/*.txt\"")]);
    let r = dir.path();
    let dropped = ["changes", "drop", "gone", "--approver", "Ana"];
    ok(
        r,
        &[&dropped[..], &["--reason", "not built", "--ref", "chat 1"]].concat(),
    );
    write(r, "apps/x.txt", "x\n");
    let out = pr_check(r, &base);
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["a", "c"]),
        "{}",
        text(&out)
    );
    assert!(claims(&out).is_null(), "{}", text(&out));

    let dir = ui_repo("");
    let r = dir.path();
    create_change(r, "done");
    write_brief(r, "done", "\"**/*.txt\"");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "done", "ui@1.0.0", step, None));
    }
    commit(r);
    let base = head(r);
    edit_brief(r, "done");
    new_change(r, "a");
    write_brief(r, "a", "\"**/a.txt\"");
    new_change(r, "c");
    write(r, "apps/x.txt", "x\n");
    commit_dated(r, "2099-01-01T00:00:00Z");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["a", "c"]),
        "{}",
        text(&out)
    );

    // The same of a check of the pull request the two are linked to, which asks a linked change finished or not.
    let dir = ui_repo("");
    let r = dir.path();
    create_change(r, "done");
    write_brief(r, "done", "\"apps/**\"");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "done", "ui@1.0.0", step, None));
    }
    commit(r);
    let base = head(r);
    new_change(r, "new");
    link_to_five(r, &["done", "new"]);
    write(r, "apps/screen.ts", "screen\n");
    commit_dated(r, "2099-01-01T00:00:00Z");
    let out = linked_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["new"]),
        "{}",
        text(&out)
    );
    assert_eq!(
        claims(&out),
        outdated_claims(&["done", "new"], &["done"]),
        "{}",
        text(&out)
    );

    // A finished change with no answer to the trigger owes it nothing either: here its waiver was for one pull request.
    let dir = ui_repo("");
    let r = dir.path();
    write(r, "workflows/note/1.0.0.yaml", NOTE);
    ok(r, &["workflows", "lock"]);
    create_change(r, "done");
    write_brief(r, "done", "\"apps/**\"");
    assert_ok(&done_in(r, "done", "note@1.0.0", "jot", None));
    assert_ok(&waive_with(r, "done", "ui", &["--one-pr"]));
    commit(r);
    let base = head(r);
    edit_brief(r, "done");
    new_change(r, "new");
    write(r, "apps/screen.ts", "screen\n");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["new"]),
        "{}",
        text(&out)
    );
    assert!(claims(&out).is_null(), "{}", text(&out));
}

/// gate.claims.07 (F1, failure path): a change whose brief does not read is asked, and a path an edit took from an approved
/// brief is still its change's.
#[test]
fn gate_claims_07_a_brief_that_does_not_read_is_asked_and_a_removed_path_is_still_its_changes() {
    let (dir, base) = claims_repo(&[("a", "\"**/a.txt\""), ("u", "nonsense")]);
    let r = dir.path();
    write(r, "apps/a.txt", "a\n");
    let out = pr_check(r, &base);
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["a", "u"]),
        "{}",
        text(&out)
    );
    assert!(claims(&out).is_null(), "{}", text(&out));

    let (dir, base) = claims_repo(&[("a", "\"**/a.txt\""), ("c", "\"**/c.txt\"")]);
    let r = dir.path();
    ok(
        r,
        &[
            "briefs",
            "approve",
            "c",
            "--approver",
            "Owner",
            "--note",
            "approved",
        ],
    );
    let path = r.join(".canon/changes/c/brief.md");
    let approved = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        approved.replace("touches: [\"**/c.txt\"]", "touches: []"),
    )
    .unwrap();
    write(r, "apps/c.txt", "c\n");
    let out = pr_check(r, &base);
    assert_eq!(subjects(&demands(&out)), ui_steps(&["c"]), "{}", text(&out));
    assert_eq!(claims(&out), ui_claims(&["c"], &["a"]), "{}", text(&out));
}

/// gate.claims.08 (F1, failure path): neither a waiver nor the steps of a change that is not asked meet the trigger.
#[test]
fn gate_claims_08_an_answer_of_a_change_that_is_not_asked_meets_no_trigger() {
    let (dir, base) = claims_repo(&[("a", "\"**/a.txt\""), ("b", "\"server/**\"")]);
    let r = dir.path();
    write(r, "apps/a.txt", "a\n");
    waive_ui(r, "b");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(subjects(&demands(&out)), ui_steps(&["a"]), "{}", text(&out));
    assert_eq!(waivers_named(&out), [""; 0]);

    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "b", "ui@1.0.0", step, None));
    }
    let out = pr_check(r, &base);
    assert_eq!(subjects(&demands(&out)), ui_steps(&["a"]), "{}", text(&out));

    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "a", "ui@1.0.0", step, None));
    }
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

/// Links each of `changes` to the pull request 5 of `acme/shop`.
fn link_to_five(r: &Path, changes: &[&str]) {
    for change in changes {
        let url = "https://github.com/acme/shop/pull/5";
        ok(r, &["changes", "link", change, "--url", url]);
    }
}

/// Commit, then the check of the pull request 5 over `<base>..HEAD`.
fn linked_check(r: &Path, base: &str) -> Output {
    commit(r);
    let range = format!("{base}..HEAD");
    let asked = ["gate", "check", "--pull-request", "acme/shop#5", "--diff"];
    run(r, &[&asked[..], &[&range]].concat())
}

/// Commits what is there as written at `date`, the author date of the commit.
fn commit_dated(r: &Path, date: &str) {
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "dated", "--date", date]);
}

/// The claims of trigger `ui` that asked every change of `asked`, those of `before` having answered before the files.
fn outdated_claims(asked: &[&str], before: &[&str]) -> Value {
    serde_json::json!([{"trigger": "ui", "asked": asked, "notAsked": [], "answeredBefore": before}])
}

/// gate.claims.10 (F1, failure path): a waiver given before the files were changed leaves nobody out, whichever way the
/// check is called, and the answer says whose it is.
#[test]
fn gate_claims_10_an_answer_older_than_the_files_leaves_nobody_out() {
    let dir = ui_repo("");
    let r = dir.path();
    create_change(r, "w");
    write_brief(r, "w", "\"**/*.txt\"");
    waive_ui(r, "w");
    commit(r);
    let base = head(r);
    edit_brief(r, "w");
    new_change(r, "n");
    write(r, "apps/x.txt", "x\n");
    commit_dated(r, "2099-01-01T00:00:00Z");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(subjects(&demands(&out)), ui_steps(&["n"]), "{}", text(&out));
    assert_eq!(
        claims(&out),
        outdated_claims(&["n", "w"], &["w"]),
        "{}",
        text(&out)
    );
    assert!(
        all_say(
            &demands(&out),
            "the answer of `w` is older than the first change of `apps/x.txt`"
        ),
        "{}",
        text(&out)
    );
    let range = format!("{base}..HEAD");
    let (_, said) = read_text(r, &["gate", "check", "--diff", &range]);
    assert!(
        said.contains("answer older than the files, so `touches` not counted: `w`"),
        "{said}"
    );

    link_to_five(r, &["w", "n"]);
    let out = linked_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(subjects(&demands(&out)), ui_steps(&["n"]), "{}", text(&out));
}

/// gate.claims.11 (F1): an answer given after the files were first changed leaves others out, also once the base branch,
/// which changed one of them after the answer, was merged in. The answer is from before the range, so nothing but the
/// files it lists says whom it serves.
#[test]
fn gate_claims_11_an_answer_after_the_first_change_still_releases_after_a_merge_of_the_base() {
    let dir = ui_repo("");
    let r = dir.path();
    write(r, "apps/a.txt", "1\n2\n3\n4\n5\n");
    create_change(r, "a");
    write_brief(r, "a", "\"**/a.txt\"");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "a", "ui@1.0.0", step, None));
    }
    commit(r);
    let base = head(r);
    git(r, &["switch", "-q", "-c", "work"]);
    write(r, "apps/a.txt", "one\n2\n3\n4\n5\n");
    commit_dated(r, "2020-01-01T00:00:00Z");
    edit_brief(r, "a");
    new_change(r, "c");
    commit(r);

    git(r, &["switch", "-q", "main"]);
    write(r, "apps/a.txt", "1\n2\n3\n4\nfive\n");
    commit(r);
    git(r, &["switch", "-q", "work"]);
    git(r, &["merge", "-q", "--no-edit", "main"]);

    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(claims(&out), ui_claims(&["a"], &["c"]), "{}", text(&out));
}

/// gate.claims.12 (F1, failure path): where git cannot date the files, as in a shallow clone, an answer leaves nobody out.
#[test]
fn gate_claims_12_an_answer_that_cannot_be_dated_leaves_nobody_out() {
    let dir = ui_repo("");
    let r = dir.path();
    create_change(r, "a");
    write_brief(r, "a", "\"**/a.txt\"");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "a", "ui@1.0.0", step, None));
    }
    commit(r);
    let base = head(r);
    write(r, "apps/a.txt", "a\n");
    commit_dated(r, "2020-01-01T00:00:00Z");
    edit_brief(r, "a");
    new_change(r, "c");
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(claims(&out), ui_claims(&["a"], &["c"]), "{}", text(&out));

    // the first commit of the repository, which the range does not reach, made its boundary
    let first = Command::new("git")
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .current_dir(r)
        .output()
        .expect("spawn git");
    std::fs::write(r.join(".git/shallow"), first.stdout).unwrap();
    let out = pr_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(subjects(&demands(&out)), ui_steps(&["c"]), "{}", text(&out));
    assert_eq!(
        claims(&out),
        serde_json::json!([{"trigger": "ui", "asked": ["a", "c"], "notAsked": [], "undated": ["a"]}]),
        "{}",
        text(&out)
    );
    assert!(
        all_say(
            &demands(&out),
            "the dates could not be read to say whether the answer of `a` is newer"
        ),
        "{}",
        text(&out)
    );
    let range = format!("{base}..HEAD");
    let (_, said) = read_text(r, &["gate", "check", "--diff", &range]);
    assert!(
        said.contains("dates could not be read, so `touches` not counted: `a`"),
        "{said}"
    );
}

/// Waits, and returns a second in git's form that is later than every record made before the call and earlier than every
/// one made after it.
fn a_second_between() -> String {
    std::thread::sleep(std::time::Duration::from_millis(2100));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    format!("@{} +0000", now - 1)
}

/// gate.claims.14 (F1, failure path): an answer that is newer than one listed file and older than another, added later,
/// leaves nobody out.
#[test]
fn gate_claims_14_an_answer_older_than_any_listed_file_leaves_nobody_out() {
    let dir = ui_repo("");
    let r = dir.path();
    create_change(r, "old");
    write_brief(r, "old", "\"apps/**\"");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "old", "ui@1.0.0", step, None));
    }
    commit(r);
    let base = head(r);
    new_change(r, "new");
    link_to_five(r, &["old", "new"]);
    write(r, "apps/a.txt", "a\n");
    commit_dated(r, "2020-01-01T00:00:00Z");
    write(r, "apps/b.txt", "b\n");
    commit_dated(r, "2099-01-01T00:00:00Z");
    let out = linked_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(
        subjects(&demands(&out)),
        ui_steps(&["new"]),
        "{}",
        text(&out)
    );
    assert_eq!(
        claims(&out),
        outdated_claims(&["new", "old"], &["old"]),
        "{}",
        text(&out)
    );
    assert!(
        all_say(
            &demands(&out),
            "the answer of `old` is older than the first change of `apps/b.txt`"
        ),
        "{}",
        text(&out)
    );
}

/// gate.claims.15 (F1, failure path): of two required workflows, one done before the files changed and one after, the
/// old one dates the answer.
#[test]
fn gate_claims_15_one_fresh_workflow_does_not_vouch_for_an_old_one() {
    let dir = bare();
    let r = dir.path();
    append_config(
        r,
        "workflows:\n  root: workflows\n  triggers:\n    - id: ui\n      paths: [\"apps/**\"]\n      require_workflows: [\"ui@1.0.0\", \"note@1.0.0\"]\n      waive_roles: [lead]\n",
    );
    write(r, "workflows/delivery/1.0.0.yaml", DELIVERY);
    write(r, "workflows/ui/1.0.0.yaml", UI);
    write(r, "workflows/note/1.0.0.yaml", NOTE);
    ok(r, &["workflows", "lock"]);
    create_change(r, "old");
    write_brief(r, "old", "\"apps/**\"");
    for step in ["shoot", "read"] {
        assert_ok(&done_in(r, "old", "ui@1.0.0", step, None));
    }
    let between = a_second_between();
    assert_ok(&done_in(r, "old", "note@1.0.0", "jot", None));
    commit(r);
    let base = head(r);
    new_change(r, "new");
    link_to_five(r, &["old", "new"]);
    write(r, "apps/screen.ts", "screen\n");
    commit_dated(r, &between);
    let out = linked_check(r, &base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(
        claims(&out),
        outdated_claims(&["new", "old"], &["old"]),
        "{}",
        text(&out)
    );
}

/// gate.claims.16 (F1): steps done after a waiver date the answer, and an answer given in the second the file was written
/// has seen it.
#[test]
fn gate_claims_16_the_newest_answer_counts_also_in_the_second_of_the_commit() {
    for waived_first in [true, false] {
        let dir = ui_repo("");
        let r = dir.path();
        create_change(r, "w");
        write_brief(r, "w", "\"**/a.txt\"");
        let between = waived_first.then(|| {
            waive_ui(r, "w");
            a_second_between()
        });
        assert_ok(&done_in(r, "w", "ui@1.0.0", "shoot", None));
        let read = assert_ok(&done_in(r, "w", "ui@1.0.0", "read", None));
        let answered = &read["data"]["event"]["at"].as_str().unwrap()[..19];
        let written = between.unwrap_or_else(|| format!("{answered}Z"));
        commit(r);
        let base = head(r);
        edit_brief(r, "w");
        new_change(r, "c");
        write(r, "apps/a.txt", "a\n");
        commit_dated(r, &written);
        let out = pr_check(r, &base);
        assert_eq!(out.status.code(), Some(0), "{waived_first} {}", text(&out));
        assert_eq!(claims(&out), ui_claims(&["w"], &["c"]), "{}", text(&out));
    }
}
