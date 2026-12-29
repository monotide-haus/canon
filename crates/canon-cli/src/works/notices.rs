//! What a holder is told of the items its work is about (`docs/design/020-plan-graph.md`, "Replacing a design"): one means
//! something else now, or is dropped. A session is told once of each such line, with the answer of its next command, as of a
//! take-over; `works open` and `works list` say nothing of items ([`Place::enter_without_items`]) and read their lines only
//! to judge which milestones a work belongs to. `works get` names the changed items that nobody looked at for the work.

use std::collections::HashSet;
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::layout::{escape, split_stem};
use canon_model::{paths, ItemContent, ItemEvent};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, Params};

use super::db::DbError;
use super::find::Found;
use super::hold::{self, Caller};
use super::item_state::unlooked;
use super::items::Items;
use super::place::Place;
use crate::cli_error::CliError;
use crate::items::{Fate, Lines};
use crate::json_out::Warning;

/// Begins what is said of an item. What is said of a take-over begins with who took the work.
const SAID: &str = "the item `";

/// A kept notice as the warning it is.
pub(crate) fn warning_of(said: String) -> Warning {
    if said.starts_with(SAID) {
        Warning::new("WORK_ITEM_CHANGED", said)
    } else {
        Warning::new("WORK_TAKEN_OVER", said)
    }
}

/// Whether `warning` is such a notice, which is said once and by no later run.
pub(crate) fn is_notice(warning: &Warning) -> bool {
    warning_of(warning.message.clone()).code == warning.code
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
            let line = unlooked(lines, &item, target, work, opened_at)?.clone();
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

/// One item an open work is about.
struct About {
    /// The repository of the work.
    repository: String,
    work: String,
    opened_at: Option<DateTime<Utc>>,
    target: String,
}

/// Of the items of `?1`: those of the works the session `?3` of `?2` holds there.
const OF_CALLER: &str = "SELECT hold.repository, work.id, work.opened_at, target.item FROM hold \
     JOIN repository ON repository.name = hold.repository \
     JOIN work ON work.repository = repository.id AND work.id = hold.work \
     JOIN target ON target.work = work.key AND target.repository = ?1 \
     WHERE hold.ended IS NULL AND work.state = 'open' AND hold.repository = ?1 AND hold.actor = ?2 AND hold.session = ?3";

/// Of the items of `?1`: those of the open works of other repositories, held or not.
const OF_OTHERS: &str = "SELECT repository.name, work.id, work.opened_at, target.item FROM target \
     JOIN work ON work.key = target.work \
     JOIN repository ON repository.id = work.repository \
     WHERE target.repository = ?1 AND repository.name <> ?1 AND work.state = 'open'";

fn time(at: Option<String>) -> Option<DateTime<Utc>> {
    at.and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
        .map(|at| at.to_utc())
}

fn about(place: &Place, query: &str, asked: impl Params) -> Result<Vec<About>, DbError> {
    Ok(place
        .db
        .conn()
        .prepare_cached(query)?
        .query_map(asked, |row| {
            Ok(About {
                repository: row.get(0)?,
                work: row.get(1)?,
                opened_at: time(row.get(2)?),
                target: row.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

/// What became of each of `about` that its work has not taken in.
fn found<'a>(lines: &Lines, about: &'a [About]) -> Vec<(&'a About, Moved)> {
    about
        .iter()
        .flat_map(|about| {
            moved(lines, &about.target, &about.work, about.opened_at)
                .into_iter()
                .map(move |moved| (about, moved))
        })
        .collect()
}

fn said(here: &str, about: &About, moved: &Moved) -> String {
    let About { work, target, .. } = about;
    let item = &moved.item;
    let (of, there) = if about.repository == here {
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
            "{SAID}{item}`{of}, which your work {work} is about{was}, means something else now{decision}. When you have looked at it: `canon items mark {item} looked --for {work}`{there}"
        ),
    }
}

/// Notes that the session of `caller` hears of `line` of `item` for the work `work`, and says whether it had not.
fn is_unheard(
    conn: &Connection,
    repository: &str,
    work: &str,
    caller: &Caller,
    item: &str,
    line: &str,
) -> Result<bool, DbError> {
    let noted = conn
        .prepare_cached("INSERT OR IGNORE INTO heard (repository, work, actor, session, item, line) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
        .execute(params![repository, work, caller.actor, caller.session, item, line])?;
    Ok(noted > 0)
}

/// Keeps for `caller` what its session has not been told of these lines.
fn queue(place: &Place, lines: &Lines, caller: &Caller, about: &[About]) -> Result<(), DbError> {
    let found = found(lines, about);
    if found.is_empty() {
        return Ok(());
    }
    let tx = place.db.write_as_read()?;
    for (about, moved) in &found {
        let line = moved
            .line
            .as_ref()
            .map_or_else(|| "retired".to_string(), |line| line.event_id.to_string());
        let (repository, work) = (&about.repository, &about.work);
        if is_unheard(&tx, repository, work, caller, &moved.item, &line)? {
            hold::tell(
                &tx,
                &caller.actor,
                &caller.session,
                &said(&place.here, about, moved),
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// What was kept of the items of other repositories for a work that `caller` holds.
struct Pending {
    repository: String,
    work: String,
    item: String,
    line: String,
    /// The repository of the item.
    about: String,
    said: String,
}

/// Keeps for `caller` what waits for the works it holds and its session has not been told, of the repositories it may read.
fn of_kept(place: &Place, caller: &Caller) -> Result<(), DbError> {
    let mut waiting = place
        .db
        .conn()
        .prepare_cached(
            "SELECT pending.repository, pending.work, pending.item, pending.line, pending.about, pending.said FROM hold \
             JOIN pending ON pending.repository = hold.repository AND pending.work = hold.work \
             WHERE hold.actor = ?1 AND hold.session = ?2 AND hold.ended IS NULL AND NOT EXISTS (\
             SELECT 1 FROM heard WHERE heard.repository = hold.repository AND heard.work = hold.work AND heard.actor = hold.actor \
             AND heard.session = hold.session AND heard.item = pending.item AND heard.line = pending.line)",
        )?
        .query_map([&caller.actor, &caller.session], |row| {
            Ok(Pending {
                repository: row.get(0)?,
                work: row.get(1)?,
                item: row.get(2)?,
                line: row.get(3)?,
                about: row.get(4)?,
                said: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    waiting.retain(|pending| {
        place
            .covered
            .iter()
            .any(|held| held.readable && held.name == pending.about)
    });
    if waiting.is_empty() {
        return Ok(());
    }
    let tx = place.db.write_as_read()?;
    for pending in &waiting {
        let (repository, work) = (&pending.repository, &pending.work);
        if is_unheard(&tx, repository, work, caller, &pending.item, &pending.line)? {
            hold::tell(&tx, &caller.actor, &caller.session, &pending.said)?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The lines of this repository as this run first read them.
pub(crate) fn lines<'p>(place: &'p Place, items: &Items) -> Result<Option<&'p Lines>, CliError> {
    if let Some(lines) = place.lines.get() {
        return Ok(lines.as_ref());
    }
    let read = lines_of(&place.repo, items)?;
    Ok(place.lines.get_or_init(|| read).as_ref())
}

/// Keeps for `caller` what it has not been told of the items of the works it holds: of this repository's as its lines say
/// now, and on a server of other repositories' as their lines were kept here ([`of_others`]).
pub(crate) fn of_caller(place: &Place, caller: &Caller, items: &Items) -> Result<(), CliError> {
    if place.served {
        of_kept(place, caller)?;
    }
    let about = about(
        place,
        OF_CALLER,
        [&place.here, &caller.actor, &caller.session],
    )?;
    if about.is_empty() {
        return Ok(());
    }
    if let Some(lines) = lines(place, items)? {
        queue(place, lines, caller, &about)?;
    }
    Ok(())
}

/// After `line` was written here: keeps what is to be said of this repository's items to whoever holds, now or later, a work
/// about them in another one of the server, whose calls read no line of this repository. A `retired` mark is no line and is
/// not kept.
pub(crate) fn of_others(place: &Place, line: &ItemEvent) -> Result<(), CliError> {
    if matches!(
        line.content,
        ItemContent::Same { .. } | ItemContent::Deferred { .. } | ItemContent::Note { .. }
    ) {
        return Ok(());
    }
    let about = about(place, OF_OTHERS, [&place.here])?;
    if about.is_empty() {
        return Ok(());
    }
    let (items, _) = Items::read_apart(&place.repo)?;
    // read after the write, so not the lines the run may hold
    let Some(lines) = lines_of(&place.repo, &items)? else {
        return Ok(());
    };
    keep_for_others(place, &lines, &about)?;
    super::note::anybody();
    Ok(())
}

/// Puts what `lines` say of `about` in the place of what was kept for those works: a look or a later line ends what an
/// earlier one had to say.
fn keep_for_others(place: &Place, lines: &Lines, about: &[About]) -> Result<(), DbError> {
    let tx = place.db.write_as_read()?;
    for about in about {
        tx.prepare_cached(
            "DELETE FROM pending WHERE repository = ?1 AND work = ?2 AND about = ?3",
        )?
        .execute([&about.repository, &about.work, &place.here])?;
    }
    for (about, moved) in found(lines, about) {
        let Some(line) = &moved.line else {
            continue;
        };
        tx.prepare_cached("INSERT OR REPLACE INTO pending (repository, work, item, line, about, said) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
            .execute(params![
                about.repository,
                about.work,
                moved.item,
                line.event_id.to_string(),
                place.here,
                said(&place.here, about, &moved)
            ])?;
    }
    tx.commit()?;
    Ok(())
}

/// Which items have a file under `kind=item_event/`, known from the directory listing alone without opening a file.
#[derive(Debug)]
pub(crate) struct ItemLineIndex {
    /// Escaped `{source}_{item}` keys of canonical item-line filenames.
    by_item: HashSet<String>,
    /// True when a directory read failed, a file name cannot be told apart (shortened or non-canonical),
    /// or a lined item is no longer standing (so its line could rename or split into a standing target).
    must_read: bool,
}

impl ItemLineIndex {
    fn scan(repo: &Path, items: &Items) -> ItemLineIndex {
        let folder = repo
            .join(paths::LEDGER_DIR)
            .join(format!("kind={}", RecordKind::ItemEvent.as_str()));
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return ItemLineIndex {
                    by_item: HashSet::new(),
                    must_read: false,
                };
            }
            Err(_) => {
                return ItemLineIndex {
                    by_item: HashSet::new(),
                    must_read: true,
                };
            }
        };
        let mut by_item = HashSet::new();
        let mut must_read = false;
        for entry in entries {
            let Ok(entry) = entry else {
                must_read = true;
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                must_read = true;
                continue;
            };
            let Some(stem) = name.strip_suffix(".json") else {
                if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    must_read = true;
                }
                continue;
            };
            let Some((key, _digest)) = split_stem(stem) else {
                must_read = true;
                continue;
            };
            let mut parts = key.split('_');
            let (Some(source), Some(item), Some(_event_id), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                must_read = true;
                continue;
            };
            if is_shortened(source) || is_shortened(item) {
                must_read = true;
                continue;
            }
            if item != "-" {
                by_item.insert(format!("{source}_{item}"));
            }
        }
        if !must_read && !by_item.is_empty() {
            let standing: HashSet<String> = items
                .items
                .iter()
                .filter_map(|item| item_key(&item.id))
                .collect();
            if by_item.iter().any(|key| !standing.contains(key)) {
                must_read = true;
            }
        }
        ItemLineIndex { by_item, must_read }
    }
}

fn is_shortened(component: &str) -> bool {
    component.len() == 17
        && component.starts_with('h')
        && component[1..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn item_key(item: &str) -> Option<String> {
    let (source, name) = item.split_once('#')?;
    Some(format!("{}_{}", escape(source), escape(name)))
}

/// Whether reading the lines of `place` could name anything in [`not_looked_at`] for `targets`.
fn may_have_lines_for<'a>(place: &Place, targets: impl Iterator<Item = &'a str>) -> bool {
    let targets: Vec<&str> = targets.collect();
    if targets
        .iter()
        .any(|target| place.items.retired.contains_key(*target))
    {
        return true;
    }
    let index = place
        .item_line_files
        .get_or_init(|| ItemLineIndex::scan(&place.repo, &place.items));
    if index.must_read {
        return true;
    }
    if index.by_item.is_empty() {
        return false;
    }
    for target in targets {
        let Some(key) = item_key(target) else {
            return true;
        };
        if index.by_item.contains(&key) {
            return true;
        }
    }
    false
}

/// The items of this repository that the work `found` is about and that mean something else since anybody looked for it.
pub(crate) fn not_looked_at(place: &Place, found: &Found) -> Result<Vec<String>, CliError> {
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
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    if place.lines.get().is_none()
        && !may_have_lines_for(place, targets.iter().map(|(target, _)| target.as_str()))
    {
        return Ok(Vec::new());
    }
    let Some(lines) = lines(place, &place.items)?.filter(|lines| lines.is_any_changed()) else {
        return Ok(Vec::new());
    };
    let mut items: Vec<String> = targets
        .iter()
        .flat_map(|(target, opened_at)| moved(lines, target, &found.id, *opened_at))
        .filter(|moved| moved.dropped_for.is_none())
        .map(|moved| moved.item)
        .collect();
    items.sort_unstable();
    items.dedup();
    Ok(items)
}
