//! `canon works`, `canon works-index` and `canon works-backup`: the dispatch of the group.

use std::process::ExitCode;

use crate::cli::works::{WorksBackupArgs, WorksIndexArgs};
use crate::cli::WorkCommand;
use crate::cli_error::CliErrorExt as _;
use crate::works::{claim, get, hand, list, machine, open, release, save};

/// The commands are declared before they are built, so that the server can be written against them.
fn not_built(command: &'static str, json: bool) -> ExitCode {
    ExitCode::from(
        crate::cli_error::failed(
            "INTERNAL",
            format!("`{command}` is declared and not built yet"),
        )
        .emit(command, json),
    )
}

pub fn run(cmd: WorkCommand) -> ExitCode {
    let (command, json) = match cmd {
        WorkCommand::Open(args) => return ExitCode::from(open::run(&args)),
        WorkCommand::Get(args) => return ExitCode::from(get::run(&args)),
        WorkCommand::List(args) => return ExitCode::from(list::run(&args)),
        WorkCommand::Claim(args) => return ExitCode::from(claim::run(&args)),
        WorkCommand::Save(args) => return ExitCode::from(save::run(&args)),
        WorkCommand::Release(args) => return ExitCode::from(release::run(&args)),
        WorkCommand::Hand(args) => return ExitCode::from(hand::run(&args)),
        WorkCommand::Search(args) => ("canon works search", args.json),
        WorkCommand::TakeOver(args) => ("canon works take-over", args.json),
        WorkCommand::Ask(args) => ("canon works ask", args.json),
        WorkCommand::Wait(args) => ("canon works wait", args.json),
        WorkCommand::Block(args) => ("canon works block", args.json),
        WorkCommand::Settle(args) => ("canon works settle", args.json),
        WorkCommand::Look(args) => ("canon works look", args.json),
        WorkCommand::Close(args) => ("canon works close", args.json),
        WorkCommand::Withdraw(args) => ("canon works withdraw", args.json),
    };
    not_built(command, json)
}

pub fn run_index(args: &WorksIndexArgs) -> ExitCode {
    ExitCode::from(machine::run_index(args))
}

pub fn run_backup(args: &WorksBackupArgs) -> ExitCode {
    ExitCode::from(machine::run_backup(args))
}
