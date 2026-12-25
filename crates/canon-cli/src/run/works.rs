//! `canon works`, `canon works-index` and `canon works-backup`: the dispatch of the group.

use std::process::ExitCode;

use crate::cli::works::{WorksBackupArgs, WorksIndexArgs};
use crate::cli::WorkCommand;
use crate::works::{
    claim, close, get, hand, list, look, machine, open, release, save, search, settle, stops,
    take_over, withdraw,
};

pub fn run(cmd: WorkCommand) -> ExitCode {
    ExitCode::from(match cmd {
        WorkCommand::Search(args) => search::run(&args),
        WorkCommand::Open(args) => open::run(&args),
        WorkCommand::Get(args) => get::run(&args),
        WorkCommand::List(args) => list::run(&args),
        WorkCommand::Claim(args) => claim::run(&args),
        WorkCommand::TakeOver(args) => take_over::run(&args),
        WorkCommand::Save(args) => save::run(&args),
        WorkCommand::Release(args) => release::run(&args),
        WorkCommand::Hand(args) => hand::run(&args),
        WorkCommand::Ask(args) => stops::run_ask(&args),
        WorkCommand::Wait(args) => stops::run_wait(&args),
        WorkCommand::Block(args) => stops::run_block(&args),
        WorkCommand::Settle(args) => settle::run(&args),
        WorkCommand::Look(args) => look::run(&args),
        WorkCommand::Close(args) => close::run(&args),
        WorkCommand::Withdraw(args) => withdraw::run(&args),
    })
}

pub fn run_index(args: &WorksIndexArgs) -> ExitCode {
    ExitCode::from(machine::run_index(args))
}

pub fn run_backup(args: &WorksBackupArgs) -> ExitCode {
    ExitCode::from(machine::run_backup(args))
}
