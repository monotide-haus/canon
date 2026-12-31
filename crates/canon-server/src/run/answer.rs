//! What a call's input says, and what the server adds to or takes out of what a run of canon printed.

use std::path::Path;

use canon_model::server::Run;
use canon_model::works_place::WorksPlace;
use serde_json::{Map, Value};

#[cfg(doc)]
use super::Operations;
use super::refusal::invalid;
use super::{Invocation, Output, Repository};

pub(crate) fn given<'v>(input: &'v Map<String, Value>, name: &str) -> Option<&'v Value> {
    input.get(name).filter(|value| !value.is_null())
}

pub(crate) fn text<'v>(input: &'v Map<String, Value>, name: &str) -> Option<&'v str> {
    input.get(name).and_then(Value::as_str)
}

/// The call that finishes a brief review refused because the server has no commit of the default branch.
pub(crate) fn finished_brief_review(input: &Map<String, Value>) -> String {
    let given = |name: &str| match input.get(name) {
        Some(Value::String(value)) => value.clone(),
        Some(value) => value.to_string(),
        None => format!("<{name}>"),
    };
    format!(
        "canon reviews brief {} --round {} --verdict {} --actor {} --rev <commit>",
        given("change"),
        given("round"),
        given("verdict"),
        given("actor"),
    )
}

/// Whether a record below `folder` is the brief review of the id `review`: one whose body names a `plan`.
pub(crate) fn holds_brief_review(folder: &Path, review: &str) -> bool {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                return holds_brief_review(&path, review);
            }
            std::fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .is_some_and(|record| {
                    record["review_id"]
                        .as_str()
                        .is_some_and(|id| id.eq_ignore_ascii_case(review))
                        && !record["plan"].is_null()
                })
        })
}

/// Whether a write that [`Operations::commit`] let through was left to the default branch's tip: a brief review, or a
/// finding of one, that names no commit.
pub(crate) fn left_to_the_tip(call: &Invocation<'_>) -> bool {
    matches!(call.operation, "reviews.brief" | "findings.create")
        && call.commit.is_none()
        && text(&call.input, "rev").is_none()
}

/// Says in canon's answer that the record took `commit`, the default branch's tip, the call naming no commit.
pub(crate) fn name_the_tip(run: &mut Run, commit: &str, output: Output) {
    let short = commit.get(..8).unwrap_or(commit);
    let note = format!("no --rev was given: took {short}, the tip of the default branch");
    match output {
        Output::Text => {
            run.stdout.push_str(&note);
            run.stdout.push('\n');
        }
        Output::Json => note_in(run, &note),
    }
}

/// Says `notice` with canon's answer. A text goes to stderr, so that one written to a file stays as it is.
pub(crate) fn add_notice(run: &mut Run, notice: &str, output: Output) {
    match output {
        Output::Text => {
            run.stderr.push_str(notice);
            run.stderr.push('\n');
        }
        Output::Json => note_in(run, notice),
    }
}

/// Puts `note` into `meta.x-canon.note` of canon's answer, after one that is there.
fn note_in(run: &mut Run, note: &str) {
    if let Ok(Value::Object(mut answer)) = serde_json::from_str(&run.stdout) {
        let meta = answer
            .entry("meta")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(meta) = meta {
            let server = meta
                .entry("x-canon")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(server) = server {
                let note = match server.get("note").and_then(Value::as_str) {
                    Some(held) => format!("{held}\n{note}"),
                    None => note.to_string(),
                };
                server.insert("note".to_string(), Value::from(note));
            }
        }
        run.stdout = format!("{}\n", Value::Object(answer));
    }
}

/// `pullRequest` names a pull request of the route's repository: canon is always told both.
pub(crate) fn name_pull_request(
    repository: &Repository,
    input: &mut Map<String, Value>,
) -> Result<(), atip::Error> {
    let Some(value) = input
        .get_mut("pullRequest")
        .filter(|value| !value.is_null())
    else {
        return Ok(());
    };
    let own = repository.to_string();
    let number = match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => pull_request_of(text, &own),
        _ => None,
    };
    let Some(number) = number.filter(|number| *number > 0) else {
        return Err(invalid(
            "pullRequest",
            format!("name a pull request of {own}: a number, `{own}#<number>` or its URL"),
        ));
    };
    *value = Value::from(format!("{own}#{number}"));
    Ok(())
}

/// The number in `text`, unless it names a pull request of another repository than `repository`.
fn pull_request_of(text: &str, repository: &str) -> Option<u64> {
    if let Ok(number) = text.parse() {
        return Some(number);
    }
    let url = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    let (named, number) = match url {
        Some(url) => {
            let (named, number) = url.split_once('/')?.1.split_once("/pull/")?;
            (named, number.trim_end_matches('/'))
        }
        None => text.split_once('#')?,
    };
    if named.eq_ignore_ascii_case(repository) {
        number.parse().ok()
    } else {
        None
    }
}

/// `text` without the folder's path, so that no answer says where the server keeps it.
pub(crate) fn without_folder(mut text: String, folder: &Path) -> String {
    let real = folder.canonicalize().ok();
    for path in real.as_deref().into_iter().chain([folder]) {
        let Some(path) = path.to_str().filter(|path| path.len() > 1) else {
            continue;
        };
        if text.contains(path) {
            text = text.replace(&format!("{path}/"), "").replace(path, ".");
        }
    }
    text
}

/// `text` without the paths `works` tells canon.
pub(crate) fn without_places(mut text: String, works: &WorksPlace) -> String {
    let places = [
        Some((&works.db, "works.db")),
        works.private.as_ref().map(|path| (path, "works-private")),
    ];
    for (path, name) in places.into_iter().flatten() {
        if text.contains(path.as_str()) {
            text = text.replace(path.as_str(), name);
        }
    }
    for repo in &works.repositories {
        if let Some(path) = &repo.path
            && path.len() > 1
            && text.contains(path.as_str())
        {
            text = text.replace(path.as_str(), &repo.name);
        }
    }
    text
}

/// The `<SUBJECT>_INCOMPLETE` code a failed run names, if it names one.
pub(crate) fn incomplete_code(run: &Run) -> Option<&str> {
    [&run.stdout, &run.stderr].into_iter().find_map(|printed| {
        printed
            .split(|c: char| !(c.is_ascii_uppercase() || c == '_'))
            .find(|word| word.ends_with("_INCOMPLETE") && word.len() > "_INCOMPLETE".len())
    })
}
