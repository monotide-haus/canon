//! `canon works verify`: post-close revalidation with code-enforced session separation.

use canon_model::work_event::{
    compute_receipt_sha256, ObservationSurface, RevalidationVerdict, WorkRevalidation, WorkState,
};
use canon_model::WorkContent;
use chrono::Utc;

use super::act::{self, Call};
use super::arguments::at;
use super::closing_report::{normalize_basis_rev, run_verify_command, validate_verified_at};
use super::report::WorkVerifyReport;
use crate::cli::works::WorkVerifyArgs;
use crate::cli_error::{failed, refused, CliError};

/// Stateless argument checks for `canon works verify` (called from `validators::run`).
pub(crate) fn check(args: &WorkVerifyArgs) -> Result<(), CliError> {
    if args.note.trim().is_empty() {
        return Err(at(
            refused("INPUT_INVALID", "`--note` must not be blank"),
            "/note",
        )
        .hint(atip::Hint::text(
            "describe what was checked and observed with `--note <TEXT>`",
        )));
    }
    Ok(())
}

fn verify(args: &WorkVerifyArgs) -> Result<(WorkVerifyReport, bool), CliError> {
    let verdict = RevalidationVerdict::from(args.verdict);
    let surface = args.observation_surface.map(ObservationSurface::from);
    let asked = serde_json::json!({
        "call": "works verify",
        "id": args.id,
        "verdict": verdict.as_str(),
        "note": args.note,
        "basisRev": args.basis_rev,
        "verifiedAt": args.verified_at,
        "surface": surface.map(ObservationSurface::as_str),
        "callersChecked": args.callers_checked,
        "verifyCommand": args.verify_command,
        "verifyExitCode": args.verify_exit_code,
        "verifyOutput": args.verify_output,
        "runVerify": args.run_verify,
    });
    let mut call = Call::begin(
        &args.repo,
        &args.author,
        &args.key,
        ("/id", Some(&args.id)),
        asked,
    )?;
    let (events, new) = call.record(|call| {
        if call.found.state() != WorkState::Closed {
            return Err(at(
                refused(
                    "WORK_STATE_CONFLICT",
                    format!(
                        "work {} is {}; only closed works can be revalidated",
                        call.found.id,
                        call.found.state().as_str()
                    ),
                ),
                "/id",
            )
            .hint(atip::Hint::text(
                "close the work with `canon works close` before recording a revalidation",
            )));
        }
        let verified_at = args
            .verified_at
            .as_deref()
            .map(|place| validate_verified_at(&call.place, "/verifiedAt", place))
            .transpose()?;
        let basis_rev = normalize_basis_rev(&call.place, args.basis_rev.as_deref());

        // Code-enforced session separation: never trust caller claims; compare verifier session
        // directly against the closing author's session id (falling back to imported end event
        // and to actor id when session id was absent on a legacy record).
        let author_event = call
            .found
            .work
            .closings()
            .last()
            .map(|(ev, _)| ev)
            .or_else(|| call.found.work.end().map(|e| e.event));
        let self_only =
            author_event.is_some_and(|close_event| match &close_event.envelope.actor.session_id {
                Some(author_session) => author_session.as_str() == call.caller.session.as_str(),
                None => close_event.envelope.actor.agent_id == call.caller.actor,
            });

        let captured = match args.run_verify.as_deref() {
            Some(cmd) => Some(run_verify_command(&call.place.repo, cmd)?),
            None => None,
        };
        let command = captured
            .as_ref()
            .map(|c| c.command.clone())
            .or_else(|| args.verify_command.clone());
        let exit_code = captured
            .as_ref()
            .map(|c| c.exit_code)
            .or(args.verify_exit_code);
        let output_excerpt = captured
            .as_ref()
            .map(|c| c.output_excerpt.clone())
            .or_else(|| args.verify_output.clone());
        let receipt_sha256 = match (command.as_deref(), exit_code) {
            (Some(cmd), Some(code)) => Some(compute_receipt_sha256(
                cmd,
                code,
                output_excerpt.as_deref(),
                basis_rev.as_deref(),
                Some(call.caller.session.as_str()),
            )),
            _ => None,
        };

        let revalidated_at = Utc::now().format("%Y-%m-%d").to_string();
        let revalidation = WorkRevalidation {
            verdict,
            note: args.note.trim().to_string(),
            basis_rev,
            verified_at,
            surface,
            callers_checked: args.callers_checked,
            command,
            exit_code,
            output_excerpt,
            receipt_sha256,
            revalidated_at,
            self_only,
        };
        Ok((None, vec![WorkContent::Revalidate(revalidation)]))
    })?;
    let Some((event, rev)) = events.first().and_then(|ev| match &ev.content {
        WorkContent::Revalidate(rev) => Some((ev, rev)),
        _ => None,
    }) else {
        return Err(failed("INTERNAL", "the call recorded no revalidation"));
    };
    Ok((
        WorkVerifyReport {
            id: call.found.id.clone(),
            event: event.event_id.to_string(),
            verdict: rev.verdict,
            revalidated_at: rev.revalidated_at.clone(),
            self_only: rev.self_only,
            basis_rev: rev.basis_rev.clone(),
            verified_at: rev.verified_at.clone(),
            surface: rev.surface,
            callers_checked: rev.callers_checked,
        },
        new,
    ))
}

pub(crate) fn run(args: &WorkVerifyArgs) -> u8 {
    act::emit("canon works verify", args.json, verify(args), |report| {
        let scope = if report.self_only {
            "self-only (same session as author)"
        } else {
            "independent"
        };
        crate::say!(
            false,
            "verified {} [{} · {} · revalidated {}]",
            report.id,
            report.verdict.as_str(),
            scope,
            report.revalidated_at
        );
    })
}
