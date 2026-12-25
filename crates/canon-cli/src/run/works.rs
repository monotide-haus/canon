//! `canon works`, `canon works-index` and `canon works-backup`: the dispatch of the group.

use std::process::ExitCode;

use crate::cli::works::{WorksBackupArgs, WorksIndexArgs};
use crate::cli::WorkCommand;
use crate::cli_error::CliErrorExt as _;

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
        WorkCommand::Search(args) => ("canon works search", args.json),
        WorkCommand::Open(args) => ("canon works open", args.json),
        WorkCommand::Get(args) => ("canon works get", args.json),
        WorkCommand::List(args) => ("canon works list", args.json),
        WorkCommand::Claim(args) => ("canon works claim", args.json),
        WorkCommand::TakeOver(args) => ("canon works take-over", args.json),
        WorkCommand::Save(args) => ("canon works save", args.json),
        WorkCommand::Release(args) => ("canon works release", args.json),
        WorkCommand::Hand(args) => ("canon works hand", args.json),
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
    not_built("canon works-index", args.json)
}

pub fn run_backup(args: &WorksBackupArgs) -> ExitCode {
    not_built("canon works-backup", args.json)
}
