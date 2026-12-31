//! What a work that is about to open has in common with the works there are (`docs/design/020-plan-graph.md`, "What the server
//! compares"). There is this one comparison, for a repository alone and for all of a server.
//!
//! | compared | asks for an answer | is only shown |
//! |---|---|---|
//! | items | the same item | an item above or below, at any depth |
//! | lists | half or more of the shorter list is shared | fewer rows are shared |
//! | deliverables | never alone | the same one for the same item, as the reason |
//! | words | never | a work in another repository that has all of them ([`works_with`]) |

use std::collections::{BTreeMap, BTreeSet};

use canon_model::work_event::{Deliverable, NotCompared};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

use super::db::DbError;
use super::items::is_issue;

/// How long an opening on its way keeps another one waiting. A run that takes longer was stopped.
const OPENING_SECONDS: i64 = 300;

/// Begins a target that is the number of a directive.
pub(crate) const DIRECTIVE: &str = "directive:";

/// An item, or a row of a list, and the repository it is of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemRef {
    /// Empty for a directive and an address, which are the same everywhere.
    pub repository: String,
    /// `<source>#<item>`; of a row what it says, without the repository it names.
    pub item: String,
}

impl ItemRef {
    /// Whether it is an item of a repository, and no directive and no address.
    pub(crate) fn is_item(&self) -> bool {
        !self.repository.is_empty()
    }

    /// Reads `<repository>:<source>#<item>`, or `<source>#<item>` for an item of `here`. The id of a source has no colon.
    /// An issue or a pull request named another way is its item ([`ItemRef::issue`]). `directive:<id>` and any other address
    /// are of no repository.
    pub fn parse(text: &str, here: &str) -> ItemRef {
        if let Some(issue) = ItemRef::issue(text) {
            return issue;
        }
        if text.contains("://") || (text.starts_with(DIRECTIVE) && !text.contains('#')) {
            return ItemRef {
                repository: String::new(),
                item: text.to_string(),
            };
        }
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

    /// The issue or pull request `text` names as `<owner/name>#<number>` or by its address on github.com: the item
    /// `issues#<number>` of that repository, since the two share one number space. An address of another host is none.
    /// An earlier canon recorded `<owner/name>#<number>` with a repository before it, `<owner/name>:`, which says nothing.
    pub(crate) fn issue(text: &str) -> Option<ItemRef> {
        let (repository, number) = if let Some(path) = text.strip_prefix("https://github.com/") {
            let path = path.split(['#', '?']).next()?;
            let mut parts = path.strip_suffix('/').unwrap_or(path).splitn(3, '/');
            let (owner, name) = (parts.next()?, parts.next()?);
            let number = match parts.next()?.split_once('/')? {
                ("issues", number) => number,
                // the tabs of a pull request are its address too
                ("pull", tab) => (tab.strip_suffix("/files"))
                    .or_else(|| tab.strip_suffix("/commits"))
                    .unwrap_or(tab),
                _ => return None,
            };
            (&path[..owner.len() + 1 + name.len()], number)
        } else {
            let text = match text.split_once(':') {
                Some((before, rest)) if is_repository(before) => rest,
                _ => text,
            };
            text.split_once('#')?
        };
        let is_number = number.starts_with(|c| matches!(c, '1'..='9'))
            && number.bytes().all(|b| b.is_ascii_digit());
        (is_number && is_repository(repository)).then(|| ItemRef {
            repository: repository.to_string(),
            item: format!("issues#{number}"),
        })
    }

    /// Reads a row of the list of a work opened in `here`. A row that names its repository, as `<owner/name>:…` or
    /// `<owner/name>#…`, or that is an address, is the same wherever the work was opened; any other is a row of `here`.
    pub fn of_row(text: &str, here: &str) -> ItemRef {
        let (repository, item) = if text.contains("://") {
            ("", text)
        } else {
            match text.find([':', '#']) {
                Some(end) if is_repository(&text[..end]) => {
                    (&text[..end], text[end..].trim_start_matches(':'))
                }
                _ => (here, text),
            }
        };
        ItemRef {
            repository: repository.to_string(),
            item: item.to_string(),
        }
    }
}

/// Whether `text` is an `<owner>/<name>`.
pub(crate) fn is_repository(text: &str) -> bool {
    let is_name = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    text.split_once('/')
        .is_some_and(|(owner, name)| is_name(owner) && is_name(name))
}

/// A repository the comparison is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    pub name: String,
    /// Whether the caller may read it. Of the others an answer says only that there are some.
    pub readable: bool,
    /// Whether the caller may write in it, and so read its private works.
    pub writable: bool,
    /// Whether it has records and no code, and its works are for other repositories.
    pub without_code: bool,
    /// Why it was not brought up to date for this comparison.
    pub not_ready: Option<String>,
    /// Local path to this repository's records checkout when readable (0.83).
    pub path: Option<std::path::PathBuf>,
}

impl Covered {
    /// Whether the caller may read a work of it, `private` or not, and not only its id and state.
    pub(crate) fn shows(&self, private: bool) -> bool {
        self.readable && (self.writable || !private)
    }
}

/// The part of an opening that is compared.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub targets: Vec<ItemRef>,
    /// The rows of its list ([`ItemRef::of_row`]).
    pub list: BTreeSet<ItemRef>,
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
    /// An issue of the repository's git host, which nobody can look up: no source of items of the repository is `issues`.
    OfHost,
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
    if let Some(reason) = reason {
        return Ok(Target::NotRead { reason });
    }
    if !is_issue(&item.item) {
        return Ok(Target::None);
    }
    let own_source = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM repository WHERE name = ?1 AND issue_source)",
        [&item.repository],
        |row| row.get(0),
    )?;
    Ok(if own_source {
        Target::None
    } else {
        Target::OfHost
    })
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
    /// The works the caller may read: first those that ask, then by repository and id.
    pub overlaps: Vec<Overlap>,
    /// The repositories the caller may read that hold a private work which would ask, and which he may not read. The work is not
    /// named, since beside its id it would say what it is about.
    pub private_overlaps: BTreeSet<String>,
    /// The repositories the caller may read, and in them the sources of items and the folders of works that do not read, none
    /// of which was compared.
    pub not_compared: Vec<NotCompared>,
    /// How many repositories the caller may not read.
    pub closed_repositories: usize,
    /// Whether one of those holds a work that would ask.
    pub overlap_there: bool,
    /// How many of the repositories the caller may not read, their sources and their folders of works were not compared.
    pub not_compared_there: usize,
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
        let list = stored(&asked.list)?;
        let mut rows = conn.prepare_cached("SELECT work.key, count(*), work.listed FROM json_each(?1) AS asked JOIN row ON row.repository = asked.value ->> 'repository' AND row.id = asked.value ->> 'item' JOIN work ON work.key = row.work GROUP BY work.key")?;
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
        ..Comparison::default()
    };
    for repository in covered {
        let out = not_compared(conn, repository)?;
        if repository.readable {
            comparison.not_compared.extend(out);
        } else {
            comparison.not_compared_there += out.len();
        }
    }
    let mut work = conn.prepare_cached("SELECT repository.name, work.id, work.state, work.title, work.private FROM work JOIN repository ON repository.id = work.repository WHERE work.key = ?1")?;
    for (key, shared) in shared {
        let (overlap, private) = work.query_row([key], |row| {
            let overlap = Overlap {
                repository: row.get(0)?,
                work: row.get(1)?,
                state: row.get(2)?,
                title: row.get(3)?,
                shared: shared.into_iter().collect(),
            };
            Ok((overlap, row.get(4)?))
        })?;
        match covering.get(overlap.repository.as_str()) {
            Some(held) if held.shows(private) => comparison.overlaps.push(overlap),
            Some(held) if held.readable => {
                if overlap.asks() {
                    comparison.private_overlaps.insert(overlap.repository);
                }
            }
            // a target of a repository the caller may not read is not known to be there, so nothing is said of it
            Some(_) => {
                comparison.overlap_there |= overlap.shared.iter().any(|shared| {
                    shared.asks()
                        && !matches!(shared, Shared::Item(item)
                            if covering.get(item.repository.as_str()).is_some_and(|held| !held.readable))
                });
            }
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

/// What of `repository` was not compared: all of it, or the sources of items and the folders of works that do not read.
pub(crate) fn not_compared(
    conn: &Connection,
    repository: &Covered,
) -> Result<Vec<NotCompared>, DbError> {
    let nothing_of = |reason: String| {
        vec![NotCompared {
            repository: repository.name.clone(),
            source: None,
            work: None,
            reason,
        }]
    };
    if let Some(reason) = &repository.not_ready {
        return Ok(nothing_of(reason.clone()));
    }
    let id: Option<i64> = conn
        .prepare_cached("SELECT id FROM repository WHERE name = ?1 AND indexed = 1")?
        .query_row([&repository.name], |row| row.get(0))
        .optional()?;
    let Some(id) = id else {
        return Ok(nothing_of("its records were not read yet".to_string()));
    };
    let mut out = conn
        .prepare_cached(
            "SELECT source, reason FROM left_out WHERE repository = ?1 ORDER BY source",
        )?
        .query_map([id], |row| {
            Ok(NotCompared {
                repository: repository.name.clone(),
                source: Some(row.get(0)?),
                work: None,
                reason: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut broken = conn.prepare_cached(
        "SELECT folder.name, min(broken.path), broken.reason, count(*) FROM broken JOIN folder ON folder.id = broken.folder WHERE folder.repository = ?1 GROUP BY folder.id ORDER BY folder.name",
    )?;
    let broken = broken.query_map([id], |row| {
        let (path, reason, files): (String, String, u32) = (row.get(1)?, row.get(2)?, row.get(3)?);
        Ok(NotCompared {
            repository: repository.name.clone(),
            source: None,
            work: Some(row.get(0)?),
            reason: match files {
                1 => format!("{path}: {reason}"),
                _ => format!("{path}: {reason} (and {} more that do not read)", files - 1),
            },
        })
    })?;
    for folder in broken {
        out.push(folder?);
    }
    Ok(out)
}

/// `rows` as the database holds them.
fn stored(rows: &BTreeSet<ItemRef>) -> Result<String, DbError> {
    serde_json::to_string(rows)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)).into())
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
    let targets: BTreeSet<ItemRef> = asked.targets.iter().cloned().collect();
    let mut others = conn.prepare_cached("SELECT at, targets, list FROM opening")?;
    let others = others.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let set =
        |text: String| -> BTreeSet<ItemRef> { serde_json::from_str(&text).unwrap_or_default() };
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
    conn.execute(
        "INSERT INTO opening (repository, work, at, targets, list) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            repository,
            work,
            now,
            stored(&targets)?,
            stored(&asked.list)?
        ],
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

/// A work [`works_with`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The key of its row.
    pub key: i64,
    pub repository: String,
    pub id: String,
    pub opened_at: Option<String>,
}

/// The works of `repositories` whose title or events hold every one of `words`, the last opened first. Beside the name of each
/// repository stands whether its private works count.
/// A word of three or more characters is looked up; a shorter one, as many Korean words are, is searched for in every text.
pub fn works_with(
    conn: &Connection,
    repositories: &[(&str, bool)],
    words: &[&str],
) -> Result<Vec<Hit>, DbError> {
    let (long, short): (Vec<&str>, Vec<&str>) =
        words.iter().partition(|word| word.chars().count() >= 3);
    let mut conditions = Vec::new();
    let mut wanted: Vec<String> = Vec::new();
    if !long.is_empty() {
        conditions.push("fts MATCH ?".to_string());
        let quoted: Vec<String> = long
            .iter()
            .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
            .collect();
        wanted.push(quoted.join(" AND "));
    }
    for word in short {
        conditions.push("instr(lower(fts.title || char(10) || fts.body), ?) > 0".to_string());
        wanted.push(word.to_lowercase());
    }
    if conditions.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = conn.prepare_cached(&format!(
        "SELECT work.key, repository.name, work.id, work.opened_at, work.private FROM fts JOIN work ON work.key = fts.rowid JOIN repository ON repository.id = work.repository WHERE {} ORDER BY work.opened_at DESC, work.key DESC",
        conditions.join(" AND ")
    ))?;
    let found = found.query_map(rusqlite::params_from_iter(wanted), |row| {
        Ok((
            Hit {
                key: row.get(0)?,
                repository: row.get(1)?,
                id: row.get(2)?,
                opened_at: row.get(3)?,
            },
            row.get::<_, bool>(4)?,
        ))
    })?;
    let mut hits = Vec::new();
    for row in found {
        let (hit, private) = row?;
        let counts = repositories
            .iter()
            .any(|(name, with_private)| *name == hit.repository && (*with_private || !private));
        if counts {
            hits.push(hit);
        }
    }
    Ok(hits)
}
