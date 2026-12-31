//! Integration tests for `canon-0-61-extends-covers-always`: a workflow that extends another covers the parent's steps
//! it inherits unchanged, against the built `canon` binary. Each test is named after its scenario id
//! (`workflow_extends_cover_02_…` proves `workflow.extends-cover.02`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, SessionId, WorkflowEvent, WorkflowEventId,
    WorkflowEventKind,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

/// Six steps: `design` and `notes` skippable, `review` verified by a `reviewer`.
const BASE: &str = "schema: workflow/1
id: base
version: 1.0.0
title: Base
labels: {scope: base}
steps:
  - {id: plan, title: Plan, evidence: {required: false, kind: path}, next: [design]}
  - {id: design, title: Design, skippable: true, evidence: {required: false, kind: path}, next: [build]}
  - {id: build, title: Build, evidence: {required: false, kind: path}, next: [review]}
  - {id: review, title: Review, evidence: {required: false, kind: path}, verify: {role: reviewer}, next: [verify]}
  - {id: verify, title: Verify, evidence: {required: false, kind: path}, next: [notes]}
  - {id: notes, title: Notes, skippable: true, evidence: {required: false, kind: path}, next: []}
";

const BASE_WF: &str = "base@1.0.0";
const CHILD_WF: &str = "child@1.0.0";
const STEPS: [&str; 6] = ["plan", "design", "build", "review", "verify", "notes"];
const SUFFIX: &str = "; or record it under";

/// `<id>@1.0.0` extending `parent` with the step entries `entries` (YAML after `steps:`).
fn extending(id: &str, parent: &str, entries: &str) -> String {
    format!(
        "schema: workflow/1\nid: {id}\nversion: 1.0.0\ntitle: {id}\nextends: {parent}\nsteps:{entries}\n"
    )
}

fn def(id: &str, body: String) -> (String, String) {
    (format!("workflows/{id}/1.0.0.yaml"), body)
}

/// The scale `full` (every step, `always: [base@1.0.0]`) and `levels`, more levels in the same form.
fn scale(levels: &str) -> String {
    format!(
        "schema: scale/1
version: 1.0.0
levels:
  - id: full
    title: Full
    criteria:
      - {{id: ui, text: Touches UI?, yes: true}}
    always: [base@1.0.0]
    steps: all
{levels}"
    )
}

fn level(id: &str, always: &str, steps: &str) -> String {
    format!(
        "  - id: {id}
    title: {id}
    criteria:
      - {{id: ui, text: Touches UI?, yes: true}}
    always: [{always}]
    steps: {steps}
"
    )
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

/// `canon <args>` as `actor` in `session`.
fn plain_as(repo: &Path, actor: &str, session: &str, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", actor)
        .env("CANON_SESSION", session)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

/// `canon <args> --json` as `actor` in `session`.
fn run_as(repo: &Path, actor: &str, session: &str, args: &[&str]) -> Output {
    let mut args = args.to_vec();
    args.push("--json");
    plain_as(repo, actor, session, &args)
}

fn run(repo: &Path, args: &[&str]) -> Output {
    run_as(repo, "impl-1", "s-impl", args)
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

fn assert_ok(o: &Output) {
    assert!(o.status.success(), "{}", text(o));
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    json(&out)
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

/// A git work tree set up by `canon init` with the subject `s`, `workflows.root: workflows` (with `extra` lines of the
/// section), `scale.yaml` when given and the definitions `files`, locked and committed.
fn configured(extra: &str, scale: Option<&str>, files: &[(String, String)]) -> TempDir {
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
    let scale_line = if scale.is_some() {
        "  scale: scale.yaml\n"
    } else {
        ""
    };
    append_config(
        r,
        &format!("workflows:\n  root: workflows\n{scale_line}{extra}"),
    );
    if let Some(scale) = scale {
        write(r, "scale.yaml", scale);
    }
    for (rel, body) in files {
        write(r, rel, body);
    }
    ok(r, &["workflows", "lock"]);
    commit(r);
    dir
}

fn create_change(r: &Path, change: &str) {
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
}

/// [`configured`] with one change per id of `changes`, each judged at the scale level `full`.
fn repo(scale: &str, files: &[(String, String)], changes: &[(&str, &str)]) -> TempDir {
    let dir = configured("", Some(scale), files);
    let r = dir.path();
    for (change, level) in changes {
        create_change(r, change);
        judge(r, change, level);
    }
    commit(r);
    dir
}

/// [`configured`] with the change `a` and its brief (with `brief_fm`), its approved brief, two scenarios of the flow
/// F1 with evidence and an independent review each, and the subject `s` in `verifying`: the workflow guard is the only
/// thing left between `s` and `shipped`.
fn verifying(
    extra: &str,
    scale: Option<&str>,
    files: &[(String, String)],
    brief_fm: &str,
) -> TempDir {
    let dir = configured(extra, scale, files);
    let r = dir.path();
    create_change(r, "a");
    write(r, ".canon/changes/a/brief.md", &brief(brief_fm));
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
    for st in ["specced", "building"] {
        ok(r, &["subjects", "move", "s", "--to", st]);
    }
    commit(r);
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
    ok(r, &["subjects", "move", "s", "--to", "verifying"]);
    dir
}

/// `canon subjects move s --to shipped`, the ship guard, after promoting the staged records.
fn ship(r: &Path) -> Output {
    ok(r, &["gate", "promote"]);
    run(r, &["subjects", "move", "s", "--to", "shipped"])
}

fn judge(r: &Path, change: &str, level: &str) {
    ok(
        r,
        &[
            "workflows",
            "judge",
            change,
            "--level",
            level,
            "--answer",
            "ui=no",
        ],
    );
}

fn done(r: &Path, change: &str, workflow: &str, step: &str) -> Output {
    run(
        r,
        &[
            "workflows",
            "done",
            change,
            "--workflow",
            workflow,
            "--step",
            step,
        ],
    )
}

fn skip(r: &Path, change: &str, workflow: &str, step: &str) -> Output {
    run(
        r,
        &[
            "workflows",
            "skip",
            change,
            "--workflow",
            workflow,
            "--step",
            step,
            "--rationale",
            "not needed here",
        ],
    )
}

/// A verification as the reviewer `rev-1`, another actor and session than the doer's.
fn verify(r: &Path, change: &str, workflow: &str, step: &str, result: &str) -> Output {
    run_as(
        r,
        "rev-1",
        "s-rev",
        &[
            "workflows",
            "verify",
            change,
            "--workflow",
            workflow,
            "--step",
            step,
            "--result",
            result,
            "--workflow-role",
            "reviewer",
        ],
    )
}

/// Settle `steps` of `workflow` in `change` on its own track: `design` and `notes` skipped, `review` done and verified,
/// the others done.
fn settle(r: &Path, change: &str, workflow: &str, steps: &[&str]) {
    for step in steps {
        match *step {
            "design" | "notes" => assert_ok(&skip(r, change, workflow, step)),
            "review" => {
                assert_ok(&done(r, change, workflow, step));
                assert_ok(&verify(r, change, workflow, step, "pass"));
            }
            _ => assert_ok(&done(r, change, workflow, step)),
        }
    }
}

/// The violations of `canon gate check --change <change>` whose subject starts with `prefix`: `(subject, message)`.
fn violations(r: &Path, change: &str, prefix: &str) -> Vec<(String, String)> {
    let out = run(r, &["gate", "check", "--change", change]);
    json(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter_map(|v| {
            let subject = v["subject"].as_str()?;
            let message = v["message"].as_str()?;
            subject
                .starts_with(prefix)
                .then(|| (subject.to_string(), message.to_string()))
        })
        .collect()
}

/// The steps of `workflow` the gate reports unsettled in `change`, in step order, with each message.
fn unsettled(r: &Path, change: &str, workflow: &str) -> Vec<(String, String)> {
    let prefix = format!("workflow {change}:{workflow}:");
    violations(r, change, &prefix)
        .into_iter()
        .map(|(subject, detail)| (subject[prefix.len()..].to_string(), detail))
        .collect()
}

fn ids(found: &[(String, String)]) -> Vec<&str> {
    found.iter().map(|(step, _)| step.as_str()).collect()
}

/// `canon workflows status <change> --json`: each followed workflow's steps by id.
fn status(r: &Path, change: &str) -> BTreeMap<String, BTreeMap<String, Value>> {
    ok(r, &["workflows", "status", change])["data"]["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let steps = w["steps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| (s["step"].as_str().unwrap().to_string(), s.clone()))
                .collect();
            (w["workflow"].as_str().unwrap().to_string(), steps)
        })
        .collect()
}

/// A `done` of `step` under `workflow` with `seq`, written straight into the ledger: the record a workflow that no
/// longer resolves left behind.
fn forge_done(r: &Path, change: &str, seq: u32, workflow: &str, step: &str) {
    let mut event = WorkflowEvent::new(
        Envelope::current(
            RecordKind::WorkflowEvent,
            Utc::now(),
            Actor::new("impl-1", RoleId::parse("implementer").unwrap())
                .with_session(SessionId::parse("s-impl").unwrap()),
        ),
        WorkflowEventId::new(),
        ChangeId::parse(change).unwrap(),
        seq,
        WorkflowEventKind::Done,
    );
    event.workflow = Some(workflow.to_string());
    event.step = Some(step.to_string());
    let mut value = serde_json::to_value(&event).unwrap();
    canon_store::seal_record(RecordKind::WorkflowEvent, &mut value).unwrap();
    let sealed: WorkflowEvent = serde_json::from_value(value).unwrap();
    GitTier::new(r.join(".canon/ledger"))
        .write(&sealed)
        .unwrap();
}

fn child() -> (String, String) {
    def("child", extending("child", BASE_WF, " []"))
}

fn grandchild() -> (String, String) {
    def("grandchild", extending("grandchild", CHILD_WF, " []"))
}

fn base() -> (String, String) {
    def("base", BASE.to_string())
}

/// workflow.extends-cover.01 (F1): the six base steps settled only under a child, or only under a grandchild, or under
/// a child while a trigger forces `base`, leave nothing for `base@1.0.0` in the gate, and the ship guard passes.
#[test]
fn workflow_extends_cover_01_inherited_steps_settled_under_a_descendant_cover_the_parent() {
    let files = [base(), child(), grandchild()];
    for covering in [CHILD_WF, "grandchild@1.0.0"] {
        let dir = verifying("", Some(&scale("")), &files, "");
        let r = dir.path();
        judge(r, "a", "full");
        let refused = ship(r);
        assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
        assert!(text(&refused).contains(BASE_WF), "{}", text(&refused));

        settle(r, "a", covering, &["plan", "design", "build"]);
        assert_ok(&done(r, "a", covering, "review"));
        // A step with verification roles counts only once its verification passes on the covering track.
        assert_eq!(
            ids(&unsettled(r, "a", BASE_WF)),
            ["review", "verify", "notes"],
            "{covering}"
        );
        assert_ok(&verify(r, "a", covering, "review", "pass"));
        settle(r, "a", covering, &["verify", "notes"]);
        assert_eq!(unsettled(r, "a", BASE_WF), [], "{covering}");
        let shipped = ship(r);
        assert!(shipped.status.success(), "{covering}: {}", text(&shipped));
    }

    // `base` followed through a trigger the brief's `touches` fires, with no scale level at all.
    let trigger = "  triggers:
    - id: base-surface
      paths: [\"ui/**\"]
      require_workflows: [\"base@1.0.0\"]
      waive_roles: [\"lead\"]
";
    let dir = verifying(trigger, None, &files, "---\ntouches: [ui/view.tsx]\n---\n");
    let r = dir.path();
    assert_eq!(ids(&unsettled(r, "a", BASE_WF)), STEPS);
    settle(r, "a", CHILD_WF, &STEPS);
    assert_eq!(unsettled(r, "a", BASE_WF), []);
    let shipped = ship(r);
    assert!(shipped.status.success(), "{}", text(&shipped));
}

/// workflow.extends-cover.02 (F1, failure path): coverage stops at steps the child reopened, at a parent's own failed
/// verification, at a non-skippable step the child skips because its level leaves it unselected there, at an override
/// in a middle level, at another parent version, at a child whose middle level does not resolve, and at a step that
/// receives a hand-off from a third workflow.
#[test]
fn workflow_extends_cover_02_coverage_stops_where_the_child_does_not_answer_for_the_parent() {
    let base_next = BASE.replace("version: 1.0.0", "version: 1.1.0");
    let levels = format!(
        "{}{}",
        level("labelled", BASE_WF, "[{labels: {scope: base}}]"),
        level("layered", "base@1.0.0, mid@1.0.0", "all")
    );
    let files = [
        base(),
        ("workflows/base/1.1.0.yaml".to_string(), base_next),
        child(),
        def(
            "mid",
            extending(
                "mid",
                BASE_WF,
                "\n  - {id: verify, override: true, title: Verify twice}",
            ),
        ),
        def("leaf", extending("leaf", "mid@1.0.0", " []")),
        def("other", extending("other", "base@1.1.0", " []")),
    ];
    let dir = repo(
        &scale(&levels),
        &files,
        &[
            ("redo", "full"),
            ("failed", "full"),
            ("unselected", "labelled"),
            ("layered", "layered"),
            ("version", "full"),
            ("broken", "full"),
        ],
    );
    let r = dir.path();

    // The child settles all six steps, then redoes `design`: the revise loop reopens 3 to 6 on the child's track.
    settle(r, "redo", CHILD_WF, &STEPS);
    assert_ok(&done(r, "redo", CHILD_WF, "design"));
    let redo = unsettled(r, "redo", BASE_WF);
    assert_eq!(ids(&redo), ["build", "review", "verify", "notes"]);
    for (step, detail) in &redo {
        assert!(
            detail.ends_with("; or record it under child@1.0.0"),
            "{step}: {detail}"
        );
    }

    // A failing verification under `base` after `base`'s own `done` keeps the step reopened for `base`.
    settle(r, "failed", CHILD_WF, &STEPS);
    assert_ok(&done(r, "failed", BASE_WF, "review"));
    assert_ok(&verify(r, "failed", BASE_WF, "review", "fail"));
    let failed = unsettled(r, "failed", BASE_WF);
    assert_eq!(ids(&failed), ["review"]);
    assert!(!failed[0].1.contains(SUFFIX), "{}", failed[0].1);
    let steps = &status(r, "failed")[BASE_WF];
    assert_eq!(steps["review"]["status"], "reopened");
    assert!(steps["review"].get("coveredBy").is_none());
    assert_eq!(steps["verify"]["coveredBy"], CHILD_WF);

    // `plan` is selected in `base` by its labels and unselected in the child, so the child may skip it although it is
    // skippable in neither: that skip does not cover it for `base`.
    assert_ok(&skip(r, "unselected", CHILD_WF, "plan"));
    settle(
        r,
        "unselected",
        CHILD_WF,
        &["design", "build", "review", "verify", "notes"],
    );
    assert_eq!(ids(&unsettled(r, "unselected", BASE_WF)), ["plan"]);
    assert_eq!(
        status(r, "unselected")[BASE_WF]["plan"]["status"],
        "pending"
    );

    // `mid` overrides `verify`: `leaf`'s record of it covers `mid` and never `base`.
    settle(r, "layered", "leaf@1.0.0", &STEPS);
    let layered = unsettled(r, "layered", BASE_WF);
    assert_eq!(ids(&layered), ["verify"]);
    assert!(!layered[0].1.contains(SUFFIX), "{}", layered[0].1);
    assert_eq!(unsettled(r, "layered", "mid@1.0.0"), []);

    // A child of `base@1.1.0` covers nothing for `base@1.0.0`.
    settle(r, "version", "other@1.0.0", &STEPS);
    let version = unsettled(r, "version", BASE_WF);
    assert_eq!(ids(&version), STEPS);
    assert!(
        version.iter().all(|(_, d)| !d.contains(SUFFIX)),
        "{version:?}"
    );

    // A grandchild whose middle level fails its check covers nothing; it is reported as a workflow of its own.
    write(
        r,
        "workflows/broken/1.0.0.yaml",
        &extending(
            "broken",
            BASE_WF,
            "\n  - {id: nosuch, override: true, title: Nothing}",
        ),
    );
    write(
        r,
        "workflows/gc/1.0.0.yaml",
        &extending("gc", "broken@1.0.0", " []"),
    );
    for (seq, step) in (2..).zip(STEPS) {
        forge_done(r, "broken", seq, "gc@1.0.0", step);
    }
    assert_eq!(ids(&unsettled(r, "broken", BASE_WF)), STEPS);
    assert!(
        !violations(r, "broken", "workflow gc@1.0.0").is_empty(),
        "the unresolved grandchild is reported"
    );
    assert!(
        status(r, "broken")[BASE_WF]
            .values()
            .all(|s| s.get("coveredBy").is_none())
    );

    // `build` receives a hand-off from a step of a third workflow: settled under the child, it is not covered.
    let feeder = "schema: workflow/1
id: feeder
version: 1.0.0
title: Feeder
steps:
  - {id: give, title: Give, outputs: [report], handsTo: [{workflow: base@1.0.0, step: build, output: report}], evidence: {required: false, kind: path}, next: []}
";
    let dir = repo(
        &scale(""),
        &[base(), child(), def("feeder", feeder.to_string())],
        &[("hand", "full")],
    );
    let r = dir.path();
    settle(r, "hand", CHILD_WF, &STEPS);
    let hand = unsettled(r, "hand", BASE_WF);
    assert_eq!(ids(&hand), ["build"]);
    assert!(!hand[0].1.contains(SUFFIX), "{}", hand[0].1);
}

/// The child of F2: it overrides `verify` and removes the skippable `notes` of `base@1.0.0`.
fn f2_repo(changes: &[(&str, &str)]) -> TempDir {
    let child = extending(
        "child",
        BASE_WF,
        "\n  - {id: notes, remove: true}\n  - {id: verify, override: true, title: Verify twice}",
    );
    repo(&scale(""), &[base(), def("child", child)], changes)
}

/// workflow.extends-cover.03 (F2): `verify` and `notes`, which the child overrides and removes, are recorded under
/// `base` after the child settled their predecessors, and the gate is clean.
#[test]
fn workflow_extends_cover_03_overridden_and_removed_steps_are_recorded_under_the_parent() {
    let dir = f2_repo(&[("a", "full")]);
    let r = dir.path();
    settle(
        r,
        "a",
        CHILD_WF,
        &["plan", "design", "build", "review", "verify"],
    );
    // `verify` requires `review`, settled only under the child.
    assert_ok(&done(r, "a", BASE_WF, "verify"));
    assert_ok(&skip(r, "a", BASE_WF, "notes"));
    assert_eq!(violations(r, "a", "workflow"), []);
    let steps = &status(r, "a")[BASE_WF];
    assert_eq!(steps["verify"]["status"], "done");
    assert!(steps["verify"].get("coveredBy").is_none());
    assert_eq!(steps["review"]["coveredBy"], CHILD_WF);
}

/// workflow.extends-cover.04 (F2, failure path): without base records, the gate reports exactly `verify` and `notes`
/// of `base` with no suffix, and a verification under `base` answers `base`'s own `done` only.
#[test]
fn workflow_extends_cover_04_overridden_steps_stay_incomplete_and_verify_stays_per_track() {
    let dir = f2_repo(&[("a", "full"), ("b", "full")]);
    let r = dir.path();
    settle(
        r,
        "a",
        CHILD_WF,
        &["plan", "design", "build", "review", "verify"],
    );
    let found = unsettled(r, "a", BASE_WF);
    assert_eq!(ids(&found), ["verify", "notes"]);
    assert!(found.iter().all(|(_, d)| !d.contains(SUFFIX)), "{found:?}");

    assert_ok(&done(r, "b", CHILD_WF, "plan"));
    assert_eq!(status(r, "b")[BASE_WF]["plan"]["coveredBy"], CHILD_WF);
    for (change, step) in [("b", "plan"), ("a", "review")] {
        let out = verify(r, change, BASE_WF, step, "pass");
        let body = json(&out);
        assert_eq!(out.status.code(), Some(2), "{}", text(&out));
        assert_eq!(body["error"]["code"], "WORKFLOW_STEP_CONFLICT");
        assert_eq!(body["error"]["reason"], "WORKFLOW_STEP_OUT_OF_ORDER");
    }
}

/// The lines `canon workflows status <change>` prints under `workflow`.
fn status_lines(r: &Path, change: &str, workflow: &str) -> Vec<String> {
    let out = plain_as(r, "impl-1", "s-impl", &["workflows", "status", change]);
    assert_ok(&out);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    stdout
        .lines()
        .skip_while(|line| *line != format!("  {workflow}"))
        .skip(1)
        .take_while(|line| line.starts_with("    "))
        .map(str::to_string)
        .collect()
}

/// workflow.extends-cover.05 (F3): covered base steps carry `coveredBy` (the nearest covering workflow) with the
/// covering track's status, event and verification, and end with `via <id>@<version>` in text.
#[test]
fn workflow_extends_cover_05_status_shows_covered_by_and_via() {
    let dir = repo(
        &scale(""),
        &[base(), child(), grandchild()],
        &[("a", "full"), ("b", "full"), ("c", "full")],
    );
    let r = dir.path();
    settle(
        r,
        "a",
        CHILD_WF,
        &["plan", "design", "build", "review", "verify"],
    );
    assert_ok(&skip(r, "a", BASE_WF, "notes"));
    let report = status(r, "a");
    for step in ["plan", "design", "build", "review", "verify"] {
        let covered = &report[BASE_WF][step];
        let own = &report[CHILD_WF][step];
        assert_eq!(covered["coveredBy"], CHILD_WF, "{step}");
        for field in ["status", "event", "verifiedBy"] {
            assert_eq!(covered.get(field), own.get(field), "{step} {field}");
        }
    }
    assert!(report[BASE_WF]["review"]["verifiedBy"].is_string());
    assert_eq!(report[BASE_WF]["notes"]["status"], "skipped");
    assert!(report[BASE_WF]["notes"].get("coveredBy").is_none());
    let lines = status_lines(r, "a", BASE_WF);
    assert_eq!(lines.len(), 6, "{lines:?}");
    for line in &lines[..5] {
        assert!(line.ends_with("  via child@1.0.0"), "{line}");
    }
    assert!(!lines[5].contains("via"), "{}", lines[5]);

    settle(r, "b", "grandchild@1.0.0", &STEPS);
    let report = status(r, "b");
    assert!(!report.contains_key(CHILD_WF));
    for step in STEPS {
        assert_eq!(
            report[BASE_WF][step]["coveredBy"], "grandchild@1.0.0",
            "{step}"
        );
    }

    // Both settled `plan`: the nearest descendant names it.
    assert_ok(&done(r, "c", "grandchild@1.0.0", "plan"));
    assert_ok(&done(r, "c", CHILD_WF, "plan"));
    assert_eq!(status(r, "c")[BASE_WF]["plan"]["coveredBy"], CHILD_WF);
}

/// workflow.extends-cover.06 (F3, failure path): a base step whose only record is a child `done` awaiting verification
/// keeps its own base status and has no `coveredBy`.
#[test]
fn workflow_extends_cover_06_a_step_awaiting_verification_keeps_its_parent_status() {
    let dir = repo(&scale(""), &[base(), child()], &[("a", "full")]);
    let r = dir.path();
    settle(r, "a", CHILD_WF, &["plan", "design", "build"]);
    assert_ok(&done(r, "a", CHILD_WF, "review"));
    let report = status(r, "a");
    assert_eq!(
        report[CHILD_WF]["review"]["status"],
        "awaiting-verification"
    );
    let review = &report[BASE_WF]["review"];
    assert_eq!(review["status"], "pending");
    assert!(review.get("coveredBy").is_none());
    assert!(review.get("event").is_none());
    assert_eq!(report[BASE_WF]["build"]["coveredBy"], CHILD_WF);
}
