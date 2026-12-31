//! `fields` of the outputs that declare field selection (ATIP-0029, ATIP-0030).
//!
//! `findings list`, `divergences list`, `query`, `export`, `status` and `context` take `--fields <FIELDS>`: a
//! comma list of field paths their operation document declares (`outputs[].fields`). Canon declares each output in
//! one row of [`OUTPUTS`] (where the records are, which paths are always kept) and reads the selectable paths off the
//! record schema of the report itself ([`resolve`]), so the declaration cannot name a member the report lacks.
//! `tests/atip_paging_fields.rs` holds every declaration to the catalog rules (projectable cut nodes, every path a
//! member of the record schema).
//!
//! A selection is made once per run ([`select`], or [`choose`] for a command that projects more than the envelope's
//! `data`): `atip::fields::Declared::select` refuses a path the declaration does not hold (`INPUT_INVALID`, `field`
//! `/fields/<index>`, `expected` the selectable paths) and otherwise the selection becomes the run's projection
//! (`atip::fields::Plan`). The envelope ([`crate::json_out`]) projects the records of `data` after the report is
//! serialized, and puts the kept paths in `meta.fields`. Paths are the record's own keys, spelled once: there is no
//! camelCase or snake_case alias.

use std::sync::Mutex;

use atip::doc::Fields;
use atip::fields::{Declared, FieldPath, Plan};
use serde_json::{Map, Value};

use crate::cli_error::CliError;

/// One output that declares `fields`.
#[derive(Debug)]
pub struct Output {
    pub command: &'static str,
    /// The name of the report schema of the output.
    pub report: &'static str,
    /// RFC 6901 pointer of the record array in `data`; `""` when `data` is the record.
    pub records: &'static str,
    /// The members of a record that every answer keeps.
    pub keep: &'static [&'static str],
    /// Members selectable only by their children (`inputs` of `status`: `inputs.digest` alone is what a dashboard copies): each is
    /// replaced in the selectable paths by `<member>.<child>` for its children.
    pub split: &'static [(&'static str, &'static [&'static str])],
}

/// The state members a report of a command that carries state may hold at its root ([`crate::json_out::state_properties`]).
const STATE: &[&str] = &["unchanged", "waitingOn", "nextOmitted"];

/// The outputs with `fields`: one per command, three for `export`.
pub const OUTPUTS: &[Output] = &[
    Output {
        command: "board",
        report: "BoardReport",
        records: "",
        keep: &[],
        split: &[],
    },
    Output {
        command: "board",
        report: "PortfolioBoardReport",
        records: "",
        keep: &[],
        split: &[],
    },
    Output {
        command: "context",
        report: "ContextReport",
        records: "",
        keep: &[],
        split: &[],
    },
    Output {
        command: "divergences list",
        report: "DivergenceListReport",
        records: "/items",
        keep: &["id", "projectId", "scenarioId"],
        split: &[],
    },
    // `export` answers one of three shapes, each its own output with its own `fields` (spec 6.10): the manifest has records to cut,
    // the other two are their own record, like `status`.
    Output {
        command: "export",
        report: "ExportReport",
        records: "/records",
        keep: &[],
        split: &[],
    },
    Output {
        command: "export",
        report: "ExportWrittenReport",
        records: "",
        keep: STATE,
        split: &[],
    },
    Output {
        command: "export",
        report: "ExportPreviewReport",
        records: "",
        keep: STATE,
        split: &[],
    },
    Output {
        command: "findings list",
        report: "FindingListReport",
        records: "/items",
        keep: &["id", "round", "seq"],
        split: &[],
    },
    Output {
        command: "query",
        report: "QueryReport",
        records: "/records",
        keep: &[],
        split: &[],
    },
    Output {
        command: "skills list",
        report: "GuideList",
        records: "/items",
        keep: &["id"],
        split: &[],
    },
    // `status` is its own record, so the members every write adds to its report stay whatever is selected.
    Output {
        command: "status",
        report: "StatusReport",
        records: "",
        keep: STATE,
        split: &[("inputs", &["digest", "files"])],
    },
];

/// An output's declaration with the schemas it was read from.
#[derive(Debug)]
pub struct Resolved {
    /// What the operation document publishes.
    pub fields: Fields,
    pub declared: Declared,
}

/// The schema `node` stands for in `schemas`: itself, or the schema its `$ref` (`#/schemas/<Name>`) names.
fn deref<'a>(schemas: &'a Map<String, Value>, node: &'a Value) -> &'a Value {
    match node["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/schemas/"))
    {
        Some(name) => schemas
            .get(name)
            .map_or(node, |schema| deref(schemas, schema)),
        None => node,
    }
}

/// The member names of the record at `records` (an RFC 6901 pointer through object members, the array of records at its
/// end) of the schema `name` in `schemas`, in the order the schema declares them.
fn member_names(schemas: &Map<String, Value>, name: &str, records: &str) -> Vec<String> {
    let Some(mut node) = schemas.get(name).map(|schema| deref(schemas, schema)) else {
        return Vec::new();
    };
    for member in records.split('/').skip(1) {
        node = deref(schemas, &node["properties"][member]);
    }
    if node["type"] == "array" || node.get("items").is_some() {
        node = deref(schemas, &node["items"]);
    }
    node["properties"]
        .as_object()
        .map_or_else(Vec::new, |properties| properties.keys().cloned().collect())
}

/// The declaration of `output`: the members of its record schema, but the kept ones, are the selectable paths.
///
/// # Errors
/// When the report has no schema, or a kept member is not one the record declares: a defect of [`OUTPUTS`].
pub fn resolve(output: &Output) -> Result<Resolved, String> {
    let report = crate::reports::rows_of(output.command)
        .find(|row| row.name() == output.report)
        .ok_or_else(|| format!("`{}` has no report `{}`", output.command, output.report))?
        .schema();
    resolve_with(output, report.schema)
}

/// [`resolve`] against `schema`, the output's report schema already built.
fn resolve_with(output: &Output, schema: Value) -> Result<Resolved, String> {
    let mut schemas = Map::new();
    atip::project::add_schema(&mut schemas, output.report, schema)?;
    let members = member_names(&schemas, output.report, output.records);
    if let Some(missing) = output
        .keep
        .iter()
        .find(|name| !members.iter().any(|member| member == *name))
    {
        return Err(format!(
            "`{}` keeps `{missing}`, which its record does not declare",
            output.command
        ));
    }
    let spell = |name: &str| {
        FieldPath::parse(name).map_or_else(|_| name.to_string(), |path| path.to_string())
    };
    let paths: Vec<String> = members
        .iter()
        .filter(|member| !output.keep.contains(&member.as_str()))
        .flat_map(
            |member| match output.split.iter().find(|(name, _)| name == member) {
                Some((name, children)) => children
                    .iter()
                    .map(|child| spell(&format!("{name}.{child}")))
                    .collect::<Vec<_>>(),
                None => vec![spell(member)],
            },
        )
        .collect();
    let keep: Vec<String> = output.keep.iter().map(|name| spell(name)).collect();
    let fields = Fields {
        records: output.records.to_string(),
        paths,
        keep,
        default: Vec::new(),
    };
    let declared = Declared::of_output(&fields, &schemas, &atip::doc::schema_ref(output.report))
        .map_err(|error| error.to_string())?;
    Ok(Resolved { fields, declared })
}

/// Whether the output named `report` of `command` declares `fields`: its operation document then lists the selectable
/// paths, read off the report's schema, so even a catalog that holds no other report schema builds this one.
pub fn declares(command: &str, report: &str) -> bool {
    OUTPUTS
        .iter()
        .any(|output| output.command == command && output.report == report)
}

/// The `fields` the operation document of `command` publishes for the output named `report`, when it declares one, read off
/// `schema`, the report's schema.
///
/// # Panics
/// When [`OUTPUTS`] is wrong for the report (`tests/atip_paging_fields.rs` finds it first).
pub fn doc_for(command: &str, report: &str, schema: &Value) -> Option<Fields> {
    let output = OUTPUTS
        .iter()
        .find(|output| output.command == command && output.report == report)?;
    Some(
        resolve_with(output, schema.clone())
            .unwrap_or_else(|problem| panic!("the `fields` of `canon {command}`: {problem}"))
            .fields,
    )
}

/// What a run projects: the plan of the projection (the kept paths), which `meta.fields` lists.
#[derive(Debug, Clone)]
pub struct Active {
    pub projection: Plan,
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

/// Forgets the projection of an element of a batch: the next one has its own `--fields` or none (`export` is a write).
pub(crate) fn forget() {
    ACTIVE
        .lock()
        .expect("the projection slot is not poisoned")
        .take();
}

/// The projection this run applies to the `data` of its envelope, if `--fields` was given.
pub fn active() -> Option<Active> {
    ACTIVE
        .lock()
        .expect("the projection slot is not poisoned")
        .clone()
}

/// A valid `--fields` selection of `command`'s output, not yet applied to the envelope.
#[derive(Debug, Clone)]
pub struct Chosen {
    active: Active,
}

impl Chosen {
    /// The kept paths, each in its one spelling: what `meta.fields` lists.
    pub fn paths(&self) -> Vec<String> {
        self.active.projection.meta_fields().unwrap_or_default()
    }

    /// Projects the records of `data` (a report as a JSON value), for a command that writes the report itself.
    pub fn apply(&self, data: &mut Value) {
        self.active.projection.apply(data);
    }

    /// Makes this the projection of the run's envelope: its `data` is projected and `meta.fields` lists the kept paths.
    pub fn activate(&self) {
        *ACTIVE.lock().expect("the projection slot is not poisoned") = Some(self.active.clone());
    }
}

/// Reads and checks `raw`, the value of `--fields` (`None` when it was not given), against the declaration of `command`.
/// `hint` adds what the caller knows about this call to the refusal's hint.
///
/// # Errors
/// `INPUT_INVALID`, `field` `/fields/<index>`, `expected` the selectable paths, for an item that is not a path or names a
/// path the command does not declare or always keeps.
pub fn choose(
    command: &str,
    raw: Option<&str>,
    hint: Option<&str>,
) -> Result<Option<Chosen>, CliError> {
    choose_output(command, None, raw, hint)
}

/// [`choose`] against the output named `report` of a command that has several (`export`): `--fields` is read against
/// the output the invocation selects (spec 6.10). `None` is the command's first output.
///
/// # Errors
/// As [`choose`].
pub fn choose_output(
    command: &str,
    report: Option<&str>,
    raw: Option<&str>,
    hint: Option<&str>,
) -> Result<Option<Chosen>, CliError> {
    // No selection is made without `--fields`: the declaration has no default (`Fields::default` is empty).
    let Some(raw) = raw else { return Ok(None) };
    let Some(output) = OUTPUTS.iter().find(|output| {
        output.command == command && report.is_none_or(|report| output.report == report)
    }) else {
        return Ok(None);
    };
    let resolved = resolve(output)
        .unwrap_or_else(|problem| panic!("the `fields` of `canon {command}`: {problem}"));
    let requested = atip::fields::split_list(raw);
    let selection = resolved
        .declared
        .select(Some(requested.as_slice()))
        .map_err(|error| refusal(command, error, hint))?;
    Ok(selection.map(|selection| {
        let projection = Plan::new(
            &crate::spec::projection().catalog,
            &crate::spec::op_id(command),
            output.records,
            Some(&resolved.declared),
            Some(&selection),
            None,
        );
        Chosen {
            active: Active { projection },
        }
    }))
}

/// [`choose`], and the run's projection when `--fields` was given.
pub fn select(command: &str, raw: Option<&str>, hint: Option<&str>) -> Result<(), CliError> {
    if let Some(chosen) = choose(command, raw, hint)? {
        chosen.activate();
    }
    Ok(())
}

/// The crate's refusal of a selection, with canon's hint.
fn refusal(command: &str, error: CliError, hint: Option<&str>) -> CliError {
    let mut text = format!(
        "--fields takes a comma list of the paths `canon schema {} --json` declares under outputs[].fields.paths; a path is the record's own key, written as it is",
        crate::spec::op_id(command)
    );
    if let Some(hint) = hint {
        text.push_str("; ");
        text.push_str(hint);
    }
    error.hint(atip::Hint::text(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_output_resolves_and_keeps_its_kept_paths_out_of_the_selectable_ones() {
        for output in OUTPUTS {
            let resolved = resolve(output).unwrap_or_else(|problem| panic!("{problem}"));
            assert!(!resolved.fields.paths.is_empty(), "{}", output.command);
            for kept in &resolved.fields.keep {
                assert!(
                    !resolved.fields.paths.contains(kept),
                    "{}: {kept}",
                    output.command
                );
            }
        }
    }

    #[test]
    fn a_path_in_the_old_case_style_is_refused_and_the_refusal_lists_the_declared_paths() {
        let refused = choose("findings list", Some("resolution_sha"), None)
            .expect_err("snake_case is not a path of a report");
        assert_eq!(refused.code(), "INPUT_INVALID");
        assert_eq!(refused.field_pointer(), Some("/fields/0"));
        assert!(
            refused
                .expected_values()
                .iter()
                .any(|path| path == "resolutionSha")
        );
        assert!(
            choose("findings list", Some("resolutionSha,summary"), None)
                .expect("declared")
                .is_some()
        );
    }
}
