//! `canon works take-over`: holding a work somebody else holds, with a reason.

use canon_model::work_event::{HandOver, WorkHandOver};
use canon_model::{Actor, SessionId, WorkContent};
use chrono::Utc;

use super::act::{self, Call};
use super::report::{TakenFrom, WorkHoldReport};
use super::{claim, hold, open_state};
use crate::cli::works::WorkTakeOverArgs;
use crate::cli_error::{CliError, failed, refused};

fn take_over(args: &WorkTakeOverArgs) -> Result<(WorkHoldReport, bool), CliError> {
    let asked =
        serde_json::json!({ "call": "works take-over", "id": args.id, "reason": args.reason });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    let held = hold::read(call.place.db.conn(), &call.place.here, &call.found.id)?;
    if let Some(held) = held.as_ref().filter(|held| held.is_of(&call.caller)) {
        open_state::require_open(&call.found)?;
        call.place.answered()?;
        return Ok((claim::report(&call.place, &call.found, held.number)?, false));
    }
    let (events, new) = call.record(|call| {
        let Call { place, found, .. } = call;
        open_state::require_open(found)?;
        super::stages::require_stage_actor(place, found, &call.caller.actor, None, "/actor")?;
        let holder = held
            .as_ref()
            .and_then(|held| held.holder(Utc::now(), place.silent_after));
        let Some(holder) = holder else {
            return Err(refused(
                "WORK_STATE_CONFLICT",
                format!("nobody holds the work {}", found.id),
            )
            .hint(atip::Hint::text(format!(
                "`canon works claim {}` takes it without a reason",
                found.id
            ))));
        };
        let mut from = Actor::new_unattributed(holder.actor);
        if let Ok(session) = SessionId::parse(&holder.session) {
            from = from.with_session(session);
        }
        let hand_over = WorkHandOver {
            to: call.caller.actor.clone(),
            stage: None,
            receipt: None,
            commissioned_by: None,
            order_ref: None,
            how: HandOver::Taken {
                taken_from: from,
                reason: args.reason.clone(),
            },
        };
        Ok((Some(holder.number), vec![WorkContent::HandOver(hand_over)]))
    })?;
    let taken = events.first().and_then(|event| match &event.content {
        WorkContent::HandOver(WorkHandOver {
            how: HandOver::Taken { taken_from, .. },
            ..
        }) => Some((event.hold?, taken_from)),
        _ => None,
    });
    let Some((number, from)) = taken else {
        return Err(failed("INTERNAL", "the call recorded no take-over"));
    };
    let mut report = claim::report(&call.place, &call.found, number.saturating_add(1))?;
    report.taken_from = Some(TakenFrom {
        actor: from.agent_id.clone(),
        session: from.session_id.as_ref().map(ToString::to_string),
        number,
    });
    Ok((report, new))
}

pub(crate) fn run(args: &WorkTakeOverArgs) -> u8 {
    act::emit(
        "canon works take-over",
        args.json,
        take_over(args),
        claim::say,
    )
}
