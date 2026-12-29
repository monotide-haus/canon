//! What a caller may run, and which paths it may name.

use std::path::{Component, Path};

use canon_model::paths;
use serde_json::{Map, Value};

use super::answer::{given, text};
use super::refusal::{denied, invalid};
use super::{Acting, Invocation, Kind, Placed, ROLES, UPLOAD_ARGUMENTS};
use crate::catalog::Operation;
use crate::errors::error;

/// Whether the call may be made by this caller at all, before anything is read.
pub(crate) fn permit(call: &Invocation<'_>, facts: &Operation) -> Result<(), atip::Error> {
    if !call.caller.may(call.repository) {
        return Err(denied("the caller is not allowed this repository"));
    }
    let (actor, role) = match (call.caller.kind, call.acting) {
        (Kind::Person, Acting::Person) => {
            let approval = call.operation == "briefs.approve" && call.caller.may_approve;
            return if facts.writes && !approval {
                Err(denied("a person approves briefs and writes nothing else"))
            } else {
                Ok(())
            };
        }
        (Kind::Person, Acting::Agent { .. }) => {
            return Err(denied("a person's sign-on is taken by the web pages only"))
        }
        (_, Acting::Person) => return Err(denied("only a signed-on person acts as a person")),
        (_, Acting::Agent { actor, role, .. }) => (actor, role),
    };
    if facts.writes && !call.caller.may_write {
        return Err(denied("this token reads only"));
    }
    if call.caller.kind == Kind::Ci
        && facts.writes
        && !matches!(
            call.operation,
            "evidence.add" | "evidence.add-all" | "ci-runs.add"
        )
    {
        return Err(denied(
            "a CI identity reads, asks the gate, adds evidence and records CI runs",
        ));
    }
    // canon takes a write without a role for a person's own; a read without one shows what every role would see
    if !role.map_or(!facts.writes, |role| ROLES.contains(&role)) {
        return Err(error(
            "ROLE_INVALID",
            "name a role: planner, implementer, reviewer or orchestrator",
        ));
    }
    if facts.writes
        && matches!(call.caller.kind, Kind::Agent | Kind::Machine)
        && actor.is_none_or(|actor| actor.trim().is_empty())
    {
        return Err(error("INPUT_INVALID", "name the actor of the call")
            .reason("MISSING_ARGUMENT")
            .field("/actor"));
    }
    // run records lie in `progress.db`, outside the records' history; a purge of the ledger's kind comes back from it
    if call.caller.kind == Kind::Machine
        && call.operation == "purge"
        && text(&call.input, "kind") != Some("trajectory")
    {
        return Err(error(
            "ACTOR_DENIED",
            "a pod's identity does not delete run records: they cannot be brought back",
        )
        .hint(atip::Hint::text(
            "an agent token may: whoever runs the server makes one with `canon-server tokens create`",
        )));
    }
    // a person's own answer reaches the records only relayed or under delegation
    if facts.writes {
        let signed = given(&call.input, "signatureFile").is_some()
            || given(&call.input, "approval").is_some();
        let answered = given(&call.input, "approver").is_some()
            && given(&call.input, "relayedVia").is_none()
            && call.input.get("delegated") != Some(&Value::Bool(true));
        if signed || answered {
            return Err(error(
                "ACTOR_DENIED",
                "this would record a person's own answer; only a relayed or delegated one is taken here",
            ));
        }
    }
    Ok(())
}

/// The paths a value may name: the value, and what follows the `FORMAT:` of a report or the `<scenario>=` of an artifact.
fn named_paths(value: &str) -> impl Iterator<Item = &str> {
    [
        Some(value),
        value.split_once(':').map(|(_, path)| path),
        value.split_once('=').map(|(_, path)| path),
    ]
    .into_iter()
    .flatten()
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice)
        .iter()
        .filter_map(Value::as_str)
}

fn leaves_the_folder(path: &str) -> bool {
    Path::new(path).components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

/// Whether some value of the document names `path`.
fn is_named(value: &Value, path: &str) -> bool {
    match value {
        Value::String(text) => named_paths(text).any(|named| named == path),
        Value::Array(items) => items.iter().any(|item| is_named(item, path)),
        Value::Object(members) => members.values().any(|item| is_named(item, path)),
        _ => false,
    }
}

/// No path argument leaves the folder, and every file of the request is one the document names, outside the records.
pub(crate) fn check_paths(call: &Invocation<'_>, facts: &Operation) -> Result<(), atip::Error> {
    for name in &facts.paths {
        let Some(value) = call.input.get(name) else {
            continue;
        };
        if strings(value).flat_map(named_paths).any(leaves_the_folder) {
            return Err(invalid(name, "a path stays inside the repository"));
        }
    }
    for (at, file) in call.files.iter().enumerate() {
        let path = Path::new(&file.path);
        let first = path
            .components()
            .find(|part| *part != Component::CurDir)
            .and_then(|part| part.as_os_str().to_str());
        let records = first.is_none_or(|first| {
            [paths::CANON_DIR, ".git", "canon.yaml", paths::PROJECT_FILE]
                .iter()
                .any(|held| first.eq_ignore_ascii_case(held))
        });
        if records || leaves_the_folder(&file.path) {
            return Err(error("INPUT_INVALID", "a file cannot be placed there")
                .reason("INVALID_VALUE")
                .field(""));
        }
        let named = call.input.values().any(|value| is_named(value, &file.path));
        if !named || call.files[..at].iter().any(|held| held.path == file.path) {
            return Err(error(
                "INPUT_INVALID",
                "each file of the request is named once by the input",
            )
            .reason("INVALID_VALUE")
            .field(""));
        }
    }
    Ok(())
}

/// An upload argument names a file of the request, or nothing of the server's folder.
pub(crate) fn check_unread(
    folder: &Path,
    input: &Map<String, Value>,
    files: &[Placed],
) -> Result<(), atip::Error> {
    for name in UPLOAD_ARGUMENTS {
        let Some(value) = input.get(name) else {
            continue;
        };
        let own = strings(value)
            .flat_map(named_paths)
            .filter(|path| !path.is_empty() && !files.iter().any(|file| file.path == *path))
            .any(|path| folder.join(path).symlink_metadata().is_ok());
        if own {
            return Err(invalid(
                name,
                "this names a file of the server; upload the file",
            ));
        }
    }
    // a test file is one of the code: nothing of the server's folder is taken for it, by whatever path
    if let Some(path) = input.get("testFile").and_then(Value::as_str) {
        if leaves_the_folder(path) || folder.join(path).symlink_metadata().is_ok() {
            return Err(invalid(
                "testFile",
                "name a test file of the code, by its path from the repository's root",
            ));
        }
    }
    Ok(())
}

/// Whether the operation is about works, which canon keeps in the database of all repositories.
pub(crate) fn is_about_works(operation: &str) -> bool {
    operation.starts_with("works.")
}

pub(crate) fn is_full_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}
