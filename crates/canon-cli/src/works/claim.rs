//! `canon works claim`: holding a work nobody holds.

use chrono::Utc;

use super::find::Found;
use super::hold::{self, Caller, Hold};
use super::place::{Place, writer};
use super::report::{Released, WorkHoldReport};
use super::{found, open_state, view};
use crate::cli::works::WorkClaimArgs;
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::context::resolve_repo_root;

/// What a holder goes on from: the brief, the draft and the rows left.
pub(crate) fn report(
    place: &Place,
    found: &Found,
    number: u32,
) -> Result<WorkHoldReport, CliError> {
    let draft = view::last_draft(place, found)?;
    let brief = view::last_brief(found);
    let list = view::list(found);
    let rows = view::left(list, &view::states(list, draft.as_ref(), brief.as_ref()));
    Ok(WorkHoldReport {
        id: found.id.clone(),
        title: found.work.title().map(str::to_string),
        hold: number,
        this_folder_alone: !place.served,
        taken_from: None,
        released: None,
        brief: brief.map(|(brief, _)| brief),
        draft: draft.map(|(draft, _)| draft),
        rows,
    })
}

/// The hold a caller has on a work after it asked for one.
struct Taken {
    number: u32,
    is_new: bool,
    /// The end of the hold before a new one.
    before: Option<Released>,
}

/// Takes the work for `caller`.
fn take(place: &mut Place, found: &Found, caller: &Caller) -> Result<Taken, CliError> {
    let now = Utc::now();
    let silent_after = place.silent_after;
    let here = place.here.clone();
    let sql = |error: rusqlite::Error| super::place::db_error(&error.into());
    let tx = place.db.write()?;
    let held = hold::read(&tx, &here, &found.id)?;
    if let Some(held) = &held {
        if held.is_of(caller) {
            return Ok(Taken {
                number: held.number,
                is_new: false,
                before: None,
            });
        }
        let id = &found.id;
        let holder = held.holder(now, silent_after);
        if let Some(holder) = holder.as_ref().filter(|holder| !holder.silent) {
            return Err(refused(
                "WORK_HOLD_CONFLICT",
                format!(
                    "{} holds the work {id} since {}, in the session {}, with number {}",
                    holder.actor, holder.since, holder.session, holder.number
                ),
            )
            .hint(atip::Hint::text(format!(
                "take other work, ask {} to hand it over, or take it with a reason: `canon works take-over {id} --reason <why>`",
                holder.actor
            ))));
        }
        if holder.is_some() {
            let by = &caller.actor;
            hold::tell(
                &tx,
                &held.actor,
                &held.session,
                &format!(
                    "{by} holds the work {id} now, which you held: no call had come from your session for {} hours",
                    silent_after / 3600
                ),
            )?;
        }
    }
    let number = hold::next_number(held.as_ref(), found.work.highest_hold());
    let hold = Hold {
        number,
        actor: caller.actor.clone(),
        session: caller.session.clone(),
        since: super::view::time(now),
        seen: now.timestamp(),
        ended: None,
        shifts: held.as_ref().map_or(0, |held| held.shifts_with(caller)),
    };
    hold::write(&tx, &here, &found.id, &hold).map_err(sql)?;
    tx.commit().map_err(sql)?;
    super::note::held_or_drafted(&here, &found.id);
    Ok(Taken {
        number,
        is_new: true,
        before: held
            .and_then(|held| held.ended)
            .map(|ended| ended.released()),
    })
}

fn claim(args: &WorkClaimArgs) -> Result<(WorkHoldReport, bool), CliError> {
    let (caller, _) = writer(&args.author)?;
    let mut place = Place::enter(&resolve_repo_root(&args.repo), Some(&caller))?;
    let found = found::here(&place, "/id", &args.id)?;
    open_state::require_open(&found)?;
    super::stages::require_stage_actor(&place, &found, &caller.actor, None, "/actor")?;
    let mut taken = take(&mut place, &found, &caller)?;
    if !taken.is_new {
        place.answered()?;
    } else if place.settle()? {
        taken = take(&mut place, &found, &caller)?;
    }
    let mut report = report(&place, &found, taken.number)?;
    report.released = taken.before;
    Ok((report, taken.is_new))
}

/// Says what a holder goes on from.
pub(crate) fn say(report: &WorkHoldReport) {
    crate::say!(
        false,
        "you hold {}{} (number {}){}",
        report.id,
        report
            .title
            .as_ref()
            .map_or_default(|title| format!("  {title}")),
        report.hold,
        if report.this_folder_alone {
            ". No server keeps it: it is known in this folder alone"
        } else {
            ""
        }
    );
    if let Some(from) = &report.taken_from {
        crate::say!(
            false,
            "taken from {}, who is told with the next answer",
            from.actor
        );
    }
    if let Some(note) = report.released.as_ref().and_then(|end| end.note.as_ref()) {
        crate::say!(false, "let go of before: {note}");
    }
    if !report.rows.is_empty() {
        crate::say!(
            false,
            "{} row(s) left: {}",
            report.rows.len(),
            some(&report.rows)
        );
    }
    if let Some(brief) = &report.brief {
        crate::say!(
            false,
            "\n{}:\n{}",
            view::brief_head(brief),
            brief.text.trim_end()
        );
    }
    if let Some(draft) = &report.draft {
        crate::say!(
            false,
            "\ndraft of {}, {}:\n{}",
            draft.by,
            draft.at,
            draft.text.trim_end()
        );
    }
}

/// The first of `rows`, and how many more there are.
pub(crate) fn some(rows: &[String]) -> String {
    const SHOWN: usize = 10;
    let first = rows
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match rows.len().checked_sub(SHOWN) {
        Some(more @ 1..) => format!("{first} and {more} more (all with --json)"),
        _ => first,
    }
}

pub(crate) fn run(args: &WorkClaimArgs) -> u8 {
    match claim(args) {
        Ok((report, new)) => {
            if !new {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works claim", &report);
            } else {
                say(&report);
            }
            0
        }
        Err(e) => e.emit("canon works claim", args.json),
    }
}
