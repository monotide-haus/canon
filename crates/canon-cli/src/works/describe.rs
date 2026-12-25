//! `canon works describe`: what a work that was brought in is about and delivers. It is said and compared as an opening is
//! ([`super::open`]).

use chrono::Utc;

use super::find::Found;
use super::hold::{self, Caller};
use super::open::{open, say};
use super::open_state;
use super::place::Place;
use crate::cli::works::WorkOpenArgs;
use crate::cli_error::{refused, CliError, CliErrorExt as _};

/// Refuses to describe a work that is over or has a description, or that somebody else is at.
pub(crate) fn require_describable(
    place: &Place,
    found: &Found,
    caller: &Caller,
) -> Result<(), CliError> {
    open_state::require_open(found)?;
    let id = &found.id;
    if !found.work.is_undescribed() {
        return Err(refused(
            "WORK_STATE_CONFLICT",
            format!("the work {id} says already what it is about and delivers"),
        )
        .field("/id")
        .hint(atip::Hint::text(format!(
            "`canon works get {id}` shows it; for something else, open a new work"
        ))));
    }
    let held = hold::read(place.db.conn(), &place.here, id)?;
    let holder = held
        .filter(|held| !held.is_of(caller))
        .and_then(|held| held.holder(Utc::now(), place.silent_after))
        .filter(|holder| !holder.silent);
    match holder {
        None => Ok(()),
        Some(holder) => Err(refused(
            "WORK_HOLD_CONFLICT",
            format!("{} holds the work {id} since {}", holder.actor, holder.since),
        )
        .field("/id")
        .hint(atip::Hint::text(format!(
            "whoever holds it says what it is about: ask {}, or take it with a reason: `canon works take-over {id} --reason <why>`",
            holder.actor
        )))),
    }
}

/// `canon works describe`: `args` hold what it says of the work `id`.
pub(crate) fn run(id: &str, args: &WorkOpenArgs) -> u8 {
    match open(args, Some(id)) {
        Ok((report, new)) => {
            if !new {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works describe", &report);
            } else {
                say(&report, "described");
            }
            0
        }
        Err(e) => e.emit("canon works describe", args.json),
    }
}
