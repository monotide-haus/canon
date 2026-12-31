//! Gathers what the states of directives are judged from, out of the database of the works.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use canon_model::DirectiveContent;
use canon_model::files::canon_yaml::{DirectivesSection, NonImplementingWorks};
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
        non_implementing: false,
        ended_at: time(row, from + 7)?,
        moved_at: time(row, from + 8)?,
    };
    Ok((work, row.get(from + 1)?))
}

/// Reads `directives.non_implementing` from `repo/canon.yaml` (defaulting to empty when absent).
pub(crate) fn non_implementing_config(repo: &Path) -> NonImplementingWorks {
    let Ok(text) = canon_store::eio::read_to_string(repo.join("canon.yaml")) else {
        return NonImplementingWorks::default();
    };
    let Ok(document) = crate::one_answer::parse_config(&text) else {
        return NonImplementingWorks::default();
    };
    let section: Option<DirectivesSection> = document
        .get("directives")
        .and_then(|v| serde_yaml::from_value(v.clone()).ok());
    section.map(|s| s.non_implementing).unwrap_or_default()
}

/// Whether `work` matches `canon.yaml`'s `directives.non_implementing` criteria.
fn is_non_implementing(
    rules: &NonImplementingWorks,
    work: &Work,
    deliverables: &[(String, String)],
) -> bool {
    if rules.kinds.is_empty() && rules.performers.is_empty() && rules.deliverables.is_empty() {
        return false;
    }
    if let Some(kind) = work.kind.as_deref()
        && rules.kinds.iter().any(|k| k == kind)
    {
        return true;
    }
    for (row, performer) in deliverables {
        if rules.performers.iter().any(|p| p == performer) {
            return true;
        }
        let pair = format!("{row}={performer}");
        if rules.deliverables.iter().any(|d| d == row || d == &pair) {
            return true;
        }
    }
    false
}

/// Loads `(row, performer)` deliverables per `work.key` from SQLite.
fn work_deliverables(place: &Place) -> Result<HashMap<i64, Vec<(String, String)>>, DbError> {
    let mut stmt = place
        .db
        .conn()
        .prepare_cached("SELECT work, row, performer FROM deliverable")?;
    let mut rows = stmt.query([])?;
    let mut map: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let key: i64 = row.get(0)?;
        let deliverable_row: String = row.get(1)?;
        let performer: String = row.get(2)?;
        map.entry(key)
            .or_default()
            .push((deliverable_row, performer));
    }
    Ok(map)
}

/// The works that name a directive (either directly via `directive` rows or via `DirectiveContent::LinkWork` lines).
/// A work that is private to the caller is left out, and so is one of a repository he may not read:
/// when it is neither private nor withdrawn, its numbers go to `closed`.
fn works(
    place: &Place,
    lines: &[Line],
    non_implementing: &NonImplementingWorks,
    closed: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<Vec<(Vec<String>, Work)>, DbError> {
    let deliverables_by_key = work_deliverables(place)?;
    let mut found = place.db.conn().prepare_cached(&format!(
        "SELECT directive.number, work.key, {}
         FROM directive JOIN work ON work.key = directive.work JOIN repository ON repository.id = work.repository
         ORDER BY work.opened_at, work.key",
        work_columns()
    ))?;
    let mut found = found.query([])?;
    let mut works: Vec<(Vec<String>, Work)> = Vec::new();
    let mut index_by_key: HashMap<i64, usize> = HashMap::new();
    let mut last = None;
    while let Some(row) = found.next()? {
        let number: String = row.get(0)?;
        let key: i64 = row.get(1)?;
        if last == Some(key) {
            if let Some((numbers, _)) = works.last_mut()
                && !numbers.contains(&number)
            {
                numbers.push(number);
            }
            continue;
        }
        let (mut work, is_private) = work(row, 2)?;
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
        let delivs = deliverables_by_key
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or_default();
        work.non_implementing = is_non_implementing(non_implementing, &work, delivs);
        last = Some(key);
        index_by_key.insert(key, works.len());
        works.push((vec![number], work));
    }

    // Attach works linked via `DirectiveContent::LinkWork` directive events without mutating closed works.
    let mut linked_by_work_id: HashMap<&str, Vec<(&str, Option<&str>)>> = HashMap::new();
    for line in lines {
        if let DirectiveContent::LinkWork {
            work: work_id,
            repository,
            ..
        } = &line.event.content
        {
            linked_by_work_id
                .entry(work_id.as_str())
                .or_default()
                .push((super::bare(&line.event.directive), repository.as_deref()));
        }
    }
    if !linked_by_work_id.is_empty() {
        let mut stmt = place.db.conn().prepare_cached(&format!(
            "SELECT work.key, {}
             FROM work JOIN repository ON repository.id = work.repository
             WHERE work.id = ?1
             ORDER BY work.opened_at, work.key",
            work_columns()
        ))?;
        for (work_id, links) in linked_by_work_id {
            let mut rows = stmt.query([work_id])?;
            while let Some(row) = rows.next()? {
                let key: i64 = row.get(0)?;
                let (mut work, is_private) = work(row, 1)?;
                let covered = place
                    .covered
                    .iter()
                    .find(|held| held.name == work.repository);
                let matched_numbers: Vec<String> = links
                    .iter()
                    .filter(|(_, repo)| repo.is_none_or(|r| r == work.repository))
                    .map(|(num, _)| (*num).to_string())
                    .collect();
                if matched_numbers.is_empty() {
                    continue;
                }
                if !covered.is_some_and(|held| held.shows(is_private)) {
                    let is_closed = covered.is_some_and(|held| !held.readable);
                    if is_closed && !is_private && work.state != WorkState::Withdrawn {
                        for num in matched_numbers {
                            closed.entry(num).or_default().insert(work.repository.clone());
                        }
                    }
                    continue;
                }
                if let Some(&idx) = index_by_key.get(&key) {
                    let (existing_numbers, _) = &mut works[idx];
                    for num in matched_numbers {
                        if !existing_numbers.contains(&num) {
                            existing_numbers.push(num);
                        }
                    }
                } else {
                    let delivs = deliverables_by_key
                        .get(&key)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    work.non_implementing = is_non_implementing(non_implementing, &work, delivs);
                    index_by_key.insert(key, works.len());
                    works.push((matched_numbers, work));
                }
            }
        }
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
    let non_implementing = non_implementing_config(repo);
    let works = works(&place, &lines, &non_implementing, &mut closed)?;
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
