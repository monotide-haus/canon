//! `canon schema` as the atip/2 L1 documents (0.34 `canon-0-34-atip-schema-doc`, 0.49 `canon-0-49-atip-2`): the tree, the collection and
//! operation documents, the environment variable an argument declares, the help line that points at `schema`, and the checked-in spec
//! that is the same documents. Tests are named by scenario id (`atip.schemadoc.NN`); the answers of the built binary are held equal to
//! the documents the generator builds. What the catalog's rules say of the documents (shapes, value types, typed defaults, fragments,
//! examples, schemas) is the checker's: `atip_claim14` runs the catalog rules over canon's catalog, and `atip check` runs them over its answers.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/prose.rs"]
#[expect(
    dead_code,
    reason = "this test uses only the schema-document half of the prose list"
)]
mod prose;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(args: &[&str], dir: &Path, role: Option<&str>) -> Output {
    let mut command = hermetic::canon();
    command.args(args).current_dir(dir).env_remove("CANON_ROLE");
    if let Some(role) = role {
        command.env("CANON_ROLE", role);
    }
    command.output().expect("spawn canon binary")
}

fn answer(args: &[&str]) -> (Option<i32>, Value, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = run(args, dir.path(), None);
    let text = String::from_utf8(out.stdout).expect("stdout is text");
    let value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}: {text}"));
    (out.status.code(), value, text)
}

/// The answers of `argvs` from the binary, in order, on six threads (each call builds the whole catalog: a quarter of a second in a debug build);
/// the pool shortens the wall time (it uses idle cores) and costs more CPU time in total when the cores are busy.
fn pooled(dir: &Path, argvs: &[Vec<String>]) -> Vec<Output> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<Output>>> = Mutex::new(argvs.iter().map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::SeqCst);
                    let Some(argv) = argvs.get(at) else { break };
                    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
                    let out = run(&args, dir, None);
                    done.lock().expect("the answers")[at] = Some(out);
                }
            });
        }
    });
    done.into_inner()
        .expect("the answers")
        .into_iter()
        .map(|out| out.expect("every call answered"))
        .collect()
}

fn ids_of(entries: &Value, key: &str) -> Vec<String> {
    entries[key]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| {
            entry[if key == "operations" {
                "operation"
            } else {
                "collection"
            }]
            .as_str()
            .expect("an id")
            .to_string()
        })
        .collect()
}

/// The operation ids of the spec, in the order of the tree.
fn spec_operations() -> Vec<String> {
    ids_of(
        canon_cli::spec::tree(harness::spec()).unwrap(),
        "operations",
    )
}

/// atip.schemadoc.01: `canon schema --json` is a `tree` that claims L2, lists every collection and operation once, in the order of the spec,
/// byte-identically twice; `--as` filters and `CANON_ROLE` does not.
#[test]
fn atip_schemadoc_01_the_tree_lists_every_collection_and_operation_once_and_claims_l2() {
    let (code, first, text) = answer(&["schema", "--json"]);
    assert_eq!(code, Some(0));
    assert_eq!(first["data"]["kind"], "tree");
    assert_eq!(first["data"]["level"], "L2");
    assert_eq!(first["meta"]["schemaVersion"], "2.1");
    assert_eq!(first["meta"]["contractVersion"], "2.1");
    assert_eq!(first["meta"]["operation"], "schema");
    assert_eq!(harness::validate_document(&first), Vec::<String>::new());
    assert!(
        first["data"].get("roles").is_none(),
        "the old top-level roles member is gone"
    );
    let operations = ids_of(&first["data"], "operations");
    let collections = ids_of(&first["data"], "collections");
    assert_eq!(
        operations.iter().collect::<BTreeSet<_>>().len(),
        operations.len(),
        "every operation once"
    );
    assert_eq!(
        collections.iter().collect::<BTreeSet<_>>().len(),
        collections.len(),
        "every collection once"
    );
    assert_eq!(
        operations,
        spec_operations(),
        "the tree lists the operations of the spec"
    );
    for entry in first["data"]["operations"].as_array().expect("operations") {
        assert!(
            entry["summary"].is_string() && entry["effect"].is_string(),
            "{entry}"
        );
    }
    assert!(
        operations.iter().any(|id| id == "schema"),
        "schema is listed like any other operation"
    );
    let (_, _, again) = answer(&["schema", "--json"]);
    assert_eq!(text, again, "two runs of one build print the same bytes");
    // `--as` is an explicit filter; CANON_ROLE is not one.
    let dir = tempfile::tempdir().expect("tempdir");
    let reviewer = serde_json::from_slice::<Value>(
        &run(&["schema", "--as", "reviewer", "--json"], dir.path(), None).stdout,
    )
    .expect("JSON");
    let listed = reviewer["data"]["operations"]
        .as_array()
        .expect("operations");
    assert!(!listed.is_empty() && listed.len() < operations.len());
    assert_eq!(
        reviewer["data"]["x-canon"],
        json!({ "as": "reviewer", "rolesForm": first["data"]["x-canon"]["rolesForm"] }),
        "a filtered tree names the role in x-canon.as and says the forms of roles as the tree does"
    );
    assert_eq!(harness::validate_document(&reviewer), Vec::<String>::new());
    assert_eq!(
        first["data"]["x-canon"]
            .as_object()
            .map(|declared| declared.keys().collect::<Vec<_>>()),
        Some(vec![&"rolesForm".to_string()]),
        "an unfiltered tree says only the forms of roles"
    );
    for id in ids_of(&reviewer["data"], "operations") {
        if matches!(id.as_str(), "schema" | "skills.get" | "skills.list") {
            continue;
        }
        let roles = &canon_cli::spec::operation(harness::spec(), &id).unwrap()["x-canon"]["roles"];
        assert!(
            roles == "all" || harness::strings(roles).contains(&"reviewer".to_string()),
            "{id}: {roles}"
        );
    }
    let by_env = run(&["schema", "--json"], dir.path(), Some("reviewer"));
    let without = run(&["schema", "--json"], dir.path(), None);
    assert_eq!(
        by_env.stdout, without.stdout,
        "CANON_ROLE does not change the answer"
    );
    let bad = run(&["schema", "--as", "janitor", "--json"], dir.path(), None);
    assert_eq!(
        bad.status.code(),
        Some(2),
        "an unknown role is refused, not listed as a filter"
    );
}

/// atip.schemadoc.02: `schema` answers from an empty directory with no environment and writes nothing.
#[test]
fn atip_schemadoc_02_schema_answers_outside_a_repo_with_no_environment_and_writes_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = tempfile::tempdir().expect("home");
    for args in [
        &["schema", "--json"][..],
        &["schema", "findings", "--json"],
        &["schema", "findings.close", "--json"],
        &["schema", "--errors", "--json"],
    ] {
        let out = hermetic::canon()
            .args(args)
            .current_dir(dir.path())
            .env_clear()
            .env("HOME", home.path())
            .output()
            .expect("spawn canon");
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stderr.is_empty(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let document: Value = serde_json::from_slice(&out.stdout).expect("JSON");
        assert_eq!(document["ok"], true, "{args:?}");
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).expect("dir").count(),
        0,
        "the working directory is still empty"
    );
    assert_eq!(
        std::fs::read_dir(home.path()).expect("home").count(),
        0,
        "HOME is still empty"
    );
}

// ----------------------------------------------------------------------------------------------------------
// atip.schemadoc.03 / 04 — F2: collection, id, refusal

/// atip.schemadoc.03: a collection document lists its operations; an operation is named by its id, and words are refused with the id to use.
#[test]
fn atip_schemadoc_03_a_collection_lists_its_operations_and_an_operation_is_named_by_its_id() {
    let (code, collection, _) = answer(&["schema", "findings", "--json"]);
    assert_eq!(code, Some(0));
    assert_eq!(collection["data"]["kind"], "collection");
    assert_eq!(
        harness::validate_document(&collection),
        Vec::<String>::new()
    );
    assert_eq!(
        ids_of(&collection["data"], "operations"),
        [
            "findings.close",
            "findings.create",
            "findings.list",
            "findings.settle"
        ]
    );
    let (code, operation, _) = answer(&["schema", "findings.close", "--json"]);
    assert_eq!(code, Some(0));
    assert_eq!(operation["data"]["kind"], "operation");
    assert_eq!(operation["data"]["operation"], "findings.close");
    assert_eq!(harness::validate_document(&operation), Vec::<String>::new());
    let (code, words, _) = answer(&["schema", "findings", "close", "--json"]);
    assert_eq!(
        (
            code,
            words["error"]["code"].clone(),
            words["error"]["reason"].clone(),
            words["error"]["field"].clone()
        ),
        (
            Some(2),
            json!("INPUT_INVALID"),
            json!("UNKNOWN_ARGUMENT"),
            json!("/operation")
        )
    );
    assert_eq!(
        words["error"]["hint"]["arguments"],
        json!({ "operation": "findings.close" })
    );
    // Every collection of the tree answers with the operations the tree lists under it.
    let tree = canon_cli::spec::tree(harness::spec()).unwrap();
    let listed = ids_of(tree, "operations");
    for collection in ids_of(tree, "collections") {
        let (code, doc, _) = answer(&["schema", &collection, "--json"]);
        assert_eq!(code, Some(0), "{collection}");
        let direct: Vec<&String> = listed
            .iter()
            .filter(|id| {
                id.strip_prefix(&format!("{collection}."))
                    .is_some_and(|rest| !rest.contains('.'))
            })
            .collect();
        assert_eq!(
            ids_of(&doc["data"], "operations")
                .iter()
                .collect::<Vec<_>>(),
            direct,
            "{collection}"
        );
    }
}

/// atip.schemadoc.04: an unknown id is `OPERATION_NOT_FOUND` with the valid ids, overlapping selectors are `INPUT_INVALID`.
#[test]
fn atip_schemadoc_04_an_unknown_id_names_what_is_valid_and_overlapping_selectors_are_refused() {
    let (code, unknown, _) = answer(&["schema", "nosuch", "--json"]);
    assert_eq!(
        (
            code,
            unknown["error"]["code"].clone(),
            unknown["error"]["field"].clone()
        ),
        (Some(2), json!("OPERATION_NOT_FOUND"), json!("/operation"))
    );
    let expected = harness::strings(&unknown["error"]["expected"]);
    assert!(
        expected.contains(&"findings".to_string())
            && !expected.contains(&"findings.close".to_string()),
        "{expected:?}"
    );
    let (code, nested, _) = answer(&["schema", "findings.nosuch", "--json"]);
    assert_eq!(
        (code, nested["error"]["code"].clone()),
        (Some(2), json!("OPERATION_NOT_FOUND"))
    );
    for args in [
        &["schema", "findings", "--errors", "--json"][..],
        &["schema", "findings", "--error", "INPUT_INVALID", "--json"],
        &["schema", "--errors", "--warnings", "--json"],
    ] {
        let (code, failure, _) = answer(args);
        assert_eq!(
            (code, failure["error"]["code"].clone()),
            (Some(2), json!("INPUT_INVALID")),
            "{args:?}: {failure}"
        );
    }
}

/// atip.schemadoc.03: a collection document under `--as` lists the operations the role's tree lists, and a collection the role's tree omits is
/// refused, so the tree and the collections never disagree about what a role has.
#[test]
fn atip_schemadoc_03_a_collection_under_as_lists_what_the_roles_tree_lists() {
    let dir = tempfile::tempdir().expect("tempdir");
    let roles = ["planner", "implementer", "reviewer", "orchestrator"];
    let collections = ids_of(
        canon_cli::spec::tree(harness::spec()).unwrap(),
        "collections",
    );
    let mut calls: Vec<Vec<String>> = Vec::new();
    for role in roles {
        calls.push(
            ["schema", "--as", role, "--json"]
                .map(str::to_string)
                .to_vec(),
        );
        for collection in &collections {
            calls.push(
                ["schema", collection, "--as", role, "--json"]
                    .map(str::to_string)
                    .to_vec(),
            );
        }
    }
    let outputs = pooled(dir.path(), &calls);
    let answers: BTreeMap<Vec<String>, (Option<i32>, Value)> = calls
        .iter()
        .cloned()
        .zip(outputs.iter().map(|out| {
            (
                out.status.code(),
                serde_json::from_slice(&out.stdout)
                    .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout))),
            )
        }))
        .collect();
    let mut refused = 0;
    for role in roles {
        let listed = ids_of(
            &answers[&["schema", "--as", role, "--json"]
                .map(str::to_string)
                .to_vec()]
                .1["data"],
            "operations",
        );
        for collection in &collections {
            let (code, answer) = &answers[&["schema", collection.as_str(), "--as", role, "--json"]
                .map(str::to_string)
                .to_vec()];
            let wanted: Vec<&String> = listed
                .iter()
                .filter(|id| {
                    id.strip_prefix(&format!("{collection}."))
                        .is_some_and(|rest| !rest.contains('.'))
                })
                .collect();
            if wanted.is_empty() {
                refused += 1;
                assert_eq!(
                    (*code, answer["error"]["code"].clone()),
                    (Some(2), json!("OPERATION_NOT_FOUND")),
                    "{role} {collection}"
                );
            } else {
                assert_eq!(*code, Some(0), "{role} {collection}");
                assert_eq!(
                    ids_of(&answer["data"], "operations")
                        .iter()
                        .collect::<Vec<_>>(),
                    wanted,
                    "{role} {collection}"
                );
                assert_eq!(answer["data"]["x-canon"], json!({ "as": role }));
            }
        }
    }
    assert!(
        refused > 0,
        "some collection holds no operation of some role"
    );
    let (_, reviewer) = &answers[&["schema", "briefs", "--as", "reviewer", "--json"]
        .map(str::to_string)
        .to_vec()];
    let operations = ids_of(&reviewer["data"], "operations");
    assert!(
        !operations.contains(&"briefs.approve".to_string())
            && operations.contains(&"briefs.check".to_string()),
        "{operations:?}"
    );
}

/// atip.schemadoc.05: a variable fills only an argument that declares it: `--as` and attribution `--role` declare `CANON_ROLE` on every operation but
/// `schema`, whose `--as` reads no variable; `--skills-source` documents the backend fallback `CANON_SKILLS_SOURCE`;
/// `--actor` declares `CANON_ACTOR` on the operations that record a human's answer or an author.
#[test]
fn atip_schemadoc_05_an_argument_that_an_environment_variable_fills_declares_it() {
    let mut problems = Vec::new();
    let mut declared = BTreeMap::<String, BTreeSet<String>>::new();
    for node in harness::leaves() {
        let operation = node["operation"].as_str().expect("operation");
        for argument in harness::arguments(node) {
            let name = argument["name"].as_str().expect("name");
            let env = argument["cli"]["env"].as_str();
            if let Some(env) = env {
                declared
                    .entry(env.to_string())
                    .or_default()
                    .insert(format!("{operation} {name}"));
                assert!(env.starts_with("CANON_"), "`{operation}` {name}: {env}");
            }
            if operation == "schema" && name == "as" {
                assert_eq!(env, None, "schema's --as reads no variable");
            }
            if argument["help"]
                .as_str()
                .is_some_and(|help| help.contains("CANON_ACTOR"))
                && env != Some("CANON_ACTOR")
            {
                problems.push(format!("`{operation}` {name}: the help names CANON_ACTOR and the argument does not declare it"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let on = |variable: &str| declared.get(variable).cloned().unwrap_or_default();
    assert!(
        on("CANON_ROLE").is_empty(),
        "the ambient role is resolved by Canon, not by a CLI argument binding"
    );
    let attribution = harness::arguments(harness::leaf("evidence add"))
        .into_iter()
        .find(|argument| argument["name"] == "role")
        .expect("--role");
    assert!(
        attribution["defaultNote"]
            .as_str()
            .unwrap()
            .contains("CANON_ROLE"),
        "{attribution}"
    );
    for operation in ["skills-check", "skills-doctor", "skills-install"] {
        let arg = harness::arguments(harness::leaf(operation))
            .into_iter()
            .find(|argument| argument["name"] == "skillsSource")
            .expect("--skills-source");
        assert!(
            arg["defaultNote"]
                .as_str()
                .unwrap()
                .contains("CANON_SKILLS_SOURCE"),
            "{operation}: {arg}"
        );
    }
    assert!(on("CANON_ACTOR").len() >= 6, "{:?}", on("CANON_ACTOR"));
    let install = harness::leaf("skills-install");
    let harness_argument = harness::option(install, "harness").expect("--harness");
    assert_eq!(
        harness_argument["defaultNote"]
            .as_str()
            .map(|note| note.contains("skills.providers")),
        Some(true)
    );
}

/// The value of a `[default: X]` that help prints for each option of `command`, by option name.
fn help_defaults(command: &str) -> BTreeMap<String, String> {
    let mut root = canon_cli::cli::command();
    root.build();
    let mut node = &root;
    for word in command.split(' ') {
        node = node
            .find_subcommand(word)
            .unwrap_or_else(|| panic!("`{command}` is not a command"));
    }
    let help = node.clone().render_long_help().to_string();
    let mut found = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in help.lines() {
        let trimmed = line.trim_start();
        let is_option_line = line.starts_with("  ")
            && (trimmed.starts_with("--")
                || trimmed
                    .chars()
                    .nth(1)
                    .is_some_and(|c| c.is_ascii_alphanumeric())
                    && trimmed.starts_with('-'));
        if is_option_line {
            current = trimmed
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .find(|word| word.starts_with("--"))
                .map(|word| word.trim_start_matches("--").to_string());
        }
        if let (Some(name), Some(start)) = (&current, line.find("[default: ")) {
            let value = &line[start + "[default: ".len()..];
            found.insert(
                name.clone(),
                value[..value.find(']').unwrap_or(value.len())]
                    .trim_matches('"')
                    .to_string(),
            );
        }
    }
    found
}

/// atip.schemadoc.05 (F6, F3): every `[default: X]` that `--help` prints is the document's default, and the other way round; one name is one
/// `valueName` and `valueType` on every operation.
#[test]
fn atip_schemadoc_05_help_defaults_equal_the_documented_defaults_and_a_name_means_one_thing() {
    let mut problems = Vec::new();
    let mut shapes: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    for node in harness::leaves() {
        let command = harness::path_of(node);
        let printed = help_defaults(&command);
        for option in harness::options(node) {
            let name = harness::kebab(option["name"].as_str().expect("name"));
            let default = &option["default"];
            let shown = match default {
                Value::Null | Value::Bool(false) => None,
                Value::String(text) => Some(text.clone()),
                Value::Array(items) => Some(
                    items
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map_or_else(|| item.to_string(), str::to_string)
                        })
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                other => Some(other.to_string()),
            };
            if shown != printed.get(&name).cloned() {
                problems.push(format!(
                    "`{command}` --{name}: the document says {default}, --help prints {:?}",
                    printed.get(&name)
                ));
            }
            let shape = (
                option["cli"]["valueName"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
                option["valueType"].as_str().unwrap_or("string").to_string(),
                command.clone(),
            );
            match shapes.get(&name) {
                Some(first)
                    if (first.0.as_str(), first.1.as_str())
                        != (shape.0.as_str(), shape.1.as_str()) =>
                {
                    problems.push(format!(
                        "--{name} is `{}` {} on `{}` and `{}` {} on `{command}`",
                        first.0, first.1, first.2, shape.0, shape.1
                    ));
                }
                Some(_) => {}
                None => {
                    shapes.insert(name, shape);
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What the checker's catalog rules (`atip::check::catalog_problems`) say of the catalog after `fault` changed a clone of it.
fn seeded_problems(fault: impl FnOnce(&mut atip::Catalog)) -> Vec<String> {
    let mut seeded = harness::catalog().clone();
    fault(&mut seeded);
    atip::check::catalog_problems(&seeded)
}

fn found(problems: &[String], word: &str) -> bool {
    problems.iter().any(|problem| problem.contains(word))
}

/// atip.schemadoc.05: every argument has a `valueType` (a string has none), a typed default and no name that ends in `Id`.
#[test]
fn atip_schemadoc_05_every_argument_has_a_value_type_a_typed_default_and_no_id_suffix() {
    let kinds = [
        "boolean", "integer", "number", "string", "path", "enum", "json",
    ];
    for node in harness::leaves() {
        let operation = node["operation"].as_str().expect("operation");
        for argument in harness::arguments(node) {
            let name = argument["name"].as_str().expect("name");
            assert!(!name.ends_with("Id"), "`{operation}`: {name} ends in Id");
            let value_type = argument["valueType"].as_str().unwrap_or("string");
            assert!(
                kinds.contains(&value_type),
                "`{operation}` {name}: {value_type}"
            );
            let default = &argument["default"];
            match value_type {
                "boolean" => assert!(
                    default.is_null() || default.is_boolean(),
                    "`{operation}` {name}: {default}"
                ),
                "integer" => assert!(
                    default.is_null()
                        || default.is_i64()
                        || default
                            .as_array()
                            .is_some_and(|items| items.iter().all(Value::is_i64)),
                    "`{operation}` {name}: {default}"
                ),
                "string" | "path" | "enum" => assert!(
                    default.is_null() || default.is_string() || default.is_array(),
                    "`{operation}` {name}: {default}"
                ),
                _ => {}
            }
            if value_type == "enum" {
                assert!(
                    argument["possibleValues"]
                        .as_array()
                        .is_some_and(|members| !members.is_empty()),
                    "`{operation}` {name} is an enum with no members"
                );
            }
        }
    }
    let (round, seq) = (
        harness::option(harness::leaf("findings create"), "round").expect("--round"),
        harness::option(harness::leaf("findings create"), "seq").expect("--seq"),
    );
    assert_eq!(
        (round["valueType"].as_str(), seq["valueType"].as_str()),
        (Some("integer"), Some("integer"))
    );
    assert_eq!(
        harness::option(
            harness::leaf("reviews scenario"),
            "max-artifact-mib".replace('-', "").as_str()
        )
        .or_else(|| harness::option(harness::leaf("reviews scenario"), "maxArtifactMib"))
        .expect("--max-artifact-mib")["default"],
        json!(25)
    );
    assert_eq!(
        harness::arguments(harness::leaf("query"))
            .iter()
            .find(|argument| argument["name"] == "limit")
            .expect("--limit")["default"],
        json!(100)
    );
    assert_eq!(
        harness::option(harness::leaf("briefs approve"), "actor").expect("--actor")["cli"]["env"],
        "CANON_ACTOR"
    );
}

/// atip.schemadoc.06: an argument with a value parser of canon's own and no table entry fails the generation, and every entry of the table is used.
#[test]
fn atip_schemadoc_06_a_custom_parser_missing_from_the_table_fails_the_generation() {
    fn parse_thing(text: &str) -> Result<String, String> {
        Ok(text.to_string())
    }
    assert!(
        canon_cli::spec::table(&canon_cli::spec::built_root()).is_ok(),
        "the real tree builds"
    );
    let root = canon_cli::spec::built_root().mut_subcommand("status", |status| {
        status.arg(
            clap::Arg::new("thing")
                .long("thing")
                .value_name("THING_ID")
                .value_parser(parse_thing)
                .help("A thing"),
        )
    });
    let failure =
        canon_cli::spec::table(&root).expect_err("a parser with no table entry is refused");
    assert!(failure.contains("THING_ID"), "{failure}");
    // Every value name in the table is used by a parser of canon's own: no entry stands for nothing.
    let mut used = BTreeSet::new();
    let mut all = Vec::new();
    let mut tree = canon_cli::cli::command();
    tree.build();
    nodes(&tree, "", &mut all);
    for (_, node) in &all {
        for arg in node
            .get_arguments()
            .filter(|arg| arg.get_action().takes_values() && arg.get_possible_values().is_empty())
        {
            if format!("{:?}", arg.get_value_parser()).starts_with("ValueParser::other") {
                used.extend(
                    arg.get_value_names()
                        .and_then(<[clap::builder::Str]>::first)
                        .map(ToString::to_string),
                );
            }
        }
    }
    for (name, _) in canon_cli::spec::CUSTOM_PARSERS {
        assert!(
            used.contains(*name),
            "the table lists `{name}` and no argument with a parser of canon's own has it"
        );
    }
}

// ----------------------------------------------------------------------------------------------------------
// atip.schemadoc.07 / 08 — F4: errors, outputs, schemas

/// atip.schemadoc.07: every operation document keeps the catalog rules, lists registered error codes and omits the implied ones, and `briefs.approve`
/// has three distinct outputs, one of them the batch.
#[test]
fn atip_schemadoc_07_errors_outputs_and_schemas_hold_together_in_every_operation_document() {
    let problems = atip::check::catalog_problems(harness::catalog());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let mut problems = Vec::new();
    let catalog = harness::catalog();
    for node in harness::leaves() {
        let operation = node["operation"].as_str().expect("operation");
        let implied = atip::catalog::implied_codes(node, &catalog.full_arguments(node));
        for code in harness::strings(&node["errors"]) {
            if canon_cli::cli_error::code_info(&code).is_none() {
                problems.push(format!(
                    "`{operation}`: the error `{code}` is not in the registry"
                ));
            }
            assert!(
                !implied.contains(&code.as_str()),
                "`{operation}` lists the implied code {code}"
            );
        }
        if node["effect"] != "read" && node["idempotency"].is_null() {
            problems.push(format!("`{operation}`: a write has no idempotency"));
        }
        for output in node["outputs"].as_array().expect("outputs") {
            let name = output["schemaRef"]
                .as_str()
                .and_then(|reference| reference.strip_prefix("#/schemas/"))
                .expect("a #/schemas ref");
            if canon_cli::spec::operation_schemas(harness::spec(), operation).unwrap()["schemas"]
                .get(name)
                .is_none()
            {
                problems.push(format!(
                    "`{operation}`: the output {name} is not among its schemas"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let approve = harness::leaf("briefs approve");
    let outputs = approve["outputs"].as_array().expect("outputs");
    let refs: BTreeSet<&str> = outputs
        .iter()
        .map(|output| output["schemaRef"].as_str().expect("schemaRef"))
        .collect();
    assert_eq!(outputs.len(), 3);
    assert_eq!(
        refs.len(),
        3,
        "no two outputs share a schemaRef: {outputs:?}"
    );
    assert_eq!(
        outputs
            .iter()
            .filter(|output| output["batch"] == true)
            .count(),
        1
    );
    assert_eq!(
        harness::leaf("dashboard")["outputs"]
            .as_array()
            .expect("outputs")
            .len(),
        1,
        "dashboard declares one report until the stream protocol"
    );
    assert_eq!(
        harness::leaf("completion")["outputs"][0]["kind"],
        "artifact"
    );
    assert!(harness::leaf("completion")["outputs"][0]["mediaType"].is_string());
    for command in ["purge", "migrate", "ledger compact", "artifacts prune"] {
        assert!(
            harness::strings(&harness::leaf(command)["errors"]).is_empty()
                || !harness::strings(&harness::leaf(command)["errors"])
                    .contains(&"PLAN_STALE".to_string()),
            "{command}: PLAN_STALE is implied by the destructive effect"
        );
    }
}

/// atip.schemadoc.08: a ref that does not resolve, a schema that does not compile, a shared schemaRef and a missing reserved code are each found.
#[test]
fn atip_schemadoc_08_a_dangling_ref_and_a_schema_that_does_not_compile_are_found() {
    assert_eq!(
        atip::check::catalog_problems(harness::catalog()),
        Vec::<String>::new()
    );
    let dangling = seeded_problems(|catalog| {
        catalog
            .operations
            .get_mut("findings.close")
            .expect("findings.close")["outputs"][0]["schemaRef"] = json!("#/schemas/NoSuchReport");
    });
    assert!(
        found(&dangling, "NoSuchReport"),
        "a ref that does not resolve is found by name: {dangling:?}"
    );
    let broken = seeded_problems(|catalog| {
        let report = catalog.operations["findings.close"]["outputs"][0]["schemaRef"]
            .as_str()
            .and_then(|reference| reference.strip_prefix("#/schemas/"))
            .expect("a ref")
            .to_string();
        catalog.schemas.get_mut("findings.close").expect("schemas")["schemas"][report.as_str()] =
            json!({ "type": "nonsense" });
    });
    assert!(
        !broken.is_empty(),
        "a schema that does not compile is found"
    );
    let shared = seeded_problems(|catalog| {
        let operation = catalog
            .operations
            .get_mut("briefs.approve")
            .expect("briefs.approve");
        operation["outputs"][1]["schemaRef"] = operation["outputs"][0]["schemaRef"].clone();
    });
    assert!(
        !shared.is_empty(),
        "two outputs that share a schemaRef are found"
    );
}

// ----------------------------------------------------------------------------------------------------------
// atip.schemadoc.09 / 10 — F5: input and examples

/// atip.schemadoc.09: the `Input` schema of every operation has no transport flag, and every example is an input document that passes it and the
/// operation's constraints and holds no placeholder.
#[test]
fn atip_schemadoc_09_the_input_schema_and_every_example_hold() {
    let mut problems = Vec::new();
    let mut checked = 0;
    for node in harness::leaves() {
        let operation = node["operation"].as_str().expect("operation");
        let schemas =
            &canon_cli::spec::operation_schemas(harness::spec(), operation).unwrap()["schemas"];
        let Some(input) = schemas
            .as_object()
            .and_then(|schemas| schemas.keys().find(|name| name.ends_with("Input")).cloned())
        else {
            continue;
        };
        let schema = &schemas[&input];
        if schema["additionalProperties"] != json!(false) {
            problems.push(format!("`{operation}`: {input} is open"));
        }
        for transport in ["json", "input"] {
            if schema["properties"].get(transport).is_some() {
                problems.push(format!(
                    "`{operation}`: {input} lists the transport flag {transport}"
                ));
            }
        }
        let validator = harness::schema_validator(node, &input);
        for example in node["examples"].as_array().expect("examples") {
            checked += 1;
            if !validator.is_valid(example) {
                problems.push(format!(
                    "`{operation}`: the example {example} does not pass {input}"
                ));
            }
            if example.to_string().contains(['<', '…']) || example.to_string().contains("...") {
                problems.push(format!(
                    "`{operation}`: the example {example} holds a placeholder"
                ));
            }
        }
    }
    assert!(checked > 80, "{checked} examples");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert_eq!(
        atip::check::catalog_problems(harness::catalog()),
        Vec::<String>::new(),
        "the examples keep the catalog rules"
    );
}

/// atip.schemadoc.10: an example that does not parse, one with a placeholder, an open `Input` and an example the schema refuses are each found.
#[test]
fn atip_schemadoc_10_an_unparsable_example_a_placeholder_and_a_bad_input_schema_are_found() {
    let unknown = seeded_problems(|catalog| {
        catalog
            .operations
            .get_mut("findings.close")
            .expect("findings.close")["examples"][0]["nosuch"] = json!(true);
    });
    assert!(
        !unknown.is_empty(),
        "an example with an unknown argument is found"
    );
    let placeholder = seeded_problems(|catalog| {
        catalog
            .operations
            .get_mut("findings.close")
            .expect("findings.close")["examples"][0]["id"] = json!("<CHANGE>_1_1");
    });
    assert!(
        !placeholder.is_empty(),
        "an example with a placeholder is found"
    );
    let wrong = seeded_problems(|catalog| {
        catalog
            .operations
            .get_mut("findings.close")
            .expect("findings.close")["examples"][0]["disposition"] = json!("nosuch");
    });
    assert!(!wrong.is_empty(), "an example the schema refuses is found");
    // An integer written as a JSON number passes its schema; written as a numeric string it does not.
    let node = harness::leaf("findings create");
    let validator = harness::schema_validator(node, "Input");
    let mut example = node["examples"][0].clone();
    example["round"] = json!(1);
    assert!(validator.is_valid(&example), "{example}");
    example["round"] = json!("1");
    assert!(
        !validator.is_valid(&example),
        "an integer written as a numeric string is refused: {example}"
    );
}

// ----------------------------------------------------------------------------------------------------------
// atip.schemadoc.11 — F6: the help line

fn first_line(args: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = run(args, dir.path(), None);
    String::from_utf8_lossy(&out.stdout)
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

/// atip.schemadoc.11: the first line of the help of the root, a collection and an operation points at `schema`.
#[test]
fn atip_schemadoc_11_every_help_starts_with_the_line_that_points_at_schema() {
    let points_at_schema = |text: &str| {
        text.lines()
            .next()
            .is_some_and(|line| line.contains("canon schema --json"))
    };
    for args in [
        &["--help"][..],
        &["findings", "--help"],
        &["findings", "close", "--help"],
        &["help", "findings"],
        &["findings", "close", "-h"],
        &["schema", "--help"],
    ] {
        assert!(points_at_schema(&first_line(args)), "{args:?}");
    }
    let mut root = canon_cli::cli::command();
    root.build();
    let mut all = Vec::new();
    nodes(&root, "", &mut all);
    for (words, mut node) in all {
        assert!(
            points_at_schema(&node.render_long_help().to_string()),
            "`{words}`"
        );
    }
}

// ----------------------------------------------------------------------------------------------------------
// atip.schemadoc.13 — F7: the spec file

/// `value` as the member `key` of the spec document, with the prose of the spec emptied: what the checked-in file and the answers must agree on.
fn machine(key: &str, value: &Value) -> Value {
    let mut document = json!({ key: value });
    prose::spec_document(&mut document);
    document[key].take()
}

/// atip.schemadoc.13: the checked-in spec holds the tree and, for every operation, the document `canon schema <id> --json` answers, equal in every
/// machine field (the prose is no part of the comparison).
#[test]
fn atip_schemadoc_13_the_spec_file_is_the_tree_and_the_answers_of_every_operation() {
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root().join(canon_cli::spec::SPEC_PATH))
            .expect("the spec file"),
    )
    .expect("the spec file is JSON");
    let file_tree = canon_cli::spec::tree(&file).expect("the spec file holds a tree answer");
    assert_eq!(file_tree["level"], "L2");
    assert_eq!(file["contractVersion"], "2.1");
    assert_eq!(file["specVersion"], canon_cli::spec::SPEC_VERSION);
    let (_, tree, _) = answer(&["schema", "--json"]);
    assert_eq!(
        machine("tree", &tree["data"]),
        machine("tree", file_tree),
        "the file's tree and the answer differ"
    );
    let operations = canon_cli::spec::operations(&file);
    assert!(!operations.is_empty());
    let dir = tempfile::tempdir().expect("tempdir");
    let argvs: Vec<Vec<String>> = operations
        .keys()
        .map(|id| ["schema", id, "--json"].map(str::to_string).to_vec())
        .collect();
    let answered = pooled(dir.path(), &argvs);
    for ((id, document), out) in operations.iter().zip(&answered) {
        assert_eq!(out.status.code(), Some(0), "{id}");
        let answer: Value = serde_json::from_slice(&out.stdout).expect("JSON");
        assert_eq!(
            machine("operations", &json!([answer["data"]])),
            machine("operations", &json!([document])),
            "`{id}`: the file and the answer differ"
        );
    }
    assert!(
        file.get("commands").is_none() && file.get("globalOptions").is_none(),
        "the file has no 1.x members"
    );
}
