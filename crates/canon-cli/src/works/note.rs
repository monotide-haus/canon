//! What a run tells the canon server it runs for beside its answer ([`WorksNote`]): which works it changed, who has something
//! to be told since, and what its answer stands on. It is gathered where each of these happens and said once, when the run ends
//! ([`say`]), a refused run's too: it may have read records into the database before it was refused.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use canon_model::works_place::{AnswerGround, ChangedWork, NamedSession, WorksNote};
use canon_model::{WorkContent, WorkEvent};
use rusqlite::{params, Connection};

use super::compare::ItemRef;
use super::db::DbError;
use super::hold;

/// Of more works a run says that everything changed, as when it reads a repository for the first time.
const NAMED: usize = 500;

static ASKED: AtomicBool = AtomicBool::new(false);
static NOTE: Mutex<Option<WorksNote>> = Mutex::new(None);
/// Whether the answer of this run can be another one in the next second.
static FOR_NOW: AtomicBool = AtomicBool::new(false);

/// A server asks for the note of this run.
pub(crate) fn ask() {
    ASKED.store(true, Ordering::Relaxed);
}

fn is_asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

fn held() -> MutexGuard<'static, Option<WorksNote>> {
    NOTE.lock().expect("the note is not poisoned")
}

fn note(add: impl FnOnce(&mut WorksNote)) {
    if is_asked() {
        add(held().get_or_insert_default());
    }
}

/// Ends the stderr of a run that was asked with its note.
pub fn say() {
    if !is_asked() {
        return;
    }
    let note = held().take().unwrap_or_default();
    // a server that gets no note takes it that everything changed
    if let Ok(line) = note.line() {
        eprint!("{line}");
    }
}

/// More changed than can be named.
pub fn everything() {
    note(|note| {
        note.everything = true;
        note.works.clear();
    });
}

/// `item` as a note spells it.
pub(crate) fn spelled(item: &ItemRef) -> String {
    format!("{}:{}", item.repository, item.item)
}

fn add(repository: &str, id: &str, items: Option<BTreeSet<String>>) {
    note(|note| {
        if note.everything {
            return;
        }
        let known = note
            .works
            .iter_mut()
            .find(|work| work.repository == repository && work.id == id);
        match (known, items) {
            (Some(known), Some(items)) => known.items.get_or_insert_default().extend(items),
            (Some(_), None) => {}
            (None, items) => note.works.push(ChangedWork {
                repository: repository.to_string(),
                id: id.to_string(),
                items,
            }),
        }
        if note.works.len() > NAMED {
            note.everything = true;
            note.works.clear();
        }
    });
}

/// Only the draft or the holder of the work `id` changed.
pub(crate) fn held_or_drafted(repository: &str, id: &str) {
    add(repository, id, None);
}

/// The works in the row `folder` of the database change: said before they do, and after.
pub(crate) fn of_folder(
    conn: &Connection,
    repository: i64,
    name: &str,
    folder: &str,
) -> Result<(), DbError> {
    if !is_asked() || held().as_ref().is_some_and(|note| note.everything) {
        return Ok(());
    }
    let mut works = conn.prepare_cached(
        "SELECT work.id, target.repository, target.item FROM folder JOIN work ON work.folder = folder.id
         LEFT JOIN target ON target.work = work.key WHERE folder.repository = ?1 AND folder.name = ?2",
    )?;
    let mut works = works.query(params![repository, folder])?;
    while let Some(work) = works.next()? {
        let target: Option<String> = work.get(1)?;
        let items = match target {
            Some(repository) => BTreeSet::from([spelled(&ItemRef {
                repository,
                item: work.get(2)?,
            })]),
            None => BTreeSet::new(),
        };
        add(name, &work.get::<_, String>(0)?, Some(items));
    }
    Ok(())
}

/// `events` are about to be recorded in the repository `here`. Whoever holds a work of them may have something to be told once
/// they are read.
pub(crate) fn recorded(conn: &Connection, here: &str, events: &[WorkEvent]) -> Result<(), DbError> {
    if !is_asked() {
        return Ok(());
    }
    let mut targets = conn.prepare_cached(
        "SELECT target.repository, target.item FROM target JOIN work ON work.key = target.work JOIN repository ON repository.id = work.repository
         WHERE repository.name = ?1 AND work.id = ?2",
    )?;
    for event in events {
        let id = event.work_id.as_str();
        let mut items: BTreeSet<String> = targets
            .query_map([here, id], |row| {
                Ok(spelled(&ItemRef {
                    repository: row.get(0)?,
                    item: row.get(1)?,
                }))
            })?
            .collect::<Result<_, _>>()?;
        if let WorkContent::Open(opening) | WorkContent::Describe(opening) = &event.content {
            let named = opening.targets.iter();
            items.extend(named.map(|target| spelled(&ItemRef::parse(target, here))));
        }
        add(here, id, Some(items));
        if let Some(held) = hold::read(conn, here, id)?.filter(|held| held.ended.is_none()) {
            waits_for(&held.actor, &held.session);
        }
    }
    Ok(())
}

/// What the database holds of the roadmap of this repository changed.
pub(crate) fn roadmap() {
    note(|note| note.roadmap = true);
}

/// Something waits to be told to the session `session` of `actor`.
pub(crate) fn waits_for(actor: &str, session: &str) {
    let named = NamedSession {
        actor: actor.to_string(),
        session: session.to_string(),
    };
    note(|note| {
        if !note.waiting.contains(&named) {
            note.waiting.push(named);
        }
    });
}

/// The session `session` of `actor` was told all that waited for it.
pub(crate) fn heard(actor: &str, session: &str) {
    note(|note| {
        note.waiting
            .retain(|named| named.actor != actor || named.session != session);
    });
}

/// Something may wait for any holder.
pub(crate) fn anybody() {
    note(|note| note.anybody = true);
}

/// Names every session that holds a work or has something to be told.
pub(crate) fn holding(conn: &Connection) -> Result<(), DbError> {
    if !is_asked() {
        return Ok(());
    }
    let sessions = conn
        .prepare("SELECT actor, session FROM hold WHERE ended IS NULL UNION SELECT actor, session FROM notice")?
        .query_map([], |row| {
            Ok(NamedSession {
                actor: row.get(0)?,
                session: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    note(|note| note.holding = Some(sessions));
    Ok(())
}

/// The policy goes by the age of a record, which counts whole days from its own second: no server can say how long the answer of
/// this run holds. All other times it is judged by are days in UTC, at whose end a server drops an answer by itself.
pub(crate) fn for_now() {
    FOR_NOW.store(true, Ordering::Relaxed);
}

/// What the answer of this run stands on.
pub(crate) fn answer(ground: AnswerGround) {
    if !FOR_NOW.load(Ordering::Relaxed) {
        note(|note| note.answer = Some(ground));
    }
}
