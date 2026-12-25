//! `canon works settle`: the end of a question, a wait or a block.

use canon_model::work_event::WorkSettlement;
use canon_model::{WorkContent, WorkEventId};

use super::act::{self, Call};
use super::arguments::at;
use super::event::{Stop, Work};
use super::report::WorkEventReport;
use crate::cli::works::WorkSettleArgs;
use crate::cli_error::{refused, CliError};

/// The questions, waits and blocks that nothing ended.
fn standing(work: &Work) -> Vec<Stop<'_>> {
    work.stops()
        .filter(|stop| {
            !work.events.iter().any(
                |later| matches!(&later.content, WorkContent::Settle(end) if end.of == stop.id),
            )
        })
        .collect()
}

fn is_named(id: WorkEventId, given: &str) -> bool {
    let id = id.to_string();
    id.eq_ignore_ascii_case(given)
        || (given.len() >= 8 && crate::short::of_id(&id).starts_with(&given.to_ascii_lowercase()))
}

fn settle(args: &WorkSettleArgs) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "works settle", "id": args.id, "event": args.event, "ref": args.reference, "note": args.note,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        let work = &call.found.work;
        let standing = standing(work);
        let ends = match &args.event {
            Some(given) => standing.iter().find(|stop| is_named(stop.id, given)),
            None => standing.first().filter(|_| standing.len() == 1),
        };
        let Some(ends) = ends else {
            let ids: Vec<String> = standing.iter().map(|stop| stop.id.to_string()).collect();
            let is_there = |given: &str| {
                work.stops().any(|stop| is_named(stop.id, given))
                    || work
                        .events
                        .iter()
                        .any(|event| is_named(event.event_id, given))
            };
            let why = match &args.event {
                Some(given) if is_there(given) => {
                    format!("`{given}` is no question, wait or block that still stands")
                }
                Some(given) => format!("the work {} has no event `{given}`", call.found.id),
                None if ids.is_empty() => {
                    format!(
                        "the work {} waits for nothing and blocks nothing",
                        call.found.id
                    )
                }
                None => format!(
                    "{} questions, waits and blocks of the work {} stand: {}",
                    ids.len(),
                    call.found.id,
                    ids.join(", ")
                ),
            };
            return Err(at(refused("WORK_EVENT_NOT_FOUND", why), "/event")
                .expected(ids)
                .hint(atip::Hint::text(format!(
                    "`canon works get {}` shows what stands; name one with `--event <id>`",
                    call.found.id
                ))));
        };
        let settlement = WorkSettlement {
            of: ends.id,
            reference: args.reference.clone(),
            note: args.note.clone(),
        };
        Ok((
            call.hold_of_caller()?,
            vec![WorkContent::Settle(settlement)],
        ))
    })
}

pub(crate) fn run(args: &WorkSettleArgs) -> u8 {
    act::emit("canon works settle", args.json, settle(args), |report| {
        crate::say!(false, "settled on {}", report.id);
    })
}
