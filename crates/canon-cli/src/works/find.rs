//! Finding a work by what a caller gives: its id, one it had in another tool, or eight or more digits of its short number.

use canon_model::work_event::WorkState;
use rusqlite::params;

use super::db::DbError;
use super::event::{works, Work};
use super::place::Place;

/// A work as the database holds it.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    /// The key of its row.
    pub(crate) key: i64,
    pub(crate) repository: String,
    pub(crate) id: String,
    /// What the caller may read of it.
    pub(crate) work: Work,
    /// Whether not everyone may read it.
    pub(crate) private: bool,
    /// Whether the caller may not: then `work` holds the states alone.
    pub(crate) hidden: bool,
}

impl Found {
    pub(crate) fn state(&self) -> WorkState {
        self.work.state()
    }
}

/// The key of the row of a work, its repository and its id.
type Key = (i64, String, String);

/// The works of the repositories `named` that have the id `given`, now or in the tool they came from.
fn exact(place: &Place, named: &[&str], given: &str) -> Result<Vec<Key>, DbError> {
    let mut found = Vec::new();
    let conn = place.db.conn();
    let mut exact = conn.prepare_cached("SELECT work.key, work.id FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND work.id = ?2 UNION SELECT work.key, work.id FROM former JOIN work ON work.key = former.work JOIN repository ON repository.id = former.repository WHERE repository.name = ?1 AND former.id = ?2")?;
    for name in named {
        for row in exact.query_map(params![name, given], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (key, id) = row?;
            found.push((key, (*name).to_string(), id));
        }
    }
    Ok(found)
}

/// The works of the repositories `named` that `given` names: none, one, or several whose short numbers begin with it.
fn ids(place: &Place, named: &[&str], given: &str) -> Result<Vec<Key>, DbError> {
    let mut found = exact(place, named, given)?;
    let conn = place.db.conn();
    let short = given.to_ascii_lowercase();
    let is_short = (8..=64).contains(&short.len()) && short.bytes().all(|b| b.is_ascii_hexdigit());
    if !found.is_empty() || !is_short {
        return Ok(found);
    }
    let mut all = conn.prepare_cached("SELECT work.key, work.id FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1")?;
    for name in named {
        for row in all.query_map([name], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })? {
            let (key, id) = row?;
            if crate::short::of_id(&id).starts_with(&short) {
                found.push((key, (*name).to_string(), id));
            }
        }
    }
    Ok(found)
}

/// The work whose row has the key `key`.
pub(crate) fn load(place: &Place, key: i64) -> Result<Found, DbError> {
    let conn = place.db.conn();
    let (repository, id, private): (String, String, bool) = conn
        .prepare_cached("SELECT repository.name, work.id, work.private FROM work JOIN repository ON repository.id = work.repository WHERE work.key = ?1")?
        .query_row([key], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    let events = conn
        .prepare_cached("SELECT body FROM event WHERE work = ?1 ORDER BY place")?
        .query_map([key], |row| row.get::<_, String>(0))?
        .map(|body| {
            serde_json::from_str(&body?).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut work = works(events)
        .remove(&id)
        .unwrap_or_else(|| Work { events: Vec::new() });
    let hidden = private && !place.may_write(&repository);
    if hidden {
        work = super::private::hidden(&work);
    }
    Ok(Found {
        key,
        repository,
        id,
        work,
        private,
        hidden,
    })
}

/// The works of this repository that have `id`, now or in the tool they came from.
pub(crate) fn known_as(place: &Place, id: &str) -> Result<Vec<Found>, DbError> {
    let mut known = Vec::new();
    for (key, ..) in exact(place, &[&place.here], id)? {
        known.push(load(place, key)?);
    }
    Ok(known)
}

/// The one work `given` names in a repository the caller may read, this one first.
pub(crate) fn anywhere(place: &Place, given: &str) -> Result<Option<Found>, DbError> {
    named(place, &place.here, given)?
        .map(|key| load(place, key))
        .transpose()
}

/// The row of the one work `given` names in a repository the caller may read, the repository `first` before the others.
pub(crate) fn named(place: &Place, first: &str, given: &str) -> Result<Option<i64>, DbError> {
    let mut found = ids(place, &[first], given)?;
    if found.is_empty() {
        let others: Vec<&str> = place
            .covered
            .iter()
            .filter(|held| held.readable && held.name != first)
            .map(|held| held.name.as_str())
            .collect();
        found = ids(place, &others, given)?;
    }
    Ok(match found.as_slice() {
        [(key, _, _)] => Some(*key),
        _ => None,
    })
}

/// The one work of this repository `given` names.
pub(crate) fn here(place: &Place, given: &str) -> Result<Option<Found>, DbError> {
    match ids(place, &[&place.here], given)?.as_slice() {
        [(key, _, _)] => load(place, *key).map(Some),
        _ => Ok(None),
    }
}
