//! What a work that is about to open has in common with the works there are (`docs/design/plan-graph.md`, "What the server
//! compares"). There is this one comparison, for a repository alone and for all of a server.
//!
//! | compared | asks for an answer | is only shown |
//! |---|---|---|
//! | items | the same item | an item above or below, at any depth |
//! | lists | half or more of the shorter list is shared | fewer rows are shared |
//! | deliverables | never alone | the same one for the same item, as the reason |

use std::collections::{BTreeMap, BTreeSet};

use canon_model::work_event::{Deliverable, NotCompared};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension as _};

use super::db::DbError;

/// How long an opening on its way keeps another one waiting. A run that takes longer was stopped.
const OPENING_SECONDS: i64 = 300;

/// An item and the repository it is of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemRef {
    pub repository: String,
    /// `<source>#<item>`.
    pub item: String,
}

impl ItemRef {
    /// Reads `<repository>:<source>#<item>`, or `<source>#<item>` for an item of `here`. The id of a source has no colon.
    pub fn parse(text: &str, here: &str) -> ItemRef {
        let source = text.split('#').next().unwrap_or(text);
        match source.rfind(':') {
            Some(colon) => ItemRef {
                repository: text[..colon].to_string(),
                item: text[colon + 1..].to_string(),
            },
            None => ItemRef {
                repository: here.to_string(),
                item: text.to_string(),
            },
        }
    }
}

/// A repository the comparison is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    pub name: String,
    /// Whether the caller may read it. Of the others an answer says only that there are some.
    pub readable: bool,
    /// Why it was not brought up to date for this comparison.
    pub not_ready: Option<String>,
}

/// The part of an opening that is compared.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub targets: Vec<ItemRef>,
    /// The ids of the rows of its list.
    pub list: BTreeSet<String>,
    pub deliverables: BTreeSet<Deliverable>,
}

/// Whether an item can be a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Item {
        title: String,
    },
    /// Its source could not be read, so nobody can say whether it is there.
    NotRead {
        reason: String,
    },
    None,
}

/// What `item` is in the repository it names.
pub fn target(conn: &Connection, item: &ItemRef) -> Result<Target, DbError> {
    let title = conn
        .query_row(
            "SELECT item.title FROM item JOIN repository ON repository.id = item.repository WHERE repository.name = ?1 AND item.id = ?2",
            params![item.repository, item.item],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(title) = title {
        return Ok(Target::Item { title });
    }
    let source = item.item.split('#').next().unwrap_or_default();
    let reason = conn
        .query_row(
            "SELECT left_out.reason FROM left_out JOIN repository ON repository.id = left_out.repository WHERE repository.name = ?1 AND left_out.source = ?2",
            params![item.repository, source],
            |row| row.get(0),
        )
        .optional()?;
    Ok(reason.map_or(Target::None, |reason| Target::NotRead { reason }))
}

/// One thing two works have in common.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shared {
    Item(ItemRef),
    /// `rows` rows are in both lists, and the shorter one has `of`.
    Rows {
        rows: u32,
        of: u32,
    },
    /// The same deliverable, for an item both are about.
    Deliverable(String),
    /// The other work is about this item, which lies above one of the targets.
    Above(ItemRef),
    /// The other work is about this item, which lies below one of the targets.
    Below(ItemRef),
}

impl Shared {
    /// Whether it asks for an answer. Half asks: 75 of 150 rows do and 74 do not.
    fn asks(&self) -> bool {
        match self {
            Shared::Item(_) => true,
            Shared::Rows { rows, of } => *rows >= of.div_ceil(2),
            Shared::Deliverable(_) | Shared::Above(_) | Shared::Below(_) => false,
        }
    }
}

/// A work that has something in common with the one that is about to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlap {
    pub repository: String,
    pub work: String,
    /// `open`, `closed` or `withdrawn`.
    pub state: String,
    pub title: Option<String>,
    pub shared: Vec<Shared>,
}

impl Overlap {
    /// Whether the work cannot open before its author says how it stands to this one.
    pub fn asks(&self) -> bool {
        self.shared.iter().any(Shared::asks)
    }
}

/// The answer of [`compare`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// The works in the repositories the caller may read: first those that ask, then by repository and id.
    pub overlaps: Vec<Overlap>,
    /// The repositories the caller may read, and the sources of items in them, that were not compared.
    pub not_compared: Vec<NotCompared>,
    /// How many repositories the caller may not read.
    pub closed_repositories: usize,
    /// Whether one of those holds a work that would ask.
    pub overlap_there: bool,
}

/// Compares `asked` with every work of the repositories `covered`.
pub fn compare(
    conn: &Connection,
    asked: &Asked,
    covered: &[Covered],
) -> Result<Comparison, DbError> {
    let mut shared: BTreeMap<i64, BTreeSet<Shared>> = BTreeMap::new();
    let targets: BTreeSet<&ItemRef> = asked.targets.iter().collect();
    for target in &targets {
        same_item(conn, target, &asked.deliverables, &mut shared)?;
        for (from, to) in [("item", "above"), ("above", "item")] {
            for (work, item) in along(conn, target, from, to)? {
                if !targets.contains(&item) {
                    let shared = shared.entry(work).or_default();
                    shared.insert(if to == "above" {
                        Shared::Above(item)
                    } else {
                        Shared::Below(item)
                    });
                }
            }
        }
    }
    if !asked.list.is_empty() {
        let list = serde_json::Value::from_iter(asked.list.iter().map(String::as_str)).to_string();
        let mut rows = conn.prepare_cached("SELECT work.key, count(*), work.listed FROM json_each(?1) AS asked JOIN row ON row.id = asked.value JOIN work ON work.key = row.work GROUP BY work.key")?;
        let found = rows.query_map([list], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, u32>(1)?,
                row.get::<_, u32>(2)?,
            ))
        })?;
        for row in found {
            let (work, rows, listed) = row?;
            let of = listed.min(size(asked.list.len()));
            shared
                .entry(work)
                .or_default()
                .insert(Shared::Rows { rows, of });
        }
    }

    let covering: BTreeMap<&str, &Covered> = covered
        .iter()
        .map(|repository| (repository.name.as_str(), repository))
        .collect();
    let mut comparison = Comparison {
        closed_repositories: covered.iter().filter(|held| !held.readable).count(),
        not_compared: not_compared(conn, covered)?,
        ..Comparison::default()
    };
    let mut work = conn.prepare_cached("SELECT repository.name, work.id, work.state, work.title FROM work JOIN repository ON repository.id = work.repository WHERE work.key = ?1")?;
    for (key, shared) in shared {
        let overlap = work.query_row([key], |row| {
            Ok(Overlap {
                repository: row.get(0)?,
                work: row.get(1)?,
                state: row.get(2)?,
                title: row.get(3)?,
                shared: shared.into_iter().collect(),
            })
        })?;
        match covering.get(overlap.repository.as_str()) {
            Some(held) if held.readable => comparison.overlaps.push(overlap),
            Some(_) => comparison.overlap_there |= overlap.asks(),
            None => {}
        }
    }
    comparison.overlaps.sort_by(|a, b| {
        (!a.asks(), &a.repository, &a.work).cmp(&(!b.asks(), &b.repository, &b.work))
    });
    Ok(comparison)
}

/// How many rows a list has. No list that fits a request comes near the largest number.
fn size(rows: usize) -> u32 {
    u32::try_from(rows).unwrap_or(u32::MAX)
}

/// The works about `target` itself, with the deliverables they share.
fn same_item(
    conn: &Connection,
    target: &ItemRef,
    deliverables: &BTreeSet<Deliverable>,
    shared: &mut BTreeMap<i64, BTreeSet<Shared>>,
) -> Result<(), DbError> {
    let works: Vec<i64> = conn
        .prepare_cached("SELECT work FROM target WHERE repository = ?1 AND item = ?2")?
        .query_map(params![target.repository, target.item], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut delivers =
        conn.prepare_cached("SELECT 1 FROM deliverable WHERE work = ?1 AND row = ?2")?;
    for work in works {
        let shared = shared.entry(work).or_default();
        shared.insert(Shared::Item(target.clone()));
        for deliverable in deliverables {
            if delivers.exists(params![work, deliverable.as_str()])? {
                shared.insert(Shared::Deliverable(deliverable.as_str().to_string()));
            }
        }
    }
    Ok(())
}

/// The works about an item that is reached from `target` by going from the column `from` of `above` to the column `to`.
fn along(
    conn: &Connection,
    target: &ItemRef,
    from: &str,
    to: &str,
) -> Result<Vec<(i64, ItemRef)>, DbError> {
    let mut reached = conn.prepare_cached(&format!(
        "WITH RECURSIVE here (id) AS (SELECT id FROM repository WHERE name = ?1),
         reached (item) AS (VALUES (?2) UNION SELECT above.{to} FROM above JOIN reached ON above.{from} = reached.item WHERE above.repository = (SELECT id FROM here))
         SELECT target.work, target.item FROM reached JOIN target ON target.repository = ?1 AND target.item = reached.item WHERE reached.item <> ?2"
    ))?;
    let found = reached
        .query_map(params![target.repository, target.item], |row| {
            Ok((
                row.get(0)?,
                ItemRef {
                    repository: target.repository.clone(),
                    item: row.get(1)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(found)
}

fn not_compared(conn: &Connection, covered: &[Covered]) -> Result<Vec<NotCompared>, DbError> {
    let mut held =
        conn.prepare_cached("SELECT id FROM repository WHERE name = ?1 AND indexed = 1")?;
    let mut left_out = conn.prepare_cached(
        "SELECT source, reason FROM left_out WHERE repository = ?1 ORDER BY source",
    )?;
    let mut out = Vec::new();
    for repository in covered.iter().filter(|repository| repository.readable) {
        let id: Option<i64> = held
            .query_row([&repository.name], |row| row.get(0))
            .optional()?;
        let reason = match (&repository.not_ready, id) {
            (Some(reason), _) => Some(reason.clone()),
            (None, None) => Some("its records were not read yet".to_string()),
            (None, Some(_)) => None,
        };
        if let Some(reason) = reason {
            out.push(NotCompared {
                repository: repository.name.clone(),
                source: None,
                reason,
            });
            continue;
        }
        for source in left_out.query_map([id], |row| {
            Ok(NotCompared {
                repository: repository.name.clone(),
                source: Some(row.get(0)?),
                reason: row.get(1)?,
            })
        })? {
            out.push(source?);
        }
    }
    Ok(out)
}

/// Notes that the work `work` of `repository` is about to open, for the runs that cannot see its record yet. `None` when it is
/// noted. Another opening on its way that shares an item or half a list is not looked past: then nothing is noted, and the
/// answer is the time from which it no longer counts.
///
/// `conn` is a transaction that holds the write lock ([`super::db::Db::write`]) and has compared `asked` in it: so of two
/// openings at once, in two repositories, one sees the other.
pub fn note_opening(
    conn: &Connection,
    repository: &str,
    work: &str,
    asked: &Asked,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, DbError> {
    let now = now.timestamp();
    conn.execute(
        "DELETE FROM opening WHERE at <= ?1 OR (repository = ?2 AND work = ?3)",
        params![now - OPENING_SECONDS, repository, work],
    )?;
    let targets: BTreeSet<String> = asked
        .targets
        .iter()
        .map(|item| format!("{}:{}", item.repository, item.item))
        .collect();
    let mut others = conn.prepare_cached("SELECT at, targets, list FROM opening")?;
    let others = others.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let set =
        |text: String| -> BTreeSet<String> { serde_json::from_str(&text).unwrap_or_default() };
    let mut rival: Option<i64> = None;
    for other in others {
        let (at, other_targets, other_list) = other?;
        let other_list = set(other_list);
        let rows = Shared::Rows {
            rows: size(asked.list.intersection(&other_list).count()),
            of: size(asked.list.len().min(other_list.len())),
        };
        let lists = !asked.list.is_empty() && !other_list.is_empty() && rows.asks();
        if lists || !targets.is_disjoint(&set(other_targets)) {
            rival = rival.max(Some(at));
        }
    }
    if let Some(at) = rival {
        return Ok(DateTime::from_timestamp(at + OPENING_SECONDS, 0));
    }
    let text = |set: &BTreeSet<String>| {
        serde_json::Value::from_iter(set.iter().map(String::as_str)).to_string()
    };
    conn.execute(
        "INSERT INTO opening (repository, work, at, targets, list) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![repository, work, now, text(&targets), text(&asked.list)],
    )?;
    Ok(None)
}

/// Takes back [`note_opening`] of an opening that was refused.
pub fn forget_opening(conn: &Connection, repository: &str, work: &str) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM opening WHERE repository = ?1 AND work = ?2",
        params![repository, work],
    )?;
    Ok(())
}

/// What [`works_with`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hits {
    /// The id and the title of each work, the last opened first.
    pub works: Vec<(String, Option<String>)>,
    /// How many there are, whatever `works` holds of them.
    pub count: u32,
}

/// The works of `repository` whose title or events hold `word`, at most `limit` of them.
/// A word of three or more characters is looked up; a shorter one, as many Korean words are, is searched for in every text.
pub fn works_with(
    conn: &Connection,
    repository: &str,
    word: &str,
    limit: u32,
) -> Result<Hits, DbError> {
    let (condition, wanted) = if word.chars().count() >= 3 {
        ("fts MATCH ?2", format!("\"{}\"", word.replace('"', "\"\"")))
    } else {
        let literal = word
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        (
            "(fts.title LIKE ?2 ESCAPE '\\' OR fts.body LIKE ?2 ESCAPE '\\')",
            format!("%{literal}%"),
        )
    };
    let from = format!("FROM fts JOIN work ON work.key = fts.rowid JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND {condition}");
    let count = conn
        .prepare_cached(&format!("SELECT count(*) {from}"))?
        .query_row(params![repository, wanted], |row| row.get(0))?;
    let works = conn
        .prepare_cached(&format!(
            "SELECT work.id, work.title {from} ORDER BY work.opened_at DESC, work.id LIMIT ?3"
        ))?
        .query_map(params![repository, wanted, limit], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Hits { works, count })
}
