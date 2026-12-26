//! Gathers what the states of directives are judged from, out of the database of the works.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::work_event::WorkState;

use super::note::{self, time};
use super::rule::{Known, Line, Work};
use crate::cli_error::{failed, CliError};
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

/// The works that name a directive, each with the numbers it names. A work that is private to the caller is left out, and so is
/// one of a repository he may not read: when it is neither private nor withdrawn, its numbers go to `closed`.
fn works(
    place: &Place,
    closed: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<Vec<(Vec<String>, Work)>, DbError> {
    let mut found = place.db.conn().prepare_cached(&format!(
        "SELECT directive.number, work.key, repository.name, work.private, work.id, work.title, work.kind, work.state, {DELIVERED}, work.ended_at, work.moved_at
         FROM directive JOIN work ON work.key = directive.work JOIN repository ON repository.id = work.repository
         ORDER BY work.opened_at, work.key"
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
        let repository: String = row.get(2)?;
        let is_private: bool = row.get(3)?;
        let state = match row.get::<_, String>(7)?.as_str() {
            "open" => WorkState::Open,
            "closed" => WorkState::Closed,
            _ => WorkState::Withdrawn,
        };
        let covered = place.covered.iter().find(|held| held.name == repository);
        if !covered.is_some_and(|held| held.shows(is_private)) {
            let is_closed = covered.is_some_and(|held| !held.readable);
            if is_closed && !is_private && state != WorkState::Withdrawn {
                closed.entry(number).or_default().insert(repository);
            }
            continue;
        }
        last = Some(key);
        let work = Work {
            repository,
            id: row.get(4)?,
            title: row.get(5)?,
            kind: row.get(6)?,
            state,
            has_delivered: row.get::<_, Option<bool>>(8)?.unwrap_or_default(),
            ended_at: time(row, 9)?,
            moved_at: time(row, 10)?,
        };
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
        if let Some(noted) = note::noted(&place, &repository, &item)? {
            let settled = note::join(&place, &repository, noted)?;
            known.items.insert((repository, item), settled);
        }
    }
    Ok(Read {
        known,
        private_not_counted: private_not_counted(&place)?,
        alone: !place.served,
        here: place.here,
    })
}
