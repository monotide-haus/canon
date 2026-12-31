//! `canon works check-dispatch`: check whether an actor is allowed to hold or receive a work's active (or named) stage.

use super::found;
use super::place::{reader, Place};
use super::report::WorkCheckDispatchReport;
use super::stages;
use crate::cli::works::WorkCheckDispatchArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

/// Stateless argument check for `canon works check-dispatch`.
pub(crate) fn check(args: &WorkCheckDispatchArgs) -> Result<(), CliError> {
    if args.receiver.is_empty() {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`--receiver` must name a target actor",
        )
        .field("/receiver"));
    }
    crate::scaffold::one_line("receiver", &args.receiver)?;
    if let Some(stage) = &args.stage {
        crate::scaffold::one_line("stage", stage)?;
    }
    Ok(())
}

fn check_dispatch(args: &WorkCheckDispatchArgs) -> Result<WorkCheckDispatchReport, CliError> {
    let place = Place::enter(&resolve_repo_root(&args.repo), reader().as_ref())?;
    let found = found::readable(&place, "/id", &args.id)?;
    stages::evaluate_dispatch(&place, &found, &args.receiver, args.stage.as_deref())
}

pub(crate) fn say(report: &WorkCheckDispatchReport) {
    let status = if report.allowed { "allowed" } else { "denied" };
    let stage = report
        .stage
        .as_deref()
        .map(|s| format!(" stage={s}"))
        .unwrap_or_default();
    crate::say!(
        false,
        "{status}: {} -> {}{stage}",
        report.work_id,
        report.actor
    );
    if let Some(reason) = &report.reason {
        crate::say!(false, "reason: {reason}");
    }
    if let Some(hint) = &report.hint {
        crate::say!(false, "hint: {hint}");
    }
}

pub(crate) fn run(args: &WorkCheckDispatchArgs) -> u8 {
    match check_dispatch(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("works check-dispatch", &report);
            } else {
                say(&report);
            }
            0
        }
        Err(e) => e.emit("canon works check-dispatch", args.json),
    }
}
