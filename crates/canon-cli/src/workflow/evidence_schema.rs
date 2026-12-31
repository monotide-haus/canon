//! The JSON Schema an `artifact` evidence names (`evidence.schema`, 0.62): one file of the repository, draft 2020-12 in
//! JSON, that refers to nothing outside itself. canon reads that one file: it fetches nothing and follows no other
//! path, whatever resolvers the `jsonschema` crate is built with.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

/// The one dialect canon reads, with or without a trailing `#`.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// One schema file, read once.
#[derive(Debug, Clone)]
pub struct EvidenceSchema {
    /// The digest of its bytes; `None` when the path names no readable file inside the repository.
    pub digest: Option<String>,
    /// The compiled schema, or why the file is not one canon takes.
    pub compiled: Result<Arc<jsonschema::Validator>, String>,
}

impl EvidenceSchema {
    /// The schema `path` (relative to the repository) names.
    pub fn load(repo: &Path, path: &str) -> Self {
        let unreadable = |why: String| Self {
            digest: None,
            compiled: Err(why),
        };
        if !super::artifact::fits_path(path) {
            return unreadable(format!(
                "`{path}` is not a path inside the repository: give it relative to the repository root, without `..`"
            ));
        }
        let bytes = match super::artifact::read_confined_file(repo, path) {
            Ok(bytes) => bytes,
            Err(e) => {
                return unreadable(format!(
                    "`{path}` names no readable file inside the repository: {e}"
                ));
            }
        };
        Self {
            digest: Some(super::define::digest(&bytes)),
            compiled: compile(&bytes)
                .map(Arc::new)
                .map_err(|why| format!("`{path}` {why}")),
        }
    }
}

/// Every retrieval is refused: a schema refers only to its own file.
struct NoRetrieval;

impl jsonschema::Retrieve for NoRetrieval {
    fn retrieve(
        &self,
        uri: &jsonschema::Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err(format!(
            "canon fetches nothing: `{}` lies outside the schema file",
            uri.as_str()
        )
        .into())
    }
}

fn compile(bytes: &[u8]) -> Result<jsonschema::Validator, String> {
    let schema: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("is not a JSON Schema written in JSON: {e}"))?;
    check_self_contained(&schema)?;
    jsonschema::draft202012::meta::validate(&schema).map_err(|e| {
        format!(
            "is not a valid draft 2020-12 schema: at {}: {e}",
            place(e.instance_path().as_str())
        )
    })?;
    jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .should_validate_formats(false)
        .with_retriever(NoRetrieval)
        .build(&schema)
        .map_err(|e| format!("cannot be compiled: {e}"))
}

/// The resources a schema file declares and the references it makes.
#[derive(Default)]
struct Found {
    /// The URI of the file's root and of every `$id` in it, without fragment.
    resources: BTreeSet<String>,
    /// Each `$ref` and `$dynamicRef` as written, with the resource it names.
    references: Vec<(String, String)>,
}

/// Refused: another dialect than draft 2020-12, or a reference to anything the file does not declare itself (another
/// file, a URL, a published meta-schema).
fn check_self_contained(schema: &Value) -> Result<(), String> {
    let root = jsonschema::uri::from_str("json-schema:///").map_err(|e| e.to_string())?;
    let mut found = Found::default();
    found.resources.insert(without_fragment(root.as_str()));
    walk(schema, &root, &mut found)?;
    match found
        .references
        .iter()
        .find(|(_, target)| !found.resources.contains(target))
    {
        Some((written, _)) => Err(format!(
            "refers to `{written}`, outside its own file: a schema refers only to itself"
        )),
        None => Ok(()),
    }
}

fn without_fragment(uri: &str) -> String {
    uri.split('#').next().unwrap_or_default().to_string()
}

fn walk(value: &Value, base: &jsonschema::Uri<String>, found: &mut Found) -> Result<(), String> {
    let map = match value {
        Value::Object(map) => map,
        Value::Array(items) => {
            for item in items {
                walk(item, base, found)?;
            }
            return Ok(());
        }
        _ => return Ok(()),
    };
    let resolve = |base: &jsonschema::Uri<String>, reference: &str| {
        jsonschema::uri::resolve_against(&base.borrow(), reference).map_err(|e| {
            format!("holds `{reference}`, which is not a reference canon can read: {e}")
        })
    };
    let owned;
    let base = match map.get("$id").and_then(Value::as_str) {
        Some(id) => {
            owned = resolve(base, id.split('#').next().unwrap_or_default())?;
            found.resources.insert(without_fragment(owned.as_str()));
            &owned
        }
        None => base,
    };
    for (key, child) in map {
        match (key.as_str(), child) {
            // Values, not schemas: a `$ref` inside them refers to nothing.
            ("const" | "enum" | "default" | "examples", _) => {}
            ("$schema", Value::String(dialect)) if dialect.trim_end_matches('#') != DIALECT => {
                return Err(format!(
                    "declares the dialect `{dialect}`: canon reads draft 2020-12 (`{DIALECT}`) only"
                ));
            }
            ("$ref" | "$dynamicRef", Value::String(reference)) => {
                let target = resolve(base, reference)?;
                found
                    .references
                    .push((reference.clone(), without_fragment(target.as_str())));
            }
            // Maps whose keys are names, so a property may be called `default` or `$ref`.
            (
                "properties" | "patternProperties" | "$defs" | "definitions" | "dependentSchemas",
                Value::Object(named),
            ) => {
                for schema in named.values() {
                    walk(schema, base, found)?;
                }
            }
            _ => walk(child, base, found)?,
        }
    }
    Ok(())
}

fn place(pointer: &str) -> String {
    if pointer.is_empty() {
        "the top level".to_string()
    } else {
        format!("`{pointer}`")
    }
}

/// Why `document` does not match, `None` when it does: up to three places, each the JSON Pointer in the document and the
/// broken rule. The document's values are not repeated.
pub fn mismatch(validator: &jsonschema::Validator, document: &Value) -> Option<String> {
    let found: Vec<String> = validator
        .iter_errors(document)
        .take(3)
        .map(|error| {
            format!(
                "at {}: {} (rule `{}`)",
                place(error.instance_path().as_str()),
                error.masked(),
                error.schema_path().as_str()
            )
        })
        .collect();
    (!found.is_empty()).then(|| found.join("; "))
}
