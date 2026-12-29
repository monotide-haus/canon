//! The validators clap's value parsers used to run: the calendar of a `<TIMESTAMP>` option, the forms of `--surface-ref` and
//! `--introduced-rev`, and an empty `--plan-digest`. The parsers take the text now, and the checks run here, in the stateless stage after the declared domains and
//! constraints (ATIP 11.7 step 6: required, domains, constraints, validators), whatever the argument order of the call. A validator
//! judges the argument object: the value given, else the one an environment variable fills, else the default.

use clap::{ArgMatches, Command};

use crate::cli_error::CliError;

/// The first of these validators the invocation breaks, with the label of its command; `None` when it breaks none.
pub fn check(root: &Command, matches: &ArgMatches) -> Option<(String, CliError)> {
    let mut command = root;
    let mut leaf = matches;
    let mut words: Vec<&str> = Vec::new();
    while let Some((name, sub)) = leaf.subcommand() {
        command = command.find_subcommand(name)?;
        leaf = sub;
        words.push(name);
    }
    if words.is_empty() {
        return None;
    }
    let label = format!("canon {}", words.join(" "));
    let args = command
        .get_positionals()
        .chain(command.get_arguments().filter(|arg| !arg.is_positional()))
        .filter(|arg| {
            !matches!(
                arg.get_action(),
                clap::ArgAction::Help
                    | clap::ArgAction::HelpShort
                    | clap::ArgAction::HelpLong
                    | clap::ArgAction::Version
            )
        });
    for arg in args {
        let id = arg.get_id().as_str();
        if leaf.try_contains_id(id).ok() != Some(true) {
            continue;
        }
        let Some(long) = arg.get_long() else { continue };
        let judge: fn(&str) -> Result<(), String> = if long == "plan-digest" {
            |text| {
                if text.is_empty() {
                    Err("it is empty".to_string())
                } else {
                    Ok(())
                }
            }
        } else if long == "approval-at" {
            |text| {
                canon_model::timestamp::parse_date_time(text)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
        } else if words == ["board"] && long == "since" {
            |text| crate::board::parse_since_arg(text).map(|_| ())
        } else if super::value_name(arg) == "TIMESTAMP" {
            |text| {
                canon_model::timestamp::parse(text)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
        } else if long == "surface-ref" {
            |text| {
                crate::evidence::parse_surface_ref(text)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
        } else if long == "introduced-rev" {
            |text| {
                crate::finding::parse_introduced_rev(text)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
        } else {
            continue;
        };
        for raw in leaf.try_get_raw(id).ok().flatten().into_iter().flatten() {
            if let Err(broken) = judge(&raw.to_string_lossy()) {
                // The refusal names the argument and the rule it breaks, never the value (ATIP-0006 1.1): the caller has the value, and
                // the judges' texts say only the rule (a leap second's names canon's reading of the instant, not the value).
                let error = crate::cli_error::refused(
                    "INPUT_INVALID",
                    format!("the value of `--{long}` breaks its rule: {broken}"),
                )
                .hint(atip::Hint::text(format!(
                    "`canon schema {} --json` lists the validators of the command",
                    words.join(".")
                )))
                .field(atip::pointer([atip::id::clap_argument_name(arg).as_str()]))
                .reason("INVALID_VALUE");
                return Some((label, error));
            }
        }
    }
    None
}
