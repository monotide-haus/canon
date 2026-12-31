//! `canon works check-dispatch` and `canon works check-directive`: check whether an actor is allowed to hold or
//! receive a work's active (or named) stage and/or whether a directive already has a conflicting open work (0.81, 0.82).

use super::directive_guard;
use super::found;
use super::place::{Place, reader};
use super::report::{WorkCheckDirectiveReport, WorkCheckDispatchReport};
use super::stages;
use crate::cli::works::{WorkCheckDirectiveArgs, WorkCheckDispatchArgs};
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
    crate::directives::check_numbers("/directive", &args.directive)?;
    Ok(())
}

/// Stateless argument check for `canon works check-directive`.
pub(crate) fn check_directive_args(args: &WorkCheckDirectiveArgs) -> Result<(), CliError> {
    if args.receiver.is_empty() {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`--receiver` must name a target actor",
        )
        .field("/receiver"));
    }
    crate::scaffold::one_line("receiver", &args.receiver)?;
    if args.directive.is_empty() {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "pass at least one `--directive <id>` to check",
        )
        .field("/directive")
        .hint(atip::Hint::text(
            "run `canon works check-directive --directive <id> --receiver <actor>`",
        )));
    }
    crate::directives::check_numbers("/directive", &args.directive)?;
    Ok(())
}

fn check_dispatch(args: &WorkCheckDispatchArgs) -> Result<WorkCheckDispatchReport, CliError> {
    let place = Place::enter(&resolve_repo_root(&args.repo), reader().as_ref())?;
    let wf_config = crate::workflow::define::config(&place.repo)?;
    let found = found::readable(&place, "/id", &args.id)?;
    let work_key = (found.repository.clone(), found.id.clone());
    let mut report =
        stages::evaluate_dispatch(&place, &found, &args.receiver, args.stage.as_deref())?;

    if directive_guard::is_multi_actor_value(&args.receiver) {
        report.allowed = false;
        let msg = format!(
            "`--receiver {}` names multiple actors; dispatch to one actor at a time",
            args.receiver
        );
        report.reason = Some(match report.reason {
            Some(prev) => format!("{prev}; {msg}"),
            None => msg,
        });
        if report.hint.is_none() {
            report.hint = Some("pass one actor id to `--receiver <actor>`".to_string());
        }
    }

    if !args.directive.is_empty() {
        let exclude = Some((work_key.0.as_str(), work_key.1.as_str()));
        let dir_check = directive_guard::evaluate_directive_dispatch(
            &place,
            &wf_config,
            exclude,
            &args.receiver,
            &args.directive,
        )?;
        report.directive_conflicts = dir_check.conflicts;
        report.advisory_directive_works = dir_check.advisory;
        if dir_check.blocked {
            report.allowed = false;
            if let Some(reason) = dir_check.reason {
                report.reason = Some(match report.reason {
                    Some(prev) => format!("{prev}; {reason}"),
                    None => reason,
                });
            }
            if report.hint.is_none() {
                report.hint = dir_check.hint;
            }
        }
    }

    Ok(report)
}

fn check_directive(args: &WorkCheckDirectiveArgs) -> Result<WorkCheckDirectiveReport, CliError> {
    let place = Place::enter(&resolve_repo_root(&args.repo), reader().as_ref())?;
    let wf_config = crate::workflow::define::config(&place.repo)?;
    let mut report = WorkCheckDirectiveReport {
        actor: args.receiver.clone(),
        allowed: true,
        enforced: wf_config.unique_directive_work,
        directive_conflicts: Vec::new(),
        advisory_directive_works: Vec::new(),
        reason: None,
        hint: None,
    };

    if directive_guard::is_multi_actor_value(&args.receiver) {
        report.allowed = false;
        report.reason = Some(format!(
            "`--receiver {}` names multiple actors; dispatch to one actor at a time",
            args.receiver
        ));
        report.hint = Some("pass one actor id to `--receiver <actor>`".to_string());
    }

    let dir_check = directive_guard::evaluate_directive_dispatch(
        &place,
        &wf_config,
        None,
        &args.receiver,
        &args.directive,
    )?;
    report.directive_conflicts = dir_check.conflicts;
    report.advisory_directive_works = dir_check.advisory;
    if dir_check.blocked {
        report.allowed = false;
        if let Some(reason) = dir_check.reason {
            report.reason = Some(match report.reason {
                Some(prev) => format!("{prev}; {reason}"),
                None => reason,
            });
        }
        if report.hint.is_none() {
            report.hint = dir_check.hint;
        }
    }

    Ok(report)
}

pub(crate) fn say(report: &WorkCheckDispatchReport) {
    let status = if report.allowed { "allowed" } else { "denied" };
    let stage = report
        .stage
        .as_deref()
        .map_or_default(|s| format!(" stage={s}"));
    crate::say!(
        false,
        "{status}: {} -> {}{stage}",
        report.work_id,
        report.actor
    );
    if !report.pending_stages.is_empty() {
        crate::say!(
            false,
            "pending stages: {}",
            report.pending_stages.join(", ")
        );
    }
    if let Some(reason) = &report.reason {
        crate::say!(false, "reason: {reason}");
    }
    if let Some(hint) = &report.hint {
        crate::say!(false, "hint: {hint}");
    }
}

pub(crate) fn say_directive(report: &WorkCheckDirectiveReport) {
    let status = if report.allowed { "allowed" } else { "denied" };
    crate::say!(false, "{status}: directive-check -> {}", report.actor);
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

pub(crate) fn run_directive(args: &WorkCheckDirectiveArgs) -> u8 {
    match check_directive(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("works check-directive", &report);
            } else {
                say_directive(&report);
            }
            0
        }
        Err(e) => e.emit("canon works check-directive", args.json),
    }
}
