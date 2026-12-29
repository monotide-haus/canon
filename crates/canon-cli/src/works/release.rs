//! `canon works release`: letting go of a work, or of every work a session holds.

use super::hold;
use super::place::{db_error, writer, Place};
use super::report::WorkReleaseReport;
use super::{found, own};
use crate::cli::works::WorkReleaseArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

fn release(args: &WorkReleaseArgs) -> Result<WorkReleaseReport, CliError> {
    let (caller, _) = writer(&args.author)?;
    let at = super::view::time(chrono::Utc::now());
    let mut place = Place::enter(&resolve_repo_root(&args.repo), Some(&caller))?;
    let (works, how) = match &args.work {
        None => (
            hold::held_by(place.db.conn(), &place.here, &caller)?,
            "ended with its session".to_string(),
        ),
        Some(given) => {
            let found = found::here(&place, "/work", given)?;
            let let_go = hold::read(place.db.conn(), &place.here, &found.id)?.is_some_and(|held| {
                held.ended.is_some() && held.actor == caller.actor && held.session == caller.session
            });
            if let_go {
                (Vec::new(), String::new())
            } else {
                own::require(&place, &found, &caller, None)?;
                (vec![found.id], format!("was released by {}", caller.actor))
            }
        }
    };
    if works.is_empty() {
        place.answered()?;
    } else {
        place.settle()?;
    }
    let mut released = Vec::new();
    for work in works {
        let ended = place
            .db
            .conn()
            .execute(
                "UPDATE hold SET ended = ?5, ended_at = ?6, note = ?7 WHERE repository = ?1 AND work = ?2 AND actor = ?3 AND session = ?4 AND ended IS NULL",
                rusqlite::params![place.here, work, caller.actor, caller.session, how, at, args.note],
            )
            .map_err(|error| db_error(&error.into()))?;
        if ended > 0 {
            super::note::held_or_drafted(&place.here, &work);
            released.push(work);
        }
    }
    Ok(WorkReleaseReport { released })
}

pub(crate) fn run(args: &WorkReleaseArgs) -> u8 {
    match release(args) {
        Ok(report) => {
            if report.released.is_empty() {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works release", &report);
            } else if report.released.is_empty() {
                crate::say!(false, "there was nothing to let go of");
            } else {
                crate::say!(false, "let go of {}", report.released.join(", "));
            }
            0
        }
        Err(e) => e.emit("canon works release", args.json),
    }
}
