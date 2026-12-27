//! `canon works searched`: what was looked for, said after the opening. It is one more event of the work, with the notes an
//! opening takes.

use std::collections::BTreeSet;

use canon_model::work_event::{Assignment, Deliverable, SearchNote};
use canon_model::WorkContent;

use super::act::{self, Call};
use super::arguments::at;
use super::described::require_described;
use super::open::{names, notes, pairs, warn_unsearched};
use super::open_state;
use super::report::WorkEventReport;
use crate::cli::works::WorkSearchedArgs;
use crate::cli_error::{refused, CliError};

/// The notes `args` give. Every row they name has to be delivered by the work and to have its record whole. Beside a
/// `--closest` of the same row, `--looked` and `--words` are not recorded, as an opening records none.
fn said(args: &WorkSearchedArgs, deliverables: &[Assignment]) -> Result<Vec<SearchNote>, CliError> {
    let given: [&[String]; 4] = [&args.closest, &[], &args.looked, &args.searched];
    let named: BTreeSet<Deliverable> = given
        .iter()
        .flat_map(|values| pairs(values))
        .map(|(row, _)| row)
        .collect();
    let (notes, _) = notes(given, deliverables);
    let lacking: Vec<Deliverable> = named
        .iter()
        .copied()
        .filter(|row| notes.iter().all(|note| note.row != *row))
        .collect();
    let delivered: Vec<Deliverable> = deliverables
        .iter()
        .filter(|held| held.performer.is_some())
        .map(|held| held.row)
        .collect();
    let why = if named.is_empty() {
        "nothing says what was looked for".to_string()
    } else if let Some(row) = lacking.iter().find(|row| !delivered.contains(row)) {
        format!(
            "the work does not deliver `{}`: it delivers {}",
            row.as_str(),
            names(&delivered)
        )
    } else if lacking.is_empty() {
        return Ok(notes);
    } else {
        format!(
            "{} has no whole record: `--looked` goes with `--words`, and neither is empty",
            names(&lacking)
        )
    };
    Err(at(refused("INPUT_INVALID", why), "/closest").hint(atip::Hint::text(
        "for a row the work delivers, add `--closest <row>=<place>`, or `--looked <row>=<place> --words <row>='<words>'`",
    )))
}

fn searched(args: &WorkSearchedArgs) -> Result<(WorkEventReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "works searched", "id": args.id, "closest": args.closest, "looked": args.looked, "words": args.searched,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    let (events, new) = call.record(|call| {
        let found = &call.found;
        open_state::require_open(found)?;
        require_described(found)?;
        let Some((_, opening)) = found.work.opening() else {
            return Err(refused(
                "WORK_STATE_CONFLICT",
                format!("the opening of the work {} does not read here", found.id),
            )
            .field("/id"));
        };
        let search = said(args, &opening.deliverables)?;
        Ok((call.hold_of_caller()?, vec![WorkContent::Search { search }]))
    })?;
    // the rows of the opening that still say nothing
    let left: Vec<Deliverable> = call
        .found
        .work
        .unsearched()
        .map(|(row, _)| row)
        .filter(|row| {
            events.iter().all(|event| match &event.content {
                WorkContent::Search { search } => search.iter().all(|note| note.row != *row),
                _ => true,
            })
        })
        .collect();
    warn_unsearched(&left, &call.found.id, None);
    Ok((call.report(&events)?, new))
}

pub(crate) fn run(args: &WorkSearchedArgs) -> u8 {
    act::emit(
        "canon works searched",
        args.json,
        searched(args),
        |report| {
            crate::say!(false, "{}: recorded what was looked for", report.id);
        },
    )
}
