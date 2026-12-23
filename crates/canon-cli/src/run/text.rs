//! `canon texts` and `canon files` — the handlers of the two groups.

use std::process::ExitCode;

use crate::cli::text::{FileCommand, TextCommand};

pub fn run_text(cmd: TextCommand) -> ExitCode {
    ExitCode::from(match cmd {
        TextCommand::Get(args) => crate::texts::run_get(&args),
        TextCommand::List(args) => crate::texts::run_list(&args),
        TextCommand::Update(args) => crate::texts::run_update(&args),
    })
}

pub fn run_file(cmd: FileCommand) -> ExitCode {
    ExitCode::from(match cmd {
        FileCommand::Get(args) => crate::files::run_get(&args),
        FileCommand::List(args) => crate::files::run_list(&args),
        FileCommand::Put(args) => crate::files::run_put(&args),
    })
}
