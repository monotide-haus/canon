//! `canon items mark`: there is nothing to build, the item means something else now, or somebody looked at it since.

use canon_model::{ItemContent, WorkId};
use chrono::Utc;
use rusqlite::params;

use super::say::{say, Call, ItemLineReport};
use crate::cli::items::{ItemMarkArgs, MarkArg};
use crate::cli_error::{failed, refused, CliError};
use crate::works::{act, found, hold};

/// The work `given` as whoever looked at `item` for it names it.
fn looked_for(call: &Call<'_>, item: &str, given: &str) -> Result<WorkId, CliError> {
    let place = &call.place;
    let work = found::readable(place, "/for", given)?;
    let names = call.lines.names(item);
    let before = call.lines.became(item);
    let mut is_about = place
        .db
        .conn()
        .prepare_cached("SELECT 1 FROM target WHERE work = ?1 AND repository = ?2 AND item = ?3")
        .map_err(crate::works::db::DbError::from)?;
    let mut is_about_it = false;
    for name in names.iter().chain(before.iter().map(|(from, _)| from)) {
        is_about_it |= is_about
            .exists(params![work.key, place.here, name])
            .map_err(crate::works::db::DbError::from)?;
    }
    if work.hidden || !is_about_it {
        return Err(refused(
            "WORK_NOT_FOUND",
            format!("no work `{given}` is about `{item}`"),
        )
        .field("/for")
        .hint(atip::Hint::text(format!(
            "`canon works list --item {item}` shows the works about it"
        ))));
    }
    let holder = hold::read(place.db.conn(), &work.repository, &work.id)?
        .filter(|held| !held.is_of(&call.caller))
        .and_then(|held| held.holder(Utc::now(), place.silent_after))
        .filter(|holder| !holder.silent);
    if let Some(holder) = holder {
        return Err(refused(
            "WORK_HOLD_CONFLICT",
            format!(
                "{} holds the work {} and looks at it",
                holder.actor, work.id
            ),
        )
        .field("/for")
        .hint(atip::Hint::text(
            "whoever works on it says that it still fits; anybody may once nobody holds it",
        )));
    }
    WorkId::parse(&work.id).map_err(|error| failed("INTERNAL", error.to_string()))
}

fn mark(args: &ItemMarkArgs) -> Result<(ItemLineReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "items mark", "item": args.item, "mark": format!("{:?}", args.mark),
        "reason": args.reason, "decision": args.decision, "for": args.for_work,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    let (event, new) = call.record(|call| {
        call.require_here("/item", &args.item)?;
        let item = args.item.clone();
        Ok(match args.mark {
            MarkArg::Note => ItemContent::Note {
                item,
                reason: args.reason.clone().unwrap_or_default(),
            },
            MarkArg::Changed => ItemContent::Changed {
                item,
                decision: args.decision.clone().unwrap_or_default(),
            },
            MarkArg::Looked => {
                let given = args.for_work.as_deref().unwrap_or_default();
                let work = looked_for(call, &item, given)?;
                ItemContent::Looked { item, work }
            }
        })
    })?;
    Ok((call.report(&event)?, new))
}

pub(crate) fn run_mark(args: &ItemMarkArgs) -> u8 {
    act::emit("canon items mark", args.json, mark(args), say)
}
