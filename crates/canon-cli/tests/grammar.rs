//! The 0.22 grammar through the real binary: the 0.21 deprecated forms are
//! gone (clap usage errors), `schema` carries no deprecation, `subject status
//! <id> --to <state>` is the only transition form, and a declared role
//! (`CANON_ROLE` / `--as`) narrows `schema` and defaults `--role` on
//! `evidence add`.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

fn canon_with(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", "canon")
        .env_remove("CANON_ROLE")
        .current_dir(repo);
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("spawn canon")
}

fn canon(repo: &Path, args: &[&str]) -> Output {
    canon_with(repo, args, &[])
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?} failed:\n{}{}",
        stdout(&out),
        stderr(&out)
    );
    out
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}):\n{}\nstderr:\n{}",
            stdout(out),
            stderr(out)
        )
    })
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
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

/// A git repo that `canon init` has set up, with one scenario.
fn repo_with_scenario() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    ok(
        dir.path(),
        &["init", "--repo", ".", "--no-policy", "--no-harness"],
    );
    ok(
        dir.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "seed"]);
    dir
}

const MANIFEST: &str = r#"{"manifestVersion":1,"capabilityVersion":1,"selectedDocs":["doc.md"],"examples":[],"toolSchemas":[],"injectedGuidance":[]}"#;

/// A committed repo holding a document and the manifest that selects it.
fn repo_with_manifest() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    std::fs::write(dir.path().join("doc.md"), "a document\n").unwrap();
    std::fs::write(dir.path().join("manifest.json"), MANIFEST).unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "seed"]);
    dir
}

// ── D7: the 0.21 deprecations are gone; the new forms are the only forms ──

#[test]
fn the_removed_command_names_are_clap_usage_errors() {
    let dir = repo_with_manifest();
    for args in [
        &["context-pack", "create", "--manifest", "manifest.json"][..],
        &[
            "prompt",
            "register",
            "--name",
            "r",
            "--version",
            "v1",
            "--manifest",
            "manifest.json",
        ],
        &["divergence", "stage", "--project", "root"],
        &["demo", "attest"],
    ] {
        let mut argv = args.to_vec();
        argv.push("--json");
        let out = canon(dir.path(), &argv);
        assert_eq!(
            out.status.code(),
            Some(2),
            "canon {args:?}: {}{}",
            stdout(&out),
            stderr(&out)
        );
        let error = &json_of(&out)["error"];
        assert_eq!(
            error["code"],
            "OPERATION_NOT_FOUND",
            "canon {args:?}: {}",
            stdout(&out)
        );
        assert!(
            error.get("field").is_none(),
            "canon {args:?}: a word no operation has is no argument: {}",
            stdout(&out)
        );
        assert!(
            error["expected"]
                .as_array()
                .is_some_and(|valid| !valid.is_empty()
                    && !valid.iter().any(|word| word.as_str() == Some(args[0]))),
            "canon {args:?}: `expected` lists the valid words: {}",
            stdout(&out)
        );
    }
}

#[test]
fn the_new_forms_run_without_any_deprecation_marker() {
    let dir = repo_with_manifest();
    let pack = ok(
        dir.path(),
        &[
            "context-packs",
            "create",
            "--manifest",
            "manifest.json",
            "--json",
        ],
    );
    assert!(
        json_of(&pack)["data"]["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("sha256:")),
        "{}",
        stdout(&pack)
    );
    assert!(
        json_of(&pack)["meta"].get("deprecated").is_none(),
        "{}",
        stdout(&pack)
    );
    ok(
        dir.path(),
        &[
            "prompts",
            "create",
            "--id",
            "reviewer@v2",
            "--manifest",
            "manifest.json",
            "--json",
        ],
    );

    let scenario = repo_with_scenario();
    ok(
        scenario.path(),
        &[
            "divergences",
            "add",
            "game.run.01",
            "--project",
            "root",
            "--round",
            "2",
            "--actor",
            "r",
            "--role",
            "reviewer",
            "--json",
        ],
    );

    let tmp = tempfile::tempdir().unwrap();
    let demo = tmp.path().join("demo");
    ok(tmp.path(), &["demo-init", "--repo", demo.to_str().unwrap()]);
    ok(
        tmp.path(),
        &["demo-review", "--repo", demo.to_str().unwrap(), "--json"],
    );
}

fn listed(out: &Output) -> Vec<Value> {
    json_of(out)["data"]["operations"]
        .as_array()
        .expect("an operation listing")
        .clone()
}

/// The operation ids of a listing, as the commands a person types (`evidence add`, `init-check`).
fn names(commands: &[Value]) -> Vec<String> {
    commands.iter().map(harness::path_of).collect()
}

fn has(names: &[String], word: &str) -> bool {
    names.iter().any(|name| name == word)
}

/// The `x-canon.roles` of the operation `path` in the checked-in spec: `all`, or the roles that use it.
fn roles_of(path: &str) -> Value {
    harness::leaf(path)["x-canon"]["roles"].clone()
}

#[test]
fn schema_lists_neither_removed_commands_nor_deprecation_fields() {
    let dir = tempfile::tempdir().unwrap();
    let all = listed(&canon(dir.path(), &["schema", "--json"]));
    for old in [
        "context-pack.create",
        "prompt.register",
        "divergence.stage",
        "demo.attest",
    ] {
        assert!(
            !names(&all).contains(&old.replace('.', " ")),
            "the listing still lists removed `{old}`"
        );
        let out = canon(dir.path(), &["schema", old, "--json"]);
        assert_eq!(out.status.code(), Some(2), "schema {old}: {}", stderr(&out));
    }
    for new in [
        "context-packs create",
        "prompts create",
        "divergences add",
        "demo-review",
    ] {
        assert!(has(&names(&all), new), "the listing lacks `{new}`");
    }
    assert!(all.iter().all(|c| c.get("deprecated").is_none()));
    let one = json_of(&canon(dir.path(), &["schema", "demo-review", "--json"]));
    assert!(one["data"].get("deprecated").is_none(), "{one}");
}

#[test]
fn subject_move_is_a_write_and_subject_show_is_a_read() {
    let dir = tempfile::tempdir().unwrap();
    let show = json_of(&canon(dir.path(), &["schema", "subjects.get", "--json"]));
    assert_eq!(show["data"]["effect"], "read");
    let schema = json_of(&canon(dir.path(), &["schema", "subjects.move", "--json"]));
    assert_eq!(schema["data"]["effect"], "write");
    let arguments: Vec<(String, bool)> = harness::arguments(&schema["data"])
        .iter()
        .map(|a| {
            (
                a["name"].as_str().unwrap().to_string(),
                a["cli"]["position"].is_number(),
            )
        })
        .collect();
    assert!(
        arguments.contains(&("to".to_string(), false)),
        "{arguments:?}"
    );
    let operands: Vec<&str> = arguments
        .iter()
        .filter(|(_, operand)| *operand)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(operands, ["id"], "the positional state is not advertised");
}

// ── D1: subject show / move ──

fn subject_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &["init", "--repo", ".", "--no-policy", "--no-harness"],
    );
    ok(
        dir.path(),
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    dir
}

#[test]
fn subject_move_to_transitions_and_subject_show_shows() {
    let dir = subject_repo();
    let shown = ok(dir.path(), &["subjects", "get", "demo", "--json"]);
    assert_eq!(
        json_of(&shown)["data"]["status"],
        "proposed",
        "{}",
        stdout(&shown)
    );

    ok(dir.path(), &["subjects", "move", "demo", "--to", "specced"]);

    let shown = ok(dir.path(), &["subjects", "get", "demo", "--json"]);
    assert_eq!(
        json_of(&shown)["data"]["status"],
        "specced",
        "{}",
        stdout(&shown)
    );

    let reason_without_to = canon(dir.path(), &["subjects", "move", "demo", "--reason", "why"]);
    assert_eq!(
        reason_without_to.status.code(),
        Some(2),
        "{}",
        stderr(&reason_without_to)
    );
}

#[test]
fn the_two_positional_subject_move_form_is_a_usage_error_and_changes_nothing() {
    let dir = subject_repo();
    let old = canon(
        dir.path(),
        &["subjects", "move", "demo", "specced", "--json"],
    );
    assert_eq!(old.status.code(), Some(2), "{}", stderr(&old));
    assert_eq!(
        json_of(&old)["error"]["code"],
        "INPUT_INVALID",
        "{}",
        stdout(&old)
    );
    let shown = ok(dir.path(), &["subjects", "get", "demo", "--json"]);
    assert_eq!(
        json_of(&shown)["data"]["status"],
        "proposed",
        "the refused form must not transition the subject: {}",
        stdout(&shown)
    );
}

// ── D3: roles ──

/// What the root of the tree says about the two forms of `x-canon.roles`.
const ROLES_FORM: &str = "x-canon.roles of a command is the string all (every role) or an array of role names; an empty array is humans only";

/// Whether the steps of `role` use a command whose `x-canon.roles` is `roles`: `all` or a list that names the role.
fn holds_role(roles: &Value, role: &str) -> bool {
    match roles {
        Value::String(all) => all == "all",
        Value::Array(roles) => roles.iter().any(|name| name == role),
        other => panic!("`roles` is all or an array of role names, not {other}"),
    }
}

fn schema_listing(env: &[(&str, &str)], args: &[&str]) -> (Output, Vec<Value>) {
    let dir = tempfile::tempdir().unwrap();
    let mut full = vec!["schema", "--json"];
    full.extend_from_slice(args);
    let out = canon_with(dir.path(), &full, env);
    let commands = if out.status.success() {
        listed(&out)
    } else {
        Vec::new()
    };
    (out, commands)
}

#[test]
fn as_reviewer_lists_the_reviewers_commands_only_and_canon_role_never_filters() {
    let (out, commands) = schema_listing(&[], &["--as", "reviewer"]);
    assert_eq!(json_of(&out)["data"]["kind"], "tree");
    assert_eq!(
        json_of(&out)["data"]["x-canon"],
        json!({ "as": "reviewer", "rolesForm": ROLES_FORM }),
        "a filtered tree says whose commands it lists and the two forms of roles"
    );
    let listed = names(&commands);
    assert!(
        has(&listed, "reviews scenario")
            && has(&listed, "findings create")
            && has(&listed, "briefs check"),
        "{listed:?}"
    );
    assert!(
        !has(&listed, "evidence add")
            && !has(&listed, "scenarios create")
            && !has(&listed, "gate promote"),
        "{listed:?}"
    );
    assert!(
        listed.iter().all(
            |path| ["schema", "skills get", "skills list"].contains(&path.as_str())
                || holds_role(&roles_of(path), "reviewer")
        ),
        "every listed operation is available to reviewers"
    );

    let (_, everyone) = schema_listing(&[], &[]);
    assert!(
        everyone.len() > commands.len(),
        "no declared role lists every command"
    );
    let (_, via_env) = schema_listing(&[("CANON_ROLE", "reviewer")], &[]);
    assert_eq!(
        names(&via_env),
        names(&everyone),
        "CANON_ROLE never filters schema"
    );
    assert_eq!(
        json_of(&canon_with(
            tempfile::tempdir().unwrap().path(),
            &["schema", "--json"],
            &[("CANON_ROLE", "reviewer")]
        ))["data"]["x-canon"],
        json!({ "rolesForm": ROLES_FORM }),
        "an unfiltered tree names no role"
    );
}

#[test]
fn the_as_flag_filters_schema_regardless_of_canon_role() {
    let (out, commands) = schema_listing(&[("CANON_ROLE", "reviewer")], &["--as", "implementer"]);
    assert_eq!(
        json_of(&out)["data"]["x-canon"],
        json!({ "as": "implementer", "rolesForm": ROLES_FORM })
    );
    assert!(has(&names(&commands), "evidence add") && !has(&names(&commands), "reviews scenario"));
}

#[test]
fn every_command_declares_its_roles_and_humans_only_commands_declare_none() {
    let (_, all) = schema_listing(&[], &[]);
    assert_eq!(roles_of("evidence add"), json!(["implementer"]));
    assert_eq!(roles_of("reviews scenario"), json!(["reviewer"]));
    assert_eq!(
        roles_of("briefs approve"),
        json!(["planner", "orchestrator"]),
        "0.46: a human's act that a delegation also gives the planner and the orchestrator"
    );
    assert_eq!(roles_of("policy approve"), json!([]));
    assert_eq!(
        roles_of("status"),
        json!("all"),
        "a command all four roles use says all"
    );
    for path in names(&all) {
        let declared = roles_of(&path);
        if ["schema", "skills get", "skills list"].contains(&path.as_str()) {
            assert!(declared.is_null(), "{path} belongs to ATIP");
        } else {
            assert!(
                declared == "all" || declared.is_array(),
                "{path}: {declared}"
            );
        }
    }
}

#[test]
fn an_unknown_canon_role_is_refused_with_unknown_role() {
    let dir = tempfile::tempdir().unwrap();
    let out = canon_with(
        dir.path(),
        &["status", "--json"],
        &[("CANON_ROLE", "janitor")],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    assert_eq!(json_of(&out)["error"]["code"], "ROLE_INVALID");
    assert!(
        !stdout(&out).contains("janitor"),
        "the variable's value is not repeated: {}",
        stdout(&out)
    );
    assert!(
        stderr(&out).is_empty(),
        "--json writes nothing to stderr: {}",
        stderr(&out)
    );

    let schema = canon_with(
        dir.path(),
        &["schema", "--json"],
        &[("CANON_ROLE", "janitor")],
    );
    assert!(
        schema.status.success(),
        "schema never consults CANON_ROLE: {}",
        stderr(&schema)
    );

    let context = canon_with(
        dir.path(),
        &["context", "--json"],
        &[("CANON_ROLE", "janitor")],
    );
    assert!(
        context.status.success(),
        "context never consults CANON_ROLE: {}{}",
        stdout(&context),
        stderr(&context)
    );
    assert_eq!(json_of(&context)["ok"], true);
    assert!(
        stderr(&context).is_empty(),
        "--json writes nothing to stderr: {}",
        stderr(&context)
    );
    assert!(
        !json_of(&context)["meta"]["warnings"]
            .as_array()
            .expect("warnings")
            .is_empty(),
        "the bad variable is a warning"
    );

    let human = canon_with(dir.path(), &["status"], &[("CANON_ROLE", "janitor")]);
    assert_eq!(human.status.code(), Some(2));
    assert!(
        stderr(&human).contains("ROLE_INVALID"),
        "{}",
        stderr(&human)
    );

    let overridden = canon_with(
        dir.path(),
        &["schema", "--as", "planner", "--json"],
        &[("CANON_ROLE", "janitor")],
    );
    assert!(
        overridden.status.success(),
        "the flag wins, so the bad variable is never consulted: {}",
        stderr(&overridden)
    );

    let seeded = repo_with_scenario();
    let wins = canon_with(
        seeded.path(),
        &["status", "--as", "planner", "--json"],
        &[("CANON_ROLE", "janitor")],
    );
    assert!(
        wins.status.success(),
        "--as wins over a bad CANON_ROLE on a command that does consult it: {}{}",
        stdout(&wins),
        stderr(&wins)
    );
    assert_eq!(json_of(&wins)["ok"], true);

    let bad_flag = canon(dir.path(), &["schema", "--as", "janitor"]);
    assert_eq!(
        bad_flag.status.code(),
        Some(2),
        "an unknown --as is a usage error"
    );
}

fn evidence_without_role(repo: &Path, env: &[(&str, &str)]) -> Output {
    canon_with(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--actor",
            "impl",
            "--json",
        ],
        env,
    )
}

#[test]
fn record_role_defaults_to_the_declared_implementer_or_reviewer() {
    let dir = repo_with_scenario();
    let repo = dir.path();

    let undeclared = evidence_without_role(repo, &[]);
    assert_eq!(undeclared.status.code(), Some(2), "{}", stderr(&undeclared));
    assert_eq!(json_of(&undeclared)["error"]["code"], "INPUT_INVALID");
    assert!(
        json_of(&undeclared)["error"].to_string().contains("--role"),
        "{}",
        stdout(&undeclared)
    );

    let implementer = evidence_without_role(repo, &[("CANON_ROLE", "implementer")]);
    assert!(
        implementer.status.success(),
        "{}{}",
        stdout(&implementer),
        stderr(&implementer)
    );
    let records = records::records_below(&repo.join(".canon/ledger/kind=evidence"));
    assert_eq!(records.len(), 1, "the record was committed");
    let text = records[0].to_string();
    assert!(
        text.contains("\"implementer\""),
        "the record carries the declared role: {text}"
    );

    let flag_wins = canon(
        repo,
        &[
            "--as",
            "reviewer",
            "evidence",
            "add",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test 2",
            "--actor",
            "rev",
            "--role",
            "implementer",
        ],
    );
    assert!(
        flag_wins.status.success(),
        "{}{}",
        stdout(&flag_wins),
        stderr(&flag_wins)
    );
}
