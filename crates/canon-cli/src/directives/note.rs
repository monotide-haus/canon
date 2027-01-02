//! What the database of the works holds of the items that a `settled` line names.
//!
//! The state of an item rests on the files of its repository: the lines about items, the scenarios with their evidence, reviews
//! and changes, the settings. A run in another repository of a server has none of them. So whoever brings a repository up to
//! date notes that part of the state, for the items its `settled` lines name and all below them ([`bring`]). The other part,
//! the works of every repository and the day of today, is joined when somebody asks ([`join`]), since both change without any
//! change here.
//!
//! The states a milestone counts come from [`States`] alone; the same [`States`], given no work, is what is noted.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::DirectiveContent;
use canon_model::work_event::WorkState;
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{OptionalExtension as _, Row, params};
use serde::{Deserialize, Serialize};

use super::read::{work, work_columns};
use super::rule::{Counted, Settled, Work};
use crate::cli_error::{CliError, failed};
use crate::items::{Fate, Ground, ItemState, Lines, States};
use crate::roadmap::count::{Tree, Unread, count};
use crate::works::db::DbError;
use crate::works::item_state::{BUILT_CODE, design::is_design};
use crate::works::items::{Items, LeftOut};
use crate::works::place::Place;

/// What the files of its repository say of an item, with no work counted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Said {
    Dropped {
        instead: Vec<String>,
    },
    Note,
    /// By its scenarios.
    Built {
        at: Option<DateTime<Utc>>,
    },
    Deferred {
        until: NaiveDate,
    },
    Open,
}

/// One item that a settled item counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct NotedItem {
    id: String,
    said: Said,
    /// The ids it has and had: a work about any of them is about it.
    names: Vec<String>,
    /// The ids of what turned into it: only a work that is still open goes on with it.
    before: Vec<String>,
    /// Whether a finished work can build it.
    is_built_by_works: bool,
}

/// What is noted of an item that a line names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Noted {
    now: String,
    counted: Vec<NotedItem>,
    /// Name and reason.
    not_read: Vec<(String, String)>,
}

/// What is noted of the items that the lines of a repository name.
pub(crate) struct Notes {
    pub(crate) items: BTreeMap<String, Noted>,
    /// Why no state of an item of this repository is sure.
    pub(crate) unsure: Vec<String>,
}

fn broken(error: &serde_json::Error) -> CliError {
    failed(
        "INTERNAL",
        format!("a note of an item does not read: {error}"),
    )
}

/// The items of this repository that its `settled` lines name.
fn named(place: &Place) -> Result<BTreeSet<String>, CliError> {
    let bodies = place
        .db
        .conn()
        .prepare_cached("SELECT body FROM directive_line JOIN repository ON repository.id = directive_line.repository WHERE repository.name = ?1 AND event = 'settled'")
        .and_then(|mut bodies| {
            let bodies = bodies.query_map([&place.here], |row| row.get::<_, String>(0))?;
            bodies.collect::<Result<Vec<_>, _>>()
        })
        .map_err(DbError::from)?;
    let mut items = BTreeSet::new();
    for body in bodies {
        let line: canon_model::DirectiveEvent =
            serde_json::from_str(&body).map_err(|error| broken(&error))?;
        if let DirectiveContent::Settled { into } = line.content {
            items.extend(into);
        }
    }
    Ok(items)
}

fn note(id: &str, lines: &Lines, states: &States) -> NotedItem {
    let judged = states.judged(id);
    let said = match judged.state {
        ItemState::Dropped => Said::Dropped {
            instead: match lines.fate(id) {
                Fate::Dropped { by } => by,
                _ => Vec::new(),
            },
        },
        ItemState::Note => Said::Note,
        ItemState::Built => Said::Built {
            at: states.built_at(id),
        },
        ItemState::Deferred => {
            let until = judged.grounds.iter().find_map(|ground| match ground {
                Ground::Line { until, .. } => *until,
                _ => None,
            });
            until.map_or(Said::Open, |until| Said::Deferred { until })
        }
        // no work was given
        ItemState::InWork | ItemState::Open => Said::Open,
    };
    let owned = |ids: Vec<&str>| ids.into_iter().map(str::to_string).collect();
    NotedItem {
        id: id.to_string(),
        said,
        names: owned(lines.names(id)),
        before: owned(lines.became(id).into_iter().map(|(from, _)| from).collect()),
        is_built_by_works: states.is_built_by_works(id),
    }
}

/// What the files of `place` say of `named`.
pub(crate) fn notes(
    place: &Place,
    items: &Items,
    left_out: &[LeftOut],
    named: BTreeSet<String>,
) -> Result<Notes, CliError> {
    let states = States::of(&place.repo, items, Lines::read(&place.repo)?, None)?;
    let lines = states.lines();
    let tree = Tree::of(&items.items, items.has_issue_source());
    let unsure = states.not_compared.iter();
    let unsure = unsure.map(|out| out.reason.clone()).collect();
    let is_dropped = |id: &str| states.judged(id).state == ItemState::Dropped;
    let named: Vec<_> = named
        .into_iter()
        .map(|item| {
            let counted = count(&item, &tree, lines, &is_dropped);
            (item, counted)
        })
        .collect();
    let counted = named.iter().flat_map(|(_, (counted, _))| counted);
    states.ask(counted.map(String::as_str));
    let mut noted = BTreeMap::new();
    for (item, (counted, unread)) in named {
        let not_read = unread.into_iter().map(|out| {
            let source = out.name.split('#').next().unwrap_or_default();
            let left = left_out.iter().find(|left| left.source == source);
            let reason = left.map_or(out.reason, |left| left.error.to_string());
            (format!("{}: {}", place.here, out.name), reason)
        });
        let not_read = not_read.collect();
        let now = match lines.fate(&item) {
            Fate::Same(to) => to,
            _ => item.clone(),
        };
        let counted = counted.iter().map(|id| note(id, lines, &states)).collect();
        noted.insert(
            item,
            Noted {
                now,
                counted,
                not_read,
            },
        );
    }
    Ok(Notes {
        items: noted,
        unsure,
    })
}

/// Brings what is noted of the items of this repository up to date with its files. A repository without a `settled` line pays
/// one look into the database.
///
/// # Errors
/// The lines, the settings or the database cannot be read.
pub(crate) fn bring(
    place: &mut Place,
    items: &Items,
    left_out: &[LeftOut],
) -> Result<(), CliError> {
    let named = named(place)?;
    let held: BTreeMap<String, String> = place
        .db
        .conn()
        .prepare_cached("SELECT item, noted FROM settled JOIN repository ON repository.id = settled.repository WHERE repository.name = ?1")
        .and_then(|mut held| {
            let held = held.query_map([&place.here], |row| Ok((row.get(0)?, row.get(1)?)))?;
            held.collect()
        })
        .map_err(DbError::from)?;
    if named.is_empty() && held.is_empty() {
        return Ok(());
    }
    let mut now: BTreeMap<String, String> = BTreeMap::new();
    let mut unsure = None;
    if !named.is_empty() {
        let notes = notes(place, items, left_out, named)?;
        for (item, noted) in notes.items {
            let noted = serde_json::to_string(&noted).map_err(|error| broken(&error))?;
            now.insert(item, noted);
        }
        if !notes.unsure.is_empty() {
            let reasons = serde_json::to_string(&notes.unsure).map_err(|error| broken(&error))?;
            unsure = Some(reasons);
        }
    }
    if now == held && unsure == held_unsure(place, &place.here)? {
        return Ok(());
    }
    write(place, &held, &now, unsure.as_deref())?;
    Ok(())
}

fn held_unsure(place: &Place, repository: &str) -> Result<Option<String>, DbError> {
    let mut unsure = place
        .db
        .conn()
        .prepare_cached("SELECT settled_unsure FROM repository WHERE name = ?1")?;
    let unsure = unsure.query_row([repository], |row| row.get(0));
    Ok(unsure.optional()?.flatten())
}

/// What was not read of `repository` that the state of each item settled there can rest on.
pub(crate) fn unsure(place: &Place, repository: &str) -> Result<Vec<Unread>, CliError> {
    let Some(reasons) = held_unsure(place, repository)? else {
        return Ok(Vec::new());
    };
    let reasons: Vec<String> = serde_json::from_str(&reasons).map_err(|error| broken(&error))?;
    let of_repository = |reason| Unread {
        name: repository.to_string(),
        reason,
    };
    Ok(reasons.into_iter().map(of_repository).collect())
}

fn write(
    place: &mut Place,
    held: &BTreeMap<String, String>,
    now: &BTreeMap<String, String>,
    unsure: Option<&str>,
) -> Result<(), DbError> {
    let here = place.here.clone();
    let tx = place.db.write()?;
    for item in held.keys().filter(|item| !now.contains_key(*item)) {
        tx.prepare_cached("DELETE FROM settled WHERE repository = (SELECT id FROM repository WHERE name = ?1) AND item = ?2")?
            .execute([&here, item])?;
    }
    for (item, noted) in now {
        if held.get(item) != Some(noted) {
            tx.prepare_cached("INSERT OR REPLACE INTO settled (repository, item, noted) SELECT id, ?2, ?3 FROM repository WHERE name = ?1")?
                .execute([&here, item, noted])?;
        }
    }
    tx.prepare_cached("UPDATE repository SET settled_unsure = ?2 WHERE name = ?1")?
        .execute(params![here, unsure])?;
    tx.commit()?;
    Ok(())
}

/// What is noted of `item` of `repository`; `None` when nobody computed it yet.
pub(crate) fn noted(
    place: &Place,
    repository: &str,
    item: &str,
) -> Result<Option<Noted>, CliError> {
    let noted: Option<String> = place
        .db
        .conn()
        .prepare_cached("SELECT noted FROM settled JOIN repository ON repository.id = settled.repository WHERE repository.name = ?1 AND item = ?2")
        .and_then(|mut noted| {
            noted
                .query_row([repository, item], |row| row.get(0))
                .optional()
        })
        .map_err(DbError::from)?;
    noted
        .map(|noted| serde_json::from_str(&noted).map_err(|error| broken(&error)))
        .transpose()
}

/// A time of the database.
pub(crate) fn time(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<DateTime<Utc>>> {
    let text: Option<String> = row.get(column)?;
    let at = text.and_then(|at| DateTime::parse_from_rfc3339(&at).ok());
    Ok(at.map(|at| at.to_utc()))
}

/// The works of every repository about an item: those that are open, and those that delivered.
#[derive(Default)]
struct Works {
    open: Vec<Work>,
    delivered: Vec<Work>,
}

impl Works {
    fn read(place: &Place, repository: &str, ids: &[String]) -> Result<Works, DbError> {
        let mut about = place.db.conn().prepare_cached(&format!(
            "SELECT {BUILT_CODE}, {}
             FROM target JOIN work ON work.key = target.work JOIN repository ON repository.id = work.repository
             WHERE target.repository = ?1 AND target.item = ?2 AND work.state <> 'withdrawn'",
            work_columns()
        ))?;
        let mut works = Works::default();
        for id in ids {
            let mut rows = about.query([repository, id])?;
            while let Some(row) = rows.next()? {
                let builds = !is_design(id) || row.get(0)?;
                let (work, is_private) = work(row, 1)?;
                if !place.shows(&work.repository, is_private) {
                    continue;
                }
                if work.state == WorkState::Open {
                    works.open.push(work);
                } else if work.has_delivered && builds {
                    works.delivered.push(work);
                }
            }
        }
        Ok(works)
    }
}

/// Orders `works` and leaves each once.
fn once(works: &mut Vec<Work>) {
    works.sort_unstable_by(|a, b| (&a.repository, &a.id).cmp(&(&b.repository, &b.id)));
    works.dedup_by(|a, b| a.repository == b.repository && a.id == b.id);
}

/// Whether the last finished survey that lists one of `ids` says that it is done, with a proof: the survey.
fn surveyed(place: &Place, repository: &str, ids: &[String]) -> Result<Option<Work>, DbError> {
    let mut rows = place.db.conn().prepare_cached(&format!(
        "SELECT row.state = 'done' AND row.proof IS NOT NULL, {}
         FROM row JOIN work ON work.key = row.work JOIN repository ON repository.id = work.repository
         WHERE row.repository = ?1 AND row.id = ?2 AND row.state IS NOT NULL AND work.state = 'closed' AND work.kind = 'survey'",
        work_columns()
    ))?;
    let mut last: Option<(Work, bool)> = None;
    for id in ids {
        let mut rows = rows.query([repository, id])?;
        while let Some(row) = rows.next()? {
            let (work, is_private) = work(row, 1)?;
            if !place.shows(&work.repository, is_private) {
                continue;
            }
            let is_later = last.as_ref().is_none_or(|(held, _)| {
                (held.ended_at, held.id.as_str()) < (work.ended_at, work.id.as_str())
            });
            if is_later {
                last = Some((work, row.get(0)?));
            }
        }
    }
    Ok(last.filter(|(_, is_done)| *is_done).map(|(work, _)| work))
}

/// The state of one noted item with the works there are now, as [`States::judged`] orders them.
fn judged(place: &Place, repository: &str, noted: NotedItem) -> Result<Counted, DbError> {
    let mut counted = Counted {
        id: noted.id,
        state: ItemState::Open,
        built_at: None,
        works: Vec::new(),
        instead: Vec::new(),
    };
    match noted.said {
        Said::Dropped { instead } => {
            counted.state = ItemState::Dropped;
            counted.instead = instead;
            return Ok(counted);
        }
        Said::Note => {
            counted.state = ItemState::Note;
            return Ok(counted);
        }
        Said::Built { .. } | Said::Deferred { .. } | Said::Open => {}
    }
    let mut works = Works::read(place, repository, &noted.names)?;
    works
        .open
        .extend(Works::read(place, repository, &noted.before)?.open);
    if !works.open.is_empty() {
        once(&mut works.open);
        counted.state = ItemState::InWork;
        counted.works = works.open;
        return Ok(counted);
    }
    let mut is_built = false;
    if let Said::Built { at } = noted.said {
        is_built = true;
        counted.built_at = at;
    }
    if noted.is_built_by_works {
        for work in works.delivered {
            is_built = true;
            counted.built_at = counted.built_at.max(work.ended_at);
            counted.works.push(work);
        }
        if let Some(survey) = surveyed(place, repository, &noted.names)? {
            is_built = true;
            counted.works.push(survey);
        }
        once(&mut counted.works);
    }
    counted.state = match noted.said {
        _ if is_built => ItemState::Built,
        Said::Deferred { until } if until >= Utc::now().date_naive() => ItemState::Deferred,
        _ => ItemState::Open,
    };
    Ok(counted)
}

/// What `noted` of `repository` is with the works there are now, those the caller may read.
pub(crate) fn join(place: &Place, repository: &str, noted: Noted) -> Result<Settled, DbError> {
    let unread = |(name, reason): (String, String)| Unread { name, reason };
    Ok(Settled {
        now: noted.now,
        counted: noted
            .counted
            .into_iter()
            .map(|item| judged(place, repository, item))
            .collect::<Result<_, _>>()?,
        not_read: noted.not_read.into_iter().map(unread).collect(),
    })
}
