//! `canon works look`: what another agent says of a work that is done separately.

use canon_model::work_event::{AnswerKind, LookVerdict, WorkLook};
use canon_model::{WorkContent, WorkEvent};

use super::act::{self, Call};
use super::event::Work;
use super::report::WorkEventReport;
use crate::cli::works::{VerdictArg, WorkLookArgs};
use crate::cli_error::{refused, CliError};

/// The answers "separately" of a work that nobody has looked at.
pub(crate) fn unread(work: &Work) -> impl Iterator<Item = &WorkEvent> {
    work.events.iter().filter(|event| {
        matches!(&event.content, WorkContent::Answer(answer) if answer.answer == AnswerKind::Separately)
            && !work.events.iter().any(|later| {
                matches!(&later.content, WorkContent::Look(look) if look.answer_event == event.event_id)
            })
    })
}

fn look(args: &WorkLookArgs) -> Result<(WorkEventReport, bool), CliError> {
    let verdict = match args.verdict {
        VerdictArg::Separate => LookVerdict::Separate,
        VerdictArg::Same => LookVerdict::Same,
    };
    let asked = serde_json::json!({
        "call": "works look", "id": args.id, "verdict": verdict, "note": args.note,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    call.answer(|call| {
        let id = &call.found.id;
        let unread: Vec<&WorkEvent> = unread(&call.found.work).collect();
        if unread.is_empty() {
            return Err(refused(
                "WORK_EVENT_NOT_FOUND",
                format!("the work {id} has no \"separately\" that nobody looked at"),
            )
            .field("/id")
            .hint(atip::Hint::text(
                "`canon works list --unread-separate` shows the works that have one",
            )));
        }
        let is_author = |event: &&WorkEvent| {
            let author = &event.envelope.actor;
            author.agent_id == call.caller.actor
                || author
                    .session_id
                    .as_ref()
                    .is_some_and(|session| session.as_str() == call.caller.session)
        };
        if unread.iter().any(is_author) {
            return Err(refused(
                "WORK_SELF_LOOK_DENIED",
                format!("you said yourself that the work {id} is separate"),
            )
            .hint(atip::Hint::text(
                "another agent looks at it, in a session of its own; the work goes on meanwhile",
            )));
        }
        let looks = unread
            .iter()
            .map(|event| {
                WorkContent::Look(WorkLook {
                    answer_event: event.event_id,
                    verdict,
                    note: args.note.clone(),
                })
            })
            .collect();
        Ok((None, looks))
    })
}

pub(crate) fn run(args: &WorkLookArgs) -> u8 {
    act::emit("canon works look", args.json, look(args), |report| {
        crate::say!(
            false,
            "{}: {}",
            report.id,
            match args.verdict {
                VerdictArg::Separate => "rightly separate",
                VerdictArg::Same => "the same work as the other one",
            }
        );
    })
}
