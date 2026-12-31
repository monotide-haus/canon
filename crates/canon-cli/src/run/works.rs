//! `canon works`, `canon works-index`, `canon works-import` and `canon works-backup`: the dispatch of the group.

use std::process::ExitCode;

use crate::cli::WorkCommand;
use crate::cli::works::{WorksBackupArgs, WorksImportArgs, WorksIndexArgs};
use crate::works::{
    align, check_dispatch, claim, close, closing_query, describe, get, hand, import, list, look,
    machine, open, release, save, search, searched, settle, settle_released, stops, take_over,
    verify, withdraw,
};

pub fn run(cmd: WorkCommand) -> ExitCode {
    ExitCode::from(match cmd {
        WorkCommand::Search(args) => search::run(&args),
        WorkCommand::Open(args) => open::run(&args),
        WorkCommand::Describe(args) => {
            let (id, args) = args.opening();
            describe::run(id, &args)
        }
        WorkCommand::Searched(args) => searched::run(&args),
        WorkCommand::Align(args) => align::run(&args),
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
        WorkCommand::SettleReleased(args) => settle_released::run(&args),
        WorkCommand::Look(args) => look::run(&args),
        WorkCommand::Close(args) => close::run(&args),
        WorkCommand::Verify(args) => verify::run(&args),
        WorkCommand::Report(args) => closing_query::run(&args),
        WorkCommand::Withdraw(args) => withdraw::run(&args),
        WorkCommand::CheckDispatch(args) => check_dispatch::run(&args),
        WorkCommand::CheckDirective(args) => check_dispatch::run_directive(&args),
        WorkCommand::Calibrate(args) => crate::roadmap::calibration::run(&args),
    })
}

pub fn run_index(args: &WorksIndexArgs) -> ExitCode {
    ExitCode::from(machine::run_index(args))
}

pub fn run_import(args: &WorksImportArgs) -> ExitCode {
    ExitCode::from(import::run(args))
}

pub fn run_backup(args: &WorksBackupArgs) -> ExitCode {
    ExitCode::from(machine::run_backup(args))
}
