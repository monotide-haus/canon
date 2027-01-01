//! The lines about directives in the database of the works, read from the records of their repository like the events of the
//! works.
//!
//! A line is never changed, so there is one stamp for all of a repository: the names, sizes and times of the files. A run whose
//! stamp is the one the database holds opens none of them. A repository without a line pays the look for a folder that is not
//! there.

use std::path::PathBuf;

use canon_model::envelope::RecordKind;
use canon_model::{CanonRecord as _, DirectiveEvent};
use canon_store::git_tier::GitTier;
use rusqlite::{OptionalExtension as _, params};
use serde::Deserialize as _;

use crate::brief_approve::sha256_hex;
use crate::works::db::Db;
use crate::works::index::{IndexError, ListedFiles, forget_state, shown};

/// Begins what is noted when the files cannot be told by their times: the digest of what they said follows.
const READ_AGAIN: &str = "?";

/// What the files of the lines say.
struct Read {
    lines: Vec<DirectiveEvent>,
    /// The files that hold no line, each with the reason.
    broken: Vec<(String, String)>,
}

fn read(tier: &GitTier, files: &[PathBuf]) -> Read {
    let mut found = Read {
        lines: Vec::with_capacity(files.len()),
        broken: Vec::new(),
    };
    for file in files {
        let read = match tier.read_at(DirectiveEvent::KIND, file) {
            Ok(read) => read,
            Err(error) => {
                found.broken.push((shown(file), error.to_string()));
                continue;
            }
        };
        let violations = read.violations.into_iter();
        found
            .broken
            .extend(violations.map(|violation| (shown(file), violation.detail)));
        for record in read.records {
            match DirectiveEvent::deserialize(&record.0) {
                Ok(line) => found.lines.push(line),
                Err(error) => found.broken.push((shown(file), error.to_string())),
            }
        }
    }
    found
}

/// Brings the lines that `db` holds of the repository with the key `repository` up to date with those in `tier`.
///
/// # Errors
/// The folder of the lines cannot be listed, or the database cannot be used.
pub(crate) fn index(db: &mut Db, repository: i64, tier: &GitTier) -> Result<(), IndexError> {
    let listed = ListedFiles::of(tier.root(), RecordKind::DirectiveEvent)?;
    let held: Option<String> = db
        .conn()
        .prepare_cached("SELECT directive_lines FROM repository WHERE id = ?1")?
        .query_row([repository], |row| row.get(0))
        .optional()?
        .flatten();
    if listed.files.is_empty() && held.is_none() {
        return Ok(());
    }
    if listed.stamp.is_some() && listed.stamp == held {
        return Ok(());
    }
    let read = read(tier, &listed.files);
    let said = serde_json::to_vec(&(&read.lines, &read.broken))
        .map_err(|error| IndexError::Records(error.to_string()))?;
    let said = format!("{READ_AGAIN}{}", sha256_hex(&said));
    let is_known = held.as_ref() == Some(&said);
    if is_known && listed.stamp.is_none() {
        return Ok(());
    }
    let tx = if is_known {
        // only the times are new: a later run can note them as well, so this one does not wait for the lock
        let Ok(tx) = db.write_if_free() else {
            return Ok(());
        };
        tx
    } else {
        db.write()?
    };
    if !is_known {
        forget_state(&tx, repository)?;
        tx.execute(
            "DELETE FROM directive_line WHERE repository = ?1",
            [repository],
        )?;
        tx.execute(
            "DELETE FROM directive_broken WHERE repository = ?1",
            [repository],
        )?;
        let mut line = tx.prepare(
            "INSERT OR REPLACE INTO directive_line (repository, id, event, body) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for held in &read.lines {
            let body = serde_json::to_string(held)
                .map_err(|error| IndexError::Records(error.to_string()))?;
            line.execute(params![
                repository,
                held.event_id.to_string(),
                held.content.name(),
                body
            ])?;
        }
        let mut broken = tx.prepare(
            "INSERT OR REPLACE INTO directive_broken (repository, path, reason) VALUES (?1, ?2, ?3)",
        )?;
        for (path, reason) in &read.broken {
            broken.execute(params![repository, path, reason])?;
        }
    }
    let stamp = (!listed.files.is_empty()).then(|| listed.stamp.unwrap_or(said));
    tx.execute(
        "UPDATE repository SET directive_lines = ?2 WHERE id = ?1",
        params![repository, stamp],
    )?;
    tx.commit()?;
    Ok(())
}
