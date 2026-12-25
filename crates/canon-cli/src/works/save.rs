//! `canon works save`: the draft of the next brief, and where the rows stand.

use canon_model::work_event::RowOutcome;
use chrono::Utc;
use rusqlite::params;

use super::hold::Caller;
use super::place::{db_error, writer, Place};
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

fn save(args: &WorkSaveArgs) -> Result<(WorkSaveReport, bool), CliError> {
    let (caller, _) = writer(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let body = lines::text(&repo, &args.file, "/file")?;
    let given = args
        .rows
        .as_deref()
        .map(|file| lines::states(&repo, file).map(|states| (file, states)))
        .transpose()?;
    let mut place = Place::enter(&repo, Some(&caller))?;
    let found = found::here(&place, "/id", &args.id)?;
    open_state::require_open(&found)?;
    let held = own::require(&place, &found, &caller, args.number)?;
    if let Some((file, states)) = &given {
        lines::of_list(view::list(&found), states, file)?;
    }
    let last = view::last_draft(&place, &place.here, &found.id)?;
    let states = match given {
        Some((_, states)) => states,
        None => view::states(
            view::list(&found),
            last.as_ref(),
            view::last_brief(&found).as_ref(),
        ),
    };
    let report = |at: String| WorkSaveReport {
        id: found.id.clone(),
        hold: held.number,
        at,
    };
    if let Some((draft, saved)) = last {
        if draft.number == held.number && draft.text == body && saved == states {
            place.answered()?;
            return Ok((report(draft.at), false));
        }
    }
    if place.settle()? {
        own::require(&place, &found, &caller, Some(held.number))?;
    }
    let at = write(&place, &found.id, &caller, held.number, &body, &states)?;
    Ok((report(at), true))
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
