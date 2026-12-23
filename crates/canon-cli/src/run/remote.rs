//! `canon login` and `canon logout`.

use std::process::ExitCode;

use atip::input::Host as _;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::remote::{LoginArgs, LogoutArgs};
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::json_out::Report;
use crate::remote::{address, credentials};

/// `login`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LoginReport {
    /// The server's URL.
    pub id: String,
}

impl Report for LoginReport {}

/// `logout`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LogoutReport {
    /// The server's URL.
    pub id: String,
    /// Whether a token was kept and is now removed.
    pub removed: bool,
}

impl Report for LogoutReport {}

fn answer<R: Report>(
    command: &str,
    json: bool,
    result: Result<R, CliError>,
    line: impl FnOnce(&R) -> String,
) -> ExitCode {
    match result {
        Ok(report) => {
            if json {
                crate::json_out::data(command, &report);
            } else {
                println!("canon {command}: {}", line(&report));
            }
            ExitCode::SUCCESS
        }
        Err(error) => ExitCode::from(error.emit(&format!("canon {command}"), json)),
    }
}

pub fn login(args: &LoginArgs) -> ExitCode {
    answer("login", args.json, keep(args), |report| {
        format!("kept a token for {}", report.id)
    })
}

pub fn logout(args: &LogoutArgs) -> ExitCode {
    answer("logout", args.json, forget(args), |report| {
        if report.removed {
            format!("forgot the token for {}", report.id)
        } else {
            format!("no token was kept for {}", report.id)
        }
    })
}

/// Keeps the token on stdin, which is read through atip's host, the one reader of canon's input. A terminal there is
/// refused, never prompted, and a token is never an argument: other users of the machine see those.
fn keep(args: &LoginArgs) -> Result<LoginReport, CliError> {
    let invalid = |message: String| {
        refused("INPUT_INVALID", message)
            .reason("INVALID_VALUE")
            .field("/tokenStdin")
    };
    if !args.token_stdin {
        return Err(refused(
            "INPUT_INVALID",
            "`login` reads the token from stdin only: pass --token-stdin",
        )
        .reason("MISSING_ARGUMENT")
        .field("/tokenStdin"));
    }
    let server = address::server_of(args.server.as_deref())?;
    let host = atip::input::Process;
    if host.stdin_is_terminal() {
        return Err(invalid(
            "`login` reads the token from stdin, and stdin is a terminal: pipe the token in".into(),
        ));
    }
    let mut token = String::new();
    std::io::Read::read_to_string(&mut host.stdin(), &mut token)
        .map_err(|e| invalid(format!("cannot read the token from stdin: {e}")))?;
    let token = token.trim();
    if token.is_empty() || token.contains(|c: char| c.is_control() || c.is_whitespace()) {
        return Err(invalid("stdin held no token: one word is read".into()));
    }
    if credentials::keep(&server, token).map_err(|e| credentials::write_error(&e))? {
        crate::json_out::mark_unchanged();
    }
    Ok(LoginReport { id: server })
}

fn forget(args: &LogoutArgs) -> Result<LogoutReport, CliError> {
    let server = address::server_of(args.server.as_deref())?;
    let removed = credentials::forget(&server).map_err(|e| credentials::write_error(&e))?;
    if !removed {
        crate::json_out::mark_unchanged();
    }
    Ok(LogoutReport {
        id: server,
        removed,
    })
}
