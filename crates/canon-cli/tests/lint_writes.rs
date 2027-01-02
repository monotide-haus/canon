//! What the level of a lint rule does to the writes it judges, and when a review round counts against a cap that was turned
//! on later, through the built `canon` binary. A ship and a reopen are judged by the gate and are tested with it.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::paths::POLICY_FILE;
use serde_json::Value;
use tempfile::TempDir;

const LEVELS: [&str; 5] = ["off", "hint", "info", "warn", "error"];
const WORKFLOW: &str = "delivery@1.0.0";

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
    next: []
";
const RESEARCH: &str = "schema: workflow/1
id: research
version: 1.0.0
title: Research
steps:
  - id: find
    title: Find
    outputs: [report]
    handsTo: [{workflow: receive@1.0.0, step: take, output: report}]
    evidence: {required: false, kind: path}
    next: []
";
const RECEIVE: &str = "schema: workflow/1
id: receive
version: 1.0.0
title: Receive
steps:
  - {id: take, title: Take, inputs: [report], evidence: {required: false, kind: path}, next: []}
";
const REVIEWED: &str = "schema: workflow/1
id: reviewed
version: 1.0.0
title: Reviewed
steps:
  - id: note
    title: Note
    skippable: true
    requires: []
    evidence: {required: false, kind: path}
    next: [write]
  - id: write
    title: Write
    requires: []
    verify: {role: reviewer, evidence: {required: true, kind: command}}
    evidence: {required: false, kind: path}
    next: []
";
const SCALE: &str = "schema: scale/1
version: 1.0.0
levels:
  - id: full
    title: Full
    criteria:
      - {id: touches-users, text: Does the change touch what users see?, yes: true}
    steps: all
";
/// Who wrote a feature or a scenario.
const BY: &str = "  # canon: {\"schema\":1,\"at\":\"2026-12-01T00:00:00Z\",\"actor\":{\"agent_id\":\"author\"}}\n";
const BRIEF: &str = "# Change\n\n\
## Intent\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

const CHORE: &str = "---\nkind: chore\n---\n\n# C\n\n\
## Intent\n\nThe client has a security fix.\n\n\
## Category\n\ndependency\n\n\
## Invariants\n\n- Requests and responses stay byte-identical. ==**No behavior changes.**==\n\n\
## Checks\n\n- The suite runs again at the chore commit. ==**The suite is the check.**==\n\n\
## Out of scope\n\nNone.\n";

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    written(&canon(repo, args))
}

fn written(out: &Output) -> Value {
    assert!(out.status.success(), "{}", text(out));
    json_of(out)
}

/// The exit, code and reason of a refusal.
fn refusal(out: &Output) -> (Option<i32>, String, String) {
    let body = json_of(out);
    let field = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (out.status.code(), field("code"), field("reason"))
}

fn write(repo: &Path, relative: &str, body: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn configure(repo: &Path, extra: &str) {
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    write(repo, "canon.yaml", &format!("{config}\n{extra}"));
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The files of the records and of the changes, with their bytes: what a refused write leaves alone.
fn store(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs: Vec<PathBuf> = ["ledger", "archive", "changes"]
        .iter()
        .map(|side| repo.join(".canon").join(side))
        .collect();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path, bytes);
            }
        }
    }
    out
}

fn create_change(repo: &Path, change: &str) {
    let by = ["--actor", "author", "--session", "author-session"];
    let create = [
        "changes",
        "create",
        "--id",
        change,
        "--subject",
        "s",
        "--title",
        change,
    ];
    ok(repo, &[&create[..], &by].concat());
    write(repo, &format!(".canon/changes/{change}/brief.md"), BRIEF);
    ok(repo, &[&["briefs", "attribute", change][..], &by].concat());
}

/// A repository without a policy: the subject `s` in building with a happy and a failure scenario, its change `a` with a draft
/// brief and an open task, the chore `c`, and four locked workflows.
fn base() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(args)
            .current_dir(repo)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
    }
    ok(repo, &["init", "--no-harness", "--no-agents-md"]);
    std::fs::remove_file(repo.join(POLICY_FILE)).unwrap();
    configure(repo, "workflows:\n  root: workflows\n");
    for (id, body) in [
        ("delivery", DELIVERY),
        ("research", RESEARCH),
        ("receive", RECEIVE),
        ("reviewed", REVIEWED),
    ] {
        write(repo, &format!("workflows/{id}/1.0.0.yaml"), body);
    }
    ok(repo, &["workflows", "lock"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    create_change(repo, "a");
    ok(
        repo,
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
            "--actor",
            "author",
            "--session",
            "author-session",
        ],
    );
    write(repo, ".canon/changes/c/brief.md", CHORE);
    for status in ["specced", "building"] {
        ok(repo, &["subjects", "move", "s", "--to", status]);
    }
    write(
        repo,
        ".canon/changes/a/tasks.md",
        "## 1. Build\n\n- [ ] 1.1 Build it\n",
    );
    write(
        repo,
        ".canon/specs/kind=feature/area=shop/cart.feature",
        &format!(
            "Feature: Cart\n{BY}\n{BY}  @subject:s @flow:a.F1 @case:happy\n  @shop.cart.01\n  Scenario: Kept\n    Given a cart\n\n{BY}  @subject:s @flow:a.F1 @case:failure\n  @shop.cart.02\n  Scenario: Lost\n    Given a cart\n"
        ),
    );
    ok(repo, &["inventory", "sync"]);
    write(
        repo,
        "report.xml",
        r#"<testsuite><testcase classname="w" name="shop.cart.01 works"/></testsuite>"#,
    );
    dir
}

fn copy_of(base: &Path) -> TempDir {
    let dir = TempDir::new().unwrap();
    copy_dir(base, dir.path());
    dir
}

fn approve_policy(repo: &Path, policy: &str) {
    write(repo, POLICY_FILE, policy);
    ok(repo, &["policy", "approve", "--approver", "Ana"]);
}

const CAP: &str =
    "lint: { rules: { review-rounds: { level: error, options: { max_rounds: 3 } } } }\n";

/// Records plan review round `round` of `change`, a later one on a brief its author edited since.
fn round(repo: &Path, change: &str, round: u32) -> Output {
    round_with(repo, change, round, &[])
}

fn round_with(repo: &Path, change: &str, round: u32, extra: &[&str]) -> Output {
    if round > 1 {
        let path = format!(".canon/changes/{change}/brief.md");
        let text = std::fs::read_to_string(repo.join(&path)).unwrap();
        let (before, rest) = text.split_once("switch devices").unwrap();
        let (_, after) = rest.split_once('.').unwrap();
        let edited = format!("{before}switch devices or come back after {round} days.{after}");
        write(repo, &path, &edited);
        let by = ["--actor", "author", "--session", "author-session"];
        ok(repo, &[&["briefs", "attribute", change][..], &by].concat());
    }
    let shown = ok(repo, &["briefs", "get", change, "--body"]);
    let digest = format!("{change}={}", shown["data"]["digest"].as_str().unwrap());
    canon(
        repo,
        &[
            &[
                "reviews",
                "brief",
                change,
                "--as",
                "reviewer",
                "--actor",
                "rev-1",
                "--session",
                "s-rev-1",
                "--round",
                &round.to_string(),
                "--verdict",
                "revise",
                "--digest",
                &digest,
            ][..],
            extra,
        ]
        .concat(),
    )
}

fn rounds(repo: &Path, change: &str, upto: u32) {
    for n in 1..=upto {
        written(&round(repo, change, n));
    }
}

fn finding(repo: &Path, round: u32, extra: &[&str]) -> Output {
    canon(
        repo,
        &[
            &[
                "findings",
                "create",
                "--change",
                "a",
                "--round",
                &round.to_string(),
                "--seq",
                "1",
                "--severity",
                "note",
                "--actor",
                "rev-1",
                "--summary",
                "x",
            ][..],
            extra,
        ]
        .concat(),
    )
}

const EVIDENCE: [&str; 12] = [
    "--project",
    "root",
    "--class",
    "test-run",
    "--ref",
    "cargo test",
    "--role",
    "implementer",
    "--actor",
    "impl-1",
    "--session",
    "s-impl",
];

fn step(repo: &Path, verb: &str, workflow: &str, step: &str, extra: &[&str]) -> Output {
    let by = ["--actor", "impl-1", "--session", "s-impl"];
    let args = [
        "workflows",
        verb,
        "a",
        "--workflow",
        workflow,
        "--step",
        step,
    ];
    canon(repo, &[&args[..], &by, extra].concat())
}

/// `workflows verify a` of the step `write` of [`REVIEWED`], by another than who did it.
fn verify(repo: &Path, extra: &[&str]) -> Output {
    let args = [
        "workflows",
        "verify",
        "a",
        "--workflow",
        "reviewed@1.0.0",
        "--step",
        "write",
        "--result",
        "pass",
        "--workflow-role",
        "reviewer",
        "--actor",
        "rev-1",
        "--session",
        "s-rev-1",
    ];
    canon(repo, &[&args[..], extra].concat())
}

fn evidence(repo: &Path, call: &[&str], extra: &[&str]) -> Output {
    canon(
        repo,
        &[&["evidence"], call, &["--promote"], &EVIDENCE, extra].concat(),
    )
}

/// `reviews <call>` of a reviewer who has read the specification.
fn reviewed(repo: &Path, call: [&str; 2], extra: &[&str]) -> Output {
    let by = [
        "--actor",
        "rev-1",
        "--session",
        "s-rev-1",
        "--role",
        "reviewer",
        "--original-spec-ref",
        "docs/prd.md",
    ];
    canon(repo, &[&["reviews"], &call[..], &by, extra].concat())
}

fn close_a_scenario(repo: &Path, call: &[&str]) -> Output {
    let by = ["--reason", "gone", "--approver", "Ana"];
    canon(repo, &[&["scenarios"], call, &by].concat())
}

/// Adds `keys` to the `workflows` section of canon.yaml.
fn set_workflows(repo: &Path, keys: &str) {
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    let root = "  root: workflows\n";
    assert!(config.contains(root), "{config}");
    write(
        repo,
        "canon.yaml",
        &config.replace(root, &format!("{root}{keys}")),
    );
}

/// Every record names its step.
fn require_tags(repo: &Path) {
    set_workflows(repo, "  required: true\n");
}

/// Every change is judged on a scale before its first record.
fn require_scale(repo: &Path) {
    write(repo, "scale/1.0.0.yaml", SCALE);
    set_workflows(repo, "  required: true\n  scale: scale/1.0.0.yaml\n");
    ok(repo, &["workflows", "lock"]);
}

/// Names the step `step` in the frontmatter of the brief of `a`.
fn tag_brief(repo: &Path, step: &str) {
    write(
        repo,
        ".canon/changes/a/brief.md",
        &format!("---\nworkflow: {WORKFLOW}\nstep: {step}\n---\n\n{BRIEF}"),
    );
    let by = ["--actor", "author", "--session", "author-session"];
    ok(repo, &[&["briefs", "attribute", "a"][..], &by].concat());
}

type Run = Box<dyn Fn(&Path) -> Output + Sync>;

/// A write a lint rule may refuse, in a repository where only what that rule asks for is missing.
struct Write {
    /// The operation, as the contract of the command line names it.
    command: &'static str,
    rule: &'static str,
    /// The code of the refusal, and of the warning.
    code: &'static str,
    /// Run under the approved policy, before the write.
    before: Box<dyn Fn(&Path) + Sync>,
    run: Run,
}

fn case(
    command: &'static str,
    rule: &'static str,
    code: &'static str,
    before: impl Fn(&Path) + Sync + 'static,
    run: impl Fn(&Path) -> Output + Sync + 'static,
) -> Write {
    Write {
        command,
        rule,
        code,
        before: Box::new(before),
        run: Box::new(run),
    }
}

/// A command that writes a record with the workflow and the step it was made in.
struct Tagged {
    command: &'static str,
    before: fn(&Path),
    run: fn(&Path, &[&str]) -> Output,
}

const TAGGED: [Tagged; 9] = [
    Tagged {
        command: "evidence.add",
        before: |_| {},
        run: |repo, tag| evidence(repo, &["add", "--scenario", "shop.cart.01"], tag),
    },
    Tagged {
        command: "evidence.add-all",
        before: |_| {},
        run: |repo, tag| evidence(repo, &["add-all", "--report", "junit:report.xml"], tag),
    },
    Tagged {
        command: "findings.create",
        before: |_| {},
        run: |repo, tag| finding(repo, 1, tag),
    },
    Tagged {
        command: "findings.close",
        before: |repo| {
            written(&finding(repo, 1, &[]));
            ok(repo, &["gate", "promote"]);
        },
        run: |repo, tag| {
            let close = [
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
            ];
            canon(repo, &[&close[..], tag].concat())
        },
    },
    Tagged {
        command: "reviews.brief",
        // The step of the brief itself is in order: what is asked is that of the review.
        before: |repo| tag_brief(repo, "plan"),
        run: |repo, tag| round_with(repo, "a", 1, tag),
    },
    Tagged {
        command: "reviews.change",
        before: |_| {},
        run: |repo, tag| reviewed(repo, ["change", "c"], tag),
    },
    Tagged {
        command: "reviews.scenario",
        before: |_| {},
        run: |repo, tag| reviewed(repo, ["scenario", "shop.cart.01"], tag),
    },
    Tagged {
        command: "reviews.surface",
        before: |repo| tag_brief(repo, "plan"),
        run: |repo, tag| {
            let call = [
                "reviews",
                "surface",
                "cart-screen",
                "--subjects",
                "s",
                "--verdict",
                "pass",
                "--fidelity",
                "shown",
                "--actor",
                "rev-1",
                "--session",
                "s-rev-1",
                "--as",
                "reviewer",
            ];
            canon(repo, &[&call[..], tag].concat())
        },
    },
    // Its step is in the frontmatter of the brief.
    Tagged {
        command: "briefs.approve",
        before: |_| {},
        run: |repo, _| {
            let approve = [
                "briefs",
                "approve",
                "a",
                "--approver",
                "Ana",
                "--note",
                "Go.",
            ];
            canon(repo, &approve)
        },
    },
];

/// Every write a rule of the policy may refuse, less a ship, a reopen and a move into a scope, which the gate judges.
fn writes() -> Vec<Write> {
    let nothing = |_: &Path| {};
    let build = ["--workflow", WORKFLOW, "--step", "build"];
    let plan = ["--workflow", WORKFLOW, "--step", "plan"];
    let planned = |repo: &Path| {
        written(&step(repo, "done", WORKFLOW, "plan", &[]));
    };
    let wrote = |repo: &Path| {
        written(&step(repo, "done", "reviewed@1.0.0", "write", &[]));
    };
    let mut out = vec![
        case(
            "evidence.add",
            "brief-unapproved",
            "BRIEF_APPROVAL_REQUIRED",
            nothing,
            |repo| evidence(repo, &["add", "--scenario", "shop.cart.01"], &[]),
        ),
        case(
            "evidence.add-all",
            "brief-unapproved",
            "BRIEF_APPROVAL_REQUIRED",
            nothing,
            |repo| evidence(repo, &["add-all", "--report", "junit:report.xml"], &[]),
        ),
        case(
            "evidence.audit",
            "brief-unapproved",
            "BRIEF_APPROVAL_REQUIRED",
            |repo| {
                let why = ["--override-reason", "the audit needs a verdict"];
                written(&evidence(
                    repo,
                    &["add", "--scenario", "shop.cart.01"],
                    &why,
                ));
            },
            |repo| {
                let digest = "a".repeat(64);
                let audit = [
                    "evidence",
                    "audit",
                    "shop.cart.01",
                    "--project",
                    "root",
                    "--ref",
                    "audit 1",
                    "--role",
                    "auditor",
                    "--actor",
                    "auditor-1",
                    "--evaluator",
                    "auditor-1",
                    "--evaluator-version",
                    "1",
                    "--evaluator-digest",
                    &digest,
                    "--audit-result",
                    "confirmed",
                ];
                canon(repo, &audit)
            },
        ),
        case(
            "tasks.done",
            "task-evidence",
            "TASK_EVIDENCE_REQUIRED",
            nothing,
            |repo| canon(repo, &["tasks", "done", "1.1", "--parent", "a"]),
        ),
        case(
            "scenarios.retire",
            "case-missing",
            "SCENARIO_CONFLICT",
            nothing,
            |repo| close_a_scenario(repo, &["retire", "shop.cart.02"]),
        ),
        case(
            "scenarios.supersede",
            "case-missing",
            "SCENARIO_CONFLICT",
            nothing,
            |repo| close_a_scenario(repo, &["supersede", "shop.cart.02", "--by", "shop.cart.01"]),
        ),
        case(
            "reviews.brief",
            "review-rounds",
            "REVIEW_ROUND_CONFLICT",
            |repo| rounds(repo, "a", 3),
            |repo| round(repo, "a", 4),
        ),
        case(
            "findings.create",
            "review-rounds",
            "REVIEW_ROUND_CONFLICT",
            |repo| {
                written(&finding(repo, 3, &[]));
            },
            |repo| finding(repo, 4, &[]),
        ),
        // A step before the one it follows.
        case(
            "workflows.done",
            "workflow-step",
            "WORKFLOW_STEP_CONFLICT",
            nothing,
            |repo| {
                step(
                    repo,
                    "done",
                    WORKFLOW,
                    "build",
                    &["--evidence", "cargo test"],
                )
            },
        ),
        case(
            "workflows.done",
            "workflow-step",
            "WORKFLOW_EVIDENCE_INVALID",
            planned,
            |repo| step(repo, "done", WORKFLOW, "build", &[]),
        ),
        case(
            "workflows.done",
            "workflow-step",
            "WORKFLOW_HANDOFF_REQUIRED",
            |repo| {
                written(&step(repo, "done", "research@1.0.0", "find", &[]));
            },
            |repo| step(repo, "done", "receive@1.0.0", "take", &[]),
        ),
        case(
            "workflows.done",
            "workflow-scale",
            "WORKFLOW_SCALE_REQUIRED",
            require_scale,
            |repo| step(repo, "done", WORKFLOW, "plan", &[]),
        ),
        // A step that may not be skipped.
        case(
            "workflows.skip",
            "workflow-step",
            "WORKFLOW_STEP_CONFLICT",
            planned,
            |repo| step(repo, "skip", WORKFLOW, "build", &["--rationale", "later"]),
        ),
        case(
            "workflows.skip",
            "workflow-scale",
            "WORKFLOW_SCALE_REQUIRED",
            require_scale,
            |repo| {
                step(
                    repo,
                    "skip",
                    "reviewed@1.0.0",
                    "note",
                    &["--rationale", "later"],
                )
            },
        ),
        case(
            "workflows.verify",
            "workflow-step",
            "WORKFLOW_EVIDENCE_INVALID",
            wrote,
            |repo| verify(repo, &[]),
        ),
        case(
            "workflows.verify",
            "workflow-scale",
            "WORKFLOW_SCALE_REQUIRED",
            move |repo| {
                wrote(repo);
                require_scale(repo);
            },
            |repo| verify(repo, &["--evidence", "cargo test"]),
        ),
    ];
    for Tagged {
        command,
        before,
        run,
    } in TAGGED
    {
        let in_brief = command == "briefs.approve";
        out.push(case(
            command,
            "workflow-step",
            "WORKFLOW_REQUIRED",
            move |repo| {
                before(repo);
                require_tags(repo);
            },
            move |repo| run(repo, &[]),
        ));
        out.push(case(
            command,
            "workflow-scale",
            "WORKFLOW_SCALE_REQUIRED",
            move |repo| {
                before(repo);
                if in_brief {
                    tag_brief(repo, "plan");
                }
                require_scale(repo);
            },
            move |repo| run(repo, &plan),
        ));
        out.push(case(
            command,
            "workflow-step",
            "WORKFLOW_STEP_CONFLICT",
            move |repo| {
                before(repo);
                if in_brief {
                    tag_brief(repo, "build");
                }
            },
            move |repo| run(repo, &build),
        ));
    }
    out
}

/// The codes a write hands to the level of a rule. `BRIEF_APPROVAL_STALE` is said where `BRIEF_APPROVAL_REQUIRED` is, of a
/// brief that was edited since.
const JUDGED: [&str; 9] = [
    "BRIEF_APPROVAL_REQUIRED",
    "REVIEW_ROUND_CONFLICT",
    "SCENARIO_CONFLICT",
    "TASK_EVIDENCE_REQUIRED",
    "WORKFLOW_EVIDENCE_INVALID",
    "WORKFLOW_HANDOFF_REQUIRED",
    "WORKFLOW_REQUIRED",
    "WORKFLOW_SCALE_REQUIRED",
    "WORKFLOW_STEP_CONFLICT",
];

/// The writes whose contract has one of [`JUDGED`] that no rule answers for: the contract gives a command the codes of the
/// whole file its refusals are made in, and two of the codes have other reasons too.
const NOT_BY_A_RULE: [(&str, &[&str]); 15] = [
    // Another reason of the same code: the scenario exists, or is closed or forked.
    ("evidence.add", &["SCENARIO_CONFLICT"]),
    ("scenarios.amend", &["SCENARIO_CONFLICT"]),
    ("scenarios.create", &["SCENARIO_CONFLICT"]),
    // It names its workflow and step always.
    ("workflows.done", &["WORKFLOW_REQUIRED"]),
    (
        "workflows.skip",
        &[
            "WORKFLOW_EVIDENCE_INVALID",
            "WORKFLOW_HANDOFF_REQUIRED",
            "WORKFLOW_REQUIRED",
        ],
    ),
    // The step has no `done` to verify: nothing there is let past.
    (
        "workflows.verify",
        &[
            "WORKFLOW_HANDOFF_REQUIRED",
            "WORKFLOW_REQUIRED",
            "WORKFLOW_STEP_CONFLICT",
        ],
    ),
    // They record no step.
    ("workflows.close", &JUDGED),
    ("workflows.judge", &JUDGED),
    ("workflows.lock", &JUDGED),
    ("workflows.retire", &JUDGED),
    ("workflows.unwaive", &JUDGED),
    ("workflows.waive", &JUDGED),
    // Work lifecycle gates follow canon.yaml `workflows.required` (not policy.yaml lint levels).
    ("works.open", &["WORKFLOW_REQUIRED"]),
    ("works.describe", &["WORKFLOW_REQUIRED"]),
    (
        "works.close",
        &["WORKFLOW_REQUIRED", "WORKFLOW_STEP_CONFLICT"],
    ),
];

/// gate.lint.02: no write is left out: each command whose contract has a code a rule answers for is among [`writes`].
#[test]
fn gate_lint_02_every_write_a_rule_judges_is_tried() {
    let contract = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli/canon.cli.json");
    let contract: Value = serde_json::from_slice(&std::fs::read(contract).unwrap()).unwrap();
    let mut declared = BTreeSet::new();
    for answer in contract["answers"].as_array().unwrap() {
        let (operation, data) = (&answer["arguments"]["operation"], &answer["data"]);
        let (Some(operation), Some(errors)) = (operation.as_str(), data["errors"].as_array())
        else {
            continue;
        };
        if data["effect"] == "read" {
            continue;
        }
        for code in errors.iter().filter_map(Value::as_str) {
            let excused = NOT_BY_A_RULE
                .iter()
                .any(|(command, codes)| *command == operation && codes.contains(&code));
            if JUDGED.contains(&code) && !excused {
                declared.insert((operation.to_string(), code.to_string()));
            }
        }
    }
    let tried: BTreeSet<(String, String)> = writes()
        .iter()
        .map(|case| (case.command.to_string(), case.code.to_string()))
        .collect();
    assert_eq!(tried, declared);
}

/// gate.lint.02: `error` refuses with the code of the rule, `warn` writes and says it, and below nothing is said.
#[test]
fn gate_lint_02_a_write_follows_the_level_of_its_rule() {
    let base = base();
    let writes = writes();
    let cases: Vec<(&Write, &str)> = writes
        .iter()
        .flat_map(|case| LEVELS.map(|level| (case, level)))
        .collect();
    std::thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(8)) {
            let base = base.path();
            scope.spawn(move || {
                for (case, level) in part {
                    follows(base, case, level);
                }
            });
        }
    });
}

fn follows(base: &Path, case: &Write, level: &str) {
    let what = format!("{} ({}) at {level}", case.command, case.code);
    let dir = copy_of(base);
    let repo = dir.path();
    let options = if case.rule == "review-rounds" {
        "max_rounds: 3"
    } else {
        ""
    };
    // The brief is a draft, which another rule refuses evidence for.
    let other = if case.rule == "brief-unapproved" {
        ""
    } else {
        "brief-unapproved: off, "
    };
    approve_policy(
        repo,
        &format!(
            "lint: {{ rules: {{ {other}{}: {{ level: {level}, options: {{ {options} }} }} }} }}\n",
            case.rule
        ),
    );
    (case.before)(repo);
    let before = store(repo);
    let out = (case.run)(repo);
    let after = store(repo);
    if level == "error" {
        if case.rule == "review-rounds" {
            assert!(out.status.success(), "{what}: {}", text(&out));
            assert!(before != after, "{what}: over-cap round is recorded");
            let body = json_of(&out);
            let warned = body["meta"]["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|warning| warning["code"] == "REVIEW_ROUND_OVER_CAP");
            assert!(warned, "{what}: expected REVIEW_ROUND_OVER_CAP: {body}");
            assert!(
                !cap_violations(repo).is_empty(),
                "{what}: progression gate must still report review-round-cap"
            );
            return;
        }
        let (exit, code, _) = refusal(&out);
        assert_eq!(
            (exit, code.as_str()),
            (Some(2), case.code),
            "{what}: {}",
            text(&out)
        );
        assert!(before == after, "{what}: nothing is written");
        return;
    }
    assert!(out.status.success(), "{what}: {}", text(&out));
    assert!(before != after, "{what}: it is written");
    let body = json_of(&out);
    let said = body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|warning| warning["code"] == case.code);
    assert_eq!(said, level == "warn", "{what}: {body}");
    for (path, bytes) in after {
        assert!(
            !String::from_utf8_lossy(&bytes).contains("\"advisory\""),
            "{what}: {} carries a mark",
            path.display()
        );
    }
    if case.rule == "task-evidence" {
        let tasks = std::fs::read_to_string(repo.join(".canon/changes/a/tasks.md")).unwrap();
        assert!(
            tasks.contains("- [x] 1.1") && tasks.contains("no passing evidence"),
            "{what}: {tasks}"
        );
        assert!(!tasks.contains("advisory"), "{what}: {tasks}");
    }
}

/// gate.lint.02: `canon briefs check` says what it let by at `warn`.
#[test]
fn gate_lint_02_a_brief_check_says_the_tag_it_let_by() {
    let dir = base();
    let repo = dir.path();
    approve_policy(repo, "lint: { rules: { workflow-step: warn } }\n");
    // the brief of `a` is a draft that names no step
    require_tags(repo);
    let out = canon(repo, &["briefs", "check", "a"]);
    let body = json_of(&out);
    let warned = body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|warning| warning["code"] == "WORKFLOW_REQUIRED");
    assert!(warned, "{}", text(&out));
}

/// gate.lint.09: what a delegated approval asks for is no lint: the levels of the rules of the same name change nothing.
#[test]
fn gate_lint_09_a_lowered_rule_lowers_no_condition_of_a_delegation() {
    const DELEGATION: &str = "delegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";
    let base = base();
    let approve = |repo: &Path| {
        canon(
            repo,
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
        )
    };
    let mut answers = Vec::new();
    for lint in [
        "",
        "lint: { rules: { review-missing: off, open-blocker: off, blocker-unverified: off } }\n",
    ] {
        let dir = copy_of(base.path());
        let repo = dir.path();
        approve_policy(repo, &format!("{DELEGATION}{lint}"));
        let before = store(repo);
        let unreviewed = refusal(&approve(repo));
        assert!(before == store(repo), "nothing is written");

        let shown = ok(repo, &["briefs", "get", "a", "--body"]);
        let digest = format!("a={}", shown["data"]["digest"].as_str().unwrap());
        let review = ok(
            repo,
            &[
                "reviews",
                "brief",
                "a",
                "--as",
                "reviewer",
                "--actor",
                "rev-1",
                "--session",
                "s-rev-1",
                "--round",
                "1",
                "--verdict",
                "approve",
                "--digest",
                &digest,
            ],
        );
        ok(
            repo,
            &[
                "findings",
                "create",
                "--change",
                "a",
                "--review",
                review["data"]["reviewId"].as_str().unwrap(),
                "--severity",
                "blocker",
                "--round",
                "1",
                "--seq",
                "1",
                "--actor",
                "rev-1",
                "--summary",
                "x",
                "--introduced-unknown",
            ],
        );
        let before = store(repo);
        let blocked = refusal(&approve(repo));
        assert!(before == store(repo), "nothing is written");
        answers.push((unreviewed, blocked));
    }
    assert_eq!(answers[0].0.2, "NO_REVIEW", "{answers:?}");
    assert_eq!(answers[0].1.2, "OPEN_BLOCKER", "{answers:?}");
    assert_eq!(answers[0], answers[1]);
}

/// The violations of the round cap in `canon gate check`.
fn cap_violations(repo: &Path) -> Vec<Value> {
    let body = json_of(&canon(repo, &["gate", "check"]));
    body["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("{body}"))
        .iter()
        .filter(|violation| violation["class"] == "review-round-cap")
        .cloned()
        .collect()
}

fn warned_past_the_cap(repo: &Path, change: &str, n: u32) {
    let before = store(repo);
    let out = round(repo, change, n);
    assert!(out.status.success(), "{change} round {n}: {}", text(&out));
    assert!(
        before != store(repo),
        "{change} round {n}: over-cap round must be written"
    );
    let body = json_of(&out);
    let warned = body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|warning| warning["code"] == "REVIEW_ROUND_OVER_CAP" && warning["field"] == "/round");
    assert!(
        warned,
        "{change} round {n}: expected REVIEW_ROUND_OVER_CAP warning: {body}"
    );
}

/// policy.lint.01: the rounds recorded before the cap are left alone, and a change begun after it is held to it.
#[test]
fn policy_lint_01_a_cap_turned_on_holds_only_what_comes_after() {
    let dir = base();
    let repo = dir.path();
    rounds(repo, "a", 5);
    approve_policy(repo, CAP);
    assert_eq!(cap_violations(repo), Vec::<Value>::new());
    create_change(repo, "b");
    rounds(repo, "b", 3);
    warned_past_the_cap(repo, "b", 4);
    assert_eq!(cap_violations(repo).len(), 1);
    assert_eq!(cap_violations(repo)[0]["subject"], "b#plan.4");
}

/// policy.lint.05: a policy nobody approved warns on new over-cap rounds and judges no earlier one.
#[test]
fn policy_lint_05_an_unapproved_cap_refuses_new_rounds_and_judges_no_earlier_one() {
    let dir = base();
    let repo = dir.path();
    rounds(repo, "a", 5);
    create_change(repo, "b");
    write(repo, POLICY_FILE, CAP);
    rounds(repo, "b", 3);
    warned_past_the_cap(repo, "b", 4);
    assert!(
        !cap_violations(repo)
            .iter()
            .any(|v| v["subject"].as_str().unwrap_or_default().starts_with("a#")),
        "earlier rounds before the cap must not be judged"
    );
}

/// An edit nobody approved changes nothing for a write: it goes by the rules approved last.
#[test]
fn an_unapproved_edit_lowers_no_rule_for_a_write() {
    let dir = base();
    let repo = dir.path();
    approve_policy(repo, CAP);
    create_change(repo, "b");
    rounds(repo, "b", 3);
    write(
        repo,
        POLICY_FILE,
        "lint: { rules: { review-rounds: off } }\n",
    );
    warned_past_the_cap(repo, "b", 4);
}

/// An approval that keeps no history approved the defaults, which no edit since changes for a write.
#[test]
fn an_edit_since_an_approval_without_a_history_changes_nothing_for_a_write() {
    let dir = base();
    let repo = dir.path();
    let old = serde_json::json!({
        "policy_digest": format!("sha256:{}", "a".repeat(64)),
        "approved_by": "Ana",
        "approved_at": "2026-10-09T00:00:00Z",
        "note": null,
    });
    write(repo, POLICY_FILE, CAP);
    write(
        repo,
        canon_model::paths::POLICY_APPROVAL_FILE,
        &old.to_string(),
    );
    rounds(repo, "a", 4);
}

/// policy.lint.07: a stage that had reached the cap ends one round later.
#[test]
fn policy_lint_07_a_stage_already_at_the_cap_takes_one_more_round() {
    let dir = base();
    let repo = dir.path();
    create_change(repo, "b");
    rounds(repo, "a", 3);
    rounds(repo, "b", 5);
    approve_policy(repo, CAP);
    for (change, next) in [("a", 4), ("b", 6)] {
        written(&round(repo, change, next));
        warned_past_the_cap(repo, change, next + 1);
    }
    let subjects: Vec<String> = cap_violations(repo)
        .iter()
        .map(|v| v["subject"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(subjects, vec!["a#plan.5", "b#plan.7"]);
}
