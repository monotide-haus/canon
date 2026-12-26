//! What a holder is told of the items its work is about (`docs/design/plan-graph.md`, "Replacing a design"): one means
//! something else now, or is dropped. A session is told once of each such line, with the answer of its next command, as of a
//! take-over. `works get` names the changed items that nobody looked at for the work.

use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::{paths, ItemContent, ItemEvent};
use chrono::{DateTime, Utc};
use rusqlite::{params, Params};

use super::db::DbError;
use super::find::Found;
use super::hold::{self, Caller};
use super::items::Items;
use super::place::Place;
use crate::cli_error::CliError;
use crate::items::{Fate, Lines};

/// Begins what is said of an item. What is said of a take-over begins with who took the work.
const SAID: &str = "the item `";

/// The warning code of a kept notice.
pub(crate) fn code_of(said: &str) -> &'static str {
    if said.starts_with(SAID) {
        "WORK_ITEM_CHANGED"
    } else {
        "WORK_TAKEN_OVER"
    }
}

/// What became of an item a work is about.
struct Moved {
    /// The id it has now.
    item: String,
    /// What takes its place, when it is dropped; `None` when it means something else now.
    dropped_for: Option<Vec<String>>,
    /// The line that says so; a retired mark is none.
    line: Option<ItemEvent>,
}

/// Whether somebody looked at `item` for the work after `line`.
fn is_looked(lines: &Lines, item: &str, work: &str, line: &ItemEvent) -> bool {
    lines
        .names(item)
        .iter()
        .flat_map(|name| lines.of(name))
        .any(|later| {
            matches!(&later.content, ItemContent::Looked { work: of, .. } if of.as_str() == work)
                && later.place() > line.place()
        })
}

/// What happened to `target` that the work `work`, opened at `opened_at`, has not taken in.
fn moved(lines: &Lines, target: &str, work: &str, opened_at: Option<DateTime<Utc>>) -> Vec<Moved> {
    let ends = match lines.fate(target) {
        Fate::Dropped { by } => {
            return vec![Moved {
                item: target.to_string(),
                dropped_for: Some(by),
                line: lines.dropped(target).cloned(),
            }]
        }
        Fate::Here => vec![target.to_string()],
        Fate::Same(to) | Fate::Became(to) => vec![to],
        Fate::Split(to) => to,
        Fate::Unknown => return Vec::new(),
    };
    ends.into_iter()
        .filter_map(|item| {
            if let Fate::Dropped { by } = lines.fate(&item) {
                let line = lines.dropped(&item).cloned();
                return Some(Moved {
                    item,
                    dropped_for: Some(by),
                    line,
                });
            }
            let changed = lines.changed(&item);
            let line = lines
                .became(&item)
                .into_iter()
                .filter(|(from, _)| *from == target)
                .filter_map(|(_, line)| line)
                .chain(changed)
                .max_by_key(|line| line.place())
                // a work that was opened later is about what the item means now
                .filter(|line| opened_at.is_none_or(|at| at <= line.envelope.at))
                .filter(|line| !is_looked(lines, &item, work, line))
                .cloned()?;
            Some(Moved {
                item,
                dropped_for: None,
                line: Some(line),
            })
        })
        .collect()
}

/// The lines of the repository at `repo` with the retired ids of its `items`; none when nothing was ever said of an item.
fn lines_of(repo: &Path, items: &Items) -> Result<Option<Lines>, CliError> {
    let folder = repo
        .join(paths::LEDGER_DIR)
        .join(format!("kind={}", RecordKind::ItemEvent.as_str()));
    if !folder.is_dir() && items.retired.is_empty() {
        return Ok(None);
    }
    Ok(Some(Lines::read(repo)?.marked(items)))
}

/// One item of an open work somebody holds.
struct Held {
    repository: String,
    actor: String,
    session: String,
    work: String,
    opened_at: Option<DateTime<Utc>>,
    target: String,
}

macro_rules! held {
    ($whose:literal) => {
        concat!(
            "SELECT hold.repository, hold.actor, hold.session, work.id, work.opened_at, target.item FROM hold \
             JOIN repository ON repository.name = hold.repository \
             JOIN work ON work.repository = repository.id AND work.id = hold.work \
             JOIN target ON target.work = work.key AND target.repository = ?1 \
             WHERE hold.ended IS NULL AND work.state = 'open' AND ",
            $whose
        )
    };
}

/// Of the items of `?1`: those of the works the session `?3` of `?2` holds there.
const OF_CALLER: &str = held!("hold.repository = ?1 AND hold.actor = ?2 AND hold.session = ?3");

/// Of the items of `?1`: those of the works that are held in other repositories.
const OF_OTHERS: &str = held!("hold.repository <> ?1");

fn time(at: Option<String>) -> Option<DateTime<Utc>> {
    at.and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
        .map(|at| at.to_utc())
}

fn held(place: &Place, query: &str, asked: impl Params) -> Result<Vec<Held>, DbError> {
    Ok(place
        .db
        .conn()
        .prepare_cached(query)?
        .query_map(asked, |row| {
            Ok(Held {
                repository: row.get(0)?,
                actor: row.get(1)?,
                session: row.get(2)?,
                work: row.get(3)?,
                opened_at: time(row.get(4)?),
                target: row.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn said(here: &str, held: &Held, moved: &Moved) -> String {
    let Held { work, target, .. } = held;
    let item = &moved.item;
    let (of, there) = if held.repository == here {
        (String::new(), String::new())
    } else {
        (format!(" of {here}"), format!(" in {here}"))
    };
    let was = if item == target {
        String::new()
    } else {
        format!(" (it was `{target}`)")
    };
    let decision = moved
        .line
        .as_ref()
        .and_then(|line| match &line.content {
            ItemContent::Changed { decision, .. }
            | ItemContent::Dropped { decision, .. }
            | ItemContent::SourceDropped { decision, .. } => Some(format!(" ({decision})")),
            _ => None,
        })
        .unwrap_or_default();
    match &moved.dropped_for {
        Some(by) => {
            let instead = if by.is_empty() {
                String::new()
            } else {
                format!(" for {}", by.join(", "))
            };
            format!("{SAID}{item}`{of}, which your work {work} is about{was}, is dropped{instead}{decision}")
        }
        None => format!(
            "{SAID}{item}`{of}, which your work {work} is about{was}, means something else now{decision}. When you have looked at it: `canon items mark {item} --looked --for {work}`{there}"
        ),
    }
}

/// Keeps for each of `held` what its session has not been told of these lines.
fn queue(place: &Place, lines: &Lines, held: &[Held]) -> Result<(), DbError> {
    let found: Vec<(&Held, Moved)> = held
        .iter()
        .flat_map(|held| {
            moved(lines, &held.target, &held.work, held.opened_at)
                .into_iter()
                .map(move |moved| (held, moved))
        })
        .collect();
    if found.is_empty() {
        return Ok(());
    }
    let tx = place.db.write_as_read()?;
    for (held, moved) in &found {
        let line = moved
            .line
            .as_ref()
            .map_or_else(|| "retired".to_string(), |line| line.event_id.to_string());
        let is_new = tx
            .prepare_cached("INSERT OR IGNORE INTO heard (repository, work, actor, session, item, line) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
            .execute(params![held.repository, held.work, held.actor, held.session, moved.item, line])?;
        if is_new > 0 {
            hold::tell(
                &tx,
                &held.actor,
                &held.session,
                &said(&place.here, held, moved),
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Keeps for `caller` what it has not been told of the items of the works it holds in this repository.
pub(crate) fn of_caller(place: &Place, caller: &Caller, items: &Items) -> Result<(), CliError> {
    let held = held(
        place,
        OF_CALLER,
        [&place.here, &caller.actor, &caller.session],
    )?;
    if held.is_empty() {
        return Ok(());
    }
    if let Some(lines) = lines_of(&place.repo, items)? {
        queue(place, &lines, &held)?;
    }
    Ok(())
}

/// After `line` was written here: keeps it for those who hold a work about this repository's items in another one of the
/// server, whose calls read no line of this repository.
pub(crate) fn of_others(place: &Place, line: &ItemEvent) -> Result<(), CliError> {
    if matches!(
        line.content,
        ItemContent::Same { .. }
            | ItemContent::Deferred { .. }
            | ItemContent::Note { .. }
            | ItemContent::Looked { .. }
    ) {
        return Ok(());
    }
    let held = held(place, OF_OTHERS, [&place.here])?;
    if held.is_empty() {
        return Ok(());
    }
    let (items, _) = Items::read_apart(&place.repo)?;
    if let Some(lines) = lines_of(&place.repo, &items)? {
        queue(place, &lines, &held)?;
    }
    Ok(())
}

/// The items of this repository that the work `found` is about and that mean something else since anybody looked for it.
pub(crate) fn not_looked_at(place: &Place, found: &Found) -> Result<Vec<String>, CliError> {
    let Some(lines) = lines_of(&place.repo, &place.items)? else {
        return Ok(Vec::new());
    };
    let targets = place
        .db
        .conn()
        .prepare_cached("SELECT target.item, work.opened_at FROM target JOIN work ON work.key = target.work WHERE work.key = ?1 AND target.repository = ?2 AND work.state <> 'withdrawn'")
        .and_then(|mut targets| {
            targets
                .query_map(params![found.key, place.here], |row| {
                    Ok((row.get::<_, String>(0)?, time(row.get(1)?)))
                })?
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(DbError::from)?;
    let mut items: Vec<String> = targets
        .iter()
        .flat_map(|(target, opened_at)| moved(&lines, target, &found.id, *opened_at))
        .filter(|moved| moved.dropped_for.is_none())
        .map(|moved| moved.item)
        .collect();
    items.sort_unstable();
    items.dedup();
    Ok(items)
}
