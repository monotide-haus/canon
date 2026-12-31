//! Gathers what the states of directives are judged from, out of the database of the works.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::work_event::WorkState;
use rusqlite::Row;

use super::note::{self, time};
use super::rule::{Known, Line, Settled, Work};
use crate::cli_error::{CliError, failed};
use crate::roadmap::count::Unread;
use crate::works::compare;
use crate::works::db::DbError;
use crate::works::index::DELIVERED;
use crate::works::item_state::private_not_counted;
use crate::works::items::Items;
use crate::works::place::Place;

/// What is known of the directives, and how many private works were not counted.
pub(crate) struct Read {
    pub(crate) known: Known,
    pub(crate) private_not_counted: usize,
    /// The name of the repository the command works on.
    pub(crate) here: String,
    /// Whether it is the only one that was read, since no server knows of others.
    pub(crate) alone: bool,
}

/// The lines of the repositories the caller may read; of the others the numbers they name go to `closed`.
pub(crate) fn lines(
    place: &Place,
    closed: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<Vec<Line>, CliError> {
    let held = place
        .db
        .conn()
        .prepare_cached("SELECT repository.name, directive_line.body FROM directive_line JOIN repository ON repository.id = directive_line.repository")
        .and_then(|mut held| {
            let held = held.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            held.collect::<Result<Vec<_>, _>>()
        })
        .map_err(DbError::from)?;
    let mut lines = Vec::with_capacity(held.len());
    for (repository, body) in held {
        let Some(covered) = place.covered.iter().find(|held| held.name == repository) else {
            continue;
        };
        let event: canon_model::DirectiveEvent =
            serde_json::from_str(&body).map_err(|error| failed("INTERNAL", error.to_string()))?;
        if covered.readable {
            lines.push(Line { repository, event });
        } else {
            let number = super::bare(&event.directive).to_string();
            closed.entry(number).or_default().insert(repository);
        }
    }
    Ok(lines)
}

/// The columns [`work`] reads.
pub(crate) fn work_columns() -> String {
    format!(
        "repository.name, work.private, work.id, work.title, work.kind, work.state, {DELIVERED}, work.ended_at, work.moved_at"
    )
}

/// The work in the [`work_columns`] of `row`, of which the first is the column `from`, and whether it is private.
pub(crate) fn work(row: &Row<'_>, from: usize) -> rusqlite::Result<(Work, bool)> {
    let work = Work {
        repository: row.get(from)?,
        id: row.get(from + 2)?,
        title: row.get(from + 3)?,
        kind: row.get(from + 4)?,
        state: match row.get_ref(from + 5)?.as_str()? {
            "open" => WorkState::Open,
            "closed" => WorkState::Closed,
            _ => WorkState::Withdrawn,
        },
        has_delivered: row.get::<_, Option<bool>>(from + 6)?.unwrap_or_default(),
        ended_at: time(row, from + 7)?,
        moved_at: time(row, from + 8)?,
    };
    Ok((work, row.get(from + 1)?))
}

/// The works that name a directive, each with the numbers it names. A work that is private to the caller is left out, and so is
/// one of a repository he may not read: when it is neither private nor withdrawn, its numbers go to `closed`.
fn works(
    place: &Place,
    closed: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<Vec<(Vec<String>, Work)>, DbError> {
    let mut found = place.db.conn().prepare_cached(&format!(
        "SELECT directive.number, work.key, {}
         FROM directive JOIN work ON work.key = directive.work JOIN repository ON repository.id = work.repository
         ORDER BY work.opened_at, work.key",
        work_columns()
    ))?;
    let mut found = found.query([])?;
    let mut works: Vec<(Vec<String>, Work)> = Vec::new();
    let mut last = None;
    while let Some(row) = found.next()? {
        let number: String = row.get(0)?;
        let key: i64 = row.get(1)?;
        if last == Some(key) {
            if let Some((numbers, _)) = works.last_mut() {
                numbers.push(number);
            }
            continue;
        }
        let (work, is_private) = work(row, 2)?;
        let mut covered = place.covered.iter();
        let covered = covered.find(|held| held.name == work.repository);
        if !covered.is_some_and(|held| held.shows(is_private)) {
            let is_closed = covered.is_some_and(|held| !held.readable);
            if is_closed && !is_private && work.state != WorkState::Withdrawn {
                let named = closed.entry(number).or_default();
                named.insert(work.repository);
            }
            continue;
        }
        last = Some(key);
        works.push((vec![number], work));
    }
    Ok(works)
}

/// What was not read of the repositories the caller may read.
fn unread(place: &Place) -> Result<Vec<Unread>, DbError> {
    let mut unread = Vec::new();
    let mut broken = place.db.conn().prepare_cached(
        "SELECT path, reason FROM directive_broken JOIN repository ON repository.id = directive_broken.repository WHERE repository.name = ?1 ORDER BY path",
    )?;
    for held in place.covered.iter().filter(|held| held.readable) {
        // a source of items that does not read says nothing of a work; an item of it that is settled says so itself
        let out = compare::not_compared(place.db.conn(), held)?;
        for out in out.into_iter().filter(|out| out.source.is_none()) {
            unread.push(Unread {
                name: match out.work {
                    Some(work) => format!("{}, {work}", out.repository),
                    None => out.repository,
                },
                reason: out.reason,
            });
        }
        let lines = broken.query_map([&held.name], |row| {
            Ok(Unread {
                name: held.name.clone(),
                reason: format!(
                    "the line `{}` does not read: {}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?
                ),
            })
        })?;
        for line in lines {
            unread.push(line?);
        }
    }
    Ok(unread)
}

/// Brings this repository up to date and reads what the states of `numbers` are judged from.
///
/// # Errors
/// The records, the settings or the database cannot be read.
pub(crate) fn read<'n>(
    repo: &Path,
    numbers: impl IntoIterator<Item = &'n str>,
) -> Result<Read, CliError> {
    let (items, left_out) = Items::read_apart(repo)?;
    let mut place = Place::with_items(repo, &items, &left_out)?;
    note::bring(&mut place, &items, &left_out)?;
    let mut closed = BTreeMap::new();
    let lines = lines(&place, &mut closed)?;
    let works = works(&place, &mut closed)?;
    let mut known = Known::of(works, lines);
    known.closed = closed;
    known.unread = unread(&place)?;
    for (repository, item) in known.items_named(numbers) {
        if !known.unsure.contains_key(&repository) {
            let unsure = note::unsure(&place, &repository)?;
            if !unsure.is_empty() {
                known.unsure.insert(repository.clone(), unsure);
            }
        }
        let settled = match note::noted(&place, &repository, &item)? {
            Some(noted) => note::join(&place, &repository, noted)?,
            None => Settled {
                now: item.clone(),
                counted: Vec::new(),
                not_read: vec![Unread {
                    name: format!("{repository}: {item}"),
                    reason: "its state was not computed yet".to_string(),
                }],
            },
        };
        known.items.insert((repository, item), settled);
    }
    Ok(Read {
        known,
        private_not_counted: private_not_counted(&place)?,
        alone: !place.served,
        here: place.here,
    })
}
