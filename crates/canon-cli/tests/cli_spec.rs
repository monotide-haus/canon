//! The generated command spec (`docs/cli/canon.cli.json`, 0.28 D2) and the
//! things built from it.
//!
//! T4: the spec regenerated in memory equals the checked-in file in every
//! machine member (names, kinds, rules, schemas, examples); the sentences a
//! person reads (summaries, help, meanings, fixes, descriptions) are not
//! compared, `support/prose.rs` lists them. `CANON_BLESS_CLI_SPEC=1 cargo test
//! -p canon-cli --test cli_spec` rewrites the file in full. The other tests
//! hold the spec to the tree it describes and the `canon completion` leaf to
//! its contract.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/prose.rs"]
#[expect(
    dead_code,
    reason = "this test uses only the schema-document half of the prose list"
)]
mod prose;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use canon_cli::cli;
use canon_cli::spec::{self, INTERNAL_ENV, SPEC_PATH};
use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn canon(args: &[&str]) -> Output {
    let dir = tempfile::tempdir().expect("tempdir");
    hermetic::canon()
        .args(args)
        .current_dir(dir.path())
        .output()
        .expect("spawn canon binary")
}

#[test]
fn the_checked_in_spec_is_the_generated_one() {
    let generated = spec::render();
    let checked_in = repo_root().join(SPEC_PATH);
    if std::env::var_os("CANON_BLESS_CLI_SPEC").is_some() {
        fs::create_dir_all(checked_in.parent().expect("the spec has a directory"))
            .expect("create docs/cli");
        fs::write(&checked_in, &generated).expect("write the spec");
        return;
    }
    let on_disk = fs::read_to_string(&checked_in).unwrap_or_else(|e| panic!("read {SPEC_PATH}: {e}; run CANON_BLESS_CLI_SPEC=1 cargo test -p canon-cli --test cli_spec"));
    let machine = |text: &str| {
        let mut document: Value =
            serde_json::from_str(text).expect("the spec is one JSON document");
        prose::spec_document(&mut document);
        document
    };
    assert!(
        machine(&on_disk) == machine(&generated),
        "{SPEC_PATH} is out of date; regenerate it with CANON_BLESS_CLI_SPEC=1 cargo test -p canon-cli --test cli_spec and commit it"
    );
}

#[test]
fn two_generations_are_byte_identical() {
    assert_eq!(spec::render(), spec::render());
    assert!(spec::render().ends_with("}\n"));
}

/// perf.release052.02 (#180): the structure stage is the whole catalog less the report schemas: every document a call reads
/// without them is the whole catalog's.
#[test]
fn perf_release052_02_the_structure_stage_is_the_whole_catalog_but_the_report_schemas() {
    let whole = &spec::projection().catalog;
    let structure = spec::structure().for_crate();
    assert_eq!(structure.tree, whole.tree);
    assert_eq!(structure.collections, whole.collections);
    assert_eq!(structure.operations, whole.operations);
    assert_eq!(structure.errors, whole.errors);
    assert_eq!(structure.warnings, whole.warnings);
}

#[test]
fn every_node_of_the_clap_tree_is_in_the_spec_and_the_reverse() {
    let doc = spec::generate();
    let mut tree_leaves = Vec::new();
    let mut tree_groups = Vec::new();
    fn walk(
        cmd: &clap::Command,
        prefix: &mut Vec<String>,
        leaves: &mut Vec<String>,
        groups: &mut Vec<String>,
    ) {
        for sub in cmd.get_subcommands().filter(|c| c.get_name() != "help") {
            prefix.push(sub.get_name().to_string());
            if sub.get_subcommands().any(|c| c.get_name() != "help") {
                groups.push(prefix.join(" "));
            } else {
                leaves.push(prefix.join(" "));
            }
            walk(sub, prefix, leaves, groups);
            prefix.pop();
        }
    }
    walk(
        &cli::command(),
        &mut Vec::new(),
        &mut tree_leaves,
        &mut tree_groups,
    );
    tree_leaves.sort();
    tree_groups.sort();
    // The tree lists every operation, and `operations` holds one document for each of them: the leaves of the clap tree, by their ids.
    let tree = spec::tree(&doc).expect("the spec holds a tree answer");
    let mut listed: Vec<String> = tree["operations"]
        .as_array()
        .expect("the tree lists operations")
        .iter()
        .map(|n| spec::path_of(n["operation"].as_str().expect("operation")))
        .collect();
    listed.sort();
    let mut documented: Vec<String> = spec::operations(&doc)
        .keys()
        .map(|id| spec::path_of(id))
        .collect();
    documented.sort();
    assert_eq!(listed, tree_leaves);
    assert_eq!(documented, tree_leaves);
    // A group of the clap tree is a collection of the spec (or a bare word the tables retire).
    let collections: Vec<String> = spec::collections(&doc)
        .keys()
        .map(|name| (*name).to_string())
        .collect();
    for collection in &collections {
        assert!(
            tree_groups.contains(collection),
            "the collection `{collection}` is a group of the clap tree"
        );
    }
}

#[test]
fn an_operation_document_says_everything_an_agent_needs() {
    let doc = spec::generate();
    let operations = spec::operations(&doc);
    for (id, node) in &operations {
        assert_eq!(node["kind"], "operation", "{id}");
        for key in [
            "summary",
            "effect",
            "arguments",
            "outputs",
            "examples",
            "input",
        ] {
            assert!(node.get(key).is_some(), "`{id}` has no `{key}`");
        }
        assert!(
            !node["outputs"].as_array().expect("outputs").is_empty(),
            "`{id}` declares no output"
        );
        assert!(
            !node["examples"].as_array().expect("examples").is_empty(),
            "`{id}` has no example"
        );
        for argument in node["arguments"]
            .as_array()
            .expect("arguments")
            .iter()
            .filter(|argument| argument.is_object())
        {
            assert!(
                argument["help"].as_str().is_some_and(|d| !d.is_empty()),
                "`{id}`: argument {} has no help",
                argument["name"]
            );
        }
        // A writing operation declares how a repeat behaves; a read has no idempotency.
        assert_eq!(
            node.get("idempotency").is_some(),
            node["effect"] != "read",
            "`{id}`"
        );
        if let Some(idempotency) = node.get("idempotency") {
            assert!(
                ["replay-safe", "content-keyed", "appends", "once"]
                    .contains(&idempotency.as_str().expect("a word")),
                "`{id}`: {idempotency}"
            );
        }
        for output in node["outputs"].as_array().expect("outputs") {
            assert!(
                output["schemaRef"]
                    .as_str()
                    .is_some_and(|reference| reference.starts_with("#/schemas/")),
                "`{id}`: an output names its schema: {output}"
            );
            assert_eq!(
                output.get("mediaType").is_some(),
                output.get("kind").is_some(),
                "`{id}`: only an artifact has a media type"
            );
        }
    }
    let groups = spec::collections(&doc).len();
    assert!(
        !operations.is_empty() && groups > 0,
        "{} operations, {groups} collections",
        operations.len()
    );
}

/// A row that names an argument by a name it no longer has would leave the argument optional without a word. An argument that
/// several operations share is listed by its name alone.
#[test]
fn every_required_argument_is_one_its_command_has() {
    let doc = spec::generate();
    for (path, names) in spec::REQUIRED {
        let id = spec::op_id(path);
        let operation = spec::operation(&doc, &id).unwrap_or_else(|| panic!("no `{id}`"));
        for name in *names {
            let held = operation["arguments"]
                .as_array()
                .unwrap()
                .iter()
                .find(|argument| argument["name"] == *name || *argument == name)
                .unwrap_or_else(|| panic!("`{path}` has no argument `{name}`"));
            assert!(
                held.is_string() || held["required"] == true,
                "`{path}` {name}"
            );
        }
    }
}

#[test]
fn every_leaf_has_one_facts_row_and_every_row_a_leaf() {
    let problems = canon_cli::spec_facts::check_facts(&cli::command());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The relations the guides' syntax lines are drawn from are the `constraints` of the operation documents: clap's conflicts and groups, and the tables' `requires`.
#[test]
fn the_relations_the_guides_draw_are_the_constraints_of_the_documents() {
    let doc = spec::generate();
    let constraints = |id: &str| {
        spec::operation(&doc, id).unwrap_or_else(|| panic!("no operation `{id}`"))["constraints"]
            .as_array()
            .unwrap_or_else(|| panic!("no constraints on `{id}`"))
            .clone()
    };
    let has = |id: &str, rule: &str, names: &[&str], condition: Option<&str>| {
        constraints(id).iter().any(|c| {
            c["rule"] == rule
                && names.iter().all(|n| {
                    c["names"]
                        .as_array()
                        .is_some_and(|list| list.iter().any(|x| x == n))
                        || c["require"]
                            .as_array()
                            .is_some_and(|list| list.iter().any(|x| x == n))
                        || c["if"]["name"] == *n
                })
                && condition.is_none_or(|n| c["if"]["name"] == n)
        })
    };
    // `scenarios create --change` requires `--flow`: the table says it, clap does not expose it.
    assert!(
        has("scenarios.create", "requires", &["flow"], Some("change")),
        "{:?}",
        constraints("scenarios.create")
    );
    // `--history` and `--plugin` exclude one another on `query`, whichever side declared it.
    assert!(
        has("query", "atMostOne", &["history", "plugin"], None),
        "{:?}",
        constraints("query")
    );
}

/// An embedded schema does not carry its own base URI: the `#/schemas/..` references of a command document
/// resolve against the document (approaches/rust.md section 5), and none of its members is a stray resource.
#[test]
fn no_embedded_schema_names_its_own_base_uri() {
    let doc = spec::generate();
    let mut checked = 0;
    // The schemas live in the `schemas` answers (`{"operation": id, "schemas": true}`); an operation document holds none.
    assert!(
        spec::operations(&doc)
            .values()
            .all(|operation| operation.get("schemas").is_none())
    );
    for (command, answer) in spec::schemas(&doc) {
        for (name, schema) in answer["schemas"]
            .as_object()
            .expect("the schemas of the answer")
        {
            assert!(
                schema.get("$id").is_none()
                    && schema.get("$schema").is_none()
                    && schema.get("$defs").is_none(),
                "`{command}` {name}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "{checked} schemas");
}

#[test]
fn the_spec_carries_what_d2_promises() {
    let doc = spec::generate();
    for key in [
        "_doNotEdit",
        "specVersion",
        "cli",
        "envVars",
        "contract",
        "contractVersion",
        "answers",
        "removed",
        "records",
    ] {
        assert!(doc.get(key).is_some(), "the spec has no `{key}`");
    }
    for legacy in [
        "tree",
        "collections",
        "operations",
        "schemas",
        "errors",
        "warnings",
    ] {
        assert!(
            doc.get(legacy).is_none(),
            "the spec uses the ATIP `answers` array, not legacy top-level `{legacy}`"
        );
    }
    let catalog = &spec::projection().catalog;
    let answers = spec::answers(&doc);
    assert!(!answers.is_empty(), "the spec carries schema answers");
    for entry in answers {
        let args = entry["arguments"]
            .as_object()
            .expect("each answer has an arguments object");
        let answered = catalog
            .schema_answer(args)
            .unwrap_or_else(|e| panic!("catalog failed for {args:?}: {e:?}"));
        assert_eq!(entry["data"], answered, "answer mismatch for {args:?}");
    }
    assert_eq!(doc["cli"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        doc["contract"], "atip/2",
        "the envelope is the contract's, not a canon schema"
    );
    assert!(doc.get("envelopes").is_none() && doc.get("exitTable").is_none());
    let env_names: Vec<&str> = doc["envVars"]
        .as_array()
        .expect("envVars")
        .iter()
        .map(|v| v["name"].as_str().expect("name"))
        .collect();
    for name in ["CANON_ROLE", "CANON_ACTOR", "CANON_SKILLS_SOURCE"] {
        assert!(env_names.contains(&name), "{name} is not in the spec");
    }
    let tree = spec::tree(&doc).expect("tree");
    assert!(
        tree["arguments"]
            .as_array()
            .expect("the tree's shared arguments")
            .iter()
            .any(|o| o["name"] == "as"),
        "the tree defines the inherited --as"
    );
    assert!(
        spec::operations(&doc).values().all(|c| c["arguments"]
            .as_array()
            .is_some_and(|arguments| arguments.iter().any(|a| a == "as" || a["name"] == "as"))),
        "every operation names the inherited --as"
    );
    let registry: Vec<&str> = canon_cli::cli_error::all_codes()
        .iter()
        .map(|info| info.code)
        .collect();
    let errors = spec::errors(&doc).expect("errors");
    let listed: Vec<&str> = errors["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .map(|e| e["code"].as_str().expect("code"))
        .collect();
    assert_eq!(listed, registry);
    for error in errors["errors"].as_array().expect("errors") {
        assert!(
            error["refused"].is_boolean() && error["retryable"].is_boolean(),
            "{error}"
        );
    }
    let kinds: Vec<&str> = doc["records"]["kinds"]
        .as_array()
        .expect("kinds")
        .iter()
        .map(|k| k["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(
        kinds,
        canon_model::envelope::RecordKind::ALL
            .iter()
            .map(|k| k.as_str())
            .collect::<Vec<_>>()
    );
    for entry in doc["records"]["kinds"]
        .as_array()
        .expect("kinds")
        .iter()
        .chain(doc["records"]["families"].as_array().expect("families"))
    {
        let schema = entry["schema"].as_str().expect("schema link");
        assert!(
            repo_root().join(schema).is_file(),
            "{schema} does not exist"
        );
    }
}

/// T5 (env half): every `CANON_*` variable the crates' sources name is in the
/// spec's list or in the internal allowlist, and every spec variable is read.
#[test]
fn every_env_var_the_sources_read_is_in_the_spec_or_the_internal_allowlist() {
    let mut read = BTreeSet::new();
    let crates = repo_root().join("crates");
    let mut files = Vec::new();
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                collect(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    for krate in fs::read_dir(&crates).expect("crates dir") {
        let krate = krate.expect("crate").path();
        collect(&krate.join("src"), &mut files);
        if krate.join("build.rs").is_file() {
            files.push(krate.join("build.rs"));
        }
    }
    for file in files {
        let text = fs::read_to_string(&file).expect("read source");
        // Test modules name variables that are never read for real.
        let live = text
            .split("#[cfg(test)]")
            .next()
            .expect("split yields a piece");
        for (i, _) in live.match_indices("\"CANON_") {
            let rest = &live[i + 1..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            // A name that is a registered code (`CANON_TIMEOUT`) or a reason of one (`CANON_YAML`, the reason of `CONFIG_INVALID`) is not a variable.
            let is_code = canon_cli::cli_error::all_codes()
                .iter()
                .any(|info| info.code == name || info.reasons.iter().any(|r| r.reason == name));
            if rest[name.len()..].starts_with('"') && !is_code {
                read.insert(name);
            }
        }
    }
    let documented: BTreeSet<String> = spec::env_var_names().map(str::to_string).collect();
    let internal: BTreeSet<String> = INTERNAL_ENV
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    assert!(
        documented.is_disjoint(&internal),
        "a variable is both user-facing and internal: {:?}",
        documented.intersection(&internal).collect::<Vec<_>>()
    );
    let unaccounted: Vec<&String> = read
        .iter()
        .filter(|v| !documented.contains(*v) && !internal.contains(*v))
        .collect();
    assert!(
        unaccounted.is_empty(),
        "read under crates/ but neither in the spec nor internal: {unaccounted:?}"
    );
    let unread: Vec<&String> = documented
        .iter()
        .chain(internal.iter())
        .filter(|v| !read.contains(*v))
        .collect();
    assert!(
        unread.is_empty(),
        "named in the spec or the allowlist but never read: {unread:?}"
    );
}

#[test]
fn completion_writes_a_script_for_each_shell() {
    for shell in ["bash", "zsh", "fish"] {
        let out = canon(&["completion", shell]);
        assert!(
            out.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let script = String::from_utf8(out.stdout).expect("a script is text");
        assert!(
            script.contains("canon"),
            "{shell}: the script never names the command"
        );
        assert!(
            script.contains("completion"),
            "{shell}: the script does not complete its own command"
        );
    }
}

#[test]
fn completion_json_is_the_script_in_an_envelope() {
    for shell in ["bash", "zsh", "fish"] {
        let plain = canon(&["completion", shell]);
        let json = canon(&["completion", shell, "--json"]);
        assert!(json.status.success());
        assert!(
            json.stderr.is_empty(),
            "{shell}: JSON mode writes nothing on stderr: {}",
            String::from_utf8_lossy(&json.stderr)
        );
        let body: Value =
            serde_json::from_slice(&json.stdout).expect("stdout is one JSON document");
        assert_eq!(body["meta"]["operation"], "completion");
        assert_eq!(body["data"]["shell"], shell);
        assert_eq!(
            body["data"]["script"].as_str().expect("script"),
            String::from_utf8(plain.stdout).expect("text")
        );
    }
}

#[test]
fn completion_refuses_a_shell_it_does_not_know_and_needs_no_repo() {
    assert_eq!(canon(&["completion", "powershell"]).status.code(), Some(2));
    assert_eq!(canon(&["completion"]).status.code(), Some(2));
    // `canon` is run from an empty temp directory above: no canon.yaml anywhere near it.
    assert!(
        canon(&["completion", "zsh", "--as", "reviewer"])
            .status
            .success()
    );
}
