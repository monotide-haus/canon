//! `canon works settle`: the end of a question, a wait or a block.

use canon_model::work_event::WorkSettlement;
use canon_model::{WorkContent, WorkEvent};

use super::act::{self, Call};
use super::arguments::at;
use super::event::Work;
use super::report::WorkEventReport;
use crate::cli::works::WorkSettleArgs;
use crate::cli_error::{refused, CliError};

/// The questions, waits and blocks that nothing ended.
fn standing(work: &Work) -> Vec<&WorkEvent> {
    work.events
        .iter()
        .filter(|event| {
            matches!(
                event.content,
                WorkContent::Ask(_) | WorkContent::Wait(_) | WorkContent::Block(_)
            ) && !work.events.iter().any(|later| {
                matches!(&later.content, WorkContent::Settle(end) if end.of == event.event_id)
            })
        })
        .collect()
}

fn is_named(event: &WorkEvent, given: &str) -> bool {
    let id = event.event_id.to_string();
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
            Some(given) => standing.iter().find(|event| is_named(event, given)),
            None => standing.first().filter(|_| standing.len() == 1),
        };
        let Some(ends) = ends else {
            let ids: Vec<String> = standing
                .iter()
                .map(|event| event.event_id.to_string())
                .collect();
            let why = match &args.event {
                Some(given) if work.events.iter().any(|event| is_named(event, given)) => {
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
            of: ends.event_id,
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
