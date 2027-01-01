//! `canon works save`: the draft of the next brief, and where the rows stand.

use canon_model::work_event::RowOutcome;
use chrono::Utc;
use rusqlite::params;

use super::find::Found;
use super::hold::Caller;
use super::place::{Place, db_error, writer};
use super::report::WorkSaveReport;
use super::{found, lines, open_state, own, view};
use crate::cli::works::WorkSaveArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

/// Writes the draft of the hold `number`; an earlier one of the same hold is replaced.
pub(crate) fn write(
    place: &Place,
    work: &str,
    caller: &Caller,
    number: u32,
    body: &str,
    states: &[RowOutcome],
) -> Result<String, CliError> {
    let at = super::view::time(Utc::now());
    let states = serde_json::to_string(states)
        .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))?;
    place
        .db
        .conn()
        .execute(
            "INSERT OR REPLACE INTO draft (repository, work, number, actor, session, at, body, states) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![place.here, work, number, caller.actor, caller.session, at, body, states],
        )
        .map_err(|error| db_error(&error.into()))?;
    Ok(at)
}

/// What a call saves, and for whom.
struct Saving<'a> {
    caller: &'a Caller,
    /// The hold the call names.
    number: Option<u32>,
    body: &'a str,
    /// The states of the rows, when the call says them.
    states: Option<&'a [RowOutcome]>,
}

/// Where the draft goes.
struct Checked {
    hold: u32,
    states: Vec<RowOutcome>,
    /// The time of the last draft, when it says the same.
    is_there: Option<String>,
}

/// Whether the caller may save, and what is there already.
fn check(place: &Place, found: &Found, saving: &Saving<'_>) -> Result<Checked, CliError> {
    let hold = own::require(place, found, saving.caller, saving.number)?.number;
    let last = view::last_draft(place, found)?;
    let states = saving.states.map_or_else(
        || {
            view::states(
                view::list(found),
                last.as_ref(),
                view::last_brief(found).as_ref(),
            )
        },
        <[_]>::to_vec,
    );
    let is_there = last
        .filter(|(draft, saved)| {
            draft.number == hold && draft.text == saving.body && *saved == states
        })
        .map(|(draft, _)| draft.at);
    Ok(Checked {
        hold,
        states,
        is_there,
    })
}

/// Checks and writes in one transaction, so nobody takes the work in between: the hold, the time of the draft and whether it is
/// new. `checked` runs between the two.
fn check_and_write(
    place: &Place,
    found: &Found,
    saving: &Saving<'_>,
    checked: impl FnOnce(),
) -> Result<(u32, String, bool), CliError> {
    let tx = place.db.write_as_read()?;
    let to = check(place, found, saving)?;
    checked();
    if let Some(at) = to.is_there {
        return Ok((to.hold, at, false));
    }
    let at = write(
        place,
        &found.id,
        saving.caller,
        to.hold,
        saving.body,
        &to.states,
    )?;
    tx.commit().map_err(|error| db_error(&error.into()))?;
    super::note::held_or_drafted(&place.here, &found.id);
    Ok((to.hold, at, true))
}

fn save(args: &WorkSaveArgs) -> Result<(WorkSaveReport, bool), CliError> {
    let (caller, _) = writer(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let body = lines::text(&repo, &args.file, "/file")?;
    let states = args
        .rows
        .as_deref()
        .map(|file| lines::states(&repo, file).map(|states| (file, states)))
        .transpose()?;
    let saving = Saving {
        caller: &caller,
        number: args.number,
        body: &body,
        states: states.as_ref().map(|(_, states)| states.as_slice()),
    };
    let find = |place: &Place| -> Result<Found, CliError> {
        let found = found::here(place, "/id", &args.id)?;
        open_state::require_open(&found)?;
        if let Some((file, states)) = &states {
            lines::of_list(view::list(&found), states, file)?;
        }
        Ok(found)
    };
    let mut place = Place::enter(&repo, Some(&caller))?;
    let mut found = find(&place)?;
    let there = check(&place, &found, &saving)?;
    let (hold, at, is_new) = if let Some(at) = there.is_there {
        place.answered()?;
        (there.hold, at, false)
    } else {
        if place.settle()? {
            found = find(&place)?;
        }
        check_and_write(&place, &found, &saving, || {})?
    };
    let report = WorkSaveReport {
        id: found.id,
        hold,
        at,
    };
    Ok((report, is_new))
}

pub(crate) fn run(args: &WorkSaveArgs) -> u8 {
    match save(args) {
        Ok((report, new)) => {
            if !new {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works save", &report);
            } else {
                crate::say!(false, "saved the draft of {} at {}", report.id, report.at);
            }
            0
        }
        Err(e) => e.emit("canon works save", args.json),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use canon_model::{WorkEvent, paths};
    use rusqlite::{Connection, ErrorCode};
    use serde_json::json;

    use super::*;

    fn saving<'a>(caller: &'a Caller, body: &'a str) -> Saving<'a> {
        Saving {
            caller,
            number: None,
            body,
            states: None,
        }
    }

    #[test]
    fn nobody_takes_a_work_between_the_check_of_the_hold_and_the_draft() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        std::fs::write(repo.join("canon.yaml"), "storage: { mode: local }\n").unwrap();
        let opened: WorkEvent = serde_json::from_value(json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "authority": "unapproved-policy",
            "actor": {"agent_id": "ada", "session_id": "s-1"},
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPK8", "work_id": "w1", "seq": 1, "hold": 1,
            "event": "open", "work_kind": "fix", "title": "t", "targets": ["standing#tests"]
        }))
        .unwrap();
        canon_store::store::Store::new(repo, false)
            .persist(&opened)
            .unwrap();
        let ada = Caller {
            actor: "ada".to_string(),
            session: "s-1".to_string(),
        };
        let mut place = Place::enter(repo, Some(&ada)).unwrap();
        place.settle().unwrap();
        let found = found::here(&place, "/id", "w1").unwrap();

        let other = Connection::open(repo.join(paths::WORKS_DB_FILE)).unwrap();
        other.busy_timeout(Duration::ZERO).unwrap();
        let take = || {
            other.execute(
                "UPDATE hold SET number = 2, actor = 'bo', session = 's-2' WHERE work = 'w1'",
                [],
            )
        };
        // another run writes for longer than one waits: nothing is saved, and the caller is told to come again
        place.db.conn().busy_timeout(Duration::ZERO).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let busy = check_and_write(&place, &found, &saving(&ada, "first"), || {
            panic!("it waits before it looks")
        });
        assert_eq!(busy.unwrap_err().code(), "WORKS_DB_UNAVAILABLE");
        other.execute_batch("ROLLBACK").unwrap();

        let (hold, _, is_new) = check_and_write(&place, &found, &saving(&ada, "first"), || {
            let refused = take().unwrap_err();
            assert_eq!(refused.sqlite_error_code(), Some(ErrorCode::DatabaseBusy));
        })
        .unwrap();
        assert_eq!((hold, is_new), (1, true));

        assert_eq!(take().unwrap(), 1);
        let late = check_and_write(&place, &found, &saving(&ada, "second"), || {
            panic!("it may not save")
        });
        assert_eq!(late.unwrap_err().code(), "WORK_HOLD_STALE");
        let (draft, _) = view::last_draft(&place, &found).unwrap().unwrap();
        assert_eq!((draft.number, draft.text.as_str()), (1, "first"));
    }
}
