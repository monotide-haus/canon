//! Who holds a work: one actor in one session, under a number that only grows.
//!
//! An opening, a hand-over and a take-over are records, so the hold they leave is read from them when they are indexed
//! ([`read_from_records`]) and never written by the run that records them: a record that never came leaves no hold. A claim,
//! a release and the last call of a session are no records and live in the database alone.

use canon_model::work_event::HandOver;
use canon_model::{WorkContent, WorkEvent};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension as _, Transaction};

use super::db::DbError;
use super::event::Work;
use super::report::Holder;

/// How long the last call of a session stays as noted before a later one is noted.
const NOTED_EVERY_SECONDS: i64 = 60;

/// Who calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub actor: String,
    pub session: String,
}

/// The last hold a work had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hold {
    pub number: u32,
    pub actor: String,
    pub session: String,
    /// RFC 3339.
    pub since: String,
    /// The last call of its session, in seconds since 1970.
    pub seen: i64,
    /// How it ended, as what follows "hold <number>"; absent while it stands.
    pub ended: Option<String>,
}

impl Hold {
    /// Whether it stands and is of `caller`.
    pub fn is_of(&self, caller: &Caller) -> bool {
        self.ended.is_none() && self.actor == caller.actor && self.session == caller.session
    }

    fn is_silent(&self, now: DateTime<Utc>, silent_after: i64) -> bool {
        now.timestamp() - self.seen > silent_after
    }

    /// Who holds the work, when the hold stands.
    pub fn holder(&self, now: DateTime<Utc>, silent_after: i64) -> Option<Holder> {
        self.ended.is_none().then(|| Holder {
            actor: self.actor.clone(),
            session: self.session.clone(),
            number: self.number,
            since: self.since.clone(),
            silent: self.is_silent(now, silent_after),
        })
    }
}

pub fn read(conn: &Connection, repository: &str, work: &str) -> Result<Option<Hold>, DbError> {
    Ok(conn
        .prepare_cached("SELECT number, actor, session, since, seen, ended FROM hold WHERE repository = ?1 AND work = ?2")?
        .query_row([repository, work], |row| {
            Ok(Hold {
                number: row.get(0)?,
                actor: row.get(1)?,
                session: row.get(2)?,
                since: row.get(3)?,
                seen: row.get(4)?,
                ended: row.get(5)?,
            })
        })
        .optional()?)
}

pub fn write(
    conn: &Connection,
    repository: &str,
    work: &str,
    hold: &Hold,
) -> Result<(), rusqlite::Error> {
    conn.prepare_cached("INSERT OR REPLACE INTO hold (repository, work, number, actor, session, since, seen, ended) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?
        .execute(params![
            repository, work, hold.number, hold.actor, hold.session, hold.since, hold.seen, hold.ended
        ])?;
    Ok(())
}

/// The number the next hold gets: one more than the highest in the database and in the records.
pub fn next_number(held: Option<&Hold>, in_records: u32) -> u32 {
    held.map_or(0, |held| held.number)
        .max(in_records)
        .saturating_add(1)
}

/// The hold the events of a work left: the one with the highest number any of them has. A hand-over leaves the next number
/// to nobody, a take-over to whoever took the work.
fn left_by(work: &Work) -> Option<Hold> {
    let mut left: Option<Hold> = None;
    for event in &work.events {
        let Some(hold) = event.hold else { continue };
        let (number, ended) = match &event.content {
            WorkContent::HandOver(hand_over) => (
                hold.saturating_add(1),
                match hand_over.how {
                    HandOver::Given { .. } => Some(format!("was handed to {}", hand_over.to)),
                    HandOver::Taken { .. } => None,
                },
            ),
            _ => (hold, None),
        };
        if left.as_ref().is_none_or(|left| number > left.number) {
            left = Some(Hold {
                number,
                actor: event.envelope.actor.agent_id.clone(),
                session: session_of(event),
                since: super::view::time(event.envelope.at),
                seen: event.envelope.at.timestamp(),
                ended,
            });
        }
    }
    left
}

fn session_of(event: &WorkEvent) -> String {
    event
        .envelope
        .actor
        .session_id
        .as_ref()
        .map_or_default(ToString::to_string)
}

/// Brings the hold of a work up to what its records say, when they know a later one than the database. A holder that a
/// take-over ended finds out why with its next answer ([`called`]).
pub fn read_from_records(
    tx: &Transaction<'_>,
    repository: &str,
    id: &str,
    work: &Work,
) -> Result<(), DbError> {
    let Some(left) = left_by(work) else {
        return Ok(());
    };
    let held = read(tx, repository, id)?;
    if held.as_ref().is_some_and(|held| held.number >= left.number) {
        return Ok(());
    }
    if let Some(former) = held.filter(|held| held.ended.is_none()) {
        let taken = work.events.iter().find_map(|event| match &event.content {
            WorkContent::HandOver(hand_over) if event.hold == Some(former.number) => {
                match &hand_over.how {
                    HandOver::Taken { reason, .. } => Some((&hand_over.to, reason)),
                    HandOver::Given { .. } => None,
                }
            }
            _ => None,
        });
        if let Some((by, reason)) = taken {
            tx.prepare_cached("INSERT INTO notice (actor, session, said) VALUES (?1, ?2, ?3)")?
                .execute(params![
                    former.actor,
                    former.session,
                    format!("{by} took over the work {id}, which you held: {reason}")
                ])?;
        }
    }
    write(tx, repository, id, &left)?;
    Ok(())
}

/// Notes a call of the session at `at`, in seconds since 1970; an earlier one than is noted changes nothing.
pub fn seen(conn: &Connection, actor: &str, session: &str, at: i64) -> Result<(), DbError> {
    conn.prepare_cached("UPDATE hold SET seen = ?3 WHERE actor = ?1 AND session = ?2 AND ended IS NULL AND seen < ?3")?
        .execute(params![actor, session, at])?;
    Ok(())
}

/// Notes that the session of `caller` called at `now`, and gives what it has not been told yet.
pub fn called(
    conn: &Connection,
    caller: &Caller,
    now: DateTime<Utc>,
) -> Result<Vec<String>, DbError> {
    let now = now.timestamp();
    let holds: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM hold WHERE actor = ?1 AND session = ?2 AND ended IS NULL AND seen <= ?3)")?
        .query_row(
            params![caller.actor, caller.session, now - NOTED_EVERY_SECONDS],
            |row| row.get(0),
        )?;
    if holds {
        seen(conn, &caller.actor, &caller.session, now)?;
    }
    let waiting: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM notice WHERE actor = ?1 AND session = ?2)")?
        .query_row([&caller.actor, &caller.session], |row| row.get(0))?;
    if !waiting {
        return Ok(Vec::new());
    }
    let mut told = conn
        .prepare("DELETE FROM notice WHERE actor = ?1 AND session = ?2 RETURNING id, said")?
        .query_map([&caller.actor, &caller.session], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    told.sort_unstable();
    Ok(told.into_iter().map(|(_, said)| said).collect())
}

/// The works of `repository` that `caller` holds.
pub fn held_by(
    conn: &Connection,
    repository: &str,
    caller: &Caller,
) -> Result<Vec<String>, DbError> {
    Ok(conn
        .prepare("SELECT hold.work FROM hold JOIN repository ON repository.name = hold.repository JOIN work ON work.repository = repository.id AND work.id = hold.work WHERE hold.repository = ?1 AND hold.actor = ?2 AND hold.session = ?3 AND hold.ended IS NULL AND work.state = 'open' ORDER BY hold.since, hold.work")?
        .query_map([repository, &caller.actor, &caller.session], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}
