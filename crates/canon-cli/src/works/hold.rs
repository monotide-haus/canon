//! Who holds a work: one actor in one session, under a number that only grows.
//!
//! An opening, a hand-over and a take-over are records, so the hold they leave is read from them when they are indexed
//! ([`read_from_records`]) and never written by the run that records them: a record that never came leaves no hold. So does
//! an import, which says who held the work in the tool it came from. A claim, a release and the last call of a session are no
//! records and live in the database alone.

use canon_model::work_event::{HandOver, WorkHandOver, WorkImport};
use canon_model::{WorkContent, WorkEvent};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension as _, Transaction};

use super::db::DbError;
use super::event::Work;
use super::report::{Holder, Released};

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
    pub ended: Option<Ended>,
    /// How often another session took the work, up to this hold.
    pub shifts: u32,
}

/// The end of a hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// What follows "hold <number>".
    pub how: String,
    /// RFC 3339.
    pub at: String,
    /// What its holder said of it.
    pub note: Option<String>,
}

impl Ended {
    /// How it ended and what was said of it.
    pub fn text(&self) -> String {
        match &self.note {
            Some(note) => format!("{}: {note}", self.how),
            None => self.how.clone(),
        }
    }

    pub fn released(&self) -> Released {
        Released {
            at: self.at.clone(),
            note: self.note.clone(),
        }
    }
}

impl Hold {
    /// How often another session took the work once `caller` holds it after this hold.
    pub fn shifts_with(&self, caller: &Caller) -> u32 {
        let is_same = self.actor == caller.actor && self.session == caller.session;
        self.shifts.saturating_add(u32::from(!is_same))
    }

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
            seen: DateTime::from_timestamp(self.seen, 0)
                .map_or_else(|| self.since.clone(), super::view::time),
            silent: self.is_silent(now, silent_after),
        })
    }
}

pub fn read(conn: &Connection, repository: &str, work: &str) -> Result<Option<Hold>, DbError> {
    Ok(conn
        .prepare_cached("SELECT number, actor, session, since, seen, ended, ended_at, note, shifts FROM hold WHERE repository = ?1 AND work = ?2")?
        .query_row([repository, work], |row| {
            Ok(Hold {
                number: row.get(0)?,
                actor: row.get(1)?,
                session: row.get(2)?,
                since: row.get(3)?,
                seen: row.get(4)?,
                ended: match row.get::<_, Option<String>>(5)? {
                    Some(how) => Some(Ended {
                        how,
                        at: row.get(6)?,
                        note: row.get(7)?,
                    }),
                    None => None,
                },
                shifts: row.get(8)?,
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
    conn.prepare_cached("INSERT OR REPLACE INTO hold (repository, work, number, actor, session, since, seen, ended, ended_at, note, shifts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")?
        .execute(params![
            repository,
            work,
            hold.number,
            hold.actor,
            hold.session,
            hold.since,
            hold.seen,
            hold.ended.as_ref().map(|ended| &ended.how),
            hold.ended.as_ref().map(|ended| &ended.at),
            hold.ended.as_ref().and_then(|ended| ended.note.as_ref()),
            hold.shifts
        ])?;
    Ok(())
}

/// The number the next hold gets: one more than the highest in the database and in the records.
pub fn next_number(held: Option<&Hold>, in_records: u32) -> u32 {
    held.map_or(0, |held| held.number)
        .max(in_records)
        .saturating_add(1)
}

/// The hand-overs and take-overs of a work, in order, each with its time as a hold has it ([`Hold::since`]).
fn handed_over(work: &Work) -> impl Iterator<Item = (String, &WorkEvent, &WorkHandOver)> {
    work.events.iter().filter_map(|event| match &event.content {
        WorkContent::HandOver(hand_over) => {
            Some((super::view::time(event.envelope.at), event, hand_over))
        }
        _ => None,
    })
}

/// The hold an import left, when the work is not over: the one of its holder, or an ended one that keeps the number.
fn brought_in(import: &WorkImport) -> Option<Hold> {
    if import.ended.is_some() {
        return None;
    }
    let since = import
        .brief
        .as_ref()
        .map_or(import.opened_at, |brief| brief.at.max(import.opened_at));
    let since = super::view::time(since);
    if let Some(holder) = &import.holder {
        return Some(Hold {
            number: holder.number,
            actor: holder.actor.clone(),
            session: holder.session.clone(),
            since,
            seen: holder.seen_at.timestamp(),
            ended: None,
            shifts: import.shifts,
        });
    }
    let released = import.released.as_ref();
    (import.highest_hold() > 0).then(|| Hold {
        number: import.highest_hold(),
        actor: String::new(),
        session: String::new(),
        ended: Some(Ended {
            how: "was released before the work was brought in".to_string(),
            at: released.map_or_else(|| since.clone(), |end| super::view::time(end.at)),
            note: released.and_then(|end| end.note.clone()),
        }),
        since,
        seen: 0,
        shifts: import.shifts,
    })
}

/// The hold the events of a work left: the one with the highest number any of them has. A hand-over leaves the next number
/// to nobody, a take-over to whoever took the work. It stands since the last hand-over at the earliest, so that none ends it
/// a second time.
fn left_by(work: &Work) -> Option<Hold> {
    let mut left: Option<Hold> = None;
    for event in &work.events {
        if let WorkContent::Import(import) = &event.content {
            left = left.or_else(|| brought_in(import));
            continue;
        }
        let Some(hold) = event.hold else { continue };
        let (number, ended) = match &event.content {
            WorkContent::HandOver(hand_over) => (
                hold.saturating_add(1),
                match hand_over.how {
                    HandOver::Given { .. } => Some(Ended {
                        how: format!("was handed to {}", hand_over.to),
                        at: super::view::time(event.envelope.at),
                        note: None,
                    }),
                    HandOver::Taken { .. } => None,
                },
            ),
            _ => (hold, None),
        };
        if left.as_ref().is_none_or(|left| number > left.number) {
            let by = Caller {
                actor: event.envelope.actor.agent_id.clone(),
                session: session_of(event),
            };
            left = Some(Hold {
                number,
                shifts: left.map_or(0, |left| left.shifts_with(&by)),
                actor: by.actor,
                session: by.session,
                since: super::view::time(event.envelope.at),
                seen: event.envelope.at.timestamp(),
                ended,
            });
        }
    }
    if let (Some(left), Some(last)) = (&mut left, handed_over(work).map(|(at, ..)| at).max()) {
        if last > left.since {
            left.since = last;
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

/// Brings the hold of a work up to what its records say, when they know a later one than the database: one with a higher
/// number, or a hand-over after the hold began. The time decides there, since a database put back from a copy can have a
/// higher number than the records reached without it; the hold then gets a number above both. A holder that a take-over ended
/// finds out why with its next answer ([`called`]).
pub fn read_from_records(
    tx: &Transaction<'_>,
    repository: &str,
    id: &str,
    work: &Work,
) -> Result<(), DbError> {
    let Some(mut left) = left_by(work) else {
        return Ok(());
    };
    let held = read(tx, repository, id)?;
    // what ended the hold, when its number does not say so
    let mut later = None;
    if let Some(held) = held.as_ref().filter(|held| held.number >= left.number) {
        later = handed_over(work).find(|(at, ..)| *at > held.since);
        if later.is_none() {
            return Ok(());
        }
        left.number = held.number.saturating_add(1);
    }
    if let Some(held) = &held {
        // the claims between two records are known to the database alone
        left.shifts = left.shifts.max(held.shifts_with(&Caller {
            actor: left.actor.clone(),
            session: left.session.clone(),
        }));
    }
    if let Some(former) = held.filter(|held| held.ended.is_none()) {
        let ended_by = later
            .or_else(|| handed_over(work).find(|(_, event, _)| event.hold == Some(former.number)));
        let taken = ended_by.and_then(|(_, event, hand_over)| match &hand_over.how {
            HandOver::Taken { reason, .. }
                if hand_over.to != former.actor || session_of(event) != former.session =>
            {
                Some((&hand_over.to, reason))
            }
            _ => None,
        });
        if let Some((by, reason)) = taken {
            let said = format!("{by} took over the work {id}, which you held: {reason}");
            tell(tx, &former.actor, &former.session, &said)?;
        }
    }
    write(tx, repository, id, &left)?;
    Ok(())
}

/// Keeps `said` for the session `session` of `actor`, which is told with its next answer ([`called`]).
pub fn tell(conn: &Connection, actor: &str, session: &str, said: &str) -> Result<(), DbError> {
    conn.prepare_cached("INSERT INTO notice (actor, session, said) VALUES (?1, ?2, ?3)")?
        .execute([actor, session, said])?;
    super::note::waits_for(actor, session);
    Ok(())
}

/// Notes a call of the session at `at`, in seconds since 1970; an earlier one than is noted changes nothing.
pub fn seen(conn: &Connection, actor: &str, session: &str, at: i64) -> Result<(), DbError> {
    conn.prepare_cached("UPDATE hold SET seen = ?3 WHERE actor = ?1 AND session = ?2 AND ended IS NULL AND seen < ?3")?
        .execute(params![actor, session, at])?;
    Ok(())
}

/// What a call of a session changed.
#[derive(Debug, Default)]
pub struct Called {
    /// Whether the time of the call was noted, for a hold it has.
    pub noted: bool,
    /// What it had not been told yet, and is told now.
    pub told: Vec<String>,
}

/// Notes that the session of `caller` called at `now`, and gives what it has not been told yet.
pub fn called(conn: &Connection, caller: &Caller, now: DateTime<Utc>) -> Result<Called, DbError> {
    let now = now.timestamp();
    let noted: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM hold WHERE actor = ?1 AND session = ?2 AND ended IS NULL AND seen <= ?3)")?
        .query_row(
            params![caller.actor, caller.session, now - NOTED_EVERY_SECONDS],
            |row| row.get(0),
        )?;
    if noted {
        seen(conn, &caller.actor, &caller.session, now)?;
    }
    Ok(Called {
        noted,
        told: untold(conn, caller)?,
    })
}

/// What the session of `caller` has not been told yet; it counts as told from here on.
pub fn untold(conn: &Connection, caller: &Caller) -> Result<Vec<String>, DbError> {
    super::note::heard(&caller.actor, &caller.session);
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

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::works::db::Db;

    fn event(seq: u32, time: &str, who: &str, hold: u32, content: &Value) -> WorkEvent {
        let mut event = json!({
            "schema": 1, "kind": "work_event", "at": format!("2026-12-25T{time}Z"), "authority": "unapproved-policy",
            "actor": {"agent_id": who, "session_id": format!("session-of-{who}")},
            "event_id": ulid::Ulid::new().to_string(), "work_id": "w1", "seq": seq, "hold": hold
        });
        let content = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(content);
        serde_json::from_value(event).unwrap()
    }

    fn opened() -> WorkEvent {
        let content = json!({"event": "open", "work_kind": "fix", "title": "Repair", "targets": ["standing#tests"]});
        event(1, "10:00:00", "ada", 1, &content)
    }

    fn handed(time: &str) -> WorkEvent {
        let content = json!({"event": "hand_over", "to": "bo", "brief": "go on"});
        event(2, time, "ada", 1, &content)
    }

    fn taken(time: &str, hold: u32) -> WorkEvent {
        let content = json!({"event": "hand_over", "to": "bo", "taken_from": {"agent_id": "ada"}, "reason": "ada is away"});
        event(2, time, "bo", hold, &content)
    }

    fn held(who: &str, number: u32, since: &str, ended: Option<&str>) -> Hold {
        Hold {
            number,
            actor: who.into(),
            session: format!("session-of-{who}"),
            since: format!("2026-12-25T{since}Z"),
            seen: 0,
            ended: ended.map(|how| Ended {
                how: how.into(),
                at: format!("2026-12-25T{since}Z"),
                note: None,
            }),
            shifts: 0,
        }
    }

    /// The hold after the records are read over `before`, twice, and what ada is then told.
    fn after(before: &Hold, events: Vec<WorkEvent>) -> (Hold, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("works.db")).unwrap();
        let work = Work { events };
        let tx = db.write().unwrap();
        write(&tx, "shop", "w1", before).unwrap();
        read_from_records(&tx, "shop", "w1", &work).unwrap();
        let once = read(&tx, "shop", "w1").unwrap().unwrap();
        read_from_records(&tx, "shop", "w1", &work).unwrap();
        assert_eq!(read(&tx, "shop", "w1").unwrap().unwrap(), once);
        let ada = Caller {
            actor: "ada".into(),
            session: "session-of-ada".into(),
        };
        (once, called(&tx, &ada, Utc::now()).unwrap().told)
    }

    #[test]
    fn a_later_hand_over_ends_a_hold_with_a_higher_number() {
        let copy = held("ada", 4, "10:05:00", None);
        let (hold, told) = after(&copy, vec![opened(), handed("11:00:00")]);
        assert_eq!(
            (hold.number, hold.ended.map(|ended| ended.how).as_deref()),
            (5, Some("was handed to bo"))
        );
        assert!(told.is_empty(), "{told:?}");

        let (hold, told) = after(&copy, vec![opened(), taken("11:00:00", 1)]);
        assert_eq!((hold.number, &*hold.actor, hold.ended), (5, "bo", None));
        assert_eq!(
            told,
            ["bo took over the work w1, which you held: ada is away"]
        );

        let released = held("ada", 4, "10:05:00", Some("was let go"));
        let (hold, told) = after(&released, vec![opened(), taken("11:00:00", 1)]);
        assert_eq!((hold.number, &*hold.actor, hold.ended), (5, "bo", None));
        assert!(told.is_empty(), "{told:?}");
    }

    #[test]
    fn a_claim_after_a_hand_over_or_in_its_second_stays() {
        for since in ["11:00:00", "11:00:01"] {
            let claim = held("cy", 3, since, None);
            for ended in [handed("11:00:00.900"), taken("11:00:00.900", 1)] {
                let (hold, _) = after(&claim, vec![opened(), ended]);
                assert_eq!(hold, claim);
            }
        }
    }

    /// Two clones: the later hand-over has the lower number. What the records left is not ended by it at the next reading.
    #[test]
    fn a_later_hand_over_with_a_lower_number_ends_a_hold_once() {
        for (number, then) in [(1, 7), (9, 10)] {
            let events = vec![opened(), taken("11:00:00", 6), handed("12:00:00")];
            let (hold, _) = after(&held("ada", number, "10:05:00", None), events);
            assert_eq!((hold.number, &*hold.actor), (then, "bo"));
        }
    }
}
