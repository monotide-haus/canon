//! The command tree the first parse of an invocation runs on (ATIP-0034 3.2).
//!
//! clap's value parsers refuse a value the moment they read it, so a value outside a declared domain (`--change Bad`, `--limit 0`)
//! would be refused by canon's parser with its own words, ahead of the merge with `--input` and of the other faults of the
//! document. This tree takes such a value as text: an argument that has a domain, an argument a validator judges alone (an item
//! `id` whose form the reserved shape does not say), and every integer argument (its Rust type's bounds are its domain), is read
//! here by a parser that refuses only what is no integer, or no text at all, and `atip::input::read` judges the value against the
//! catalog. The real tree parses the request afterwards, from the input document `input::read` returned, for the typed arguments
//! the handlers read: there the validator's parser answers, after the required arguments, the domains and the constraints.

use atip::catalog::SAFE_INTEGER;
use clap::{Arg, Command};

use super::{domain_for, name_of, value_name};

/// `command` with the arguments that have a domain read as text (integers as `i64`): the tree to parse an invocation on before
/// its arguments are judged. Closed sets (`possibleValues`) stay as they are: a value outside one is a failure to parse.
pub fn tree(command: Command) -> Command {
    walk(command, &mut Vec::new())
}

/// Like [`tree`], but relaxes only top-level subcommands named by non-option words in `args` (skipping `argv[0]`).
/// Every invocation can only enter a subcommand whose name or alias appears in `args`, so untouched branches keep their
/// already-built state without scanning all ~150 leaves on startup.
pub fn tree_for(command: Command, args: &[std::ffi::OsString]) -> Command {
    let words: Vec<&str> = args
        .iter()
        .skip(1)
        .filter_map(|arg| arg.to_str())
        .filter(|word| !word.starts_with('-'))
        .collect();
    let children: Vec<String> = command
        .get_subcommands()
        .filter(|sub| {
            words.iter().any(|word| {
                sub.get_name() == *word || sub.get_all_aliases().any(|alias| alias == *word)
            })
        })
        .map(|sub| sub.get_name().to_string())
        .collect();
    let mut command = command;
    let mut path = Vec::new();
    for name in children {
        path.push(name.clone());
        command = command.mut_subcommand(&name, |sub| walk(sub, &mut path));
        path.pop();
    }
    command
}

/// The failure to parse that comes before the one clap reported, when clap dropped it. clap reads an option's value when the next token
/// begins, and when that token is an unknown option or command word, a stray operand or an option that takes no value, it answers for that
/// token and drops the verdict on the value it was holding (`--seq x --bogus` is answered by `--bogus`). The contract answers the earliest
/// failure on the line (spec 11.7 step 6), so the words before the reported token are parsed again: a failure they have is earlier, whatever
/// it is, except that something is still to come (a missing `required` argument or command word).
pub fn earlier_failure(
    tree: &Command,
    args: &[std::ffi::OsString],
    error: &clap::Error,
) -> Option<clap::Error> {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    if !matches!(
        error.kind(),
        ErrorKind::UnknownArgument
            | ErrorKind::InvalidSubcommand
            | ErrorKind::NoEquals
            | ErrorKind::TooManyValues
            | ErrorKind::InvalidUtf8
    ) {
        return None;
    }
    let named: Vec<String> = [ContextKind::InvalidArg, ContextKind::InvalidSubcommand]
        .into_iter()
        .filter_map(|kind| match error.get(kind) {
            Some(ContextValue::String(text)) => Some(text.clone()),
            Some(ContextValue::Strings(texts)) => texts.first().cloned(),
            _ => None,
        })
        .filter_map(|text| text.split_whitespace().next().map(str::to_string))
        .collect();
    let end = args
        .iter()
        .skip(1)
        .position(|word| word == "--")
        .map_or(args.len(), |at| at + 1);
    let at = 1 + args.get(1..end)?.iter().position(|word| {
        let word = word.to_string_lossy();
        named
            .iter()
            .any(|name| word == name.as_str() || word.starts_with(&format!("{name}=")))
    })?;
    match tree.clone().try_get_matches_from(args[..at].to_vec()) {
        Err(earlier)
            if !matches!(
                earlier.kind(),
                ErrorKind::MissingRequiredArgument
                    | ErrorKind::MissingSubcommand
                    | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
                    | ErrorKind::ArgumentConflict
                    | ErrorKind::DisplayHelp
                    | ErrorKind::DisplayVersion
            ) =>
        {
            Some(earlier)
        }
        _ => None,
    }
}

/// The unknown option behind an operand too many: that operand answers after every fault of an option (ATIP-0033 2.5),
/// though clap stops where it stands. It is the failure of the line without the spare operands.
pub fn option_behind_operand(
    tree: &Command,
    args: &[std::ffi::OsString],
    error: &clap::Error,
) -> Option<clap::Error> {
    use clap::error::ErrorKind;
    let mut word = spare_operand(error)?;
    let mut args = args.to_vec();
    loop {
        let end = args
            .iter()
            .position(|word| word == "--")
            .unwrap_or(args.len());
        let at = (1..end).find(|&at| {
            args[at] == word.as_str()
                && matches!(
                    tree.clone().try_get_matches_from(&args[..=at]),
                    Err(prefix) if spare_operand(&prefix).as_ref() == Some(&word)
                )
        })?;
        args.remove(at);
        let next = tree.clone().try_get_matches_from(&args).err()?;
        match spare_operand(&next) {
            Some(again) => word = again,
            None => {
                return (next.kind() == ErrorKind::UnknownArgument
                    && named_argument(&next).is_some_and(|name| name.starts_with('-')))
                .then_some(next);
            }
        }
    }
}

/// The word clap refused as an operand the command has no position for.
fn spare_operand(error: &clap::Error) -> Option<String> {
    (error.kind() == clap::error::ErrorKind::UnknownArgument)
        .then(|| named_argument(error))?
        .filter(|word| !word.starts_with('-'))
}

fn named_argument(error: &clap::Error) -> Option<String> {
    match error.get(clap::error::ContextKind::InvalidArg) {
        Some(clap::error::ContextValue::String(text)) => Some(text.clone()),
        _ => None,
    }
}

fn walk(command: Command, path: &mut Vec<String>) -> Command {
    let children: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();
    let mut command = command;
    for name in children {
        path.push(name.clone());
        command = command.mut_subcommand(&name, |sub| walk(sub, path));
        path.pop();
    }
    if path.is_empty() {
        return command;
    }
    leaf(command, &path.join(" "))
}

/// The arguments of the one command `path` as [`tree`] has them.
pub fn leaf(command: Command, path: &str) -> Command {
    let validators = super::validators_for(path);
    command.mut_args(|arg| relax(path, validators, arg))
}

/// `arg` with the parser that leaves the domain to the domain stage, or as it was when it has none to leave.
fn relax(path: &str, validators: &[super::Validator], arg: Arg) -> Arg {
    if !arg.get_action().takes_values() || arg.get_value_parser().possible_values().is_some() {
        return arg;
    }
    if crate::input::is_integer(&arg) {
        return arg.value_parser(signed_safe_integer);
    }
    let name = name_of(&arg);
    let has_domain = domain_for(path, &name, Some(&value_name(&arg))).is_some();
    let judged_alone = validators
        .iter()
        .any(|validator| validator.arguments == [name.as_str()]);
    if has_domain || judged_alone {
        arg.value_parser(clap::value_parser!(String))
    } else {
        arg
    }
}

/// An integer the contract's grammar reads (spec 11.5): digits with an optional sign, `-0` and `+0` the number 0, nothing outside
/// ±(2^53-1) rounded into range. A value no integer, or beyond the safe range, is not of the `valueType`: a failure to parse.
fn signed_safe_integer(text: &str) -> Result<i64, String> {
    let unsigned = text.strip_prefix('+').unwrap_or(text);
    let (negative, digits) = unsigned
        .strip_prefix('-')
        .map_or((false, unsigned), |digits| (true, digits));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("not an integer".to_string());
    }
    let magnitude = digits
        .parse::<u128>()
        .ok()
        .filter(|value| *value <= u128::from(SAFE_INTEGER as u64));
    let Some(magnitude) = magnitude else {
        return Err(format!(
            "beyond 9007199254740991 (2^53-1): an integer within ±{SAFE_INTEGER}"
        ));
    };
    let value = i64::try_from(magnitude).unwrap_or(SAFE_INTEGER);
    Ok(if negative { -value } else { value })
}
