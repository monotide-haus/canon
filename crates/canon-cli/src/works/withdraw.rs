//! `canon works withdraw`: giving a work up, with the reason.

use canon_model::WorkContent;
use chrono::Utc;

use super::act::{self, Call};
use super::report::WorkWithdrawReport;
use super::{hold, open_state};
use crate::cli::works::WorkWithdrawArgs;
use crate::cli_error::{refused, CliError};

fn withdraw(args: &WorkWithdrawArgs) -> Result<(WorkWithdrawReport, bool), CliError> {
    let asked =
        serde_json::json!({ "call": "works withdraw", "id": args.id, "reason": args.reason });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    let (report, new) = call.answer(|call| {
        let Call { place, found, .. } = call;
        open_state::require_open(found)?;
        let held = hold::read(place.db.conn(), &place.here, &found.id)?;
        let is_own = held.as_ref().is_some_and(|held| held.is_of(&call.caller));
        let holder = held
            .and_then(|held| held.holder(Utc::now(), place.silent_after))
            .filter(|holder| !is_own && !holder.silent);
        if let Some(holder) = holder {
            let id = &found.id;
            return Err(refused(
                "WORK_STATE_CONFLICT",
                format!("{} is at work on {id} since {}", holder.actor, holder.since),
            )
            .hint(atip::Hint::text(format!(
                "ask {} to withdraw it, or take it first with a reason: `canon works take-over {id} --reason <why>`",
                holder.actor
            ))));
        }
        let content = WorkContent::Withdraw {
            reason: args.reason.clone(),
        };
        Ok((call.hold_of_caller()?, vec![content]))
    })?;
    let report = WorkWithdrawReport {
        id: report.id,
        event: Some(report.event),
        state: report.state,
    };
    Ok((report, new))
}

pub(crate) fn run(args: &WorkWithdrawArgs) -> u8 {
    act::emit(
        "canon works withdraw",
        args.json,
        withdraw(args),
        |report| {
            crate::say!(false, "withdrew {}", report.id);
        },
    )
}
