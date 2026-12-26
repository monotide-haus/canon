//! `canon works hand`: giving a work to somebody else, with a brief.

use std::path::Path;

use canon_model::work_event::{HandOver, WorkHandOver};
use canon_model::WorkContent;

use super::act::{self, Call};
use super::arguments::at;
use super::report::WorkEventReport;
use super::{described, lines, open_state, own, view};
use crate::cli::works::WorkHandArgs;
use crate::cli_error::{refused, CliError};
use crate::context::resolve_repo_root;

fn hand(args: &WorkHandArgs) -> Result<(WorkEventReport, bool), CliError> {
    let repo = resolve_repo_root(&args.repo);
    let brief = args
        .file
        .as_deref()
        .map(|file| lines::text(&repo, file, "/file"))
        .transpose()?;
    let states = args
        .rows
        .as_deref()
        .map(|file| lines::states(&repo, file).map(|states| (file, states)))
        .transpose()?;
    let asked = serde_json::json!({
        "call": "works hand", "id": args.id, "receiver": args.receiver, "brief": brief,
        "rows": states.as_ref().map(|(_, states)| states), "number": args.number,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    let (events, new) = call.record(|call| {
        let Call { place, found, .. } = call;
        open_state::require_open(found)?;
        let held = own::require(place, found, &call.caller, args.number)?;
        described::require_described(found)?;
        let list = view::list(found);
        if let Some((file, states)) = &states {
            lines::of_list(list, states, file)?;
        }
        let draft = view::last_draft(place, found)?;
        let states = match states {
            Some((_, states)) => states,
            None => view::states(list, draft.as_ref(), view::last_brief(found).as_ref()),
        };
        // a draft of an earlier holder is no brief of this one
        let own_draft = draft.filter(|(draft, _)| draft.number == held.number);
        let Some(brief) = brief.or_else(|| own_draft.map(|(draft, _)| draft.text)) else {
            return Err(at(refused(
                "WORK_BRIEF_REQUIRED",
                format!("nothing tells {} where the work stands", args.receiver),
            ), "/file")
            .hint(atip::Hint::text(
                "write what is done, what is left and what to look out for into a file, and add `--file <file>`",
            )));
        };
        let hand_over = WorkHandOver {
            to: args.receiver.clone(),
            how: HandOver::Given {
                brief,
                rows: view::left(list, &states),
            },
        };
        Ok((Some(held.number), vec![WorkContent::HandOver(hand_over)]))
    })?;
    if let Some(WorkContent::HandOver(WorkHandOver {
        how: HandOver::Given { brief, .. },
        ..
    })) = events.first().map(|event| &event.content)
    {
        warn_missing(&repo, brief)?;
    }
    Ok((call.report(&events)?, new))
}

/// Says what the brief of a hand-over lacks. The hand-over stands.
fn warn_missing(repo: &Path, brief: &str) -> Result<(), CliError> {
    let language = crate::language::for_brief(repo, brief)
        .map_err(|error| crate::read_cause::config_error(error.to_string()))?
        .language;
    let missing = crate::brief_parts::missing_of_hand_over(brief, &language);
    if !missing.is_empty() {
        crate::json_out::warn(
            "WORK_BRIEF_INCOMPLETE",
            format!(
                "the brief of the hand-over says nothing under `{}`; the work is handed over as it is",
                missing.join("`, `")
            ),
        );
    }
    Ok(())
}

pub(crate) fn run(args: &WorkHandArgs) -> u8 {
    act::emit("canon works hand", args.json, hand(args), |report| {
        crate::say!(
            false,
            "handed {} to {}, who takes it with `canon works claim {}`",
            report.id,
            args.receiver,
            report.id
        );
    })
}
