//! The refusal of a call that only the holder of a work may make.

use super::arguments::at;
use super::find::Found;
use super::hold::{self, Caller, Hold};
use super::place::Place;
use crate::cli_error::{refused, CliError};

/// The hold `caller` has on the work, which must be the one with `number` when the call names it.
///
/// # Errors
/// `WORK_HOLD_STALE` when the caller held the work before and does not now, `WORK_HOLD_REQUIRED` when it never did.
pub(crate) fn require(
    place: &Place,
    found: &Found,
    caller: &Caller,
    number: Option<u32>,
) -> Result<Hold, CliError> {
    let conn = place.db.conn();
    let held = hold::read(conn, &place.here, &found.id)?;
    if let Some(held) = &held {
        if held.is_of(caller) && number.is_none_or(|number| number == held.number) {
            return Ok(held.clone());
        }
    }
    let now = held.as_ref().map_or_else(
        || "nobody holds it".to_string(),
        |held| match &held.ended {
            Some(ended) => format!("hold {} {}", held.number, ended.text()),
            None => format!(
                "{} holds it since {} with number {}",
                held.actor, held.since, held.number
            ),
        },
    );
    let drafted: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM draft WHERE repository = ?1 AND work = ?2 AND actor = ?3 AND session = ?4)")
        .and_then(|mut drafted| {
            drafted.query_row(
                [&place.here, &found.id, &caller.actor, &caller.session],
                |row| row.get(0),
            )
        })
        .map_err(|error| super::place::db_error(&error.into()))?;
    let recorded = found.work.events.iter().any(|event| {
        let actor = &event.envelope.actor;
        event.hold.is_some()
            && actor.agent_id == caller.actor
            && actor
                .session_id
                .as_ref()
                .is_some_and(|session| session.as_str() == caller.session)
    });
    let brought_in = found
        .work
        .import()
        .and_then(|import| import.holder.as_ref());
    let was_brought_in = brought_in
        .is_some_and(|holder| holder.actor == caller.actor && holder.session == caller.session);
    let id = &found.id;
    if number.is_some() || drafted || recorded || was_brought_in {
        return Err(refused(
            "WORK_HOLD_STALE",
            format!("your hold on the work {id} ended: {now}. Nothing was written"),
        )
        .hint(atip::Hint::text(format!(
            "keep your draft and read `canon works get {id}`; when nobody holds it, `canon works claim {id}` takes it again"
        ))));
    }
    Err(refused(
        "WORK_HOLD_REQUIRED",
        format!("you do not hold the work {id}: {now}"),
    )
    .hint(atip::Hint::text(format!(
        "`canon works claim {id}` takes it when nobody holds it"
    ))))
}

/// The one work `caller` holds, for a call that names none.
pub(crate) fn only_one(place: &Place, caller: &Caller) -> Result<String, CliError> {
    let mut held = hold::held_by(place.db.conn(), &place.here, caller)?;
    if held.len() == 1 {
        return Ok(held.remove(0));
    }
    let what = if held.is_empty() {
        "you hold no work".to_string()
    } else {
        format!("you hold {} works: {}", held.len(), held.join(", "))
    };
    Err(at(refused("WORK_HOLD_REQUIRED", what), "/work")
        .expected(held)
        .hint(atip::Hint::text(
            "name the work; `canon works list --mine` shows what you hold",
        )))
}
