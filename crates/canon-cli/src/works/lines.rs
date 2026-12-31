//! The files a call brings: a draft or a brief, and the rows of a list, one a line.

use std::collections::BTreeMap;
use std::path::Path;

use canon_model::work_event::{RowOutcome, RowState, WorkRow};

use crate::cli_error::{CliError, refused};

/// The largest file taken. A list of a hundred thousand rows fits.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

fn invalid(field: &str, file: &Path, why: impl std::fmt::Display) -> CliError {
    refused("WORK_FILE_INVALID", format!("`{}`: {why}", file.display())).field(field)
}

/// The text of `file`, which the argument at `field` names.
pub(crate) fn text(repo: &Path, file: &Path, field: &str) -> Result<String, CliError> {
    let lies = crate::served::brought(repo, file).map_err(|error| invalid(field, file, error))?;
    let meta = std::fs::metadata(&lies).map_err(|error| invalid(field, file, error))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(invalid(field, file, "it is no file of at most 8 MiB"));
    }
    let bytes = std::fs::read(&lies).map_err(|error| invalid(field, file, error))?;
    let text = String::from_utf8(bytes)
        .map_err(|error| invalid(field, file, format!("it is not UTF-8 text: {error}")))?;
    if text.trim().is_empty() {
        return Err(invalid(field, file, "it is empty"));
    }
    Ok(text)
}

/// The rows of a list: `<row>` or `<row><TAB><version>` a line. A row that stands twice counts once.
pub(crate) fn rows(repo: &Path, file: &Path) -> Result<Vec<WorkRow>, CliError> {
    let text = text(repo, file, "/rows")?;
    let mut versions: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    let mut rows = Vec::new();
    for (at, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split('\t').map(str::trim);
        let id = parts.next().unwrap_or_default();
        let version = parts.next().filter(|version| !version.is_empty());
        if id.is_empty() || parts.next().is_some() {
            return Err(invalid(
                "/rows",
                file,
                format!("line {} is not `<row>` or `<row><TAB><version>`", at + 1),
            ));
        }
        match versions.insert(id, version) {
            None => rows.push(WorkRow {
                id: id.to_string(),
                version: version.map(str::to_string),
            }),
            Some(earlier) if earlier == version => {}
            Some(_) => {
                return Err(invalid(
                    "/rows",
                    file,
                    format!("line {} gives `{id}` another version than before", at + 1),
                ));
            }
        }
    }
    Ok(rows)
}

/// Where the rows of a list stand: `<row><TAB><state>[<TAB><proof>[<TAB><to><TAB><reason>]]` a line, a row at most once.
pub(crate) fn states(repo: &Path, file: &Path) -> Result<Vec<RowOutcome>, CliError> {
    let text = text(repo, file, "/rows")?;
    let mut found: Vec<RowOutcome> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (at, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(5, '\t').map(str::trim);
        let id = parts.next().unwrap_or_default();
        let state = match parts.next() {
            Some("done") => RowState::Done,
            Some("open") => RowState::Open,
            Some("not_applicable") => RowState::NotApplicable,
            Some("deferred") => RowState::Deferred,
            Some("dropped") => RowState::Dropped,
            _ => {
                return Err(invalid(
                    "/rows",
                    file,
                    format!(
                        "line {} is not `<row><TAB><state><TAB><proof>` with the state `done`, `open`, `not_applicable`, `deferred` or `dropped`",
                        at + 1
                    ),
                ));
            }
        };
        if id.is_empty() || !seen.insert(id.to_string()) {
            return Err(invalid(
                "/rows",
                file,
                format!("line {} names no row, or one that stands above", at + 1),
            ));
        }
        let col3 = parts
            .next()
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let col4 = parts
            .next()
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let col5 = parts
            .next()
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let (proof, to, reason) = match state {
            RowState::Deferred => {
                if col5.is_some() {
                    (col3, col4, col5)
                } else {
                    (None, col3, col4)
                }
            }
            RowState::Dropped => {
                if col5.is_some() {
                    (col3, col4, col5)
                } else if col4.is_some() {
                    (col3, None, col4)
                } else {
                    (None, None, col3)
                }
            }
            RowState::Done | RowState::Open | RowState::NotApplicable => (col3, col4, col5),
        };
        found.push(RowOutcome {
            id: id.to_string(),
            state,
            proof,
            to,
            reason,
        });
    }
    Ok(found)
}

/// Refuses the state of a row the list `list` does not have.
pub(crate) fn of_list(
    list: &[WorkRow],
    states: &[RowOutcome],
    file: &Path,
) -> Result<(), CliError> {
    let known: std::collections::HashSet<&str> = list.iter().map(|row| row.id.as_str()).collect();
    match states.iter().find(|row| !known.contains(row.id.as_str())) {
        Some(row) => Err(invalid(
            "/rows",
            file,
            format!("`{}` is no row of the work's list", row.id),
        )),
        None => Ok(()),
    }
}
