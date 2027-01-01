//! `canon-0-36-claim-1-4` (scenarios `atip.claim14.*`): canon writes `canon schema` in the 1.4 form, which holds at 1.5 and 1.6 too (contract 15.1). The documents are read in process from the declared model (`canon_cli::spec`);
//! the built binary answers the calls that need a process: a bare destructive command, the refusals of `--schemas`, the compact envelopes.
//!
//! The 1.4 form (contract 5.1, 9, 15.7): the tree defines the shared options once
//! and carries no `path`, no `kind: "command"` and no member at its default; a command document is the call surface only (no `schemas`, `path`,
//! `input.schemaRef`, `input.option`, `rejects`, no implied option or code); `schema <COMMAND> --schemas` answers the schemas, the derived `Input` and the
//! `rejects`; every JSON document is compact.
//!
//! The checks that seeded faults must trip are small pure functions over text or `serde_json::Value` in this file (`form_problems`, `whitespace_problems`):
//! each real document passes them, each seeded fault is found, and no sweep is vacuous.
//! Tests are named by scenario id (`atip_claim14_05_…` proves `atip.claim14.05`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;

use serde_json::{Value, json};
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Running the binary.

fn canon(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "atip-claim14")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("canon runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The one JSON document on stdout, with nothing on stderr.
fn json_of(output: &Output) -> Value {
    assert!(
        output.stderr.is_empty(),
        "stderr is empty in JSON mode: {}",
        stderr(output)
    );
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("stdout is one JSON document ({e}): {}", stdout(output)))
}

/// A git repo with canon's config, a subject and a change, to run the commands that need state in.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let path = dir.path();
    let run = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        hermetic::scrub(&mut command);
        let out = command
            .current_dir(path)
            .args(args)
            .env_remove("CANON_ROLE")
            .env("CANON_ACTOR", "atip-claim14")
            .output()
            .expect("spawn");
        assert!(
            out.status.success(),
            "{program} {args:?}: {}{}",
            stdout(&out),
            stderr(&out)
        );
    };
    run("git", &["init", "-q"]);
    run(env!("CARGO_BIN_EXE_canon"), &["init", "--no-harness"]);
    run("git", &["add", "-A"]);
    run(
        "git",
        &[
            "-c",
            "user.name=canon",
            "-c",
            "user.email=canon@example.invalid",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    );
    run(
        env!("CARGO_BIN_EXE_canon"),
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    run(
        env!("CARGO_BIN_EXE_canon"),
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
    run(
        env!("CARGO_BIN_EXE_canon"),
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
    dir
}

/// Every file of `root` by path and bytes, `.git` left out.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == ".git" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(rel, std::fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// The catalog every `canon schema` answer is served from.
fn catalog() -> &'static atip::Catalog {
    &canon_cli::spec::projection().catalog
}

/// A `schema` answer as the binary prints its `data`: the document of the catalog and its compact line.
struct Answer {
    data: Value,
    text: String,
}

fn answer_of(data: &Value) -> Answer {
    Answer {
        data: data.clone(),
        text: data.to_string(),
    }
}

/// The tree, every collection and every operation document.
struct Surface {
    tree: Answer,
    groups: BTreeMap<String, Answer>,
    docs: BTreeMap<String, Answer>,
}

impl Surface {
    fn data(&self, operation: &str) -> &Value {
        &self.docs[operation].data
    }
}

static SURFACE: LazyLock<Surface> = LazyLock::new(|| Surface {
    tree: answer_of(&catalog().tree),
    groups: catalog()
        .collections
        .iter()
        .map(|(name, document)| (name.clone(), answer_of(document)))
        .collect(),
    docs: catalog()
        .operations
        .iter()
        .map(|(id, document)| (id.clone(), answer_of(document)))
        .collect(),
});

/// The `--schemas` answer of every operation.
static SCHEMAS: LazyLock<BTreeMap<String, Answer>> = LazyLock::new(|| {
    catalog()
        .schemas
        .iter()
        .map(|(id, document)| (id.clone(), answer_of(document)))
        .collect()
});

/// What the checker's catalog rules (`atip::check::catalog_problems`) say of the catalog after `fault` changed a clone of it.
fn seeded_problems(fault: impl FnOnce(&mut atip::Catalog)) -> Vec<String> {
    let mut seeded = catalog().clone();
    fault(&mut seeded);
    atip::check::catalog_problems(&seeded)
}

fn assert_found(what: &str, problems: &[String], rule: &str) {
    assert!(
        problems.iter().any(|problem| problem.starts_with(rule)),
        "the catalog rules find {what} (a problem of `{rule}`): {problems:?}"
    );
}

// ---------------------------------------------------------------------------
// The whitespace check (spec 5.1).

/// Every whitespace (space, tab, CR, LF) outside a string of `text`, which is one JSON document without its line end.
fn whitespace_problems(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            ' ' | '\t' | '\r' | '\n' => found.push(format!("{c:?} outside a string at byte {at}")),
            _ => {}
        }
    }
    if in_string {
        found.push("a string is never closed".to_string());
    }
    found
}

/// The stdout of a call as one document's text: it must end with exactly one newline.
fn line_of(output: &Output) -> String {
    let text = stdout(output);
    text.strip_suffix('\n')
        .unwrap_or_else(|| panic!("stdout ends with a newline: {text}"))
        .to_string()
}

// ===========================================================================
// atip.claim14.02 (F1)

#[test]
fn atip_claim14_02_schema_answers_the_same_bytes_without_a_repository_and_the_form_check_finds_an_atip_1_tree()
 {
    let one = TempDir::new().unwrap();
    let two = TempDir::new().unwrap();
    let bare = |dir: &Path, args: &[&str]| {
        let output = hermetic::canon()
            .args(args)
            .current_dir(dir)
            .env_clear()
            .stdin(Stdio::null())
            .output()
            .expect("canon runs");
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "canon {args:?} answers with an empty environment: {}{}",
            stdout(&output),
            stderr(&output)
        );
        output.stdout
    };
    for args in [
        &["schema", "--json"][..],
        &["schema", "findings.close", "--json"][..],
    ] {
        let first = bare(one.path(), args);
        let second = bare(two.path(), args);
        assert!(
            !first.is_empty() && first == second,
            "canon {args:?} answers the same bytes from two directories without a repository and without an environment"
        );
        let with_environment = canon(one.path(), args);
        assert_eq!(
            first, with_environment.stdout,
            "canon {args:?} answers the same bytes with the environment of a caller"
        );
    }

    assert_eq!(
        atip::check::catalog_problems(catalog()),
        Vec::<String>::new(),
        "the real catalog is in the atip/2 form"
    );
    let mut old: Value =
        serde_json::from_slice(&bare(one.path(), &["schema", "--json"])).expect("tree envelope");
    old["data"]["kind"] = json!("group");
    assert!(
        atip::check::contract_problem(atip::schema::Shape::Catalog, &old).is_some(),
        "an atip/1 group does not pass the atip/2 catalog schema"
    );
    assert_found(
        "a member at its default",
        &seeded_problems(|c| c.tree["arguments"][0]["required"] = serde_json::json!(false)),
        "cat.default-member",
    );
}

// ===========================================================================
// atip.claim14.03 - 06 (F2)

const DESTRUCTIVE: [&str; 8] = [
    "artifacts.prune",
    "findings.settle",
    "ledger.compact",
    "migrate",
    "migrate-revert",
    "purge",
    "workflows.close",
    "workflows.retire",
];

fn argument_names(operation: &str) -> Vec<String> {
    let doc = catalog()
        .operation(operation)
        .unwrap_or_else(|| panic!("`{operation}` is an operation"));
    catalog()
        .full_arguments(doc)
        .iter()
        .map(|argument| argument["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn atip_claim14_03_an_operation_document_carries_the_call_surface_only() {
    let surface = &*SURFACE;
    let close = surface.data("findings.close");
    assert!(close.get("input").is_some(), "findings.close has `input`");
    for key in ["schemas", "path", "rejects"] {
        assert!(
            close.get(key).is_none(),
            "the document of findings.close has no `{key}`"
        );
    }
    assert!(
        close["input"].get("schemaRef").is_none() && close["input"].get("option").is_none(),
        "no `input.schemaRef` and no `input.option`: {}",
        close["input"]
    );
    let own: Vec<&str> = close["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| {
            argument
                .as_str()
                .or_else(|| argument["name"].as_str())
                .unwrap()
        })
        .collect();
    assert!(!own.is_empty(), "findings.close lists its arguments");
    for implied in ["json", "input"] {
        assert!(
            !own.contains(&implied),
            "the implied `--{implied}` is not listed: {own:?}"
        );
    }
    let codes: Vec<&str> = close["errors"]
        .as_array()
        .expect("findings.close lists errors")
        .iter()
        .map(|code| code.as_str().unwrap())
        .collect();
    assert!(
        !codes.is_empty()
            && codes.iter().all(|code| !matches!(
                *code,
                "INTERNAL"
                    | "INPUT_INVALID"
                    | "INPUT_CONFLICT"
                    | "INPUT_TOO_LARGE"
                    | "BATCH_INCOMPLETE"
            )),
        "no implied code is listed: {codes:?}"
    );
    assert_eq!(
        atip::check::catalog_problems(catalog()),
        Vec::<String>::new(),
        "the catalog is in the atip/2 form"
    );

    // The destructive operations, and only they, list `commit` and `planDigest` by name.
    let destructive: Vec<&str> = surface
        .docs
        .iter()
        .filter(|(_, doc)| doc.data["effect"] == "destructive")
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(destructive, DESTRUCTIVE, "the destructive operations");
    for id in DESTRUCTIVE {
        let names = argument_names(id);
        for reserved in ["commit", "planDigest"] {
            assert!(
                names.iter().any(|name| name == reserved),
                "`{id}` lists `{reserved}` by name: {names:?}"
            );
        }
    }
    for (id, doc) in &surface.docs {
        if !DESTRUCTIVE.contains(&id.as_str()) {
            assert!(
                !doc.data["arguments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|argument| argument == "commit"),
                "`{id}` offers `commit` without a destructive effect"
            );
        }
    }

    // A shared name is used by multiple operations. Variants such as an operation-specific default can be defined inline.
    assert!(!surface.docs.is_empty(), "the sweep covered the operations");
    let with_validators = surface
        .docs
        .values()
        .filter(|doc| {
            doc.data["validators"]
                .as_array()
                .is_some_and(|list| !list.is_empty())
        })
        .count();
    assert!(with_validators > 0, "the sweep saw validators");
    let mut uses: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (id, doc) in &surface.docs {
        assert!(
            doc.data.get("schemas").is_none()
                && doc.data.get("path").is_none()
                && doc.data.get("rejects").is_none(),
            "`{id}` has no `schemas`, `path` or `rejects`"
        );
        for argument in doc.data["arguments"]
            .as_array()
            .map_or_default(Vec::as_slice)
        {
            if let Some(reference) = argument.as_str() {
                let (named, total) = uses.entry(reference).or_default();
                *named += 1;
                *total += 1;
            } else if let Some(name) = argument["name"].as_str() {
                uses.entry(name).or_default().1 += 1;
            }
        }
    }
    let shared: Vec<&str> = surface.tree.data["arguments"]
        .as_array()
        .expect("the tree has shared arguments")
        .iter()
        .map(|argument| argument["name"].as_str().unwrap())
        .collect();
    assert!(!shared.is_empty(), "the tree shares arguments");
    for name in shared {
        let (named, total) = uses.get(name).copied().unwrap_or_default();
        assert!(
            named > 0 && total >= 2,
            "the tree argument `{name}` has {named} references among {total} uses"
        );
    }
}

#[test]
fn atip_claim14_04_the_catalog_rules_find_an_implied_argument_an_implied_code_or_a_default_member()
{
    assert_eq!(
        atip::check::catalog_problems(catalog()),
        Vec::<String>::new(),
        "no real operation document breaks a rule"
    );
    let with_fields = catalog()
        .operations
        .iter()
        .find(|(_, doc)| {
            doc["outputs"]
                .as_array()
                .is_some_and(|outputs| outputs.iter().any(|output| output.get("fields").is_some()))
        })
        .map(|(id, _)| id.clone())
        .expect("an operation declares selectable fields");
    let faults: Vec<(&str, Vec<String>, &str)> = vec![
        (
            "the implied argument json",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["arguments"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!({ "name": "json", "valueType": "boolean" }));
            }),
            "cat.argument-name-reserved-for-cli",
        ),
        (
            "the implied argument fields",
            seeded_problems(|c| {
                c.operations.get_mut(&with_fields).unwrap()["arguments"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!("fields"));
            }),
            "cat.fields-listed-and-implied",
        ),
        (
            "the implied code INTERNAL",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["errors"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!("INTERNAL"));
            }),
            "cat.implied-code-listed",
        ),
        (
            "the implied code INPUT_INVALID",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["errors"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!("INPUT_INVALID"));
            }),
            "cat.implied-code-listed",
        ),
        (
            "the implied code BATCH_INCOMPLETE",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["errors"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!("BATCH_INCOMPLETE"));
            }),
            "cat.implied-code-listed",
        ),
        (
            "the implied code PLAN_STALE with commit",
            seeded_problems(|c| {
                c.operations.get_mut("purge").unwrap()["errors"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!("PLAN_STALE"));
            }),
            "cat.implied-code-listed",
        ),
        (
            "`required: false` on an argument",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["arguments"][0]["required"] =
                    serde_json::json!(false);
            }),
            "cat.default-member",
        ),
        (
            "`repeatable: false` on an argument",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["arguments"][0]["repeatable"] =
                    serde_json::json!(false);
            }),
            "cat.default-member",
        ),
        (
            "`input.batch: false`",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["input"]["batch"] =
                    serde_json::json!(false);
            }),
            "cat.default-member",
        ),
        (
            "an output at schemaVersion 1.0",
            seeded_problems(|c| {
                c.operations.get_mut("findings.close").unwrap()["outputs"][0]["schemaVersion"] =
                    serde_json::json!("1.0");
            }),
            "cat.default-member",
        ),
    ];
    for (what, problems, rule) in &faults {
        assert_found(what, problems, rule);
    }
}

/// The previews the fixture of the checker runs: the first bare call of each destructive operation.
fn preview_argvs() -> BTreeMap<String, Vec<String>> {
    let call = |words: &[&str]| {
        words
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<String>>()
    };
    BTreeMap::from([
        (
            "artifacts.prune".to_string(),
            call(&["artifacts", "prune", "--json"]),
        ),
        (
            "ledger.compact".to_string(),
            call(&["ledger", "compact", "--json"]),
        ),
        ("migrate".to_string(), call(&["migrate", "--json"])),
        (
            "purge".to_string(),
            call(&["purge", "--kind", "run", "--before", "2030-01-01", "--json"]),
        ),
    ])
}

/// `a` against `b`: the paths that differ.
fn differing(a: &BTreeMap<String, Vec<u8>>, b: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    a.keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|path| a.get(*path) != b.get(*path))
        .cloned()
        .collect()
}

#[test]
fn atip_claim14_05_a_bare_destructive_command_is_a_preview_that_writes_nothing() {
    let dir = repo();
    let at = dir.path();
    for (name, argv) in preview_argvs() {
        let names = argument_names(&name);
        assert!(
            names.iter().any(|argument| argument == "commit"),
            "the document of `{name}` lists `commit`: {names:?}"
        );
        let before = tree(at);
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        let output = canon(at, &args);
        let result = json_of(&output);
        assert!(
            output.status.success() && result["ok"] == true,
            "the bare `canon {name}` runs: {result}"
        );
        assert_eq!(
            result["data"]["committed"], false,
            "the bare `canon {name}` says it did not commit: {}",
            result["data"]
        );
        assert!(
            result["data"]["planDigest"]
                .as_str()
                .is_some_and(|digest| digest.starts_with("sha256:")),
            "the bare `canon {name}` names the plan to commit: {}",
            result["data"]
        );
        let after = tree(at);
        assert!(!before.is_empty(), "the repository has files");
        assert_eq!(
            differing(&before, &after),
            Vec::<String>::new(),
            "the bare `canon {name}` writes nothing"
        );
    }
}

#[test]
fn atip_claim14_06_commit_without_plan_digest_is_refused_and_a_destructive_document_needs_commit() {
    let dir = repo();
    let at = dir.path();
    let digest = format!("sha256:{}", "0".repeat(64));
    for (_command, argv) in preview_argvs() {
        let base: Vec<String> = argv.into_iter().filter(|word| word != "--json").collect();
        let cases = [
            (vec!["--commit".to_string()], "/planDigest"),
            (vec!["--plan-digest".to_string(), digest.clone()], "/commit"),
        ];
        for (extra, field) in cases {
            let mut args: Vec<&str> = base.iter().map(String::as_str).collect();
            args.extend(extra.iter().map(String::as_str));
            args.push("--json");
            let before = tree(at);
            let output = canon(at, &args);
            let result = json_of(&output);
            assert_eq!(
                output.status.code(),
                Some(2),
                "`canon {args:?}` is refused: {result}"
            );
            assert_eq!(result["ok"], false);
            assert_eq!(
                result["error"]["field"], field,
                "`canon {args:?}` names the missing `{field}`: {result}"
            );
            assert_eq!(
                differing(&before, &tree(at)),
                Vec::<String>::new(),
                "`canon {args:?}` writes nothing"
            );
        }
    }
    // The checker's rules: a destructive operation that offers a commit without the digest of its preview.
    let without = |name: &'static str| {
        seeded_problems(move |c| {
            c.operations.get_mut("purge").unwrap()["arguments"]
                .as_array_mut()
                .unwrap()
                .retain(|argument| argument.as_str() != Some(name) && argument["name"] != name);
        })
    };
    assert_found(
        "a destructive document without `commit`",
        &without("commit"),
        "cat.commit-digest-pair",
    );
    assert_found(
        "a destructive document without `planDigest`",
        &without("planDigest"),
        "cat.commit-digest-pair",
    );
}

// ===========================================================================
// atip.claim14.07 - 08 (F3)

#[test]
fn atip_claim14_07_schemas_answers_exactly_the_referenced_schemas_and_the_derived_input() {
    let close = SURFACE.data("findings.close");
    let answered = &SCHEMAS["findings.close"].data;
    assert_eq!(answered["kind"], "schemas");
    assert_eq!(answered["operation"], "findings.close");
    let schemas = answered["schemas"].as_object().unwrap();
    assert!(
        schemas.contains_key("Input") && schemas.contains_key("FindingCloseReport"),
        "findings.close answers its schemas and `Input`: {:?}",
        schemas.keys()
    );
    assert_eq!(
        schemas["Input"],
        catalog().input_schema(close),
        "`Input` is the schema the catalog derives from the arguments (ATIP-0022 6.1)"
    );
    // The same holds for every operation: the rules find nothing in the answers (every schema compiles, every ref resolves, none is unreached).
    assert_eq!(
        atip::check::catalog_problems(catalog()),
        Vec::<String>::new()
    );
    assert!(
        SCHEMAS.len() == SURFACE.docs.len() && SCHEMAS.len() > 50,
        "the sweep covered the operations"
    );

    // The rules can fail: each seeded fault is found.
    assert_found(
        "an extra schema",
        &seeded_problems(|c| {
            c.schemas.get_mut("findings.close").unwrap()["schemas"]["Extra"] =
                serde_json::json!({ "type": "string" });
        }),
        "cat.schema-unreached",
    );
    assert_found(
        "a changed `Input`",
        &seeded_problems(|c| {
            c.schemas.get_mut("findings.close").unwrap()["schemas"]["Input"]["additionalProperties"] =
                serde_json::json!(true);
        }),
        "cat.input-differs",
    );
    assert_found(
        "a ref that does not resolve",
        &seeded_problems(|c| {
            c.schemas.get_mut("findings.close").unwrap()["schemas"]["FindingCloseReport"]["$ref"] =
                serde_json::json!("#/schemas/Nope");
        }),
        "cat.schema-does-not-compile",
    );
    assert_found(
        "a schema that does not compile",
        &seeded_problems(|c| {
            c.schemas.get_mut("findings.close").unwrap()["schemas"]["FindingCloseReport"] =
                serde_json::json!({ "type": "nosuchtype" });
        }),
        "cat.schema-does-not-compile",
    );
}

#[test]
fn atip_claim14_08_schemas_is_refused_without_an_operation_and_with_the_registries() {
    let dir = TempDir::new().unwrap();
    let at = dir.path();
    let constraint: [&[&str]; 5] = [
        &["schema", "--schemas", "--json"],
        &["schema", "--schemas", "--errors", "--json"],
        &["schema", "--schemas", "--error", "INTERNAL", "--json"],
        &["schema", "--schemas", "--warnings", "--json"],
        &[
            "schema",
            "--schemas",
            "--warning",
            "STORAGE_ROWS_NOT_CARRIED",
            "--json",
        ],
    ];
    for args in constraint {
        let output = canon(at, args);
        let result = json_of(&output);
        assert_eq!(
            output.status.code(),
            Some(2),
            "canon {args:?} is a refusal: {result}"
        );
        assert_eq!(
            (
                result["error"]["code"].as_str(),
                result["error"]["reason"].as_str(),
                result["error"]["field"].as_str()
            ),
            (
                Some("INPUT_INVALID"),
                Some("CONSTRAINT"),
                Some("/operation")
            ),
            "canon {args:?}: {result}"
        );
        assert!(
            result.get("data").is_none(),
            "a refusal carries no schemas: canon {args:?}"
        );
    }
    let output = canon(at, &["schema", "findings", "--schemas", "--json"]);
    let result = json_of(&output);
    assert_eq!(output.status.code(), Some(2), "{result}");
    assert_eq!(
        (
            result["error"]["code"].as_str(),
            result["error"]["reason"].as_str(),
            result["error"]["field"].as_str()
        ),
        (
            Some("INPUT_INVALID"),
            Some("INVALID_VALUE"),
            Some("/schemas")
        ),
        "{result}"
    );
    let output = canon(at, &["schema", "nosuch", "--schemas", "--json"]);
    let result = json_of(&output);
    assert_eq!(output.status.code(), Some(2), "{result}");
    assert_eq!(result["error"]["code"], "OPERATION_NOT_FOUND", "{result}");
}

// ===========================================================================
// atip.claim14.09 - 10 (F4)

#[test]
fn atip_claim14_09_no_schema_answer_and_no_envelope_has_whitespace_outside_a_string() {
    let surface = &*SURFACE;
    let mut texts: Vec<(String, &str)> =
        vec![("schema --json".to_string(), surface.tree.text.as_str())];
    texts.extend(
        surface
            .groups
            .iter()
            .map(|(name, got)| (format!("schema {name} --json"), got.text.as_str())),
    );
    texts.extend(
        surface
            .docs
            .iter()
            .map(|(name, got)| (format!("schema {name} --json"), got.text.as_str())),
    );
    texts.extend(
        SCHEMAS
            .iter()
            .map(|(name, got)| (format!("schema {name} --schemas --json"), got.text.as_str())),
    );
    assert!(
        !surface.docs.is_empty() && !surface.groups.is_empty() && !SCHEMAS.is_empty(),
        "the sweep covered the tree, the groups and both answers of the commands"
    );
    let mut found = Vec::new();
    for (what, text) in &texts {
        assert!(
            !text.is_empty() && text.starts_with('{') && text.ends_with('}'),
            "`{what}` is one document"
        );
        found.extend(
            whitespace_problems(text)
                .into_iter()
                .map(|problem| format!("{what}: {problem}")),
        );
    }
    assert!(found.is_empty(), "whitespace outside strings: {found:#?}");

    // The envelopes of a success, a refusal and a batch.
    let dir = repo();
    let at = dir.path();
    let batch = r#"[{"id":"add-login_1_1","disposition":"rejected","role":"reviewer","reason":"works as designed"},{"id":"add-login_1_9","disposition":"rejected","role":"reviewer","reason":"no such finding"}]"#;
    let calls: [(&str, Vec<&str>); 5] = [
        (
            "a success",
            vec!["findings", "list", "--change", "add-login", "--json"],
        ),
        (
            "a refusal",
            vec!["findings", "list", "--change", "NOT A SLUG", "--json"],
        ),
        ("an unknown operation", vec!["nosuchoperation", "--json"]),
        (
            "a batch",
            vec!["findings", "close", "--input", batch, "--json"],
        ),
        ("a status", vec!["status", "--json"]),
    ];
    for (what, args) in calls {
        let output = canon(at, &args);
        assert!(output.stderr.is_empty(), "{what}: stderr is empty");
        let text = line_of(&output);
        let document: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{what} is one document ({e}): {text}"));
        assert_eq!(
            whitespace_problems(&text),
            Vec::<String>::new(),
            "{what} (`canon {args:?}`) has no whitespace outside a string"
        );
        match what {
            "a success" => assert_eq!(document["ok"], true, "{text}"),
            "a refusal" | "an unknown operation" => assert_eq!(document["ok"], false, "{text}"),
            "a batch" => assert!(
                document["data"]["items"]
                    .as_array()
                    .is_some_and(|items| items.len() == 2),
                "the batch envelope reports its items: {text}"
            ),
            _ => {}
        }
    }
}
