//! What `main` needs around the parse: SIGPIPE, usage errors, the
//! missing-config refusal.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cli_error::{CliError, CliErrorExt as _};

/// Rust starts with SIGPIPE ignored, so every write to a stdout whose reader
/// has gone (`canon status | head`) fails and `println!` panics (exit 101).
/// canon restores the default action: the process ends quietly on SIGPIPE,
/// as other command-line tools do (0.20). `dashboard` serves sockets and
/// keeps it ignored, so a client that disconnects never kills the server.
#[cfg(unix)]
#[expect(
    unsafe_code,
    reason = "libc::signal is an unsafe FFI call with no safe std equivalent for restoring SIGPIPE"
)]
pub fn set_sigpipe(default: bool) {
    let action = if default {
        libc::SIG_DFL
    } else {
        libc::SIG_IGN
    };
    // SAFETY: it only changes the process's SIGPIPE action, to one of the two predefined ones, which the kernel does for
    // every thread at once.
    unsafe {
        libc::signal(libc::SIGPIPE, action);
    }
}

#[cfg(not(unix))]
pub fn set_sigpipe(_default: bool) {}

/// A clap parse failure (0.20 D3, 0.33 F5). Help and version requests print as
/// clap prints them (stdout, exit 0). Any other parse failure is a shared
/// error with its own code: `OPERATION_NOT_FOUND` for a command word the tree does
/// not have, `OPERATION_REQUIRED` for the bare tool or a group, `INPUT_INVALID`
/// with the reason of the fault for the rest ([`reason_of`]). It is a JSON failure envelope when `--json` is in argv (before `--`)
/// and, in text mode, `canon: <CODE>: <message>` on stderr; never clap's own text.
pub fn usage_error(error: &clap::Error) -> ExitCode {
    let json = atip::argv_wants_json();
    if !error.use_stderr() {
        error.exit();
    }
    // A removed spelling (the removed-spellings table): the refusal names its replacement.
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Two 0.48 forms on a 0.49 command: the path of a command after `schema`, and a `<change>#<n>` task id.
    if let Some((message, hint)) = crate::removed::schema_words(&args) {
        return ExitCode::from(
            crate::cli_error::refused("INPUT_INVALID", message)
                .reason("UNKNOWN_ARGUMENT")
                .field("/operation")
                .expected(crate::spec::argument_names("schema"))
                .hint(hint)
                .emit("canon schema", json),
        );
    }
    if let Some((message, hint)) = crate::removed::task_operand(&args) {
        return ExitCode::from(
            crate::cli_error::refused("INPUT_INVALID", message)
                .reason("INVALID_VALUE")
                .field("/id")
                .hint(hint)
                .emit("canon tasks done", json),
        );
    }
    let root = crate::cli::command();
    let removed = crate::removed::find(&root, &args);
    if let Some(removed) = removed.as_ref().filter(|removed| !removed.is_bare()) {
        let hint = crate::removed::step_hint(&root, removed, &args)
            .unwrap_or_else(|| atip::Hint::text(removed.hint()));
        // A removed command word is no operation of the tree: the answer names none (ATIP-0001 1.5). A removed option is an
        // argument the operation does not take, and a retired value of `--kind` one outside its set.
        let (refusal, label) = match removed.field.strip_prefix('-') {
            Some(_) if removed.retired_kind || removed.field == "--kind" => (
                crate::cli_error::refused("INPUT_INVALID", removed.message())
                    .reason("INVALID_VALUE")
                    .field(removed.field.clone())
                    .expected(removed.expected_values()),
                format!("canon {}", removed.command),
            ),
            Some(_) => {
                // `expected` is every argument of the operation (ATIP-0002 1.1); the hint names the replacement.
                let arguments: Vec<String> = crate::spec::input_spec(&crate::spec::op_id(
                    &removed.command,
                ))
                .map_or_else(Vec::new, |spec| {
                    spec.arguments
                        .iter()
                        .map(|argument| argument.name.clone())
                        .collect()
                });
                // A short option (`-k`) is the pointer of the letter it was typed with.
                let field = if removed.field.starts_with("--") {
                    removed.field.clone()
                } else {
                    format!("/{}", removed.field.trim_start_matches('-'))
                };
                (
                    crate::cli_error::refused("INPUT_INVALID", removed.message())
                        .reason("UNKNOWN_ARGUMENT")
                        .field(field)
                        .expected(arguments),
                    format!("canon {}", removed.command),
                )
            }
            None => {
                let path = command_path(error, &root);
                let collection = (!path.is_empty()).then(|| path.join("."));
                let mut expected: Vec<String> = crate::spec::structure()
                    .expected_at(collection.as_deref())
                    .into_iter()
                    .map(str::to_string)
                    .collect();
                // 0.50 (#168): the operation the hint names is one of `expected`, so a reader that scans `expected` for the new name finds it.
                if let Some(operation) = hint
                    .operation
                    .as_ref()
                    .filter(|operation| !expected.contains(operation))
                {
                    expected.push(operation.clone());
                }
                (
                    crate::cli_error::refused("OPERATION_NOT_FOUND", removed.message())
                        .expected(expected),
                    "canon".to_string(),
                )
            }
        };
        return ExitCode::from(refusal.hint(hint).emit(label.trim(), json));
    }
    let (path, mut usage) = usage_parts(error, &root);
    // A group that once ran bare (`canon brief`): still the contract's OPERATION_REQUIRED, and the hint names what replaced it.
    if let Some(removed) = removed
        && usage.code() == "OPERATION_REQUIRED"
    {
        usage = usage.hint(
            crate::removed::step_hint(&root, &removed, &args)
                .unwrap_or_else(|| atip::Hint::text(removed.hint())),
        );
    }
    // An unknown command word resolved no operation: the answer names none (ATIP-0001 1.5).
    let label = if usage.code() == "OPERATION_NOT_FOUND" {
        "canon".to_string()
    } else {
        format!("canon {path}")
    };
    ExitCode::from(usage.emit(label.trim(), json))
}

/// The refusal of a malformed command line (ATIP-0033 2.4 and 2.5): an option without its value, a value on a switch, an
/// option given twice, an element that is no option, an operand too many. [`atip::argv_refusal`] finds it in `args`
/// (the program first) before clap reads them; its other refusals (a command word or an option the tree lacks) are left
/// to [`usage_error`], which names canon's replacements and close matches. The message and hint name the option as canon
/// declares it and never a value.
pub(crate) fn malformed_argv(args: &[std::ffi::OsString]) -> Option<ExitCode> {
    let words: Vec<String> = args
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let (atip::help::Resolved::Operation(operation), error) = atip::argv_refusal(
        crate::spec::structure().for_crate(),
        &as_long_options(&words),
    )?
    else {
        return None;
    };
    // A removed spelling keeps naming its replacement: `canon schema evidence add` (0.48), and an option canon dropped,
    // however it is written (`export -oout.json`).
    if error.reason_name() != Some("SYNTAX")
        || crate::removed::schema_words(&words).is_some_and(|(_, hint)| hint.operation.is_some())
        || crate::removed::find(&crate::cli::command(), &words)
            .is_some_and(|removed| !removed.is_bare())
    {
        return None;
    }
    let schema = format!("canon schema {operation} --json");
    let text = match error
        .message()
        .strip_prefix('`')
        .and_then(|rest| rest.split_once('`'))
    {
        Some((option, _)) => format!("give `{option}` as `{schema}` declares it"),
        None => format!("`{schema}` lists the arguments the operation takes"),
    };
    let label = format!("canon {}", operation.replace('.', " "));
    let arguments = serde_json::Map::from_iter([(
        "operation".to_string(),
        serde_json::Value::String(operation),
    )]);
    Some(ExitCode::from(
        error
            .hint(atip::Hint::operation("schema", arguments).with_text(text))
            .emit(&label, atip::argv_wants_json()),
    ))
}

/// `words` with each `--Name` whose name no option of the contract can have (`--planDigest`, the `--input` key typed as an
/// option) spelled as one no operation takes: [`atip::argv_refusal`] would call it no option at all (`SYNTAX`), and it is
/// an unknown argument, which [`usage_error`] names with the option to type.
fn as_long_options(words: &[String]) -> Vec<String> {
    let end = words
        .iter()
        .position(|word| word == "--")
        .unwrap_or(words.len());
    words
        .iter()
        .enumerate()
        .map(|(at, word)| {
            let name = word
                .strip_prefix("--")
                .map(|rest| rest.split_once('=').map_or(rest, |(name, _)| name));
            match name {
                Some(name) if at < end && !name.is_empty() && !atip::id::is_word(name) => {
                    "--unknown-option".to_string()
                }
                _ => word.clone(),
            }
        })
        .collect()
}

/// The refusal of the `--input` source of a call whose value clap refused: the source is judged first (ATIP-0033 2.5).
pub(crate) fn framing_refusal(
    root: &clap::Command,
    args: &[std::ffi::OsString],
    error: &clap::Error,
) -> Option<ExitCode> {
    use clap::error::ErrorKind;
    if !matches!(
        error.kind(),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation | ErrorKind::InvalidUtf8
    ) {
        return None;
    }
    let path = command_path(error, root);
    let spec = crate::spec::input_spec(&path.join("."))?;
    let words: Vec<String> = args
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let refusal = atip::input::framing_refusal(&spec, &words, &atip::Process)?;
    Some(ExitCode::from(refusal.emit(
        &format!("canon {}", path.join(" ")),
        atip::argv_wants_json(),
    )))
}

/// `--help` or `--version` with `--json` (spec 4.4.1, a 1.4 rule canon applies at every minor): the answer is the failure
/// envelope, never text. `--help` is text for people and `canon schema` is the machine description, so the call is refused with
/// `INPUT_INVALID` (`field` `""`, the `hint` naming the `schema` call of the path the call named), and `--version` with
/// `field` `""` and the `hint` `canon --version`. The path is resolved first, with the help or version request left out: a word that is no
/// command still answers `OPERATION_NOT_FOUND`, wherever the flag sits. `args` are the words clap parsed (`--json` already
/// moved, a `canon help <command>` call without it); `None` is any other parse failure, or a call that did not ask for JSON, which
/// clap prints as it always did.
pub(crate) fn help_json_refusal(
    root: &clap::Command,
    args: &[std::ffi::OsString],
    error: &clap::Error,
) -> Option<ExitCode> {
    use clap::error::ErrorKind;
    let (field, hint_of): (&str, fn(&str) -> String) = match error.kind() {
        ErrorKind::DisplayHelp => ("--help", |joined| {
            if joined.is_empty() {
                "canon schema --json".to_string()
            } else {
                format!("canon schema {joined} --json")
            }
        }),
        ErrorKind::DisplayVersion => ("--version", |_| "canon --version".to_string()),
        _ => return None,
    };
    let end = args
        .iter()
        .skip(1)
        .position(|arg| arg == "--")
        .map_or(args.len(), |at| at + 1);
    if !args.get(1..end)?.iter().any(|arg| arg == "--json") {
        return None;
    }
    let without_request: Vec<std::ffi::OsString> = args
        .iter()
        .enumerate()
        .filter(|(at, arg)| {
            *at == 0
                || *at >= end
                || !matches!(arg.to_str(), Some("--help" | "-h" | "--version" | "-V"))
        })
        .map(|(_, arg)| arg.clone())
        .collect();
    let path: Vec<String> = match root.clone().try_get_matches_from(&without_request) {
        Ok(matches) => {
            let mut path = Vec::new();
            let mut at = &matches;
            while let Some((name, inner)) = at.subcommand() {
                path.push(name.to_string());
                at = inner;
            }
            path
        }
        Err(unresolved) if unresolved.kind() == ErrorKind::InvalidSubcommand => {
            return Some(usage_error(&unresolved));
        }
        Err(other) => command_path(&other, root),
    };
    let joined = path.join(" ");
    let id = path.join(".");
    let at = format!("canon {joined}").trim().to_string();
    let message = if field == "--help" {
        format!(
            "`--help` prints text for people and is refused with `--json`; `{}` describes `{at}` for a program",
            hint_of(&id)
        )
    } else {
        "`--version` prints text for people and is refused with `--json`; the version is `meta.toolVersion` of every answer".to_string()
    };
    // The `--help` hint is the `schema` call of the operation or collection the call named (ATIP-0035 1.2).
    let hint = if field == "--help" {
        let arguments = if id.is_empty() {
            serde_json::Map::new()
        } else {
            serde_json::Map::from_iter([(
                "operation".to_string(),
                serde_json::Value::String(id.clone()),
            )])
        };
        atip::Hint::operation("schema", arguments).with_text(hint_of(&id))
    } else {
        atip::Hint::text(hint_of(&id))
    };
    // The input document as a whole is at fault (ATIP-0035 1.2): `field` is `""`.
    Some(ExitCode::from(
        crate::cli_error::refused("INPUT_INVALID", message)
            .reason("SYNTAX")
            .field("")
            .hint(hint)
            .emit(&at, true),
    ))
}

/// The reason of `INPUT_INVALID` a clap parse failure of `kind` is (ATIP-0002 4.3): an option the command does not take, a
/// required argument absent, a value outside its type or set, two arguments clap holds exclusive, else a command line that does
/// not parse.
fn reason_of(kind: clap::error::ErrorKind) -> &'static str {
    use clap::error::ErrorKind;
    match kind {
        ErrorKind::UnknownArgument => "UNKNOWN_ARGUMENT",
        ErrorKind::MissingRequiredArgument
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => "MISSING_ARGUMENT",
        ErrorKind::InvalidValue | ErrorKind::ValueValidation | ErrorKind::InvalidUtf8 => {
            "INVALID_VALUE"
        }
        ErrorKind::ArgumentConflict => "CONSTRAINT",
        _ => "SYNTAX",
    }
}

/// The command path and the error a clap parse failure becomes: the refused
/// argument (`field`), what would have parsed (`expected`), the nearest valid
/// words (`suggestions`), and a working invocation (`hint`), all read from the
/// clap tree, never clap's usage text. The code is `OPERATION_NOT_FOUND` for a
/// command word the tree lacks, `OPERATION_REQUIRED` for a group or the bare
/// tool, `INPUT_INVALID` otherwise. Nothing of what the caller sent is repeated
/// (ATIP-0006@2.0 1.1): the message names the argument by its declared name and
/// says the rule, and an unknown option is named only by the pointer in `field`.
pub(crate) fn usage_parts(error: &clap::Error, root: &clap::Command) -> (String, CliError) {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let string = |kind: ContextKind| match error.get(kind) {
        Some(ContextValue::String(value)) => Some(value.clone()),
        Some(ContextValue::Strings(values)) => values.first().cloned(),
        _ => None,
    };
    let path = command_path(error, root);
    let node = crate::suggest::node_at(root, &path).unwrap_or(root);
    let first_word = |arg: String| {
        arg.split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string()
    };
    // The declared argument a value failure is about (`--limit`, `<ID>`): canon's own name, not the caller's word.
    let declared = string(ContextKind::InvalidArg).map_or_else(String::new, first_word);
    let message = usage_message(error, &declared);
    let children: Vec<String> = crate::spec::structure()
        .expected_at((!path.is_empty()).then(|| path.join(".")).as_deref())
        .into_iter()
        .map(str::to_string)
        .collect();
    let joined = path.join(" ");
    let at = if joined.is_empty() {
        "canon".to_string()
    } else {
        format!("canon {joined}")
    };
    let mut usage =
        crate::cli_error::refused("INPUT_INVALID", message).reason(reason_of(error.kind()));
    let mut suggested: Vec<String> = Vec::new();
    // For an unknown option: what the leaf does take, and why an attribution flag cannot apply to a read leaf.
    let mut unknown_option: Option<String> = None;
    // The option an unknown one is the schema name of: the hint leads with it.
    let mut schema_named: Option<String> = None;
    // A group given no command is answered for that, whatever option it holds (ATIP-0033 2.5).
    let missing_command = match error.kind() {
        ErrorKind::MissingSubcommand | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            !children.is_empty()
        }
        ErrorKind::UnknownArgument => {
            node.get_subcommands().any(|sub| sub.get_name() != "help")
                && string(ContextKind::InvalidArg).is_some_and(|arg| arg.starts_with('-'))
        }
        _ => false,
    };
    match error.kind() {
        ErrorKind::InvalidSubcommand => {
            let word = string(ContextKind::InvalidSubcommand).unwrap_or_default();
            suggested = crate::suggest::commands(root, &path, &word);
            usage = crate::cli_error::refused(
                "OPERATION_NOT_FOUND",
                format!("the word after `{at}` is not one of its commands"),
            )
            .expected(children);
        }
        _ if missing_command => {
            usage =
                crate::cli_error::refused("OPERATION_REQUIRED", format!("`{at}` needs a command"))
                    .expected(children);
        }
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            usage = crate::cli_error::refused("INPUT_INVALID", format!("`{at}` needs arguments"))
                .reason("MISSING_ARGUMENT");
        }
        ErrorKind::UnknownArgument => {
            let arg = first_word(string(ContextKind::InvalidArg).unwrap_or_default());
            if arg.len() > 1 && arg.starts_with('-') {
                // A short option (`-z`) has no long spelling to suggest: its pointer is the letter.
                let field = if arg.starts_with("--") {
                    suggested = crate::suggest::options(root, &path, &arg);
                    schema_named = crate::suggest::schema_named(node, &arg);
                    crate::input::field_for_body(&arg).into_owned()
                } else {
                    atip::pointer([arg.trim_start_matches('-')])
                };
                unknown_option = Some(arg);
                usage = crate::cli_error::refused(
                    "INPUT_INVALID",
                    format!("`{at}` takes no option of that name"),
                )
                .reason("UNKNOWN_ARGUMENT")
                .field(field);
            } else {
                // A word the operation has no operand for: the command line does not parse.
                usage = crate::cli_error::refused(
                    "INPUT_INVALID",
                    format!("`{at}` takes no further operand"),
                )
                .reason("SYNTAX")
                .field("");
            }
        }
        _ => {
            let raw = string(ContextKind::InvalidArg).map(first_word);
            if let Some(arg) = &raw {
                usage = usage.field(crate::arg_rules::pointer_of(node, arg).unwrap_or_default());
            }
            let valid: Vec<String> = match error.get(ContextKind::ValidValue) {
                Some(ContextValue::Strings(values)) => values.clone(),
                _ => raw
                    .as_deref()
                    .map_or_default(|arg| possible_values(node, arg)),
            };
            if !valid.is_empty() {
                // The close matches are worked out here, from the value, and only the matches (names of `expected`) are kept.
                if let Some(value) =
                    string(ContextKind::InvalidValue).filter(|value| !value.is_empty())
                {
                    usage = usage.suggestions(crate::suggest::nearest(
                        &value,
                        valid.iter().map(String::as_str),
                    ));
                }
                usage = usage.expected(valid);
            }
        }
    }
    if matches!(
        usage.reason_name(),
        Some("MISSING_ARGUMENT" | "UNKNOWN_ARGUMENT")
    ) {
        usage = usage.expected(crate::spec::argument_names(&crate::spec::op_id(&joined)));
    }
    if !suggested.is_empty() {
        // `suggestions` are close matches from `expected`: a command word, not the whole path.
        let words: Vec<String> = suggested
            .iter()
            .map(|s| s.rsplit(' ').next().unwrap_or(s).to_string())
            .collect();
        usage = usage.suggestions(words);
    }
    let example = |path: &str| crate::schema::example_for(path);
    let mut hint = match (
        suggested
            .first()
            .and_then(|s| s.strip_prefix("canon "))
            .and_then(example),
        example(&joined),
        first_leaf_example(root, &path),
    ) {
        (Some(example), _, _) | (None, Some(example), _) | (None, None, Some(example)) => format!(
            "a working call: {example}; `{}` lists every argument",
            format!("canon schema {} --json", crate::spec::op_id(&joined))
                .replace("schema  --json", "schema --json")
        ),
        _ => "run `canon schema --json` to list the commands".to_string(),
    };
    if let (Some(arg), true) = (&unknown_option, node.get_subcommands().next().is_none()) {
        let takes = crate::suggest::long_options(node).join(" ");
        hint.push_str(&format!(
            "; `canon {joined}` takes only: {takes} (and the global --as)"
        ));
        let read = crate::schema::META
            .iter()
            .any(|row| row.path == joined && row.effect == crate::schema::Effect::Read);
        if read && matches!(arg.as_str(), "--actor" | "--session" | "--role") {
            hint.push_str(&format!("; `canon {joined}` is a read leaf: it records nothing, so the attribution flags (--actor, --session, --role) do not apply to it"));
        }
    }
    // `purge --kind` is closed over `run` and `trajectory`: the refusal says what the retired `session` and `event` have become.
    if joined == "purge"
        && error.kind() == ErrorKind::InvalidValue
        && usage.field_pointer() == Some("/kind")
    {
        hint = "`--kind` takes `run` or `trajectory`; `session` and `event` are removed, and `canon migrate` deletes the records of those kinds an older canon stored: `canon purge --kind run --before <date>`".to_string();
    }
    if let Some(option) = schema_named {
        hint =
            format!("{option} is the option to type: the word typed is its `--input` key; {hint}");
    }
    (joined, usage.hint(atip::Hint::text(hint)))
}

/// The message of a clap parse failure. clap's own text quotes the value or the word the caller sent for the kinds that judge one,
/// and a value parser's own text may too, so those are said here by the declared argument (`declared`, `--limit` or `<ID>`) and
/// the rule it breaks, which `canon schema` states as the argument's domain. The other kinds quote only the tree (an argument's
/// declared name, a count) and keep clap's first line.
fn usage_message(error: &clap::Error, declared: &str) -> String {
    use clap::error::ErrorKind;
    match error.kind() {
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            format!("the value given for `{declared}` is not one it takes")
        }
        ErrorKind::InvalidUtf8 => format!("the value given for `{declared}` is not UTF-8"),
        ErrorKind::TooManyValues => format!("`{declared}` was given more values than it takes"),
        ErrorKind::NoEquals => format!("`{declared}` takes its value after `=`"),
        _ => {
            let text = error.render().to_string();
            text.lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default()
                .trim()
                .trim_start_matches("error: ")
                .to_string()
        }
    }
}

/// Tool-wide options a group (or the bare tool) takes without using them (spec 9.13): `--repo` and `--as`, with their
/// value. `--json` is moved by `relocate_json`.
fn is_tool_wide(arg: &str) -> Option<bool> {
    match arg {
        "--repo" | "--as" => Some(true),
        _ if arg.starts_with("--repo=") || arg.starts_with("--as=") => Some(false),
        _ => None,
    }
}

/// `--repo` and `--as` given after a group word (`canon finding --repo . list`) or before the command (`canon --as
/// planner status`) are accepted wherever `--json` is (spec 9.13.1): they are moved to the end of the words before
/// the first `--`, where the leaf that takes them sees them. Where no leaf follows (`canon finding --repo . --json`)
/// they do nothing and are dropped, so the answer is `OPERATION_REQUIRED`, not `INPUT_INVALID` for an option the group "does
/// not take". An option a group does not know is left where it is.
pub fn hoist_tool_wide_options(
    root: &clap::Command,
    args: Vec<std::ffi::OsString>,
) -> Vec<std::ffi::OsString> {
    let end = args
        .iter()
        .skip(1)
        .position(|arg| arg == "--")
        .map_or(args.len(), |at| at + 1);
    let mut node = root;
    let mut kept: Vec<std::ffi::OsString> = vec![args[0].clone()];
    let mut hoisted: Vec<std::ffi::OsString> = Vec::new();
    let mut at = 1;
    while at < end {
        let word = args[at].to_string_lossy().into_owned();
        let is_group = node.get_subcommands().any(|sub| sub.get_name() != "help");
        // An option with no value (`canon finding --repo --json`) is not hoisted: the next word is another option,
        // not its value, and the option stays where it was for the parser to refuse.
        let valueless = is_tool_wide(&word) == Some(true)
            && args.get(at + 1).is_some_and(|next| {
                at + 1 < end && next.to_string_lossy().starts_with('-') && next != "-"
            });
        if let (true, Some(takes_value), false) = (is_group, is_tool_wide(&word), valueless) {
            hoisted.push(args[at].clone());
            if takes_value && at + 1 < end {
                hoisted.push(args[at + 1].clone());
                at += 1;
            }
            at += 1;
            continue;
        }
        if word.starts_with('-') {
            // `--json` stays where `relocate_json` put it; any other option belongs to the leaf from here on.
            if word == "--json" {
                kept.push(args[at].clone());
                at += 1;
                continue;
            }
            break;
        }
        match node
            .get_subcommands()
            .find(|sub| sub.get_name() == word || sub.get_all_aliases().any(|alias| alias == word))
        {
            Some(sub) => {
                kept.push(args[at].clone());
                node = sub;
                at += 1;
            }
            None => break,
        }
    }
    if hoisted.is_empty() {
        return args;
    }
    let leaf_follows = !node.get_subcommands().any(|sub| sub.get_name() != "help");
    let mut out = kept;
    if !leaf_follows {
        // Where no leaf follows the options do nothing, but a value that is no role is a failure to parse at the place it was written, which is
        // ahead of the unknown or missing command word that follows: it stays there for the parser to refuse.
        out.extend(unknown_role_option(&hoisted));
    }
    out.extend(args[at..end].iter().cloned());
    if leaf_follows {
        out.extend(hoisted);
    }
    out.extend(args[end..].iter().cloned());
    out
}

/// The first `--as` among the hoisted options whose value is no role, with its value (`--as zzz`, or `--as=zzz`); none when every `--as` names a role.
fn unknown_role_option(hoisted: &[std::ffi::OsString]) -> Vec<std::ffi::OsString> {
    let mut at = 0;
    while at < hoisted.len() {
        let word = hoisted[at].to_string_lossy();
        match word.as_ref() {
            "--as" => {
                let value = hoisted.get(at + 1);
                if value.is_some_and(|value| {
                    crate::role::Role::parse(&value.to_string_lossy()).is_none()
                }) {
                    return hoisted[at..at + 2].to_vec();
                }
                at += 2;
            }
            "--repo" => at += 2,
            _ => {
                if word
                    .strip_prefix("--as=")
                    .is_some_and(|value| crate::role::Role::parse(value).is_none())
                {
                    return vec![hoisted[at].clone()];
                }
                at += 1;
            }
        }
    }
    Vec::new()
}

/// The accepted values of the option `--name` of `node`, when it takes a closed set.
fn possible_values(node: &clap::Command, field: &str) -> Vec<String> {
    let name = field.trim_start_matches('-');
    // A switch has the values `true` and `false` only to clap: they are not a set the caller chooses from.
    node.get_arguments()
        .find(|arg| arg.get_long() == Some(name) && arg.get_action().takes_values())
        .map_or_default(|arg| {
            arg.get_possible_values()
                .iter()
                .filter(|v| !v.is_hide_set())
                .map(|v| v.get_name().to_string())
                .collect()
        })
}

/// The example of the first leaf at or below the group at `path`.
fn first_leaf_example(root: &clap::Command, path: &[String]) -> Option<&'static str> {
    fn walk(node: &clap::Command, path: &mut Vec<String>) -> Option<&'static str> {
        let children: Vec<&clap::Command> = node
            .get_subcommands()
            .filter(|c| c.get_name() != "help")
            .collect();
        if children.is_empty() {
            return crate::schema::example_for(&path.join(" "));
        }
        children.into_iter().find_map(|child| {
            path.push(child.get_name().to_string());
            let found = walk(child, path);
            path.pop();
            found
        })
    }
    walk(crate::suggest::node_at(root, path)?, &mut path.to_vec())
}

/// The command a parse failure happened in: read from clap's `Usage` line,
/// else the longest run of argv words that name subcommands.
fn command_path(error: &clap::Error, root: &clap::Command) -> Vec<String> {
    use clap::error::{ContextKind, ContextValue};
    let mut path: Vec<String> = Vec::new();
    if let Some(ContextValue::StyledStr(usage)) = error.get(ContextKind::Usage) {
        let usage = usage.to_string();
        let words = usage
            .trim()
            .trim_start_matches("Usage:")
            .split_whitespace()
            .skip(1);
        for word in words {
            let mut candidate = path.clone();
            candidate.push(word.to_string());
            if crate::suggest::node_at(root, &candidate).is_none() {
                break;
            }
            path = candidate;
        }
        return path;
    }
    for word in std::env::args().skip(1).take_while(|arg| arg != "--") {
        if word.starts_with('-') {
            continue;
        }
        let mut candidate = path.clone();
        candidate.push(word);
        if crate::suggest::node_at(root, &candidate).is_none() {
            break;
        }
        path = candidate;
    }
    path
}

/// Tells the JSON envelope which repo the command works in (`meta.context.repo`):
/// the leaf's `--repo` (or the discovered repo) when the leaf takes `--repo`,
/// nothing when it takes no context option; and whether the run is in JSON mode.
pub fn record_context(command_tree: &clap::Command, parsed: &clap::ArgMatches) {
    let mut leaf = parsed;
    let mut names = Vec::new();
    while let Some((name, sub)) = leaf.subcommand() {
        names.push(name);
        leaf = sub;
    }
    if leaf_takes_repo(command_tree, &names) {
        crate::json_out::set_repo(leaf.try_get_one::<PathBuf>("repo").ok().flatten().cloned());
    } else {
        crate::json_out::set_repo_unused();
    }
    atip::set_json_mode(
        atip::argv_wants_json()
            || leaf
                .try_get_one::<bool>("json")
                .ok()
                .flatten()
                .copied()
                .unwrap_or(false),
    );
}

/// Whether the leaf at `names` (`["gate", "check"]`) declares a `--repo` option. Asked of the command tree, not
/// of the matches: `ArgMatches::try_get_one` reports an undeclared id as an error only in debug builds, and in a
/// release build answers `Ok(None)`, which read as "no `--repo` given" and refused `canon schema` outside a repo.
pub fn leaf_takes_repo(command: &clap::Command, names: &[&str]) -> bool {
    let mut leaf = command;
    for name in names {
        match leaf.find_subcommand(name) {
            Some(sub) => leaf = sub,
            None => return false,
        }
    }
    leaf.get_arguments().any(|arg| arg.get_id() == "repo")
}

/// A command that needs canon state refuses, `CONFIG_REQUIRED`, when `--repo`
/// (absent: the nearest ancestor of cwd with a `canon.yaml`; present: that
/// directory as given) holds no `canon.yaml`. The exceptions are
/// [`crate::context::CONFIG_EXEMPT`], a leaf without `--repo` (`schema`,
/// `selftest`, ...: it names no repo to check), and `canon format <DIR>`
/// without `--repo`, which validates the corpus it is handed. A `canon.yaml` it finds is validated against
/// `canon-yaml.schema.json` ([`crate::context::validate_config`], 0.57) and a violation is refused, `CONFIG_INVALID`.
pub fn refuse_without_config(
    command_tree: &clap::Command,
    parsed: &clap::ArgMatches,
) -> Option<ExitCode> {
    let mut names = Vec::new();
    let mut leaf = parsed;
    while let Some((name, sub)) = leaf.subcommand() {
        names.push(name);
        leaf = sub;
    }
    let command = names.join(" ");
    if !leaf_takes_repo(command_tree, &names) {
        return None;
    }
    let json = leaf
        .try_get_one::<bool>("json")
        .ok()
        .flatten()
        .copied()
        .unwrap_or(false);
    // What repairs `canon.yaml` runs whatever is wrong in it. On a server a setting that leads out of the repository stops every
    // other command, also those that need no `canon.yaml`.
    let repairs = command == "texts get"
        || command == "texts put"
            && leaf
                .try_get_one::<String>("id")
                .ok()
                .flatten()
                .is_some_and(|id| id == "canon.yaml");
    if !repairs {
        let root = leaf.try_get_one::<PathBuf>("repo").ok().flatten();
        let root = root.map_or(Path::new("."), PathBuf::as_path);
        if let Err(error) = crate::context::validate_places(root) {
            return Some(ExitCode::from(
                error.emit(&format!("canon {command}"), json),
            ));
        }
    }
    if !crate::context::needs_config(&command) {
        return None;
    }
    let repo = leaf.get_one::<PathBuf>("repo");
    if command == "format"
        && leaf.try_get_one::<PathBuf>("dir").ok().flatten().is_some()
        && repo.is_none()
    {
        return None;
    }
    // The found canon.yaml is validated against its schema (0.57); `init-check` reports the same problems as its `schema` section instead.
    let error = match crate::context::require_config(repo.map(PathBuf::as_path)) {
        Ok(root) if command != "init-check" && !repairs => {
            crate::context::validate_config(&root).err()?
        }
        Ok(_) => return None,
        Err(error) => error,
    };
    Some(ExitCode::from(
        error.emit(&format!("canon {command}"), json),
    ))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{hoist_tool_wide_options, leaf_takes_repo};

    fn hoisted(args: &[&str]) -> Vec<String> {
        let tree = crate::cli::command();
        hoist_tool_wide_options(&tree, args.iter().map(OsString::from).collect())
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn atip_contract11_11_tool_wide_options_after_a_group_word_move_to_the_leaf_or_are_dropped() {
        assert_eq!(
            hoisted(&["canon", "findings", "--repo", ".", "--json"]),
            ["canon", "findings", "--json"]
        );
        assert_eq!(
            hoisted(&["canon", "findings", "--as", "planner", "--json"]),
            ["canon", "findings", "--json"]
        );
        assert_eq!(
            hoisted(&["canon", "findings", "--repo=.", "list", "--change", "c"]),
            ["canon", "findings", "list", "--change", "c", "--repo=."]
        );
        assert_eq!(
            hoisted(&["canon", "--as", "planner", "findings", "list"]),
            ["canon", "findings", "list", "--as", "planner"]
        );
        assert_eq!(
            hoisted(&["canon", "findings", "--repo", "--json"]),
            ["canon", "findings", "--repo", "--json"],
            "an option with no value stays for the parser to refuse"
        );
        assert_eq!(
            hoisted(&["canon", "findings", "--repo", "-", "list"]),
            ["canon", "findings", "list", "--repo", "-"],
            "`-` is a value"
        );
        assert_eq!(
            hoisted(&["canon", "findings", "--bogus", "--json"]),
            ["canon", "findings", "--bogus", "--json"],
            "an option the group does not know stays an INPUT_INVALID"
        );
        assert_eq!(
            hoisted(&["canon", "status", "--repo", "x"]),
            ["canon", "status", "--repo", "x"],
            "after a leaf nothing moves"
        );
        assert_eq!(
            hoisted(&["canon", "findings", "list", "--repo", "x", "--", "--repo"]),
            ["canon", "findings", "list", "--repo", "x", "--", "--repo"]
        );
    }

    /// The context check reads `--repo` from the command tree: a leaf that declares none (`schema`) is never
    /// judged against a `canon.yaml`, in debug and release builds alike.
    #[test]
    fn only_leaves_that_declare_repo_are_judged_against_a_canon_yaml() {
        let tree = crate::cli::command();
        assert!(!leaf_takes_repo(&tree, &["schema"]));
        assert!(!leaf_takes_repo(&tree, &["skills", "get"]));
        assert!(leaf_takes_repo(&tree, &["gate", "check"]));
        assert!(leaf_takes_repo(&tree, &["evidence", "add"]));
        assert!(!leaf_takes_repo(&tree, &["no-such-command"]));
    }
}
