//! Integration tests for `canon-0-62-role-binding`: the `roles` and `separate` keys of a workflow version, against the
//! built `canon` binary. Each test is named after its scenario id (`workflow_roles_05_…` proves `workflow.roles.05`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, SessionId, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::{Value, json};
use tempfile::TempDir;

/// `implementer` is bound to a canon role, `reviewer` to an actor pattern; `implementer` and `owner` are kept apart.
const RULED: &str = "schema: workflow/1
id: ruled
version: 1.0.0
title: Ruled
roles:
  implementer: {as: implementer}
  reviewer: {actor: \"rev-.*\"}
separate:
  - [implementer, owner]
steps:
  - {id: build, title: Build, role: [implementer, owner], evidence: {required: false, kind: command}, verify: {role: reviewer}, next: [ship, accept]}
  - {id: ship, title: Ship, skippable: true, role: [implementer, owner], evidence: {required: false, kind: path}, next: []}
  - {id: accept, title: Accept, role: owner, requires: [], evidence: {required: false, kind: path}, next: []}
";

/// The same roles with no rule about them.
const PLAIN: &str = "schema: workflow/1
id: plain
version: 1.0.0
title: Plain
steps:
  - {id: build, title: Build, role: implementer, evidence: {required: false, kind: command}, next: [accept]}
  - {id: accept, title: Accept, role: owner, evidence: {required: false, kind: path}, next: []}
";

/// No rule, and a step its doer may verify as `owner`.
const CHECKED: &str = "schema: workflow/1
id: checked
version: 1.0.0
title: Checked
steps:
  - {id: build, title: Build, role: implementer, evidence: {required: false, kind: command}, verify: {role: owner, independent: false}, next: []}
";

/// Two verifying roles kept apart, both of which must pass.
const PAIR: &str = "schema: workflow/1
id: pair
version: 1.0.0
title: Pair
separate:
  - [qa, legal]
steps:
  - {id: build, title: Build, evidence: {required: false, kind: path}, verify: {role: [qa, legal], mode: all}, next: []}
";

const RULED_WF: &str = "ruled@1.0.0";
const PLAIN_WF: &str = "plain@1.0.0";
const CHECKED_WF: &str = "checked@1.0.0";
const PAIR_WF: &str = "pair@1.0.0";
const CHILD_WF: &str = "child@1.0.0";

const MISMATCH: &str = "WORKFLOW_WRITER_MISMATCH";
const SEPARATION: &str = "WORKFLOW_ROLE_SEPARATION";

/// Who runs canon: the actor, the session and the declared canon role.
#[derive(Clone, Copy)]
struct Who(&'static str, &'static str, Option<&'static str>);

const IMPLEMENTER: Who = Who("impl-1", "s-impl", Some("implementer"));
const REVIEWER: Who = Who("rev-1", "s-rev", Some("reviewer"));
const OWNER: Who = Who("owner-1", "s-owner", None);
/// A coordinator that declares the implementer's canon role.
const COORDINATOR: Who = Who("coordinator", "s-coord", Some("implementer"));

fn file(id: &str) -> String {
    format!("workflows/{id}/1.0.0.yaml")
}

/// `<id>@1.0.0` extending `parent`, with the YAML `keys` before `steps:` and the step entries `entries` after it.
fn extending(id: &str, parent: &str, keys: &str, entries: &str) -> (String, String) {
    (
        file(id),
        format!(
            "schema: workflow/1\nid: {id}\nversion: 1.0.0\ntitle: {id}\nextends: {parent}\n{keys}steps:{entries}\n"
        ),
    )
}

fn ruled() -> (String, String) {
    (file("ruled"), RULED.to_string())
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

fn plain_as(repo: &Path, who: Who, args: &[&str]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", who.0)
        .env("CANON_SESSION", who.1)
        .current_dir(repo);
    if let Some(role) = who.2 {
        command.env("CANON_ROLE", role);
    }
    command.output().expect("spawn canon binary")
}

fn run_as(repo: &Path, who: Who, args: &[&str]) -> Output {
    let mut args = args.to_vec();
    args.push("--json");
    plain_as(repo, who, &args)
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

fn assert_ok(o: &Output) -> Value {
    assert!(o.status.success(), "{}", text(o));
    body(o)
}

/// `canon <args> --json` by a writer that declares no canon role, for the fixture and the reads.
fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run_as(repo, Who("impl-1", "s-impl", None), args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    body(&out)
}

/// The refused write: exit 2 with `WORKFLOW_ROLE_DENIED` and `reason`; the refusal's message and its hint.
fn denied(o: &Output, reason: &str) -> (String, String) {
    let body = body(o);
    let error = &body["error"];
    assert_eq!(
        (o.status.code(), &error["code"], &error["reason"]),
        (Some(2), &json!("WORKFLOW_ROLE_DENIED"), &json!(reason)),
        "{}",
        text(o)
    );
    (
        error["message"].as_str().unwrap().to_string(),
        error["hint"]["text"].as_str().unwrap().to_string(),
    )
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

/// A git work tree set up by `canon init` with `workflows.root: workflows` and the definitions `files`, not locked.
fn defined(files: &[(String, String)]) -> TempDir {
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
    for (rel, body) in files {
        write(r, rel, body);
    }
    dir
}

/// [`defined`] with the versions locked, the subject `s` and its change `a`.
fn repo(files: &[(String, String)]) -> TempDir {
    let dir = defined(files);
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
    commit(r);
    dir
}

/// The problems of `canon workflows check` over `files`, which fails: `(file, pointer)`.
fn problems(files: &[(String, String)]) -> Vec<(String, String)> {
    let dir = defined(files);
    let out = run_as(dir.path(), OWNER, &["workflows", "check"]);
    let body = body(&out);
    assert_eq!(
        (out.status.code(), &body["error"]["code"]),
        (Some(1), &json!("WORKFLOW_CHECK_FAILED")),
        "{}",
        text(&out)
    );
    body["data"]["problems"]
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

fn at(id: &str, pointer: &str) -> (String, String) {
    (file(id), pointer.to_string())
}

/// Every file under `.canon/ledger` with its bytes: what a refused write leaves alone.
fn ledger(r: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut stack = vec![r.join(".canon/ledger")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

/// `canon workflows done a … --workflow-role <role>` with `extra` arguments.
fn done(r: &Path, who: Who, workflow: &str, step: &str, role: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "workflows",
        "done",
        "a",
        "--workflow",
        workflow,
        "--step",
        step,
        "--workflow-role",
        role,
    ];
    args.extend_from_slice(extra);
    run_as(r, who, &args)
}

/// A passing `canon workflows verify a … --workflow-role <role>`.
fn verify(r: &Path, who: Who, workflow: &str, step: &str, role: &str) -> Output {
    run_as(
        r,
        who,
        &[
            "workflows",
            "verify",
            "a",
            "--workflow",
            workflow,
            "--step",
            step,
            "--result",
            "pass",
            "--workflow-role",
            role,
        ],
    )
}

/// The id of the event a write reports.
fn event(o: &Output) -> String {
    assert_ok(o)["data"]["event"]["event_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The messages of the violations `canon gate check` finds in change `a` that name `reason`.
fn gate(r: &Path, reason: &str) -> Vec<String> {
    let out = run_as(r, OWNER, &["gate", "check"]);
    body(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter(|v| {
            v["subject"]
                .as_str()
                .is_some_and(|s| s.starts_with("workflow a:"))
        })
        .filter_map(|v| v["message"].as_str())
        .filter(|message| message.contains(reason))
        .map(str::to_string)
        .collect()
}

/// A `done` of `step` by `who` as the workflow role `role`, written straight into the ledger: a record from a canon that
/// did not know the rules. Its event id.
fn forge_done(r: &Path, who: Who, seq: u32, workflow: &str, step: &str, role: &str) -> String {
    let actor = match who.2 {
        Some(declared) => Actor::new(who.0, RoleId::parse(declared).unwrap()),
        None => Actor::new_unattributed(who.0),
    };
    let mut event = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            actor.with_session(SessionId::parse(who.1).unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse("a").unwrap(),
        seq,
        WorkflowEventKind::Done,
    );
    event.workflow = Some(workflow.to_string());
    event.step = Some(step.to_string());
    event.workflow_role = Some(role.to_string());
    let mut value = serde_json::to_value(&event).unwrap();
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut value).unwrap();
    let sealed: WorkflowEvent = serde_json::from_value(value).unwrap();
    GitTier::new(r.join(".canon/ledger"))
        .write(&sealed)
        .unwrap();
    event.event_id.to_string()
}

// ------------------------------------------------------------------------------------------------ F1 declaring

/// workflow.roles.01 (F1): a version with `roles` and `separate` locks, a child narrows a rule and adds a group, and
/// `workflows get --effective` prints every rule with the version it comes from.
#[test]
fn workflow_roles_01_effective_shows_every_rule_with_its_version() {
    let child = extending(
        "child",
        RULED_WF,
        "roles:\n  implementer: {actor: [\"impl-.*\", \"bot-.*\"]}\nseparate:\n  - [reviewer, owner]\n",
        "\n  - {id: build, override: true, role: implementer}",
    );
    let dir = defined(&[ruled(), child]);
    let r = dir.path();
    ok(r, &["workflows", "lock"]);
    ok(r, &["workflows", "check"]);

    let shown = ok(r, &["workflows", "get", CHILD_WF, "--effective"]);
    assert_eq!(
        shown["data"]["roles"],
        json!([
            {"role": "implementer", "as": ["implementer"], "definedIn": RULED_WF},
            {"role": "reviewer", "actor": ["rev-.*"], "definedIn": RULED_WF},
            {"role": "implementer", "actor": ["impl-.*", "bot-.*"], "definedIn": CHILD_WF},
        ])
    );
    assert_eq!(
        shown["data"]["separate"],
        json!([
            {"roles": ["implementer", "owner"], "definedIn": RULED_WF},
            {"roles": ["reviewer", "owner"], "definedIn": CHILD_WF},
        ])
    );
    let human = text(&plain_as(
        r,
        OWNER,
        &["workflows", "get", CHILD_WF, "--effective"],
    ));
    for rule in ["roles.implementer", "roles.reviewer", "separate"] {
        assert!(
            human
                .lines()
                .any(|line| line.trim_start().starts_with(rule) && line.contains(RULED_WF)),
            "{rule}: {human}"
        );
    }
    // the child's narrowed rule and added group stand beside the parent's, under the child's name
    for said in [
        format!("  roles.implementer: actor impl-.* or bot-.*  (from {CHILD_WF})"),
        format!("  separate: reviewer, owner  (from {CHILD_WF})"),
    ] {
        assert!(human.lines().any(|line| line == said), "{said}: {human}");
    }
}

/// workflow.roles.02 (F1, failure path): each malformed rule fails `workflows check` at its pointer.
#[test]
fn workflow_roles_02_check_refuses_a_malformed_rule_at_its_pointer() {
    for (from, to, pointer) in [
        ("  implementer: {", "  implementor: {", "/roles/implementor"),
        ("as: implementer", "as: builder", "/roles/implementer/as"),
        ("{as: implementer}", "{}", "/roles/implementer"),
        ("as: implementer", "as: []", "/roles/implementer/as"),
        ("rev-.*", "rev-(", "/roles/reviewer/actor"),
        ("- [implementer, owner]", "- [implementer]", "/separate/0"),
        ("- [implementer, owner]", "- [owner, owner]", "/separate/0"),
        (
            "- [implementer, owner]",
            "- [implementer, ownr]",
            "/separate/0/1",
        ),
    ] {
        let found = problems(&[(file("ruled"), RULED.replacen(from, to, 1))]);
        assert!(
            found.contains(&at("ruled", pointer)),
            "{to}: no problem at {pointer} in {found:?}"
        );
    }

    // No canon role is on both `as` lists of the chain, so nobody could write the role.
    let disjoint = extending(
        "child",
        RULED_WF,
        "roles:\n  implementer: {as: [reviewer, planner]}\n",
        " []",
    );
    assert_eq!(
        problems(&[ruled(), disjoint]),
        [at("child", "/roles/implementer/as")]
    );
}

/// workflow.roles.03 (F1, failure path): an override cannot add a name to a list that holds a ruled role; it can take
/// names off.
#[test]
fn workflow_roles_03_an_override_cannot_rename_a_ruled_role() {
    for (entry, pointer) in [
        ("role: builder", "/steps/0/role"),
        ("role: [implementer, builder]", "/steps/0/role"),
        ("verify: {role: [reviewer, peer]}", "/steps/0/verify/role"),
    ] {
        let child = extending(
            "child",
            RULED_WF,
            "",
            &format!("\n  - {{id: build, override: true, {entry}}}"),
        );
        assert_eq!(
            problems(&[ruled(), child]),
            [at("child", pointer)],
            "{entry}"
        );
    }

    let narrower = extending(
        "child",
        RULED_WF,
        "",
        "\n  - {id: build, override: true, role: implementer}",
    );
    let dir = defined(&[ruled(), narrower]);
    ok(dir.path(), &["workflows", "lock"]);
    ok(dir.path(), &["workflows", "check"]);
}

/// workflow.roles.04 (F1, failure path): dropping a step and adding it again under the same name does not loosen the
/// rule, in one version or across two.
#[test]
fn workflow_roles_04_a_step_dropped_and_added_again_keeps_the_parents_rule() {
    let again = |role: &str| {
        format!(
            "\n  - {{id: ship, title: Ship, skippable: true, requires: [build], {role}evidence: {{required: false, kind: path}}, next: []}}\n  - {{id: build, override: true, next: [ship, accept]}}"
        )
    };
    const DROP: &str = "\n  - {id: ship, remove: true}";

    for (role, pointer) in [("role: builder, ", "/steps/1/role"), ("", "/steps/1")] {
        let child = extending("child", RULED_WF, "", &format!("{DROP}{}", again(role)));
        assert_eq!(
            problems(&[ruled(), child]),
            [at("child", pointer)],
            "{role:?}"
        );
    }

    let dropped = extending("child", RULED_WF, "", DROP);
    let added = extending("grandchild", CHILD_WF, "", &again("role: builder, "));
    assert_eq!(
        problems(&[ruled(), dropped.clone(), added]),
        [at("grandchild", "/steps/0/role")]
    );

    let narrower = extending("grandchild", CHILD_WF, "", &again("role: owner, "));
    let dir = defined(&[ruled(), dropped, narrower]);
    ok(dir.path(), &["workflows", "lock"]);
    ok(dir.path(), &["workflows", "check"]);
}

// ------------------------------------------------------------------------------------------------ F2 recording

/// workflow.roles.05 (F2, failure path): an orchestrator cannot record the implementer's step. The refusal names the
/// rule, its version, the declaration and the implementer's command, and writes nothing, under `--dry-run` too.
#[test]
fn workflow_roles_05_a_coordinator_cannot_record_the_implementers_step() {
    let dir = repo(&[ruled()]);
    let r = dir.path();
    let before = ledger(r);
    for dry_run in [false, true] {
        // The write of the issue: the role from the environment, the actor and session from the options.
        let mut command = hermetic::canon();
        command
            .args([
                "workflows",
                "done",
                "a",
                "--workflow",
                RULED_WF,
                "--step",
                "build",
                "--evidence",
                "cargo test",
                "--workflow-role",
                "implementer",
                "--actor",
                "coordinator",
                "--session",
                "s-coord",
                "--json",
            ])
            .env("CANON_ROLE", "orchestrator")
            .current_dir(r);
        if dry_run {
            command.arg("--dry-run");
        }
        let (message, hint) = denied(&command.output().expect("spawn canon binary"), MISMATCH);
        for named in ["roles.implementer", RULED_WF, "orchestrator", "coordinator"] {
            assert!(message.contains(named), "{named}: {message}");
        }
        assert!(
            hint.contains("canon workflows done a --workflow ruled@1.0.0 --step build --evidence 'cargo test' --workflow-role implementer --as implementer --actor <implementer actor id> --session <implementer session id>"),
            "{hint}"
        );
        assert_eq!(ledger(r), before, "dry run {dry_run}");
    }
}

/// workflow.roles.06 (F2): writers that fit the rules record the step and its verification, a dry run of a permitted
/// write passes and writes nothing, and the gate has nothing to say about roles.
#[test]
fn workflow_roles_06_permitted_writers_record_done_and_verify() {
    let dir = repo(&[ruled()]);
    let r = dir.path();
    let before = ledger(r);
    assert_ok(&done(
        r,
        IMPLEMENTER,
        RULED_WF,
        "build",
        "implementer",
        &["--dry-run"],
    ));
    assert_eq!(ledger(r), before);

    assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    let verified = assert_ok(&verify(r, REVIEWER, RULED_WF, "build", "reviewer"));
    assert_eq!(verified["data"]["step"]["status"], "done", "{verified}");
    assert_ok(&done(r, OWNER, RULED_WF, "accept", "owner", &[]));
    for reason in [MISMATCH, SEPARATION] {
        assert_eq!(gate(r, reason), [""; 0]);
    }
}

/// workflow.roles.07 (F2, failure path): a verification by an actor the rule does not name is refused, with its verdict
/// and evidence kept in the command, and a pattern matches the whole actor id only.
#[test]
fn workflow_roles_07_a_verifier_outside_the_actor_pattern_is_refused() {
    let dir = repo(&[ruled()]);
    let r = dir.path();
    assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    let before = ledger(r);
    for actor in ["qa-1", "not-rev-1"] {
        let out = verify(
            r,
            Who(actor, "s-rev", Some("reviewer")),
            RULED_WF,
            "build",
            "reviewer",
        );
        let (message, hint) = denied(&out, MISMATCH);
        assert!(message.contains("rev-.*"), "{message}");
        assert!(
            hint.contains("canon workflows verify a --workflow ruled@1.0.0 --step build --result pass --workflow-role reviewer --as reviewer --actor <reviewer actor id>"),
            "{hint}"
        );
    }
    assert_eq!(ledger(r), before);
}

/// workflow.roles.08 (F2, failure path): a coordinator that declares the implementer's canon role passes that rule, and
/// then cannot record an owner's step from the same session (even under another actor), before the first step is
/// verified; a distinct non-empty session (subagent) may hold the separated role.
#[test]
fn workflow_roles_08_one_writer_cannot_hold_two_separated_roles() {
    let dir = repo(&[ruled()]);
    let r = dir.path();
    let built = done(r, COORDINATOR, RULED_WF, "build", "implementer", &[]);
    let held = event(&built);
    assert_eq!(
        body(&built)["data"]["step"]["status"],
        "awaiting-verification"
    );
    let before = ledger(r);
    for who in [
        Who("coordinator", "s-coord", None),
        Who("owner-1", "s-coord", None),
    ] {
        let (message, hint) = denied(&done(r, who, RULED_WF, "accept", "owner", &[]), SEPARATION);
        for named in [held.as_str(), RULED_WF, who.0, who.1] {
            assert!(message.contains(named), "{named}: {message}");
        }
        assert!(
            hint.contains("canon workflows done a --workflow ruled@1.0.0 --step accept --workflow-role owner --actor <owner actor id> --session <owner session id>"),
            "{hint}"
        );
    }
    assert_eq!(ledger(r), before);
    // Distinct non-empty session under the same actor id (subagent) passes separation.
    assert_ok(&done(
        r,
        Who("coordinator", "s-other", None),
        RULED_WF,
        "accept",
        "owner",
        &[],
    ));
    assert_ok(&done(r, OWNER, RULED_WF, "accept", "owner", &[]));
}

/// workflow.roles.09 (F2, failure path): a child version that leaves its parent's rule out still refuses the write.
#[test]
fn workflow_roles_09_a_child_without_the_rule_still_refuses() {
    let dir = repo(&[ruled(), extending("child", RULED_WF, "", " []")]);
    let r = dir.path();
    let orchestrator = Who("coordinator", "s-coord", Some("orchestrator"));
    let before = ledger(r);
    let (message, hint) = denied(
        &done(r, orchestrator, CHILD_WF, "build", "implementer", &[]),
        MISMATCH,
    );
    assert!(message.contains(RULED_WF), "{message}");
    assert!(hint.contains("--workflow child@1.0.0"), "{hint}");
    assert_eq!(ledger(r), before);
}

/// workflow.roles.10 (F2): what a write replaces or reopens holds no role any more, and the write names the steps it
/// reopens.
#[test]
fn workflow_roles_10_replaced_and_reopened_records_hold_no_role() {
    let dir = repo(&[ruled()]);
    let r = dir.path();
    assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    assert_ok(&verify(r, REVIEWER, RULED_WF, "build", "reviewer"));
    assert_ok(&done(r, COORDINATOR, RULED_WF, "ship", "implementer", &[]));
    // The coordinator's own `ship` as implementer is what this replaces.
    assert_ok(&done(r, COORDINATOR, RULED_WF, "ship", "owner", &[]));
    // Its `ship` as owner is what this reopens.
    let rebuilt = assert_ok(&done(r, COORDINATOR, RULED_WF, "build", "implementer", &[]));
    assert_eq!(rebuilt["data"]["reopened"], json!(["ship"]), "{rebuilt}");
    assert_eq!(gate(r, SEPARATION), [""; 0]);
}

/// workflow.roles.11 (F2, failure path): under `verify.mode: all` each role's latest pass holds its role: one session
/// cannot give both, until another session's pass replaces its first.
#[test]
fn workflow_roles_11_under_mode_all_every_roles_current_pass_counts() {
    let dir = repo(&[(file("pair"), PAIR.to_string())]);
    let r = dir.path();
    let build = run_as(
        r,
        IMPLEMENTER,
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            PAIR_WF,
            "--step",
            "build",
        ],
    );
    assert_ok(&build);
    let first = event(&verify(
        r,
        Who("ver-1", "s-ver-1", None),
        PAIR_WF,
        "build",
        "qa",
    ));
    let legal = Who("ver-1", "s-ver-1", None);
    let (message, _) = denied(
        &verify(r, legal, PAIR_WF, "build", "legal"),
        "WORKFLOW_VERIFY_SESSION_COLLISION",
    );
    assert!(message.contains(&first), "{message}");

    assert_ok(&verify(
        r,
        Who("ver-3", "s-ver-3", None),
        PAIR_WF,
        "build",
        "qa",
    ));
    let settled = assert_ok(&verify(r, legal, PAIR_WF, "build", "legal"));
    assert_eq!(settled["data"]["step"]["status"], "done", "{settled}");
}

// ------------------------------------------------------------------------------------------------ F3 checking

const BOTH: Who = Who("both", "s-both", Some("implementer"));

/// workflow.roles.12 (F3): one actor holds both roles under a version without rules. Another writer's record under a
/// version that separates them succeeds and names the conflict, the gate reports it with both events and the command,
/// and recording the later step again from another actor and session removes it.
#[test]
fn workflow_roles_12_recording_one_side_again_removes_the_conflict() {
    let dir = repo(&[ruled(), (file("plain"), PLAIN.to_string())]);
    let r = dir.path();
    let built = event(&done(r, BOTH, PLAIN_WF, "build", "implementer", &[]));
    let accepted = event(&done(r, BOTH, PLAIN_WF, "accept", "owner", &[]));
    assert_eq!(gate(r, SEPARATION), [""; 0]);

    let written = assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    let conflicts = written["data"]["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 1, "{written}");
    let conflict = &conflicts[0];
    assert_eq!(conflict["event"], json!(accepted));
    assert_eq!(conflict["with"], json!([built]));
    assert_eq!(conflict["separate"], json!(["implementer", "owner"]));
    assert_eq!(conflict["definedIn"], RULED_WF);

    let command = conflict["command"].as_str().unwrap();
    assert!(
        command.starts_with(
            "canon workflows done a --workflow plain@1.0.0 --step accept --workflow-role owner"
        ),
        "{command}"
    );
    let found = gate(r, SEPARATION);
    assert_eq!(found.len(), 1, "{found:?}");
    for named in [accepted.as_str(), built.as_str(), command, "both", "s-both"] {
        assert!(found[0].contains(named), "{named}: {}", found[0]);
    }

    let again = assert_ok(&done(r, OWNER, PLAIN_WF, "accept", "owner", &[]));
    assert!(again["data"].get("conflicts").is_none(), "{again}");
    assert_eq!(gate(r, SEPARATION), [""; 0]);
}

/// workflow.roles.13 (F3): in a conflict between a `done` and its verification, the verification is the side to record
/// again, with its verdict kept.
#[test]
fn workflow_roles_13_a_conflict_with_a_verification_asks_for_the_verification() {
    let dir = repo(&[ruled(), (file("checked"), CHECKED.to_string())]);
    let r = dir.path();
    let built = event(&done(r, BOTH, CHECKED_WF, "build", "implementer", &[]));
    let verified = event(&verify(r, BOTH, CHECKED_WF, "build", "owner"));
    let written = assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    let conflict = &written["data"]["conflicts"][0];
    assert_eq!(conflict["event"], json!(verified), "{written}");
    assert_eq!(conflict["with"], json!([built]));
    assert!(conflict.get("reopens").is_none(), "{written}");
    assert!(
        conflict["command"].as_str().unwrap().starts_with(
            "canon workflows verify a --workflow checked@1.0.0 --step build --result pass --workflow-role owner"
        ),
        "{written}"
    );

    assert_ok(&verify(r, OWNER, CHECKED_WF, "build", "owner"));
    assert_eq!(gate(r, SEPARATION), [""; 0]);
}

/// workflow.roles.14 (F3, failure path): a stored record whose writer does not fit the rule fails the gate until a
/// permitted writer records the step again; a deferred or dropped change is not judged.
#[test]
fn workflow_roles_14_the_gate_reports_a_stored_mismatch_and_skips_closed_changes() {
    let coordinator = Who("coordinator", "s-coord", Some("orchestrator"));

    let dir = repo(&[ruled()]);
    let r = dir.path();
    let forged = forge_done(r, coordinator, 1, RULED_WF, "build", "implementer");
    let found = gate(r, MISMATCH);
    assert_eq!(found.len(), 1, "{found:?}");
    for named in [
        forged.as_str(),
        RULED_WF,
        "canon workflows done a --workflow ruled@1.0.0 --step build --workflow-role implementer --as implementer --actor <implementer actor id> --session <implementer session id>",
    ] {
        assert!(found[0].contains(named), "{named}: {}", found[0]);
    }
    assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    assert_eq!(gate(r, MISMATCH), [""; 0]);

    for leaf in ["defer", "drop"] {
        let dir = repo(&[ruled()]);
        let r = dir.path();
        // Only an approved change can be deferred.
        write(r, ".canon/changes/a/brief.md", BRIEF);
        ok(r, &["briefs", "attribute", "a"]);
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
        forge_done(r, coordinator, 1, RULED_WF, "build", "implementer");
        assert_eq!(gate(r, MISMATCH).len(), 1);
        ok(
            r,
            &[
                "changes",
                leaf,
                "a",
                "--reason",
                "not now",
                "--ref",
                "chat 2026-11-16",
                "--approver",
                "Ana",
            ],
        );
        assert_eq!(gate(r, MISMATCH), [""; 0], "{leaf}");
    }
}

const BRIEF: &str = "# Change\n\n\
## Intent\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

/// [`repo`] with the subject `s` in `verifying`: the approved brief of `a`, two scenarios with evidence and an
/// independent review each, so the workflow guard is all that is left between `s` and `shipped`.
fn verifying(files: &[(String, String)]) -> TempDir {
    let dir = repo(files);
    let r = dir.path();
    write(r, ".canon/changes/a/brief.md", BRIEF);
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
        r#"<testsuite>
  <testcase classname="cart" name="cart.add.01 valid sign in"/>
  <testcase classname="cart" name="cart.add.02 invalid sign in"/>
</testsuite>"#,
    );
    commit(r);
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
    for status in ["specced", "building"] {
        ok(r, &["subjects", "move", "s", "--to", status]);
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
        assert_ok(&run_as(
            r,
            Who("rev-1", "s-rev", None),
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
        ));
    }
    ok(r, &["gate", "promote"]);
    ok(r, &["subjects", "move", "s", "--to", "verifying"]);
    dir
}

/// `canon subjects move s --to shipped` after promoting the staged records.
fn ship(r: &Path) -> Output {
    ok(r, &["gate", "promote"]);
    run_as(
        r,
        Who("impl-1", "s-impl", None),
        &["subjects", "move", "s", "--to", "shipped"],
    )
}

/// workflow.roles.15 (F3, failure path): the move to shipped is refused while a record that settles a step breaks a
/// rule, although every step is settled; recording the step again (and what that reopens) lets it ship.
#[test]
fn workflow_roles_15_a_broken_rule_blocks_the_move_to_shipped() {
    let dir = verifying(&[ruled()]);
    let r = dir.path();
    let forged = forge_done(
        r,
        Who("coordinator", "s-coord", Some("orchestrator")),
        1,
        RULED_WF,
        "build",
        "implementer",
    );
    let rest = || {
        assert_ok(&verify(r, REVIEWER, RULED_WF, "build", "reviewer"));
        assert_ok(&done(r, OWNER, RULED_WF, "ship", "owner", &[]));
        assert_ok(&done(r, OWNER, RULED_WF, "accept", "owner", &[]));
    };
    rest();
    let refused = ship(r);
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    let said = text(&refused);
    assert!(said.contains(MISMATCH) && said.contains(&forged), "{said}");

    let rebuilt = assert_ok(&done(r, IMPLEMENTER, RULED_WF, "build", "implementer", &[]));
    assert_eq!(
        rebuilt["data"]["reopened"],
        json!(["ship", "accept"]),
        "{rebuilt}"
    );
    rest();
    let shipped = ship(r);
    assert!(shipped.status.success(), "{}", text(&shipped));
}

/// workflow.roles.16: a change with no record under a version with rules is written, shown and judged as before, next to
/// such a version: one actor holds both roles, the reports have no new member and the gate is silent.
#[test]
fn workflow_roles_16_a_change_without_a_ruled_record_behaves_as_before() {
    let dir = repo(&[ruled(), (file("plain"), PLAIN.to_string())]);
    let r = dir.path();
    // The second `build` reopens `accept`: a ruled change would name it.
    for (step, role) in [
        ("build", "implementer"),
        ("accept", "owner"),
        ("build", "implementer"),
        ("accept", "owner"),
    ] {
        let written = assert_ok(&done(r, BOTH, PLAIN_WF, step, role, &[]));
        let members: Vec<&String> = written["data"].as_object().unwrap().keys().collect();
        assert_eq!(members, ["event", "step"], "{written}");
        assert_eq!(written["data"]["step"]["status"], "done", "{written}");
    }
    let status = ok(r, &["workflows", "status", "a"]);
    let followed = status["data"]["workflows"].as_array().unwrap();
    assert_eq!(followed.len(), 1, "{status}");
    assert_eq!(followed[0]["workflow"], PLAIN_WF);
    assert_eq!(gate(r, ""), [""; 0]);
}

/// workflow.roles.17 (F2, failure path): the command of a refused write that receives a handoff keeps its `--from`.
#[test]
fn workflow_roles_17_the_suggested_command_keeps_the_handoff() {
    let feeder = "schema: workflow/1
id: feeder
version: 1.0.0
title: Feeder
steps:
  - {id: give, title: Give, outputs: [report], handsTo: [{workflow: ruled@1.0.0, step: build, output: report}], evidence: {required: false, kind: path}, next: []}
";
    let dir = repo(&[ruled(), (file("feeder"), feeder.to_string())]);
    let r = dir.path();
    let given = event(&run_as(
        r,
        OWNER,
        &[
            "workflows",
            "done",
            "a",
            "--workflow",
            "feeder@1.0.0",
            "--step",
            "give",
        ],
    ));
    let from = ["--from", given.as_str()];
    let orchestrator = Who("coordinator", "s-coord", Some("orchestrator"));
    let (_, hint) = denied(
        &done(r, orchestrator, RULED_WF, "build", "implementer", &from),
        MISMATCH,
    );
    assert!(
        hint.contains(&format!(
            "--step build --from {given} --workflow-role implementer --as implementer"
        )),
        "{hint}"
    );
    assert_ok(&done(
        r,
        IMPLEMENTER,
        RULED_WF,
        "build",
        "implementer",
        &from,
    ));
}
