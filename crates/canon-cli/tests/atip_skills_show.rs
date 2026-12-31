//! `canon skills list` and `canon skills get <ID>` (canon 0.49): `skills list` names every guide with its description, `skills get` answers one guide
//! in the contract's guide shape, an unknown id refuses with the guide ids, the first line of every `--help` points at `schema` and `skills` too. Tests
//! are named by scenario id (`atip.skillsshow.NN`).

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
mod rule_support;

use std::collections::BTreeSet;
use std::path::Path;

use rule_support::run_empty_with;
use serde_json::{Value, json};

fn canon_in(dir: &Path, args: &[&str]) -> std::process::Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", dir)
        .output()
        .expect("spawn canon")
}

fn json_of(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "not JSON ({e}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn guide_names() -> Vec<String> {
    canon_cli::guide::names()
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// Every file of a directory tree with its bytes, to compare a directory before and after a call.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("read a directory")
            .flatten()
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, files);
            } else {
                files.push((
                    path.strip_prefix(root)
                        .expect("inside")
                        .display()
                        .to_string(),
                    std::fs::read(&path).unwrap_or_default(),
                ));
            }
        }
    }
    walk(dir, dir, &mut files);
    files
}

// ----------------------------------------------------------------------------------------------------------------- F1

fn data_of(args: &[&str]) -> Value {
    let empty = tempfile::tempdir().expect("an empty directory");
    let document = json_of(&canon_in(empty.path(), args));
    assert_eq!(document["ok"], true, "{args:?}: {document}");
    document
}

/// atip.skillsshow.01: `canon skills list --json` names every guide with its description, in an empty directory, and `skills get` without an id
/// is refused.
#[test]
fn atip_skillsshow_01_the_list_names_every_guide_and_a_get_without_an_id_is_refused() {
    let empty = tempfile::tempdir().expect("an empty directory");
    let output = canon_in(empty.path(), &["skills", "list", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let document = json_of(&output);
    let items = document["data"]["items"].as_array().expect("items");
    let ids: Vec<String> = items
        .iter()
        .map(|item| item["id"].as_str().expect("an id").to_string())
        .collect();
    assert_eq!(ids, guide_names());
    assert!(!ids.is_empty());
    for item in items {
        let id = item["id"].as_str().expect("an id");
        assert_eq!(
            item["description"].as_str(),
            canon_cli::guide::description(id).as_deref(),
            "{id}"
        );
    }
    // The default guide's own text names every guide.
    let canon = data_of(&["skills", "get", "canon", "--json"]);
    let text = canon["data"]["text"].as_str().expect("text");
    let unnamed: Vec<&String> = ids
        .iter()
        .filter(|name| !text.contains(name.as_str()))
        .collect();
    assert!(
        unnamed.is_empty(),
        "the default guide does not name {unnamed:?}"
    );
    let bare = run_empty_with(&["skills".to_string(), "get".to_string()], &[]);
    assert_eq!(
        (
            bare.exit,
            bare.code.as_deref(),
            bare.reason.as_deref(),
            bare.field.as_deref()
        ),
        (
            2,
            Some("INPUT_INVALID"),
            Some("MISSING_ARGUMENT"),
            Some("/id")
        ),
        "{bare:?}"
    );
}

/// atip.skillsshow.02: the text of `skills get <ID>` is the guide's Markdown byte for byte, and no call writes anything, in an empty directory or in one
/// that holds files.
#[test]
fn atip_skillsshow_02_a_get_prints_the_guides_bytes_and_no_call_writes() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::create_dir_all(dir.path().join(".canon")).expect("state");
    std::fs::write(dir.path().join("canon.yaml"), "project: x\n").expect("a file");
    let before = snapshot(dir.path());
    let named = canon_in(dir.path(), &["skills", "get", "canon"]);
    assert_eq!(named.status.code(), Some(0));
    assert_eq!(
        named.stdout,
        canon_cli::guide::guide("canon")
            .expect("the core guide")
            .as_bytes()
    );
    for args in [
        &["skills", "list", "--json"][..],
        &["skills", "list"],
        &["skills", "get"],
        &["skills", "get", "canon", "--full", "--json"],
        &["skills", "get", "role-planner", "--json"],
        &["skills", "get", "nosuch-xyz", "--json"],
    ] {
        canon_in(dir.path(), args);
    }
    assert_eq!(snapshot(dir.path()), before, "no call of `skills` writes");
    // Without a repository at all, and without a role, it answers the same.
    let empty = tempfile::tempdir().expect("an empty directory");
    assert_eq!(
        canon_in(empty.path(), &["skills", "get", "canon"]).stdout,
        named.stdout
    );
    assert!(snapshot(empty.path()).is_empty());
}

// ----------------------------------------------------------------------------------------------------------------- F2

/// atip.skillsshow.03: every guide's `--json` is `{id, description, text, x-canon}` and passes the operation's guide schema, `id` is the one asked for,
/// `x-canon.version` is canon's, and `--full` adds material to the guides that have more.
#[test]
fn atip_skillsshow_03_every_guide_passes_the_operations_guide_schema() {
    let node = harness::leaf("skills get");
    let validator = harness::schema_validator(node, "Guide");
    for name in guide_names() {
        let document = data_of(&["skills", "get", &name, "--json"]);
        let data = &document["data"];
        assert!(validator.is_valid(data), "`{name}`: {data}");
        assert_eq!(data["id"], name.as_str());
        assert_eq!(
            data["description"].as_str(),
            canon_cli::guide::description(&name).as_deref(),
            "{name}"
        );
        assert_eq!(
            data["text"].as_str(),
            canon_cli::guide::guide(&name),
            "{name}"
        );
        assert_eq!(
            data["x-canon"]["version"],
            env!("CARGO_PKG_VERSION"),
            "{name}"
        );
        assert_eq!(
            harness::validate_document(&document),
            Vec::<String>::new(),
            "{name}"
        );
        assert_eq!(document["meta"]["operation"], "skills.get");
    }
    let full = data_of(&["skills", "get", "canon", "--full", "--json"]);
    assert!(
        full["data"]["text"].as_str().expect("text").len()
            > canon_cli::guide::guide("canon").expect("guide").len()
    );
    // `--full` on a guide that is complete already changes nothing.
    let other = data_of(&["skills", "get", "role-planner", "--full", "--json"]);
    assert_eq!(
        other["data"]["text"].as_str(),
        canon_cli::guide::guide("role-planner")
    );
}

/// atip.skillsshow.04: the old members are gone, the operation's guide schema refuses a changed document, and the operation refers to the schema by
/// its `$id`.
#[test]
fn atip_skillsshow_04_the_old_members_are_gone_and_the_schema_is_held() {
    let document = data_of(&["skills", "get", "canon", "--json"]);
    let data = document["data"].as_object().expect("data");
    assert!(
        !data.contains_key("markdown")
            && !data.contains_key("version")
            && !data.contains_key("name")
            && !data.contains_key("guides"),
        "{:?}",
        data.keys().collect::<Vec<_>>()
    );
    let keys: BTreeSet<&str> = data.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        BTreeSet::from(["id", "description", "text", "x-canon"])
    );
    // A document of the old shape, and a changed one, break the schema.
    let node = harness::leaf("skills get");
    let validator = harness::schema_validator(node, "Guide");
    assert!(
        !validator
            .is_valid(&json!({ "name": "canon", "version": "0.34.0", "markdown": "# canon" }))
    );
    let mut no_id = document["data"].clone();
    no_id.as_object_mut().expect("data").remove("id");
    assert!(!validator.is_valid(&no_id), "an id is required");
    let mut upper = document["data"].clone();
    upper["id"] = json!("Canon");
    assert!(
        !validator.is_valid(&upper),
        "an id is lower-case and hyphens"
    );
    let mut extra = document["data"].clone();
    extra["version"] = json!("0.49.0");
    assert!(!validator.is_valid(&extra), "only `x-` members are open");
    // The operation refers to the schema by the contract's `$id`.
    assert_eq!(
        canon_cli::spec::operation_schemas(harness::spec(), "skills.get").unwrap()["schemas"]["Guide"]
            ["$ref"],
        "https://atip.chorok.dev/2/guide.schema.json"
    );
    assert_eq!(node["outputs"][0]["schemaRef"], "#/schemas/Guide");
    assert_eq!(
        harness::arguments(node)
            .iter()
            .find(|argument| argument["name"] == "id")
            .map(|argument| argument["cli"]["position"].clone()),
        Some(json!(0))
    );
}

// ----------------------------------------------------------------------------------------------------------------- F3

/// atip.skillsshow.05: an unknown id and an id that is not one (an upper-case letter) refuse with exit 2, `SKILL_NOT_FOUND`, field `/id` and `expected` the
/// guide ids, a value with a space or no value is `INVALID_VALUE`; and an id that exists is not refused.
#[test]
fn atip_skillsshow_05_an_unknown_id_refuses_with_the_guide_ids() {
    for value in ["nosuch-xyz", "Canon", "role_implementer"] {
        let outcome = run_empty_with(
            &["skills".to_string(), "get".to_string(), value.to_string()],
            &[],
        );
        assert_eq!(outcome.exit, 2, "`{value}`: {outcome:?}");
        assert_eq!(
            outcome.code.as_deref(),
            Some("SKILL_NOT_FOUND"),
            "`{value}`"
        );
        assert_eq!(outcome.field.as_deref(), Some("/id"), "`{value}`");
        let document: Value = serde_json::from_str(&outcome.stdout).expect("a failure envelope");
        let expected: Vec<String> = document["error"]["expected"]
            .as_array()
            .expect("expected")
            .iter()
            .map(|name| name.as_str().expect("a name").to_string())
            .collect();
        assert_eq!(expected, guide_names(), "`{value}`");
        assert!(
            document["error"].get("received").is_none(),
            "`{value}`: {document}"
        );
        assert!(outcome.changed.is_empty());
    }
    for value in ["role implementer", ""] {
        let outcome = run_empty_with(
            &["skills".to_string(), "get".to_string(), value.to_string()],
            &[],
        );
        assert_eq!(
            (
                outcome.exit,
                outcome.code.as_deref(),
                outcome.reason.as_deref(),
                outcome.field.as_deref()
            ),
            (2, Some("INPUT_INVALID"), Some("INVALID_VALUE"), Some("/id")),
            "`{value}`: {outcome:?}"
        );
    }
    let known = run_empty_with(
        &[
            "skills".to_string(),
            "get".to_string(),
            "role-reviewer".to_string(),
        ],
        &[],
    );
    assert_eq!(known.exit, 0, "{known:?}");
}

// ----------------------------------------------------------------------------------------------------------------- F4

fn first_line(args: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("a directory");
    String::from_utf8_lossy(&canon_in(dir.path(), args).stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Every command of the tree, the root first, with its words.
fn nodes(command: &clap::Command, words: &str, out: &mut Vec<(String, clap::Command)>) {
    out.push((words.to_string(), command.clone()));
    for child in command
        .get_subcommands()
        .filter(|child| child.get_name() != "help")
    {
        nodes(child, format!("{words} {}", child.get_name()).trim(), out);
    }
}

fn tree_nodes() -> Vec<(String, clap::Command)> {
    let mut root = canon_cli::cli::command();
    root.build();
    let mut all = Vec::new();
    nodes(&root, "", &mut all);
    all
}

/// Whether a first line of help points at both entrances, `schema` and `skills`.
fn points_at_both(line: &str) -> bool {
    line.contains("canon schema")
        && line.contains("canon skills list")
        && line.contains("canon skills get")
}

/// atip.skillsshow.06: the first line of the help of the root and of a group and a command names `schema` and `skills`, and the introduction stays
/// below it.
#[test]
fn atip_skillsshow_06_the_first_line_of_every_help_points_at_schema_and_skills() {
    for args in [
        &["--help"][..],
        &["findings", "--help"],
        &["findings", "close", "--help"],
        &["skills", "get", "--help"],
        &["help", "findings"],
        &["schema", "-h"],
    ] {
        let line = first_line(args);
        assert!(points_at_both(&line), "{args:?}: {line}");
    }
}

/// atip.skillsshow.10 (the failure path of F4): a first line that names only `schema`, only `skills`, or neither is not the pointer; and a help whose
/// pointer line is cut is read from the line below it, which is not the pointer either.
#[test]
fn atip_skillsshow_10_the_first_line_of_every_help_is_the_pointer_and_the_line_below_is_not() {
    assert!(!points_at_both(
        "Agents: \"canon schema --json\" describes every operation."
    ));
    assert!(!points_at_both(
        "Agents: \"canon skills list\" lists the guides and \"canon skills get <ID>\" shows one."
    ));
    for (words, mut node) in tree_nodes() {
        let help = node.render_long_help().to_string();
        let mut lines = help.lines();
        assert!(
            points_at_both(lines.next().unwrap_or_default()),
            "`{words}`: the first line is the pointer"
        );
        let below = lines
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        assert!(
            !points_at_both(below),
            "`{words}`: the line below the pointer is the introduction, not a second pointer: {below}"
        );
    }
}
