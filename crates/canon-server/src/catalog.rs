//! The server's `atip/2` catalog on the HTTP binding, surface `v1`: the singleton `server`, the collection
//! `repositories` (`get`, and the action `archive` on an item) and the collection `tokens` (`create`).
//!
//! | operation | route |
//! | --- | --- |
//! | `server.get` | `GET /v1/server` |
//! | `repositories.get` | `GET /v1/repositories/{id}` |
//! | `repositories.archive` | `POST /v1/repositories/{id}/archive` |
//! | `tokens.create` | `POST /v1/tokens` |

use std::collections::BTreeMap;

use atip::doc::{
    Argument, ArgumentItem, Binding, CollectionDoc, Effect, Idempotency, InputDoc, Level, On,
    OperationDoc, Output, SchemasDoc, TreeDoc, TreeEntry,
};
use atip::input::Spec;
use atip::Catalog;
use serde_json::{json, Map, Value};

/// The tool name the server answers as.
pub const TOOL: &str = "canon-server";

/// The largest body the server reads.
const MAX_BYTES: u64 = 16 * 1024;

/// A records repository id, `<owner>:<name>` in Forgejo's lowercase name characters.
const REPOSITORY_PATTERN: &str = "^[a-z0-9._-]+:[a-z0-9._-]+$";

/// One operation of the server: its document and its full typed argument set.
#[derive(Debug, Clone)]
pub struct Operation {
    pub doc: OperationDoc,
    pub arguments: Vec<Argument>,
    schemas: Map<String, Value>,
}

struct Shape<'a> {
    id: &'a str,
    summary: &'a str,
    effect: Effect,
    idempotency: Option<Idempotency>,
    on: Option<On>,
    errors: &'a [&'a str],
    output: &'a str,
    schema: Value,
    example: Map<String, Value>,
}

fn operation(shape: Shape<'_>, items: Vec<ArgumentItem>, arguments: Vec<Argument>) -> Operation {
    let mut schemas = Map::new();
    schemas.insert(shape.output.to_string(), shape.schema);
    let doc = OperationDoc {
        operation: shape.id.to_string(),
        summary: shape.summary.to_string(),
        effect: shape.effect,
        on: shape.on,
        idempotency: shape.idempotency,
        effect_note: None,
        plan_memory: None,
        monitor: None,
        arguments: items,
        constraints: Vec::new(),
        validators: Vec::new(),
        errors: shape
            .errors
            .iter()
            .map(|code| (*code).to_string())
            .collect(),
        outputs: vec![Output::report(shape.output)],
        input: InputDoc {
            max_bytes: MAX_BYTES,
            batch: false,
            max_items: None,
        },
        examples: vec![shape.example],
        extensions: BTreeMap::new(),
    };
    Operation {
        doc,
        arguments,
        schemas,
    }
}

fn object(required: &[&str], properties: Value) -> Value {
    json!({"type": "object", "required": required, "properties": properties, "additionalProperties": false})
}

fn item_id() -> (Vec<ArgumentItem>, Vec<Argument>) {
    let id = atip::input::reserved_in("id", true, false).expect("id is a reserved argument");
    (vec![ArgumentItem::Named("id".into())], vec![id])
}

fn example(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.clone()))
        .collect()
}

/// The four operations, in tree order.
pub fn operations() -> Vec<Operation> {
    let server = operation(
        Shape {
            id: "server.get",
            summary: "Show the server: its version, the layout versions and surface it speaks, and Forgejo's version",
            effect: Effect::Read,
            idempotency: None,
            on: None,
            errors: &["UPSTREAM_UNAVAILABLE"],
            output: "Server",
            schema: object(
                &["id", "version", "layout", "surface", "forgejoVersion"],
                json!({"id": {"const": "server"}, "version": {"type": "string"}, "layout": {"type": "array", "items": {"type": "integer"}}, "surface": {"type": "string"}, "forgejoVersion": {"type": "string"}}),
            ),
            example: Map::new(),
        },
        Vec::new(),
        Vec::new(),
    );
    let (items, arguments) = item_id();
    let get = operation(
        Shape {
            id: "repositories.get",
            summary: "Show a records repository: its default branch, layout, protection rules and git URL",
            effect: Effect::Read,
            idempotency: None,
            on: None,
            errors: &["REPOSITORY_NOT_FOUND", "UPSTREAM_UNAVAILABLE"],
            output: "Repository",
            schema: object(
                &["id", "defaultBranch", "layout", "exists", "protections", "gitUrl"],
                json!({
                    "id": {"type": "string"},
                    "defaultBranch": {"type": "string"},
                    "layout": {"type": ["integer", "null"]},
                    "exists": {"type": "boolean"},
                    "protections": object(&["default", "progress", "records"], json!({"default": {"type": "boolean"}, "progress": {"type": "boolean"}, "records": {"type": "boolean"}})),
                    "gitUrl": {"type": "string"}
                }),
            ),
            example: example(&[("id", json!("acme:widget"))]),
        },
        items,
        arguments,
    );
    let (items, arguments) = item_id();
    let archive = operation(
        Shape {
            id: "repositories.archive",
            summary: "Make a records repository read-only with an organization administrator's Forgejo token; nothing is deleted",
            effect: Effect::Destructive,
            idempotency: Some(Idempotency::ReplaySafe),
            on: Some(On::Item),
            errors: &["AUTHENTICATION_REQUIRED", "OWNER_DENIED", "REPOSITORY_NOT_FOUND", "UPSTREAM_UNAVAILABLE"],
            output: "Archived",
            schema: object(&["id", "archived"], json!({"id": {"type": "string"}, "archived": {"const": true}})),
            example: example(&[("id", json!("acme:widget"))]),
        },
        items,
        arguments,
    );
    let repository = Argument {
        required: true,
        domain: Some(json!({"pattern": REPOSITORY_PATTERN})),
        ..Argument::new("repository", "The records repository, `<owner>:<name>`")
    };
    let default_branch = Argument::new(
        "defaultBranch",
        "The default branch of the product repository; an organization administrator's request that makes the records repository needs it",
    );
    let create_arguments = vec![repository, default_branch];
    let create = operation(
        Shape {
            id: "tokens.create",
            summary: "Exchange a CI identity token or an organization administrator's Forgejo token for a token narrowed to one records repository",
            effect: Effect::Write,
            idempotency: Some(Idempotency::Appends),
            on: None,
            errors: &["AUTHENTICATION_REQUIRED", "OWNER_DENIED", "REPOSITORY_CONFLICT", "REPOSITORY_NOT_FOUND", "UPSTREAM_UNAVAILABLE"],
            output: "Token",
            schema: object(
                &["id", "token", "account", "repository", "expiresAt"],
                json!({"id": {"type": "string"}, "token": {"type": "string"}, "account": {"type": "string"}, "repository": {"type": "string"}, "expiresAt": {"type": "string", "format": "date-time"}}),
            ),
            example: example(&[("repository", json!("acme:widget"))]),
        },
        create_arguments.iter().cloned().map(|argument| ArgumentItem::Defined(Box::new(argument))).collect(),
        create_arguments,
    );
    vec![get, archive, server, create]
}

fn entry(doc: &OperationDoc) -> TreeEntry {
    TreeEntry {
        operation: doc.operation.clone(),
        summary: doc.summary.clone(),
        effect: doc.effect,
        on: doc.on,
    }
}

fn collection(
    name: &str,
    summary: &str,
    singleton: bool,
    item: &str,
    operations: &[Operation],
) -> CollectionDoc {
    CollectionDoc {
        collection: name.to_string(),
        summary: summary.to_string(),
        parent: None,
        singleton,
        item: Some(atip::doc::schema_ref(item)),
        query: None,
        operations: operations
            .iter()
            .filter(|operation| operation.doc.operation.split('.').next() == Some(name))
            .map(|operation| entry(&operation.doc))
            .collect(),
        extensions: BTreeMap::new(),
    }
}

fn value(document: &impl serde::Serialize) -> Value {
    serde_json::to_value(document).expect("a catalog document serializes")
}

/// The server's catalog and its operations.
#[derive(Debug)]
pub struct Served {
    pub catalog: Catalog,
    pub operations: Vec<Operation>,
}

impl Served {
    /// The catalog of the server at `version`.
    pub fn new(version: &str) -> Served {
        let operations = operations();
        let collections = vec![
            collection(
                "repositories",
                "The records repositories of the served owners",
                false,
                "Repository",
                &operations,
            ),
            collection("server", "This server", true, "Server", &operations),
            collection(
                "tokens",
                "Tokens narrowed to one records repository",
                false,
                "Token",
                &operations,
            ),
        ];
        let tree = TreeDoc {
            binding: Binding::Http,
            level: Level::L1,
            surface: canon_model::remote::SURFACE.to_string(),
            arguments: Vec::new(),
            collections: collections.clone(),
            query: None,
            operations: operations
                .iter()
                .map(|operation| TreeEntry {
                    operation: operation.doc.operation.clone(),
                    summary: operation.doc.summary.clone(),
                    effect: operation.doc.effect,
                    on: operation.doc.on,
                })
                .collect(),
            extensions: BTreeMap::new(),
        };
        let mut catalog = Catalog::new(TOOL, version);
        catalog.insert(value(&tree));
        for collection in &collections {
            catalog.insert(value(collection));
        }
        for operation in &operations {
            catalog.insert(value(&operation.doc));
        }
        for operation in &operations {
            let doc = value(&operation.doc);
            let mut schemas = operation.schemas.clone();
            schemas.insert("Input".into(), catalog.input_schema(&doc));
            catalog.insert(value(&SchemasDoc {
                operation: operation.doc.operation.clone(),
                schemas,
                rejects: Vec::new(),
            }));
        }
        catalog.insert(atip::doc::errors_doc(crate::errors::CODES));
        catalog.insert(atip::doc::warnings_doc(&[]));
        Served {
            catalog,
            operations,
        }
    }

    /// The validation spec of the operation `id`.
    ///
    /// # Panics
    /// When `id` is not an operation of the server: the caller holds an id the catalog framed.
    pub fn spec(&self, id: &str) -> Spec<'_> {
        let operation = self
            .operations
            .iter()
            .find(|operation| operation.doc.operation == id)
            .unwrap_or_else(|| panic!("{id} is no operation of the server"));
        Spec {
            operation: &operation.doc.operation,
            arguments: &operation.arguments,
            constraints: &operation.doc.constraints,
            input: operation.doc.input,
            errors: crate::errors::CODES,
            catalog: &self.catalog,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_operations_have_the_routes_of_the_brief() {
        let served = Served::new("0.0.0");
        let route = |id: &str| {
            served
                .catalog
                .route_template(served.catalog.operation(id).unwrap())
        };
        assert_eq!(route("server.get"), "/v1/server");
        assert_eq!(route("repositories.get"), "/v1/repositories/{id}");
        assert_eq!(
            route("repositories.archive"),
            "/v1/repositories/{id}/archive"
        );
        assert_eq!(route("tokens.create"), "/v1/tokens");
    }

    #[test]
    fn every_operation_is_reached_by_its_route() {
        let served = Served::new("0.0.0");
        for (path, id) in [
            ("/v1/server", "server.get"),
            ("/v1/repositories/acme:widget", "repositories.get"),
            (
                "/v1/repositories/acme:widget/archive",
                "repositories.archive",
            ),
            ("/v1/tokens", "tokens.create"),
        ] {
            let atip::http::Target::Route(route) = atip::http::resolve(&served.catalog, "", path)
            else {
                panic!("{path} names no route")
            };
            assert!(
                route
                    .operations
                    .iter()
                    .any(|operation| operation["operation"] == id),
                "{path} reaches {id}"
            );
        }
    }
}
