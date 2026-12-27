//! The server's operations: canon's own, read from its checked-in operation list (`docs/cli/canon.cli.json`) and
//! served by `atip` on HTTP, once per repository under `/repos/<owner>/<name>/v2/`. An operation the list gains is served
//! without a change here.
//!
//! The server's surface differs from the command line in five ways: `repo`, `as` and `branch` are not offered (the path
//! names the repository, `Canon-Role` the role, and records have no branch); an argument that names a file is text, the
//! name of an upload; every write takes `Idempotency-Key`; a server remembers no
//! plan, so a commit names its digest; and the commands of the caller's own machine are not served.

use std::collections::{BTreeMap, BTreeSet};

use atip::{Binding, Catalog};
use canon_model::server::{serves, SURFACE};
use serde_json::{json, Value};

use crate::run::FILE_LIMIT;

const SPEC: &str = include_str!("../../../docs/cli/canon.cli.json");

/// The tool name the server answers as: canon's.
const TOOL: &str = "canon";

/// The arguments of the command line the server never takes.
pub const DROPPED_ARGUMENTS: [&str; 3] = ["repo", "as", "branch"];

/// Arguments that name a path although their values are not typed as one.
const UNTYPED_PATHS: [&str; 3] = ["fileRef", "pointer", "report"];

/// The codes the front answers for any operation, added to each operation's declared ones.
const FRONT_CODES: [&str; 5] = [
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
    "OWNER_DENIED",
    "REPOSITORY_NOT_FOUND",
    "UPSTREAM_UNAVAILABLE",
];

/// What the front has to know of one operation beyond the catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Operation {
    /// Whether it may change the records.
    pub writes: bool,
    /// Whether canon itself takes `idempotencyKey`.
    pub takes_key: bool,
    /// Whether it takes `rev`.
    pub takes_rev: bool,
    /// Whether it binds files, up to the size its `maxArtifactMib` says.
    pub takes_files: bool,
    /// The arguments whose values are paths.
    pub paths: Vec<String>,
}

/// The server's catalog and the facts of its operations.
#[derive(Debug)]
pub struct Served {
    pub catalog: Catalog,
    operations: BTreeMap<String, Operation>,
}

/// The name of an argument entry: an argument object, or the name of a shared or reserved one.
fn name_of(argument: &Value) -> &str {
    argument
        .as_str()
        .or_else(|| argument["name"].as_str())
        .unwrap_or_default()
}

/// The ids in the `operations` list of a tree answer, as `canon schema --json` gives it.
pub(crate) fn operation_ids(tree: &Value) -> BTreeSet<&str> {
    tree["operations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["operation"].as_str())
        .collect()
}

/// The tree answer of the list the server was built with: every operation of canon, served or not.
///
/// # Panics
/// When the operation list the server was built with cannot be read: a bug of the build.
pub(crate) fn listed_tree() -> Value {
    let mut spec: Value =
        serde_json::from_str(SPEC).expect("docs/cli/canon.cli.json is valid JSON");
    spec["answers"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .map(|answer| answer["data"].take())
        .find(|data| data["kind"] == "tree")
        .expect("the operation list holds the tree")
}

/// Drops the arguments the server never takes and makes every path argument text; the names of those that were paths.
fn adapt_arguments(arguments: &mut Vec<Value>) -> Vec<String> {
    arguments.retain(|argument| !DROPPED_ARGUMENTS.contains(&name_of(argument)));
    let mut paths = Vec::new();
    for argument in arguments {
        if argument["valueType"] == json!("path") {
            paths.push(name_of(argument).to_string());
            if let Some(object) = argument.as_object_mut() {
                object.remove("valueType");
            }
        }
    }
    paths
}

/// Adapts one operation document; `shared_paths` are the path arguments of the tree, which operations name.
fn adapt_operation(document: &mut Value, shared_paths: &BTreeSet<String>) -> Operation {
    let mut facts = Operation {
        writes: document["effect"] != json!("read"),
        ..Operation::default()
    };
    if let Some(arguments) = document["arguments"].as_array_mut() {
        facts.paths = adapt_arguments(arguments);
        for argument in arguments.iter() {
            let name = name_of(argument);
            facts.takes_key |= name == "idempotencyKey";
            facts.takes_rev |= name == "rev";
            facts.takes_files |= name == FILE_LIMIT;
            if UNTYPED_PATHS.contains(&name)
                || (argument.is_string() && shared_paths.contains(name))
            {
                facts.paths.push(name.to_string());
            }
        }
        if facts.writes && !facts.takes_key {
            arguments.push(json!("idempotencyKey"));
        }
    }
    // A plan is remembered for a session on its own machine; callers of a server may share a token.
    let remembers = document
        .as_object_mut()
        .is_some_and(|object| object.remove("planMemory").is_some());
    if remembers {
        if let Some(constraints) = document["constraints"].as_array_mut() {
            constraints.push(
                json!({"rule": "requires", "if": {"name": "commit"}, "require": ["planDigest"]}),
            );
        }
    }
    let mut errors: BTreeSet<String> = document["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    errors.extend(FRONT_CODES.iter().map(|code| (*code).to_string()));
    document["errors"] = json!(errors);
    if let Some(examples) = document["examples"].as_array_mut() {
        for example in examples.iter_mut().filter_map(Value::as_object_mut) {
            example.retain(|name, _| !DROPPED_ARGUMENTS.contains(&name.as_str()));
        }
    }
    facts
}

/// The server's rows that canon's error registry does not hold.
fn add_server_codes(registry: &mut Value) {
    let Some(rows) = registry["errors"].as_array_mut() else {
        return;
    };
    for row in crate::errors::CODES {
        if !rows.iter().any(|held| held["code"] == row.code) {
            rows.push(serde_json::to_value(row).expect("a registry row serializes"));
        }
    }
    rows.sort_by(|a, b| a["code"].as_str().cmp(&b["code"].as_str()));
}

impl Served {
    /// The catalog of a server at `version`.
    ///
    /// # Panics
    /// When the operation list the server was built with cannot be read: a bug of the build.
    pub fn new(version: &str) -> Served {
        let mut spec: Value =
            serde_json::from_str(SPEC).expect("docs/cli/canon.cli.json is valid JSON");
        let answers = spec["answers"]
            .as_array_mut()
            .expect("the operation list holds answers");
        let mut catalog = Catalog::new(TOOL, version);
        let mut operations = BTreeMap::new();
        // the tree comes first: the operations name its shared arguments
        let mut shared_paths = BTreeSet::new();
        for answer in answers.iter_mut() {
            let data = &mut answer["data"];
            if data["kind"] == "tree" {
                if let Some(arguments) = data["arguments"].as_array_mut() {
                    shared_paths.extend(adapt_arguments(arguments));
                }
                data["surface"] = json!(SURFACE);
                catalog.insert(data.take());
            }
        }
        for answer in answers {
            let mut data = answer["data"].take();
            match data["kind"].as_str() {
                Some("operation") => {
                    let id = data["operation"].as_str().unwrap_or_default().to_string();
                    if !serves(&id) {
                        continue;
                    }
                    operations.insert(id, adapt_operation(&mut data, &shared_paths));
                }
                Some("errors") => add_server_codes(&mut data),
                Some("schemas") if !serves(data["operation"].as_str().unwrap_or_default()) => {
                    continue;
                }
                _ => {}
            }
            catalog.insert(data);
        }
        // `project` leaves out what is not in `operations`; the derived `Input` follows the adapted arguments
        let inputs: Vec<(String, Value)> = catalog
            .operations
            .iter()
            .map(|(id, document)| (id.clone(), catalog.input_schema(document)))
            .collect();
        for (id, input) in inputs {
            if let Some(schemas) = catalog.schemas.get_mut(&id) {
                schemas["schemas"]["Input"] = input;
            }
        }
        let catalog = catalog.project(Binding::Http, false);
        Served {
            catalog,
            operations,
        }
    }

    /// The facts of the served operation `id`.
    pub fn operation(&self, id: &str) -> Option<&Operation> {
        self.operations.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_serves_canon_s_operations_without_the_arguments_of_a_machine() {
        let served = Served::new("9.9.9");
        for id in [
            "status",
            "briefs.get",
            "briefs.check",
            "briefs.approve",
            "reviews.brief",
            "reviews.scenario",
            "findings.create",
            "findings.close",
            "evidence.add",
            "gate.check",
            "workflows.done",
        ] {
            assert!(served.operation(id).is_some(), "{id}");
            assert!(served.catalog.operations.contains_key(id), "{id}");
        }
        for id in ["init", "remote.sync", "skills.get", "schema"] {
            assert!(!served.catalog.operations.contains_key(id), "{id}");
        }
        for (id, document) in &served.catalog.operations {
            for argument in served.catalog.full_arguments(document) {
                assert!(!DROPPED_ARGUMENTS.contains(&name_of(&argument)), "{id}");
                assert_ne!(argument["valueType"], "path", "{id}");
            }
        }
        // canon's own list says that these remember the plan they showed
        for id in ["findings.settle", "workflows.retire"] {
            let document = &served.catalog.operations[id];
            assert!(document.get("planMemory").is_none(), "{id}");
            assert!(
                document["constraints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|rule| rule["if"]["name"] == "commit"
                        && rule["require"] == json!(["planDigest"])),
                "{id}"
            );
        }
        let evidence = served.operation("evidence.add").expect("served");
        assert!(evidence.writes && evidence.takes_rev && evidence.takes_key);
        assert!(evidence.paths.iter().any(|name| name == "report"));
        assert!(evidence.paths.iter().any(|name| name == "artifact"));
        let paths = served.catalog.openapi()["paths"]
            .as_object()
            .map_or_default(|paths| paths.keys().cloned().collect::<Vec<_>>());
        assert!(
            paths.iter().any(|path| path == "/v2/reviews/scenario"),
            "{paths:?}"
        );
        assert!(
            paths.iter().any(|path| path == "/v2/findings/{id}/close"),
            "{paths:?}"
        );
    }
}
