//! `canon gate` — the handlers of the group.

use crate::cli::gate::{
    GateCheckArgs, GateCommand, GateInstallHooksArgs, GatePromoteArgs, PromoteKind,
};
use std::process::ExitCode;

pub fn run(cmd: GateCommand) -> ExitCode {
    match cmd {
        GateCommand::Check(GateCheckArgs {
            repo,
            release,
            pull_request,
            rev,
            diff,
            change,
            json,
            ..
        }) => ExitCode::from(crate::gate::run_check(
            &repo,
            &crate::gate::CheckAsked {
                release,
                pull_request: pull_request.as_ref(),
                rev: rev.as_deref(),
                diff: diff.as_deref(),
                change: change.as_ref(),
            },
            json,
        )),
        GateCommand::Promote(GatePromoteArgs {
            repo,
            kind,
            dry_run,
            json,
            ..
        }) => ExitCode::from(crate::gate::run_promote(
            &repo,
            kind.map(PromoteKind::record_kind),
            dry_run.dry_run,
            json,
        )),
        GateCommand::InstallHooks(GateInstallHooksArgs {
            repo,
            event,
            matcher,
            command,
            timeout,
            dry_run,
            json,
            ..
        }) => ExitCode::from(crate::gate::run_install_hooks(
            &repo,
            &event,
            matcher.as_deref(),
            &command,
            timeout,
            dry_run.dry_run,
            json,
        )),
    }
}
