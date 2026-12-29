//! Finding a work by what a caller gives: its id, one it had in another tool, or eight or more digits of its short number.

use std::collections::HashMap;

use canon_model::work_event::WorkState;
use rusqlite::params;

use super::db::{one_moment, DbError};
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

/// The ids of the works of one repository, each with the key of its row.
fn current(place: &Place, repository: &str) -> Result<Vec<(String, i64)>, DbError> {
    let mut all = place.db.conn().prepare_cached("SELECT work.id, work.key FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1")?;
    let all = all.query_map([repository], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(all.collect::<Result<_, _>>()?)
}

/// `given` as the beginning of a short number; `None` when it cannot be one.
fn short_number(given: &str) -> Option<String> {
    let is_short = (8..=64).contains(&given.len()) && given.bytes().all(|b| b.is_ascii_hexdigit());
    is_short.then(|| given.to_ascii_lowercase())
}

/// The works of the repositories `named` that `given` names: none, one, or several whose short numbers begin with it.
fn ids(place: &Place, named: &[&str], given: &str) -> Result<Vec<Key>, DbError> {
    let mut found = exact(place, named, given)?;
    let Some(short) = short_number(given).filter(|_| found.is_empty()) else {
        return Ok(found);
    };
    for name in named {
        for (id, key) in current(place, name)? {
            if crate::short::of_id(&id).starts_with(&short) {
                found.push((key, (*name).to_string(), id));
            }
        }
    }
    Ok(found)
}

/// The repositories the caller may read, but for `first`.
fn others<'p>(place: &'p Place, first: &str) -> Vec<&'p str> {
    place
        .covered
        .iter()
        .filter(|held| held.readable && held.name != first)
        .map(|held| held.name.as_str())
        .collect()
}

/// The works of one repository by what names them.
struct Ids {
    /// By every id, now or in the tool the work came from.
    by_id: HashMap<String, Vec<i64>>,
    /// The ids they have now.
    current: Vec<(String, i64)>,
    /// And their short numbers, once a name looked like one.
    short: Option<Vec<(String, i64)>>,
}

impl Ids {
    fn read(place: &Place, repository: &str) -> Result<Ids, DbError> {
        let current = current(place, repository)?;
        let mut by_id: HashMap<String, Vec<i64>> = current
            .iter()
            .map(|(id, key)| (id.clone(), vec![*key]))
            .collect();
        let mut former = place.db.conn().prepare_cached("SELECT former.id, former.work FROM former JOIN repository ON repository.id = former.repository WHERE repository.name = ?1")?;
        let former = former.query_map([repository], |row| Ok((row.get(0)?, row.get(1)?)))?;
        for row in former {
            let (id, key): (String, i64) = row?;
            let keys = by_id.entry(id).or_default();
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        Ok(Ids {
            by_id,
            current,
            short: None,
        })
    }

    fn short(&mut self) -> &[(String, i64)] {
        self.short.get_or_insert_with(|| {
            let current = self.current.iter();
            current
                .map(|(id, key)| (crate::short::of_id(id), *key))
                .collect()
        })
    }
}

/// What names the works, each repository read once: for a run that looks many names up. It finds what [`anywhere`] finds.
#[derive(Default)]
pub(crate) struct Names {
    read: HashMap<String, Ids>,
}

impl Names {
    /// The row of the one work `given` names in a repository the caller may read, the repository `first` before the others.
    pub(crate) fn row(
        &mut self,
        place: &Place,
        first: &str,
        given: &str,
    ) -> Result<Option<i64>, DbError> {
        if let Some((repo, id)) = given.split_once(':') {
            if repo == first || others(place, first).contains(&repo) {
                let found = self.among(place, &[repo], id)?;
                if let [key] = found[..] {
                    return Ok(Some(key));
                }
            }
        }
        let mut found = self.among(place, &[first], given)?;
        if found.is_empty() {
            found = self.among(place, &others(place, first), given)?;
        }
        Ok(match found[..] {
            [key] => Some(key),
            _ => None,
        })
    }

    /// The rows [`ids`] gives.
    fn among(&mut self, place: &Place, named: &[&str], given: &str) -> Result<Vec<i64>, DbError> {
        let mut found = Vec::new();
        for &name in named {
            if !self.read.contains_key(name) {
                self.read.insert(name.to_string(), Ids::read(place, name)?);
            }
            found.extend(self.read[name].by_id.get(given).into_iter().flatten());
        }
        let Some(short) = short_number(given).filter(|_| found.is_empty()) else {
            return Ok(found);
        };
        for &name in named {
            let all = self.read.get_mut(name).into_iter().flat_map(Ids::short);
            let begins = all.filter(|(number, _)| number.starts_with(&short));
            found.extend(begins.map(|(_, key)| key));
        }
        Ok(found)
    }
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
    let _moment = one_moment(place.db.conn())?;
    let mut known = Vec::new();
    for (key, ..) in exact(place, &[&place.here], id)? {
        known.push(load(place, key)?);
    }
    Ok(known)
}

/// The one work `given` names in a repository the caller may read, this one first.
pub(crate) fn anywhere(place: &Place, given: &str) -> Result<Option<Found>, DbError> {
    let _moment = one_moment(place.db.conn())?;
    if let Some((repo, id)) = given.split_once(':') {
        if repo == place.here || others(place, &place.here).contains(&repo) {
            let found = ids(place, &[repo], id)?;
            if let [(key, _, _)] = found.as_slice() {
                return load(place, *key).map(Some);
            }
        }
    }
    let mut found = ids(place, &[&place.here], given)?;
    if found.is_empty() {
        found = ids(place, &others(place, &place.here), given)?;
    }
    match found.as_slice() {
        [(key, _, _)] => load(place, *key).map(Some),
        _ => Ok(None),
    }
}

/// The one work of this repository `given` names.
pub(crate) fn here(place: &Place, given: &str) -> Result<Option<Found>, DbError> {
    let _moment = one_moment(place.db.conn())?;
    match ids(place, &[&place.here], given)?.as_slice() {
        [(key, _, _)] => load(place, *key).map(Some),
        _ => Ok(None),
    }
}
