//! `canon works ask`, `wait` and `block`: what keeps a work, or what it keeps, from going on.

use canon_model::work_event::{WorkQuestion, WorkStop};
use canon_model::WorkContent;

use super::act::{self, Call};
use super::report::WorkEventReport;
use super::{find, open_state};
use crate::cli::works::{WorkAskArgs, WorkStopArgs, WorkWaitArgs};
use crate::cli_error::CliError;

type Until = Option<chrono::DateTime<chrono::Utc>>;

fn ask(args: &WorkAskArgs) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "works ask", "id": args.id, "whom": args.whom, "ref": args.reference, "note": args.note,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        open_state::require_open(&call.found)?;
        let question = WorkQuestion {
            whom: args.whom.clone(),
            reference: args.reference.clone(),
            note: args.note.clone(),
        };
        Ok((call.hold_of_caller()?, vec![WorkContent::Ask(question)]))
    })
}

fn stop(
    name: &str,
    args: &WorkStopArgs,
    until: Until,
) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": name, "id": args.id, "on": args.on, "ref": args.reference, "note": args.note, "until": until,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        open_state::require_open(&call.found)?;
        // a work is written with its whole id; anything else as it was given
        let what = match find::anywhere(&call.place, &args.on)? {
            Some(work) if work.repository == call.place.here => work.id,
            Some(work) => format!("{}:{}", work.repository, work.id),
            None => args.on.clone(),
        };
        let stop = WorkStop {
            what,
            reference: args.reference.clone(),
            note: args.note.clone(),
            until,
        };
        let content = if name == "works block" {
            WorkContent::Block(stop)
        } else {
            WorkContent::Wait(stop)
        };
        Ok((call.hold_of_caller()?, vec![content]))
    })
}

fn say(report: &WorkEventReport, what: &str) {
    crate::say!(
        false,
        "{} {what}. `canon works settle {} --event {} --note '<the answer>'` ends it",
        report.id,
        report.id,
        report.event
    );
}

pub(crate) fn run_ask(args: &WorkAskArgs) -> u8 {
    act::emit("canon works ask", args.json, ask(args), |report| {
        say(report, &format!("waits for an answer of {}", args.whom));
    })
}

pub(crate) fn run_wait(args: &WorkWaitArgs) -> u8 {
    let until = args.until;
    let args = &args.stop;
    act::emit(
        "canon works wait",
        args.json,
        stop("works wait", args, until),
        |report| {
            say(report, &format!("waits for {}", args.on));
        },
    )
}

pub(crate) fn run_block(args: &WorkStopArgs) -> u8 {
    act::emit(
        "canon works block",
        args.json,
        stop("works block", args, None),
        |report| {
            say(report, &format!("blocks {}", args.on));
        },
    )
}
