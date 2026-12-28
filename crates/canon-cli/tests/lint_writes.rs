//! What the level of a lint rule does to the writes it judges, and when a review round counts against a cap that was turned
//! on later, through the built `canon` binary. A ship and a reopen are judged by the gate and are tested with it.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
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
/// brief and an open task, and three locked workflows.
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
        &format!("Feature: Cart\n{BY}\n{BY}  @subject:s @case:happy\n  @shop.cart.01\n  Scenario: Kept\n    Given a cart\n\n{BY}  @subject:s @case:failure\n  @shop.cart.02\n  Scenario: Lost\n    Given a cart\n"),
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

/// Records plan review round `round` of `change`.
fn round(repo: &Path, change: &str, round: u32) -> Output {
    let shown = ok(repo, &["briefs", "get", change, "--body"]);
    let digest = format!("{change}={}", shown["data"]["digest"].as_str().unwrap());
    canon(
        repo,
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
        ],
    )
}

fn rounds(repo: &Path, change: &str, upto: u32) {
    for n in 1..=upto {
        written(&round(repo, change, n));
    }
}

fn finding(repo: &Path, round: u32) -> Output {
    canon(
        repo,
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
        ],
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

/// A write a lint rule may refuse, in a repository where only what that rule asks for is missing.
struct Write {
    rule: &'static str,
    options: &'static str,
    /// The code of the refusal, and of the warning.
    code: &'static str,
    /// Run under the approved policy, before the write.
    before: fn(&Path),
    write: fn(&Path) -> Output,
}

const WRITES: [Write; 11] = [
    Write {
        rule: "brief-unapproved",
        options: "",
        code: "BRIEF_APPROVAL_REQUIRED",
        before: |_| {},
        write: |repo| {
            canon(
                repo,
                &[
                    &["evidence", "add", "--scenario", "shop.cart.01", "--promote"][..],
                    &EVIDENCE,
                ]
                .concat(),
            )
        },
    },
    Write {
        rule: "brief-unapproved",
        options: "",
        code: "BRIEF_APPROVAL_REQUIRED",
        before: |_| {},
        write: |repo| {
            canon(
                repo,
                &[
                    &[
                        "evidence",
                        "add-all",
                        "--report",
                        "junit:report.xml",
                        "--promote",
                    ][..],
                    &EVIDENCE,
                ]
                .concat(),
            )
        },
    },
    Write {
        rule: "task-evidence",
        options: "",
        code: "TASK_EVIDENCE_REQUIRED",
        before: |_| {},
        write: |repo| canon(repo, &["tasks", "done", "1.1", "--parent", "a"]),
    },
    Write {
        rule: "case-missing",
        options: "",
        code: "SCENARIO_CONFLICT",
        before: |_| {},
        write: |repo| {
            canon(
                repo,
                &[
                    "scenarios",
                    "retire",
                    "shop.cart.02",
                    "--reason",
                    "gone",
                    "--approver",
                    "Ana",
                ],
            )
        },
    },
    // A step before the one it follows.
    Write {
        rule: "workflow-step",
        options: "",
        code: "WORKFLOW_STEP_CONFLICT",
        before: |_| {},
        write: |repo| {
            step(
                repo,
                "done",
                WORKFLOW,
                "build",
                &["--evidence", "cargo test"],
            )
        },
    },
    // A step that may not be skipped.
    Write {
        rule: "workflow-step",
        options: "",
        code: "WORKFLOW_STEP_CONFLICT",
        before: |repo| {
            written(&step(repo, "done", WORKFLOW, "plan", &[]));
        },
        write: |repo| step(repo, "skip", WORKFLOW, "build", &["--rationale", "later"]),
    },
    Write {
        rule: "workflow-step",
        options: "",
        code: "WORKFLOW_EVIDENCE_INVALID",
        before: |repo| {
            written(&step(repo, "done", WORKFLOW, "plan", &[]));
        },
        write: |repo| step(repo, "done", WORKFLOW, "build", &[]),
    },
    Write {
        rule: "workflow-step",
        options: "",
        code: "WORKFLOW_HANDOFF_REQUIRED",
        before: |repo| {
            written(&step(repo, "done", "research@1.0.0", "find", &[]));
        },
        write: |repo| step(repo, "done", "receive@1.0.0", "take", &[]),
    },
    Write {
        rule: "workflow-step",
        options: "",
        code: "WORKFLOW_REQUIRED",
        before: |repo| {
            let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
            let required = config.replace(
                "  root: workflows\n",
                "  root: workflows\n  required: true\n",
            );
            write(repo, "canon.yaml", &required);
        },
        write: |repo| finding(repo, 1),
    },
    Write {
        rule: "workflow-scale",
        options: "",
        code: "WORKFLOW_SCALE_REQUIRED",
        before: |repo| {
            write(repo, "scale/1.0.0.yaml", SCALE);
            let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
            let scaled = config.replace(
                "  root: workflows\n",
                "  root: workflows\n  required: true\n  scale: scale/1.0.0.yaml\n",
            );
            write(repo, "canon.yaml", &scaled);
            ok(repo, &["workflows", "lock"]);
        },
        write: |repo| step(repo, "done", WORKFLOW, "plan", &[]),
    },
    Write {
        rule: "review-rounds",
        options: "max_rounds: 3",
        code: "REVIEW_ROUND_CONFLICT",
        before: |repo| rounds(repo, "a", 3),
        write: |repo| round(repo, "a", 4),
    },
];

/// gate.lint.02: `error` refuses with the code of the rule, `warn` writes and says it, and below nothing is said.
#[test]
fn gate_lint_02_a_write_follows_the_level_of_its_rule() {
    let base = base();
    std::thread::scope(|scope| {
        for case in &WRITES {
            let base = base.path();
            scope.spawn(move || {
                for level in LEVELS {
                    follows(base, case, level);
                }
            });
        }
    });
}

fn follows(base: &Path, case: &Write, level: &str) {
    let what = format!("{} ({}) at {level}", case.rule, case.code);
    let dir = copy_of(base);
    let repo = dir.path();
    approve_policy(
        repo,
        &format!(
            "lint: {{ rules: {{ {}: {{ level: {level}, options: {{ {} }} }} }} }}\n",
            case.rule, case.options
        ),
    );
    (case.before)(repo);
    let before = store(repo);
    let out = (case.write)(repo);
    let after = store(repo);
    if level == "error" {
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
        .filter(|warning| warning["code"] == case.code)
        .count();
    assert_eq!(said, usize::from(level == "warn"), "{what}: {body}");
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

/// A finding is a round too.
#[test]
fn gate_lint_02_a_finding_past_the_cap_follows_the_level() {
    let base = base();
    for (level, written) in [("error", false), ("warn", true)] {
        let dir = copy_of(base.path());
        let repo = dir.path();
        approve_policy(repo, &CAP.replace("error", level));
        assert!(finding(repo, 3).status.success());
        let out = finding(repo, 4);
        assert_eq!(out.status.success(), written, "{level}: {}", text(&out));
        assert!(
            text(&out).contains("REVIEW_ROUND_CONFLICT"),
            "{level}: {}",
            text(&out)
        );
    }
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
    assert_eq!(answers[0].0 .2, "NO_REVIEW", "{answers:?}");
    assert_eq!(answers[0].1 .2, "OPEN_BLOCKER", "{answers:?}");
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

fn refused_past_the_cap(repo: &Path, change: &str, n: u32) {
    let before = store(repo);
    let out = round(repo, change, n);
    assert_eq!(
        refusal(&out),
        (
            Some(2),
            "REVIEW_ROUND_CONFLICT".to_string(),
            "OVER_CAP".to_string()
        ),
        "{change} round {n}: {}",
        text(&out)
    );
    assert!(
        before == store(repo),
        "{change} round {n}: nothing is written"
    );
}

/// An approval is dated to the second: what was recorded before it has to be a second old.
fn approve_later(repo: &Path, policy: &str) {
    std::thread::sleep(std::time::Duration::from_millis(1100));
    approve_policy(repo, policy);
}

/// policy.lint.01: the rounds recorded before the cap are left alone, and a change begun after it is held to it.
#[test]
fn policy_lint_01_a_cap_turned_on_holds_only_what_comes_after() {
    let dir = base();
    let repo = dir.path();
    rounds(repo, "a", 5);
    approve_later(repo, CAP);
    assert_eq!(cap_violations(repo), Vec::<Value>::new());
    create_change(repo, "b");
    rounds(repo, "b", 3);
    refused_past_the_cap(repo, "b", 4);
}

/// policy.lint.05: a policy nobody approved judges the write of now and no earlier record.
#[test]
fn policy_lint_05_an_unapproved_cap_refuses_new_rounds_and_judges_no_earlier_one() {
    let dir = base();
    let repo = dir.path();
    rounds(repo, "a", 5);
    create_change(repo, "b");
    write(repo, POLICY_FILE, CAP);
    rounds(repo, "b", 3);
    refused_past_the_cap(repo, "b", 4);
    assert_eq!(cap_violations(repo), Vec::<Value>::new());
}

/// policy.lint.07: a stage that had reached the cap ends one round later.
#[test]
fn policy_lint_07_a_stage_already_at_the_cap_takes_one_more_round() {
    let dir = base();
    let repo = dir.path();
    create_change(repo, "b");
    rounds(repo, "a", 3);
    rounds(repo, "b", 5);
    approve_later(repo, CAP);
    for (change, next) in [("a", 4), ("b", 6)] {
        written(&round(repo, change, next));
        refused_past_the_cap(repo, change, next + 1);
    }
}
