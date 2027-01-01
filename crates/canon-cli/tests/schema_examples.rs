//! `canon schema <command>` carries one `example` per leaf command (0.21 D5),
//! and every example runs: in a scratch repo with one subject, change,
//! scenario and finding, it exits 0 or refuses with a code its command
//! documents. The examples that cannot exit 0 there are named below with the
//! state they need, so an example that rots (or starts to work) fails here.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

/// Examples that do not run to success in the scratch repo, and the state they
/// need. Each must refuse with a code the command documents; one that exits 0
/// must leave this list.
const NEEDS_STATE: &[(&str, &str)] = &[
    ("adapter-authorize", "a provider's adapter response file"),
    ("adapter-validate", "a provider's adapter response file"),
    (
        "briefs.approve",
        "a brief with no blockers (the scaffolded one is a template to fill in)",
    ),
    (
        "briefs.check",
        "a finished brief: the scaffolded one has blocker findings, which exit 2 by contract",
    ),
    (
        "changes.reopen",
        "a deferred change: the scratch repo's add-login was never closed, so the reopen is refused (CHANGE_CONFLICT, NOT_DEFERRED)",
    ),
    ("context-packs.create", "a context manifest file"),
    (
        "context-packs.get",
        "a context pack made by `context-pack add`",
    ),
    (
        "context-packs.verify",
        "a context pack made by `context-pack add`",
    ),
    (
        "divergences.accept",
        "a scenario whose latest evidence is divergent, attested by another actor and session",
    ),
    ("docs.check", "a design document file at docs/01-design.md"),
    (
        "runs.end",
        "a run opened by `dispatch begin`, whose run id this one closes",
    ),
    (
        "texts.put",
        "the sha256 `texts get` answers for the text as it is now: the example's `none` is for a text that does not exist (TEXT_CONFLICT)",
    ),
    ("tasks.done", "a plan corpus with the task row"),
    (
        "strategies.approval-payload",
        "a strategy and its evaluation file",
    ),
    ("strategies.promote", "a strategy in the strategy store"),
    (
        "strategies.rollback",
        "a strategy, and a human's signed approval",
    ),
    ("plugins.sync", "an installed plugin"),
    ("prompts.create", "a prompt bundle manifest file"),
    ("prompts.get", "a registered prompt bundle"),
    (
        "report.check",
        "a written report: `canon report build` creates .canon/REPORT.md, and a missing one is stale",
    ),
    (
        "reviews.brief",
        "the digest `canon brief show <change> --body` prints for the brief as it is now: the example's is a stale one (RELAY_DIGEST_STALE)",
    ),
    (
        "reviews.change",
        "a chore change: the scratch repo's add-login is a feature, and a feature is reviewed per scenario",
    ),
    (
        "workflows.retire",
        "a newer locked version of the workflow: the scratch repo has delivery@1.0.0 alone (WORKFLOW_NOT_FOUND)",
    ),
    (
        "workflows.close",
        "a change whose governing subjects are `shipped` or `adopted`: the scratch repo's demo subject is proposed (WORKFLOW_CLOSE_CONFLICT)",
    ),
    (
        "scenarios.supersede",
        "an existing active replacement scenario: the scratch repo leaves `auth.login.02` free for `scenarios create`, so superseding with `--by auth.login.02` is refused (SCENARIO_NOT_FOUND)",
    ),
    (
        "scenarios.amend",
        "a retired or superseded scenario: the scratch repo keeps `auth.login.01` active (SCENARIO_NOT_FOUND)",
    ),
    (
        "directives.migrate-links",
        "a JSON file of directive-to-work links at links.json",
    ),
    (
        "items.replace",
        "an item: the scratch repo names no source of items",
    ),
    (
        "items.defer",
        "an item: the scratch repo names no source of items",
    ),
    (
        "items.mark",
        "an item: the scratch repo names no source of items",
    ),
    (
        "milestones.get",
        "a milestone: the scratch repo has no roadmap",
    ),
    (
        "milestones.reschedule",
        "a milestone: the scratch repo has no roadmap",
    ),
    (
        "milestones.health",
        "a milestone: the scratch repo has no roadmap",
    ),
    (
        "works.open",
        "an item: the scratch repo names no source of items",
    ),
    ("works.close", "a work this session holds"),
    ("works.describe", "a work that came from another tool"),
    ("works-import", "a file of works"),
    ("works.searched", "a work with the id of the example"),
    ("works.align", "a work with the id of the example"),
    ("works.get", "a work with the id of the example"),
    ("works.check-dispatch", "a work with the id of the example"),
    ("works.claim", "a work with the id of the example"),
    ("works.take-over", "a work with the id of the example"),
    ("works.save", "a work with the id of the example"),
    ("works.release", "a work with the id of the example"),
    ("works.hand", "a work with the id of the example"),
    ("works.ask", "a work with the id of the example"),
    ("works.wait", "a work with the id of the example"),
    ("works.block", "a work with the id of the example"),
    ("works.settle", "a work with the id of the example"),
    ("works.verify", "a closed work with the id of the example"),
    ("works.look", "a work with the id of the example"),
    ("works.withdraw", "a work with the id of the example"),
];

/// Examples that are not run at all.
const SKIPPED: &[(&str, &str)] = &[(
    "dashboard",
    "binds a port and serves until the process is stopped",
)];

fn canon(dir: &Path, home: &Path, args: &[String]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "schema-examples")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env(
            "CANON_SKILLS_SOURCE",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../canon/skills"),
        );
    harness::output_with_example_stdin(&mut command, args)
}

fn ok(dir: &Path, home: &Path, args: &[&str]) {
    let out = canon(
        dir,
        home,
        &args
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>(),
    );
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo with the story every example tells: subject `demo`, change
/// `add-login`, scenario `auth.login.01` of spec root `root`, finding 1, and
/// the locked workflow `delivery@1.0.0` and scale file with `build` done (0.58).
fn fixture(home: &Path) -> TempDir {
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
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    ok(repo, home, &["init", "--no-harness"]);
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    harness::put(
        repo,
        "canon.yaml",
        &format!("{}{config}", harness::WORKFLOWS_YAML),
    );
    harness::put(
        repo,
        "workflows/delivery/1.0.0.yaml",
        harness::DELIVERY_WORKFLOW,
    );
    harness::put(repo, "workflows-scale/1.0.0.yaml", harness::STORY_SCALE);
    ok(repo, home, &["workflows", "lock"]);
    ok(
        repo,
        home,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        home,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    ok(
        repo,
        home,
        &[
            "features",
            "create",
            "--id",
            "auth.login",
            "--title",
            "Login",
        ],
    );
    ok(
        repo,
        home,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.01",
            "--title",
            "Sign in",
            "--feature",
            ".canon/specs/kind=feature/area=auth/login.feature",
        ],
    );
    ok(repo, home, &["inventory", "sync"]);
    ok(
        repo,
        home,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "bob",
            "--summary",
            "Naming nit",
        ],
    );
    ok(
        repo,
        home,
        &[
            "workflows",
            "done",
            "add-login",
            "--workflow",
            "delivery@1.0.0",
            "--step",
            "build",
            "--evidence",
            "cargo test",
            "--actor",
            "impl",
            "--session",
            "s1",
        ],
    );
    dir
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

fn schema(dir: &Path, home: &Path, args: &[&str]) -> Value {
    let mut argv: Vec<String> = vec!["schema".into()];
    argv.extend(args.iter().map(std::string::ToString::to_string));
    argv.push("--json".into());
    let out = canon(dir, home, &argv);
    serde_json::from_slice::<Value>(&out.stdout).unwrap_or_else(|e| panic!("{argv:?}: {e}"))["data"]
        .clone()
}

#[test]
fn every_leaf_has_an_example_and_it_runs_in_a_scratch_repo() {
    let home = TempDir::new().unwrap();
    let base = fixture(home.path());
    let listing = schema(base.path(), home.path(), &[]);
    let leaves: Vec<String> = listing["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["operation"].as_str().unwrap().to_string())
        .collect();
    assert!(leaves.len() > 60, "{leaves:?}");
    for (name, _) in NEEDS_STATE.iter().chain(SKIPPED) {
        assert!(
            leaves.iter().any(|l| l == name),
            "`{name}` is not an operation"
        );
    }

    let catalog = &canon_cli::spec::projection().catalog;
    let mut problems = Vec::new();
    for leaf in &leaves {
        let detail = schema(base.path(), home.path(), &[leaf.as_str()]);
        let Some(arguments) = detail["examples"][0].as_object() else {
            problems.push(format!("{leaf}: `canon schema {leaf}` has no example"));
            continue;
        };
        let example = atip::Step::new(leaf.as_str(), arguments.clone())
            .to_argv()
            .join(" ");
        if SKIPPED.iter().any(|(name, _)| name == leaf) {
            continue;
        }

        // Each example runs on its own copy, so none depends on another's writes.
        let scratch = TempDir::new().unwrap();
        let mut cwd = scratch.path().join("repo");
        copy_dir(base.path(), &cwd);
        if leaf.as_str() == "init" {
            cwd = scratch.path().join("fresh");
            std::fs::create_dir_all(&cwd).unwrap();
        }
        harness::prepare_report_example(&cwd, home.path(), leaf);
        let argv = atip::Step::new(leaf.as_str(), arguments.clone()).to_argv();
        let out = canon(&cwd, home.path(), &argv);
        let code = out.status.code();
        // D3: every leaf's `--json` stdout is one envelope naming the leaf, and stderr stays empty.
        match serde_json::from_slice::<Value>(&out.stdout) {
            Ok(document) => {
                if !document["ok"].is_boolean() {
                    problems.push(format!(
                        "{leaf}: the document has no boolean `ok`: {document}"
                    ));
                }
                if document["meta"]["operation"].as_str() != Some(leaf.as_str()) {
                    problems.push(format!(
                        "{leaf}: meta.operation is {}",
                        document["meta"]["operation"]
                    ));
                }
                if document["ok"].as_bool() == Some(true) && code != Some(0)
                    || document["ok"].as_bool() == Some(false) && code == Some(0)
                {
                    problems.push(format!("{leaf}: ok={} but exit {code:?}", document["ok"]));
                }
            }
            Err(e) => problems.push(format!(
                "{leaf}: stdout is not one JSON document ({e}): {}",
                String::from_utf8_lossy(&out.stdout)
            )),
        }
        if !out.stderr.is_empty() {
            problems.push(format!(
                "{leaf}: stderr is not empty in JSON mode: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let needs = NEEDS_STATE.iter().find(|(name, _)| name == leaf);
        match (code, needs) {
            (Some(0), None) => {}
            (Some(0), Some((_, state))) => problems.push(format!(
                "{leaf}: now exits 0; drop it from NEEDS_STATE ({state})"
            )),
            (Some(code), Some(_)) => {
                let body: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
                let error = body["error"]["code"].as_str().unwrap_or_default();
                // The operation's declared codes: the document leaves out the codes every operation has.
                let declared = catalog
                    .operation(leaf)
                    .expect("the catalog has the operation");
                let codes: Vec<&str> = declared["errors"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap())
                    .collect();
                let exit_of_error = canon_cli::cli_error::all_codes()
                    .iter()
                    .find(|info| info.code == error)
                    .map(|info| i64::from(exit_of(info)));
                if error == "INPUT_INVALID"
                    || !codes.contains(&error)
                    || exit_of_error != Some(i64::from(code))
                {
                    problems.push(format!("{leaf}: exit {code} with `{error}` is not a documented refusal (codes {codes:?}): {example}"));
                }
            }
            (code, _) => problems.push(format!(
                "{leaf}: `{example}` exited {code:?}: {}",
                String::from_utf8_lossy(&out.stdout)
            )),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The exit of a registry row: 2 when the code is a refusal, 1 when the command ran and stopped.
fn exit_of(info: &canon_cli::cli_error::CodeInfo) -> u8 {
    if info.refused {
        atip::EXIT_REFUSED
    } else {
        atip::EXIT_FAILED
    }
}
