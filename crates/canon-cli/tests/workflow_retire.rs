//! `canon workflows retire` (0.62 `canon-0-62-workflow-retire`) against the built `canon` binary: a change that moved to
//! a newer version of a workflow stops being asked for the older one. The tests read machine fields (codes, reasons,
//! exits, stored fields, bytes); they read a message only where a scenario is about what a refusal names.
//!
//! Tests are named by scenario id (`workflow_retire_02_…` proves `workflow.retire.02`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(String, Vec<u8>)>;

const OLD: &str = "delivery@1.3.0";
const NEW: &str = "delivery@1.4.0";

/// `delivery@1.3.0`: `plan`, `build`, `ship`.
const DELIVERY_13: &str = "schema: workflow/1
id: delivery
version: 1.3.0
title: Delivery
steps:
  - id: plan
    title: Plan
    evidence: {required: false, kind: path}
    next: [build]
  - id: build
    title: Build
    evidence: {required: true, kind: command}
    next: [ship]
  - id: ship
    title: Ship
    evidence: {required: false, kind: path}
    next: []
";

/// `delivery@1.4.0`, which does not extend 1.3.0: `design`, `build`, `release`.
const DELIVERY_14: &str = "schema: workflow/1
id: delivery
version: 1.4.0
title: Delivery
steps:
  - id: design
    title: Design
    evidence: {required: false, kind: path}
    next: [build]
  - id: build
    title: Build
    evidence: {required: true, kind: command}
    next: [release]
  - id: release
    title: Release
    evidence: {required: false, kind: path}
    next: []
";

/// `quick` follows nothing of its own; `pinned` always follows 1.3.0.
const SCALE: &str = "schema: scale/1
version: 1.0.0
levels:
  - id: quick
    title: Quick
    criteria:
      - {id: risky, text: Is it risky?, no: true}
    steps: all
  - id: pinned
    title: Pinned
    criteria:
      - {id: risky, text: Is it risky?, yes: true}
    always: [delivery@1.3.0]
    steps: all
";

const TRIGGER: &str = "  triggers:\n    - id: ui-surface\n      paths: [\"ui/**\"]\n      require_workflows: [\"delivery@1.3.0\"]\n";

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

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    json(&out)
}

/// The refusal of a call that must write nothing: `(code, reason)`.
fn refused(repo: &Path, args: &[&str]) -> (String, String) {
    let before = state(repo);
    let out = run(repo, args);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {}", text(&out));
    assert_eq!(state(repo), before, "a refused call writes nothing");
    let body = json(&out);
    let field = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (field("code"), field("reason"))
}

fn conflict(reason: &str) -> (String, String) {
    ("WORKFLOW_RETIRE_CONFLICT".to_string(), reason.to_string())
}

fn message(repo: &Path, args: &[&str]) -> String {
    json(&run(repo, args))["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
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

/// What a refused write and a preview leave alone: the ledger, the changes and the lock.
fn state(r: &Path) -> (Files, Files, Vec<u8>) {
    (
        tree(&r.join(".canon/ledger")),
        tree(&r.join(".canon/changes")),
        std::fs::read(r.join(".canon/workflows.lock")).unwrap_or_default(),
    )
}

fn events(r: &Path) -> Vec<Value> {
    tree(&r.join(".canon/ledger"))
        .into_iter()
        .filter_map(|(_, bytes)| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(|body| body["kind"] == "workflow_event")
        .collect()
}

fn retire_events(r: &Path) -> Vec<Value> {
    let mut out: Vec<Value> = events(r)
        .into_iter()
        .filter(|e| e["event"] == "retire")
        .collect();
    out.sort_by_key(|e| e["change_id"].as_str().unwrap_or_default().to_string());
    out
}

fn write(r: &Path, rel: &str, body: &str) {
    let path = r.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn commit(r: &Path) {
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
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

fn set_brief(r: &Path, change: &str, frontmatter: &str) {
    write(
        r,
        &format!(".canon/changes/{change}/brief.md"),
        &brief(frontmatter),
    );
    ok(r, &["briefs", "attribute", change]);
}

/// A repo with the subject `s`, the changes `a` and `b`, `delivery` 1.3.0 and 1.4.0 locked, and `extra` lines of the
/// `workflows:` section with its `files`; everything committed.
fn repo_with(extra: &str, files: &[(&str, &str)]) -> TempDir {
    repo_of(&["a", "b"], extra, files)
}

/// [`repo_with`] with the changes `changes`.
fn repo_of(changes: &[&str], extra: &str, files: &[(&str, &str)]) -> TempDir {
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
    let config = r.join("canon.yaml");
    let current = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!(
            "{}\nworkflows:\n  root: workflows\n{extra}",
            current.trim_end()
        ),
    )
    .unwrap();
    write(r, "workflows/delivery/1.3.0.yaml", DELIVERY_13);
    write(r, "workflows/delivery/1.4.0.yaml", DELIVERY_14);
    for (rel, body) in files {
        write(r, rel, body);
    }
    ok(r, &["workflows", "lock"]);
    for &change in changes {
        ok(
            r,
            &[
                "changes",
                "create",
                "--id",
                change,
                "--subject",
                "s",
                "--title",
                change,
            ],
        );
        set_brief(r, change, "");
    }
    commit(r);
    dir
}

fn repo() -> TempDir {
    repo_with("", &[])
}

fn done(r: &Path, change: &str, workflow: &str, step: &str) {
    let mut args = vec![
        "workflows",
        "done",
        change,
        "--workflow",
        workflow,
        "--step",
        step,
    ];
    if step == "build" {
        args.extend(["--evidence", "cargo test"]);
    }
    ok(r, &args);
}

/// The arguments of a retirement of `changes`, without `--commit`.
fn retire_args<'a>(changes: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["workflows", "retire"];
    args.extend_from_slice(changes);
    args.extend(["--workflow", OLD, "--successor", NEW]);
    args
}

fn preview(r: &Path, changes: &[&str]) -> Value {
    ok(r, &retire_args(changes))["data"].clone()
}

fn digest(r: &Path, changes: &[&str]) -> String {
    preview(r, changes)["planDigest"]
        .as_str()
        .expect("a plan digest")
        .to_string()
}

/// The commit of `changes` with the digest `plan` and `extra` arguments.
fn commit_args<'a>(changes: &[&'a str], plan: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = retire_args(changes);
    args.extend(["--commit", "--plan-digest", plan]);
    args.extend_from_slice(extra);
    args
}

const BY_ANA: [&str; 4] = ["--rationale", "1.4.0 replaces it", "--approver", "Ana"];

fn retire(r: &Path, changes: &[&str]) {
    let plan = digest(r, changes);
    let out = run(r, &commit_args(changes, &plan, &BY_ANA));
    assert!(out.status.success(), "{}", text(&out));
}

/// The subjects of the workflow violations `canon gate check --change <change>` reports.
fn gate(r: &Path, change: &str) -> Vec<String> {
    let out = run(r, &["gate", "check", "--change", change]);
    json(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter_map(|v| v["subject"].as_str())
        .filter(|subject| subject.starts_with(&format!("workflow {change}:")))
        .map(str::to_string)
        .collect()
}

fn open_steps(r: &Path, change: &str, version: &str) -> Vec<String> {
    gate(r, change)
        .iter()
        .filter_map(|subject| subject.strip_prefix(&format!("workflow {change}:{version}:")))
        .map(str::to_string)
        .collect()
}

/// workflow.retire.01 (F1): a preview lists each change with the open steps of the old version and writes nothing; the
/// commit records one `retire` event per change and changes no earlier record.
#[test]
fn workflow_retire_01_a_previewed_retirement_records_one_event_per_change() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    done(r, "a", OLD, "build");
    done(r, "b", OLD, "plan");
    let before = state(r);
    let listed = preview(r, &["a", "b"]);
    assert_eq!(state(r), before, "a preview writes nothing");
    assert_eq!(listed["committed"], false);
    assert_eq!(listed["changes"][0]["change"], "a");
    assert_eq!(
        listed["changes"][0]["openSteps"],
        serde_json::json!(["ship"])
    );
    assert_eq!(listed["changes"][1]["change"], "b");
    assert_eq!(
        listed["changes"][1]["openSteps"],
        serde_json::json!(["build", "ship"])
    );
    retire(r, &["a", "b"]);
    let recorded = retire_events(r);
    assert_eq!(recorded.len(), 2);
    for (event, change) in recorded.iter().zip(["a", "b"]) {
        assert_eq!(event["change_id"], change);
        assert_eq!(event["workflow"], OLD);
        assert_eq!(event["successor"], NEW);
        assert_eq!(event["rationale"], "1.4.0 replaces it");
        assert_eq!(event["approver"], "Ana");
        assert_eq!(event["actor"]["session_id"], "s-impl");
        assert!(event["at"].is_string());
    }
    let after = state(r).0;
    for file in &before.0 {
        assert!(
            after.contains(file),
            "an earlier record changed: {}",
            file.0
        );
    }
}

/// workflow.retire.02 (F1, failure path): a successor that is not a higher version of the same id.
#[test]
fn workflow_retire_02_a_successor_that_is_not_newer_is_refused() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    for successor in [OLD, "delivery@1.2.0", "other@2.0.0"] {
        let args = [
            "workflows",
            "retire",
            "a",
            "--workflow",
            OLD,
            "--successor",
            successor,
        ];
        assert_eq!(
            refused(r, &args),
            conflict("WORKFLOW_RETIRE_NOT_NEWER"),
            "{successor}"
        );
    }
}

/// workflow.retire.03 (F1, failure path): a change that does not follow the version, or has retired it, refuses the whole
/// call and is named, also when only the second change fails.
#[test]
fn workflow_retire_03_a_change_that_does_not_follow_the_version_refuses_every_change() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    assert_eq!(
        refused(r, &retire_args(&["a", "b"])),
        conflict("WORKFLOW_RETIRE_NOT_FOLLOWED")
    );
    assert!(message(r, &retire_args(&["a", "b"])).contains("`b`"));
    assert_eq!(
        refused(r, &commit_args(&["a", "b"], "sha256:00", &BY_ANA)),
        conflict("WORKFLOW_RETIRE_NOT_FOLLOWED")
    );
    retire(r, &["a"]);
    assert_eq!(
        refused(r, &retire_args(&["a"])),
        conflict("WORKFLOW_RETIRE_NOT_FOLLOWED")
    );
}

/// workflow.retire.04 (F1, failure path): the change's scale level always follows the old version.
#[test]
fn workflow_retire_04_a_version_the_scale_level_follows_is_still_required() {
    let dir = repo_with("  scale: scale.yaml\n", &[("scale.yaml", SCALE)]);
    let r = dir.path();
    ok(
        r,
        &[
            "workflows",
            "judge",
            "a",
            "--level",
            "pinned",
            "--answer",
            "risky=yes",
        ],
    );
    done(r, "a", OLD, "plan");
    assert_eq!(
        refused(r, &retire_args(&["a"])),
        conflict("WORKFLOW_RETIRE_STILL_REQUIRED")
    );
    assert!(message(r, &retire_args(&["a"])).contains("`pinned`"));
}

/// workflow.retire.05 (F1, failure path): an unwaived trigger that matches the paths the brief touches.
#[test]
fn workflow_retire_05_a_version_an_unwaived_trigger_requires_is_still_required() {
    let dir = repo_with(TRIGGER, &[]);
    let r = dir.path();
    set_brief(r, "a", "---\ntouches: [ui/app.tsx]\n---\n");
    done(r, "a", OLD, "plan");
    assert_eq!(
        refused(r, &retire_args(&["a"])),
        conflict("WORKFLOW_RETIRE_STILL_REQUIRED")
    );
    assert!(message(r, &retire_args(&["a"])).contains("`ui-surface`"));
}

/// #398 point 1: where a trigger requires the retired version and no path of the brief asks for it, the refusal of a
/// record names the two ways on, since a `--diff` check can ask for the version still.
#[test]
fn a_record_refused_as_retired_names_touches_and_the_waiver_where_a_trigger_requires_the_version() {
    let dir = repo_with(TRIGGER, &[]);
    let r = dir.path();
    done(r, "a", OLD, "plan");
    retire(r, &["a"]);
    let args = [
        "workflows",
        "done",
        "a",
        "--workflow",
        OLD,
        "--step",
        "ship",
    ];
    assert_eq!(refused(r, &args), conflict("WORKFLOW_RETIRED"));
    let said = message(r, &args);
    assert!(
        said.contains("`touches`") && said.contains("canon workflows waive a --trigger ui-surface"),
        "{said}"
    );
}

/// workflow.retire.06 (F1): the brief's `workflow` tag keeps the version asked for, and the refusal names it; once the tag
/// names the newer version and the brief is approved again, the retirement passes and the gate asks for 1.4.0 alone.
#[test]
fn workflow_retire_06_the_briefs_tag_holds_the_version_until_a_new_approval_changes_it() {
    let dir = repo();
    let r = dir.path();
    let approve = [
        "briefs",
        "approve",
        "a",
        "--approver",
        "Ana",
        "--note",
        "ok",
    ];
    set_brief(r, "a", "---\nworkflow: delivery@1.3.0\nstep: plan\n---\n");
    ok(r, &approve);
    done(r, "a", OLD, "plan");
    done(r, "a", OLD, "build");
    assert_eq!(
        refused(r, &retire_args(&["a"])),
        conflict("WORKFLOW_RETIRE_STILL_REQUIRED")
    );
    let refusal = message(r, &retire_args(&["a"]));
    assert!(refusal.contains("workflow: delivery@1.3.0"), "{refusal}");

    set_brief(r, "a", "---\nworkflow: delivery@1.4.0\nstep: design\n---\n");
    ok(r, &approve);
    retire(r, &["a"]);
    assert_eq!(open_steps(r, "a", OLD), Vec::<String>::new());
    assert_eq!(open_steps(r, "a", NEW), ["design", "build", "release"]);
}

/// A delegate is told that the tag a person's approval did not read waits for that person.
#[test]
fn a_delegated_approval_over_a_persons_names_the_workflow_changed_since() {
    let dir = repo();
    let r = dir.path();
    set_brief(r, "a", "---\nworkflow: delivery@1.3.0\nstep: plan\n---\n");
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "ok",
        ],
    );
    set_brief(r, "a", "---\nworkflow: delivery@1.4.0\nstep: design\n---\n");
    let policy = r.join(".canon/policy.yaml");
    let delegating = format!(
        "{}\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n",
        std::fs::read_to_string(&policy).unwrap_or_default()
    );
    std::fs::write(&policy, delegating).unwrap();
    let refusal = message(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-session",
            "--delegated",
        ],
    );
    for tag in ["`Ana`", "`delivery@1.3.0`", "`delivery@1.4.0`"] {
        assert!(refusal.contains(tag), "{tag}: {refusal}");
    }
}

/// workflow.retire.07 (F1, failure path): a successor that is unknown, unlocked or changed gives today's refusal.
#[test]
fn workflow_retire_07_an_unusable_successor_is_refused_as_today() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    let to = |successor: &'static str| {
        [
            "workflows",
            "retire",
            "a",
            "--workflow",
            OLD,
            "--successor",
            successor,
        ]
    };
    assert_eq!(refused(r, &to("delivery@1.9.0")).0, "WORKFLOW_NOT_FOUND");
    write(
        r,
        "workflows/delivery/1.5.0.yaml",
        &DELIVERY_14.replace("version: 1.4.0", "version: 1.5.0"),
    );
    assert_eq!(
        refused(r, &to("delivery@1.5.0")).0,
        "WORKFLOW_LOCK_REQUIRED"
    );
    write(
        r,
        "workflows/delivery/1.4.0.yaml",
        &DELIVERY_14.replace("title: Delivery", "title: Delivery, edited"),
    );
    assert_eq!(refused(r, &to(NEW)).0, "WORKFLOW_LOCK_CONFLICT");
}

/// workflow.retire.08 (F1): an agent role needs a relayed answer or `--delegated`; a relayed answer records who relayed it.
#[test]
fn workflow_retire_08_an_agent_role_records_only_a_relayed_answer() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    let plan = digest(r, &["a"]);
    let mut bare = commit_args(&["a"], &plan, &BY_ANA);
    bare.extend(["--as", "implementer"]);
    assert_eq!(refused(r, &bare).0, "ACTOR_DENIED");
    let mut relayed = bare.clone();
    relayed.extend(["--relayed-via", "ask", "--relay-ref", "issue:335"]);
    let out = run(r, &relayed);
    assert!(out.status.success(), "{}", text(&out));
    let event = retire_events(r).remove(0);
    assert_eq!(event["approver"], "Ana");
    assert_eq!(event["relay"]["tool"], "ask");
    assert_eq!(event["relay"]["role"], "implementer");
    assert_eq!(event["actor"]["agent_id"], "impl-1");
}

/// workflow.retire.09 (F1, failure path): a commit says why.
#[test]
fn workflow_retire_09_a_blank_rationale_is_refused() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    let plan = digest(r, &["a"]);
    for extra in [
        &["--rationale", "  ", "--approver", "Ana"][..],
        &["--approver", "Ana"],
    ] {
        assert_eq!(
            refused(r, &commit_args(&["a"], &plan, extra)).0,
            "INPUT_INVALID",
            "{extra:?}"
        );
    }
}

/// workflow.retire.10 (F1, failure path): the list changed since the preview.
#[test]
fn workflow_retire_10_a_stale_digest_records_nothing() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    let plan = digest(r, &["a"]);
    done(r, "a", OLD, "build");
    assert_eq!(
        refused(r, &commit_args(&["a"], &plan, &BY_ANA)),
        ("PLAN_STALE".into(), String::new())
    );
}

/// workflow.retire.11 (F2): before, the gate reports open steps of 1.3.0; after, only those of 1.4.0, and it is clean once
/// they are done. `status` shows the retirement beside the old events.
#[test]
fn workflow_retire_11_the_gate_asks_only_for_the_newer_version() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    done(r, "a", OLD, "build");
    done(r, "a", NEW, "design");
    done(r, "a", NEW, "build");
    assert_eq!(open_steps(r, "a", OLD), ["ship"]);
    retire(r, &["a"]);
    assert_eq!(open_steps(r, "a", OLD), Vec::<String>::new());
    assert_eq!(open_steps(r, "a", NEW), ["release"]);

    let status = ok(r, &["workflows", "status", "a"])["data"].clone();
    let shown = &status["retired"][0];
    assert_eq!(shown["workflow"], OLD);
    assert_eq!(shown["successor"], NEW);
    assert_eq!(shown["rationale"], "1.4.0 replaces it");
    assert_eq!(shown["approver"], "Ana");
    assert_eq!(shown["actor"], "Ana");
    assert_eq!(shown["session"], "s-impl");
    assert_eq!(shown["askedAgain"], false);
    assert!(events(r)
        .iter()
        .any(|e| e["workflow"] == OLD && e["event"] == "done"));

    done(r, "a", NEW, "release");
    // The whole gate, not the workflow violations alone.
    let out = run(r, &["gate", "check", "--change", "a"]);
    assert_eq!(json(&out)["data"]["violations"], serde_json::json!([]));
}

/// workflow.retire.12 (F2, failure path): a later judgement to a level that names the old version brings its steps back.
#[test]
fn workflow_retire_12_a_level_that_names_the_old_version_brings_its_steps_back() {
    let dir = repo_with("  scale: scale.yaml\n", &[("scale.yaml", SCALE)]);
    let r = dir.path();
    let judge = |level: &str, answer: &str| {
        ok(
            r,
            &[
                "workflows",
                "judge",
                "a",
                "--level",
                level,
                "--answer",
                answer,
            ],
        );
    };
    judge("quick", "risky=no");
    done(r, "a", OLD, "plan");
    retire(r, &["a"]);
    assert_eq!(open_steps(r, "a", OLD), Vec::<String>::new());
    judge("pinned", "risky=yes");
    assert_eq!(open_steps(r, "a", OLD), ["build", "ship"]);
    let status = ok(r, &["workflows", "status", "a"])["data"].clone();
    assert_eq!(status["retired"][0]["askedAgain"], true);
    done(r, "a", OLD, "build");
}

/// workflow.retire.13 (F3): `done`, `skip`, `verify`, a tagged finding and a tagged review of the retired version are
/// refused; the same calls for the newer one succeed.
#[test]
fn workflow_retire_13_nothing_is_recorded_under_a_retired_version() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    retire(r, &["a"]);
    let finding = |seq: &'static str, workflow: &'static str, step: &'static str| {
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
            "note",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "x",
            "--workflow",
            workflow,
            "--step",
            step,
        ]
    };
    let step = |verb: &'static str, workflow: &'static str, step: &'static str| {
        vec![
            "workflows",
            verb,
            "a",
            "--workflow",
            workflow,
            "--step",
            step,
        ]
    };
    let mut skipped = step("skip", OLD, "ship");
    skipped.extend(["--rationale", "later"]);
    let mut verified = step("verify", OLD, "plan");
    verified.extend(["--result", "pass"]);
    let mut built = step("done", OLD, "build");
    built.extend(["--evidence", "cargo test"]);
    for args in [built, skipped, verified, finding("1", OLD, "plan").to_vec()] {
        assert_eq!(refused(r, &args), conflict("WORKFLOW_RETIRED"), "{args:?}");
    }
    let said = message(r, &finding("1", OLD, "plan"));
    assert!(said.contains(NEW), "the successor is named: {said}");
    let digest = ok(r, &["briefs", "get", "a", "--body"])["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string();
    let digest = format!("a={digest}");
    let review = |workflow: &'static str, step: &'static str| {
        vec![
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
            &digest,
            "--workflow",
            workflow,
            "--step",
            step,
        ]
    };
    assert_eq!(
        refused(r, &review(OLD, "plan")),
        conflict("WORKFLOW_RETIRED")
    );
    done(r, "a", NEW, "design");
    ok(r, &finding("1", NEW, "design"));
    ok(r, &review(NEW, "design"));
}

/// workflow.retire.14 (F3): an old-version record that arrives from another branch is kept and does not revive it.
#[test]
fn workflow_retire_14_old_records_from_another_branch_do_not_revive_the_version() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    commit(r);
    git(r, &["checkout", "-q", "-b", "other"]);
    done(r, "a", OLD, "build");
    commit(r);
    git(r, &["checkout", "-q", "main"]);
    retire(r, &["a"]);
    commit(r);
    git(r, &["merge", "-q", "--no-edit", "other"]);
    assert!(events(r)
        .iter()
        .any(|e| e["workflow"] == OLD && e["step"] == "build"));
    assert_eq!(open_steps(r, "a", OLD), Vec::<String>::new());
    assert_eq!(open_steps(r, "a", NEW), ["design", "build", "release"]);
}

const ENTRY: &str = "delegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [workflow-retire]\n    requires: approver-reading\n";
const BRIEF_ENTRY: &str = "delegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";

/// Replace the policy's `delegation:` with `entry`.
fn write_policy(r: &Path, entry: &str) {
    let path = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&path).unwrap();
    let base = current
        .split("\ndelegation:")
        .next()
        .unwrap()
        .trim_end()
        .to_string();
    std::fs::write(path, format!("{base}\n\n{entry}")).unwrap();
}

/// [`write_policy`], approved by a person.
fn set_policy(r: &Path, entry: &str) {
    write_policy(r, entry);
    let out = run(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    assert!(out.status.success(), "{}", text(&out));
}

/// The commit of `changes` under the delegation, by `actor` as `role`.
fn delegated<'a>(
    changes: &[&'a str],
    plan: &'a str,
    role: &'a str,
    actor: &'a str,
) -> Vec<&'a str> {
    commit_args(
        changes,
        plan,
        &[
            "--rationale",
            "1.4.0 replaces it",
            "--delegated",
            "--as",
            role,
            "--actor",
            actor,
            "--session",
            "orch-session",
        ],
    )
}

fn delegation_refused(r: &Path, plan: &str, role: &str, actor: &str, reason: &str) {
    assert_eq!(
        refused(r, &delegated(&["a"], plan, role, actor)),
        ("DELEGATION_REQUIRED".to_string(), reason.to_string())
    );
}

/// workflow.retire.15 (F4): with the entry approved, the role retires without a person's answer, beside a `brief-approve`
/// entry of the same role, and each event shows the delegation.
#[test]
fn workflow_retire_15_a_delegated_role_retires_and_the_event_names_the_delegation() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    done(r, "b", OLD, "plan");
    set_policy(
        r,
        &format!("{BRIEF_ENTRY}{}", ENTRY.trim_start_matches("delegation:\n")),
    );
    let plan = digest(r, &["a", "b"]);
    let out = run(r, &delegated(&["a", "b"], &plan, "orchestrator", "orch-1"));
    assert!(out.status.success(), "{}", text(&out));
    let recorded = retire_events(r);
    assert_eq!(recorded.len(), 2);
    for event in recorded {
        assert_eq!(event["approver"], "Ana");
        assert_eq!(event["delegation"]["approver"], "Ana");
        assert_eq!(event["delegation"]["role"], "orchestrator");
        assert_eq!(event["delegation"]["actor"], "orch-1");
        assert!(event["delegation"]["policy_digest"]
            .as_str()
            .is_some_and(|d| d.starts_with("sha256:")));
        assert_eq!(event["actor"]["session_id"], "orch-session");
    }
}

/// workflow.retire.16 (F4, failure path): no entry for the act, another role, a change outside the scope, an unapproved
/// policy, and an actor or session that did the work.
#[test]
fn workflow_retire_16_an_unmet_delegation_records_nothing() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    let plan = digest(r, &["a"]);
    delegation_refused(r, &plan, "orchestrator", "orch-1", "NO_GRANT");
    set_policy(r, BRIEF_ENTRY);
    delegation_refused(r, &plan, "orchestrator", "orch-1", "NO_GRANT");
    set_policy(r, ENTRY);
    delegation_refused(r, &plan, "implementer", "orch-1", "NO_GRANT");
    delegation_refused(r, &plan, "orchestrator", "impl-1", "SELF_APPROVAL");
    let mut same_session = delegated(&["a"], &plan, "orchestrator", "orch-1");
    let last = same_session.len() - 1;
    same_session[last] = "s-impl";
    assert_eq!(refused(r, &same_session).1, "SELF_APPROVAL");
    // The author of a tagged finding stays its author after someone else closed it.
    let finding = |verb: &'static [&'static str], actor: &'static str| {
        let mut args = vec!["findings"];
        args.extend_from_slice(verb);
        let out = run_as(r, actor, &format!("s-{actor}"), &args);
        assert!(out.status.success(), "{}", text(&out));
    };
    finding(
        &[
            "create",
            "--change",
            "a",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--introduced-unknown",
            "--actor",
            "orch-2",
            "--summary",
            "x",
            "--workflow",
            OLD,
            "--step",
            "plan",
            "--promote",
        ],
        "orch-2",
    );
    finding(
        &[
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
        ],
        "rev-1",
    );
    ok(r, &["gate", "promote"]);
    let plan = digest(r, &["a"]);
    delegation_refused(r, &plan, "orchestrator", "orch-2", "SELF_APPROVAL");
    set_policy(r, &format!("{ENTRY}    kinds: [chore]\n"));
    delegation_refused(r, &plan, "orchestrator", "orch-1", "SCOPE_KINDS");
    write_policy(r, ENTRY);
    delegation_refused(r, &plan, "orchestrator", "orch-1", "POLICY_UNAPPROVED");
}

/// workflow.retire.17 (F4, failure path): an entry for this act with `requires: clean-plan-review` gives no authority:
/// `status` warns, and `policy approve` refuses the policy.
#[test]
fn workflow_retire_17_a_plan_review_condition_gives_the_act_no_authority() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    write_policy(r, &ENTRY.replace("approver-reading", "clean-plan-review"));
    let status = ok(r, &["status"]).to_string();
    assert!(status.contains("DELEGATION_INVALID"), "{status}");
    assert_eq!(
        refused(
            r,
            &["policy", "approve", "--approver", "Ana", "--note", "ok"]
        ),
        ("CONFIG_INVALID".to_string(), "POLICY".to_string())
    );
    let plan = digest(r, &["a"]);
    delegation_refused(r, &plan, "orchestrator", "orch-1", "NO_GRANT");
}

/// workflow.retire.18 (F1): a change whose subject is already `shipped` retires an old version.
#[test]
fn workflow_retire_18_a_change_of_a_shipped_subject_retires_the_old_version() {
    let dir = repo_of(&["a"], "", &[]);
    let r = dir.path();
    for (id, case) in [("cart.add.01", "happy"), ("cart.add.02", "failure")] {
        ok(
            r,
            &[
                "scenarios",
                "create",
                "--id",
                id,
                "--title",
                id,
                "--subject",
                "s",
                "--flow",
                "F1",
                "--case",
                case,
            ],
        );
    }
    ok(r, &["inventory", "sync"]);
    write(
        r,
        "reports/junit.xml",
        r#"<testsuite><testcase classname="cart" name="cart.add.01 ok"/><testcase classname="cart" name="cart.add.02 refused"/></testsuite>"#,
    );
    commit(r);
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "ok",
        ],
    );
    for step in ["plan", "build", "ship"] {
        done(r, "a", OLD, step);
    }
    for state in ["specced", "building"] {
        ok(r, &["subjects", "move", "s", "--to", state]);
    }
    commit(r);
    for id in ["cart.add.01", "cart.add.02"] {
        ok(
            r,
            &[
                "evidence",
                "add",
                "--scenario",
                id,
                "--role",
                "implementer",
                "--report",
                "junit:reports/junit.xml",
            ],
        );
        ok(r, &["gate", "promote"]);
        let review = run_as(
            r,
            "rev-1",
            "s-rev",
            &[
                "reviews",
                "scenario",
                id,
                "--actor",
                "rev-1",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                ".canon/changes/a/brief.md",
            ],
        );
        assert!(review.status.success(), "{}", text(&review));
    }
    ok(r, &["gate", "promote"]);
    for state in ["verifying", "shipped"] {
        ok(r, &["subjects", "move", "s", "--to", state]);
    }
    commit(r);
    retire(r, &["a"]);
    assert_eq!(retire_events(r).len(), 1);
}

/// workflow.retire.19 (F1, failure path): a tag edited after the approval, and not approved again, still holds the old
/// version, whether the edit names the newer version or drops the tag.
#[test]
fn workflow_retire_19_an_edited_tag_that_is_not_approved_does_not_release_the_version() {
    let dir = repo();
    let r = dir.path();
    let approve = [
        "briefs",
        "approve",
        "a",
        "--approver",
        "Ana",
        "--note",
        "ok",
    ];
    set_brief(r, "a", "---\nworkflow: delivery@1.3.0\nstep: plan\n---\n");
    ok(r, &approve);
    done(r, "a", OLD, "plan");
    set_brief(r, "a", "---\nworkflow: delivery@1.4.0\nstep: design\n---\n");
    assert_eq!(
        refused(r, &retire_args(&["a"])),
        conflict("WORKFLOW_RETIRE_STILL_REQUIRED")
    );
    assert!(message(r, &retire_args(&["a"])).contains("as approved"));
    set_brief(r, "a", "");
    assert_eq!(
        refused(r, &retire_args(&["a"])),
        conflict("WORKFLOW_RETIRE_STILL_REQUIRED")
    );
}

/// workflow.retire.13 (F3, failure path): evidence tagged with the retired version is refused, one record or a report's
/// batch; the same calls for the newer version succeed.
#[test]
fn workflow_retire_13_evidence_tagged_with_a_retired_version_is_refused() {
    let dir = repo_of(&["a"], "", &[]);
    let r = dir.path();
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.01",
            "--title",
            "cart.add.01",
            "--subject",
            "s",
            "--flow",
            "F1",
            "--case",
            "happy",
        ],
    );
    ok(r, &["inventory", "sync"]);
    write(
        r,
        "reports/junit.xml",
        r#"<testsuite><testcase classname="cart" name="cart.add.01 ok"/></testsuite>"#,
    );
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "ok",
        ],
    );
    done(r, "a", OLD, "plan");
    retire(r, &["a"]);
    done(r, "a", NEW, "design");
    commit(r);
    let single = |workflow: &'static str, step: &'static str| {
        vec![
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "cart.add.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--workflow",
            workflow,
            "--step",
            step,
        ]
    };
    let report = |workflow: &'static str, step: &'static str| {
        vec![
            "evidence",
            "add",
            "--scenario",
            "cart.add.01",
            "--report",
            "junit:reports/junit.xml",
            "--role",
            "implementer",
            "--workflow",
            workflow,
            "--step",
            step,
        ]
    };
    for args in [single(OLD, "plan"), report(OLD, "plan")] {
        assert_eq!(refused(r, &args), conflict("WORKFLOW_RETIRED"), "{args:?}");
    }
    ok(r, &single(NEW, "design"));
    ok(r, &report(NEW, "design"));
}

/// workflow.retire.20 (F2, failure path): the records of a retired version hold no role under the newer version's rules.
/// One writer who held both roles before breaks a rule until the retirement, which leaves nothing to record again.
#[test]
fn workflow_retire_20_the_records_of_a_retired_version_hold_no_role() {
    let version = |number: &str, rule: &str| {
        format!(
            "schema: workflow/1\nid: delivery\nversion: {number}\ntitle: Delivery\n{rule}steps:\n  - {{id: make, title: Make, role: implementer, evidence: {{required: false, kind: path}}, next: [accept]}}\n  - {{id: accept, title: Accept, role: owner, evidence: {{required: false, kind: path}}, next: []}}\n"
        )
    };
    let dir = repo_with(
        "",
        &[
            ("workflows/delivery/1.3.0.yaml", &version("1.3.0", "")),
            (
                "workflows/delivery/1.4.0.yaml",
                &version("1.4.0", "separate:\n  - [implementer, owner]\n"),
            ),
        ],
    );
    let r = dir.path();
    let record = |actor: &str, workflow: &str, step: &str, role: &str| {
        run_as(
            r,
            actor,
            &format!("s-{actor}"),
            &[
                "workflows",
                "done",
                "a",
                "--workflow",
                workflow,
                "--step",
                step,
                "--workflow-role",
                role,
            ],
        )
    };
    for (step, role) in [("make", "implementer"), ("accept", "owner")] {
        let out = record("both", OLD, step, role);
        assert!(out.status.success(), "{}", text(&out));
    }
    let out = record("both", NEW, "make", "implementer");
    assert_eq!(json(&out)["error"]["reason"], "WORKFLOW_ROLE_SEPARATION");
    let out = record("maker", NEW, "make", "implementer");
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        !open_steps(r, "a", OLD).is_empty(),
        "both steps are done, so only the rule reports one"
    );

    retire(r, &["a"]);
    let out = record("both", NEW, "accept", "owner");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(gate(r, "a"), Vec::<String>::new());
    let out = record("maker", NEW, "accept", "owner");
    assert_eq!(json(&out)["error"]["reason"], "WORKFLOW_ROLE_SEPARATION");
}

#[test]
fn a_finding_that_does_not_read_refuses_a_delegated_retirement() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    set_policy(r, ENTRY);
    let plan = digest(r, &["a"]);
    let records = r.join(".canon/ledger/kind=finding/change=a");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("a_1_9_0000000000000000.json"), "{").unwrap();
    let said = refused(r, &delegated(&["a"], &plan, "orchestrator", "orch-1"));
    assert_eq!(said.0, "RECORD_CORRUPT");
}

#[test]
fn evidence_storage_16_evidence_that_does_not_read_refuses_a_delegated_retirement() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    set_policy(r, ENTRY);
    let plan = digest(r, &["a"]);
    let file =
        r.join(".canon/ledger/kind=evidence/month=2026-12/20261224t000000000z_0a1b2c3d.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "{").unwrap();
    let said = refused(r, &delegated(&["a"], &plan, "orchestrator", "orch-1"));
    assert_eq!(said.0, "RECORD_CORRUPT");
}

#[test]
fn the_gate_names_a_workflow_event_not_named_as_its_content_computes() {
    let dir = repo();
    let r = dir.path();
    done(r, "a", OLD, "plan");
    let events = r.join(".canon/ledger/kind=workflow_event");
    let event = std::fs::read_dir(&events).unwrap().next().unwrap().unwrap();
    std::fs::rename(event.path(), events.join("moved_0000000000000000.json")).unwrap();
    let out = run(r, &["gate", "check", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("kind=workflow_event/moved_0000000000000000.json"),
        "{}",
        text(&out)
    );
}
