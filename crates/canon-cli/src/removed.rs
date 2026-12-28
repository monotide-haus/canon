//! Removed spellings: an old command, option or bare group is a usage error
//! (exit 2) whose `error.hint` names the spelling that replaced it and whose
//! `error.expected` lists it.
//!
//! Nothing parses through the table, and no alias runs: clap refuses the line
//! first, then [`find`] reads the same argv against the clap tree and the one
//! data table, [`crate::removed_028::ROWS`], to write the refusal. The table is
//! also the spec's `removed` section.

use clap::Command;

use serde_json::{Map, Value};

use crate::removed_028::{Kind, Row, NONE, ROWS, V31, V49, V71};

/// The commands whose `--kind` names a record kind. A `<kind>_record` value
/// of it was the 0.23 spelling.
pub const KIND_COMMANDS: &[&str] = &["export", "purge", "query"];

/// The commands whose `--kind` read a record kind that canon 0.39 retired (`session`, `event`).
/// `purge` is not one: it takes `run` and `trajectory` only.
pub const RETIRED_KIND_COMMANDS: &[&str] = &["export", "query", "search"];

/// `value` when it names one of the two retired record kinds.
fn retired_kind(value: &str) -> Option<&'static str> {
    canon_store::tier::RetiredKind::parse(value).map(canon_store::tier::RetiredKind::as_str)
}

/// The removal of `value` as the value of `option` on `command` (0.54), when the table has a [`Kind::Value`] row for it: the
/// refusal of a value the clap tree accepts as any text and the command reads itself (`canon ingest-plans --dialect` with a dialect that was removed).
pub fn removed_value(command: &str, option: &str, value: &str) -> Option<Removed> {
    let place = format!("{command} {option}");
    let row = ROWS.iter().find(|row| {
        row.kind == Kind::Value && row.old == value && row.scope.contains(&place.as_str())
    })?;
    Some(Removed {
        command: command.to_string(),
        used: format!("{option} {}", row.old),
        replacement: row.new.to_string(),
        note: row.note,
        field: option.to_string(),
        since: row.since,
        line: None,
        retired_kind: false,
        removed_value: Some(row.old),
    })
}

/// The hint for `key` of an `--input` document of `command` when it is the old name of an option 0.71 renamed (`change`
/// was `--change`). A document has no command line for [`find`] to read.
pub fn renamed_key_hint(command: &str, key: &str) -> Option<String> {
    let row = ROWS.iter().find(|row| {
        row.since == V71 && row.old.strip_prefix("--") == Some(key) && row.scope.contains(&command)
    })?;
    let old = row.old.to_string();
    Some(Removed::from_row(row, command.to_string(), old.clone(), old).hint())
}

/// The canonical `--kind` value a removed `<kind>_record` one stood for.
fn kind_replacement(old: &str) -> Option<&'static str> {
    let stem = old.strip_suffix("_record")?;
    crate::query::parse_kind(stem)
        .ok()
        .map(canon_model::envelope::RecordKind::as_str)
}

/// A removed spelling an invocation used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// The command path the invocation resolved to, e.g. `brief approve`.
    pub command: String,
    /// What was typed, e.g. `--by`, `gate task` or `--kind evidence_record`.
    pub used: String,
    /// What to type instead: the spelling the table names, or `--kind <value>`.
    pub replacement: String,
    /// What else changed, one clause; empty when the replacement says it all.
    pub note: &'static str,
    /// The argument the usage error points at.
    pub field: String,
    /// The release that removed the spelling.
    pub since: &'static str,
    /// The corrected argv without `canon`, when the removed arguments can be translated without asking for values: the
    /// source of the hint's step, never of its text.
    pub line: Option<Vec<String>>,
    /// Set when the spelling is a record kind that no longer exists (`--kind session`), not a renamed one: the
    /// refusal says so, lists the thirteen kinds that remain, and points at `canon migrate` for the rows already stored.
    pub retired_kind: bool,
    /// Set when the spelling is a value of an option that no longer exists (the value `--dialect` took for a dialect removed in 0.54), not a renamed one: the
    /// refusal lists the values that remain and says what to do with the source ([`removed_value`]).
    pub removed_value: Option<&'static str>,
}

impl Removed {
    /// Whether this is a group run with no command (`canon brief`): the contract's `OPERATION_REQUIRED`,
    /// with this removal as its hint, not a removed option or command.
    pub fn is_bare(&self) -> bool {
        self.used.ends_with(" without a subcommand")
    }

    /// The usage error's message.
    pub fn message(&self) -> String {
        if self.retired_kind {
            return format!(
                "{} was removed in {}: the `session` and `event` record kinds no longer exist",
                self.used, self.since
            );
        }
        format!("{} was removed in {}", self.used, self.since)
    }

    /// The usage error's `expected`: the spelling that replaced it (the corrected line for a value that became an operand).
    pub fn expected(&self) -> String {
        self.replacement.clone()
    }

    /// The usage error's `expected` as a list: [`Self::expected`], or for a retired record kind the kinds that remain.
    pub fn expected_values(&self) -> Vec<String> {
        if self.retired_kind {
            return canon_model::envelope::RecordKind::ALL
                .iter()
                .map(|kind| kind.as_str().to_string())
                .collect();
        }
        // A removed value leaves the values that remain: the plan dialects canon still reads.
        if self.removed_value.is_some() {
            return crate::plans::registered_dialect_ids()
                .into_iter()
                .map(str::to_string)
                .collect();
        }
        // A spelling nothing replaced has no replacement to list (0.50, `removed_028::NONE`).
        if self.replacement == NONE {
            return Vec::new();
        }
        vec![self.expected()]
    }

    /// The usage error's hint: the old spelling, the release that removed it, the new one, or the whole corrected line.
    pub fn hint(&self) -> String {
        if self.retired_kind {
            return "rows of the retired kinds that are already stored stay in the store and nothing reads them; `canon migrate` deletes them".to_string();
        }
        if let Some(value) = self.removed_value {
            return format!(
                "the `{value}` dialect was removed in {}; remove the source and keep the directory as history",
                self.since
            );
        }
        if self.replacement == NONE {
            let reason = if self.note.is_empty() {
                String::new()
            } else {
                format!(": {}", self.note)
            };
            return format!(
                "{} was removed in {} and nothing replaces it{reason}",
                self.used, self.since
            );
        }
        // The replacement spelling from the table, never the caller's line: a refusal repeats no value the caller sent
        // (ATIP-0006@2.0 1.1). The corrected line is the hint's step ([`step_hint`]), with arguments that parse.
        let shown = if self.replacement.starts_with('-') {
            self.replacement.clone()
        } else {
            format!("canon {}", self.replacement)
        };
        // A hint that starts with `canon ` is one command line (spec 7.1.2); this one is a sentence, so a removed
        // command (`canon brief` run bare) is quoted instead of leading it.
        let used = match self.used.strip_suffix(" without a subcommand") {
            Some(group) if group.starts_with("canon ") => format!("a bare `{group}`"),
            _ if self.used.starts_with("canon ") => format!("`{}`", self.used),
            _ => self.used.clone(),
        };
        let mut hint = format!("{used} was removed in {}; use `{shown}`", self.since);
        if !self.note.is_empty() {
            hint.push_str(&format!(" ({})", self.note));
        }
        hint
    }

    fn from_row(row: &'static Row, command: String, used: String, field: String) -> Removed {
        Removed {
            command,
            used,
            replacement: row.new.to_string(),
            note: row.note,
            field,
            since: row.since,
            line: None,
            retired_kind: false,
            removed_value: None,
        }
    }

    /// A removed option whose value became an operand: the replacement is the line the caller typed, on the
    /// leaf the row names (the typed leaf when it is one of the row's own), with the value as the operand
    /// and every other token kept, so it runs as it stands. `renamed` holds the other removed options on the
    /// line, which are replaced in place.
    fn operand_row(
        row: &'static Row,
        command: String,
        used: String,
        args: &[String],
        path_at: &[usize],
        renamed: &[(usize, String)],
    ) -> Removed {
        let mut args = args.to_vec();
        for (at, token) in renamed {
            args[*at].clone_from(token);
        }
        let args = args.as_slice();
        let mut taken = vec![false; args.len()];
        for &i in path_at {
            taken[i] = true;
        }
        let leaf = if row.scope.contains(&row.new) {
            command.as_str()
        } else {
            row.new
        };
        let mut operand = take_option(args, &used, &mut taken);
        if row.scope.iter().any(|scope| scope.starts_with("prompt ")) {
            // `--name` and `--version` are one operand, name@version.
            let (other, joined) = if used == "--name" {
                ("--version", true)
            } else {
                ("--name", false)
            };
            let sibling = take_option(args, other, &mut taken);
            operand = match (operand, sibling) {
                (Some(a), Some(b)) if joined => Some(format!("{a}@{b}")),
                (Some(a), Some(b)) => Some(format!("{b}@{a}")),
                _ => None,
            };
        }
        // No value was typed, so there is no operand to fill in: the leaf says it, with the row's note.
        let Some(operand) = operand else {
            return Removed {
                command: command.clone(),
                used: used.clone(),
                replacement: leaf.to_string(),
                note: row.note,
                field: used,
                since: row.since,
                line: None,
                retired_kind: false,
                removed_value: None,
            };
        };
        let mut words: Vec<String> = leaf.split(' ').map(str::to_string).collect();
        words.push(operand);
        words.extend(
            args.iter()
                .zip(&taken)
                .filter(|(_, taken)| !**taken)
                .map(|(arg, _)| arg.clone()),
        );
        let replacement = leaf.to_string();
        Removed {
            command,
            used: used.clone(),
            replacement,
            note: row.note,
            field: used,
            since: row.since,
            line: Some(words),
            retired_kind: false,
            removed_value: None,
        }
    }

    /// A removed option that is renamed in place: the whole typed line with every removed option replaced. A `--providers` list
    /// (`expanded`: where it stands, how many tokens it spans, and the words that replace them) becomes one `--harness` for each name.
    fn renamed_line(
        row: &'static Row,
        command: String,
        used: String,
        args: &[String],
        renamed: &[(usize, String)],
        expanded: &[(usize, usize, &[String])],
    ) -> Removed {
        let mut words: Vec<String> = Vec::with_capacity(args.len());
        let mut i = 0;
        while i < args.len() {
            if let Some((_, span, with)) = expanded.iter().find(|(at, _, _)| *at == i) {
                words.extend_from_slice(with);
                i += span;
                continue;
            }
            words.push(match renamed.iter().find(|(at, _)| *at == i) {
                Some((_, token)) => token.clone(),
                None => args[i].clone(),
            });
            i += 1;
        }
        Removed {
            command,
            used: used.clone(),
            replacement: row.new.to_string(),
            note: row.note,
            field: used,
            since: row.since,
            line: Some(words),
            retired_kind: false,
            removed_value: None,
        }
    }
}

/// The value of the option `name` (`--name value` or `--name=value`) in `args`,
/// marking the tokens it used in `taken`; nothing after `--` is read.
fn take_option(args: &[String], name: &str, taken: &mut [bool]) -> Option<String> {
    for (i, arg) in args.iter().enumerate() {
        if arg == "--" {
            break;
        }
        if arg == name {
            let value = args.get(i + 1).filter(|value| !value.starts_with("--"))?;
            taken[i] = true;
            taken[i + 1] = true;
            return Some(value.clone());
        }
        if let Some(value) = arg
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('='))
        {
            taken[i] = true;
            return Some(value.to_string());
        }
    }
    None
}

/// A removed one-letter option of the command at `path` typed as `token` (`-o`, `-ofile`, `-o=file`), when a long option
/// replaced it: that option's name and the value attached to the letter.
fn removed_short<'a>(token: &'a str, path: &str) -> Option<(&'a str, Option<String>)> {
    let mut letters = token.strip_prefix('-')?.chars();
    let row = option_row(&format!("-{}", letters.next()?), path)?;
    let attached = letters.as_str();
    let attached = attached.strip_prefix('=').unwrap_or(attached);
    Some((
        row.new.strip_prefix("--")?,
        (!attached.is_empty()).then(|| attached.to_string()),
    ))
}

/// Whether `row` removed the option `old` on the command at `path`.
fn option_row(old: &str, path: &str) -> Option<&'static Row> {
    ROWS.iter()
        .find(|row| row.kind == Kind::Option && row.old == old && row.scope.contains(&path))
}

/// A removed command: the command words the walk is at (`path`), the unresolved
/// word `token` and the positional words that follow it spell a row's `old`.
fn command_row(path: &str, token: &str, following: &[&str]) -> Option<&'static Row> {
    let mut spelled = if path.is_empty() {
        token.to_string()
    } else {
        format!("{path} {token}")
    };
    let mut found = ROWS
        .iter()
        .find(|row| row.kind == Kind::Command && row.old == spelled);
    for word in following.iter().take(2) {
        if found.is_some() {
            break;
        }
        spelled = format!("{spelled} {word}");
        found = ROWS
            .iter()
            .find(|row| row.kind == Kind::Command && row.old == spelled);
    }
    found
}

/// A removed option typed on the line.
struct Hit {
    row: &'static Row,
    command: String,
    /// The index of its token in the line.
    at: usize,
    /// The option as typed, `--name`.
    used: String,
    /// What the token becomes when the option is renamed in place: `--new` or `--new=value`; `None` when it is not a
    /// rename of one option to one option.
    renamed: Option<String>,
    /// A `--providers` list the 0.37 spelling took: how many tokens it spans from `at` (the option and its value) and the words
    /// that replace them (`--harness claude --harness omp`, or `--no-harness`); `None` for any other removed option.
    replace: Option<(usize, Vec<String>)>,
    /// A `--providers` whose value is no list the 0.37 spelling took (or has none): no corrected line can be written for it.
    unfixable: bool,
}

/// The first removed spelling in `args` (argv without the program name), read
/// against the clap tree `root`; call it once clap refused the line.
///
/// A token is an option only where clap would read it as one: the value of an
/// option that takes a value is skipped (`--title --by` uses no option), and
/// nothing after `--` is read. Both `--old value` and `--old=value` count; an
/// option counts only on the commands the table names. A command word counts
/// where its group has no such subcommand, and a group that ends the line
/// without a subcommand counts when it ran bare in 0.27. The error names the
/// first spelling it meets; when it is an option, the hint is the whole line
/// with every removed option on it replaced, so the hint runs as printed.
pub fn find(root: &Command, args: &[String]) -> Option<Removed> {
    let mut root = root.clone();
    root.build();
    let mut cmd = &root;
    let mut path: Vec<String> = Vec::new();
    let mut path_at: Vec<usize> = Vec::new();
    let mut hits: Vec<Hit> = Vec::new();
    // A word that is no subcommand of the group it follows: the call is not a bare group.
    let mut stray = false;
    let mut i = 0;
    while i < args.len() {
        let token = args[i].as_str();
        if token == "--" {
            break;
        }
        let here = path.join(" ");
        if let Some(rest) = token.strip_prefix("--") {
            let (name, inline) = match rest.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (rest, None),
            };
            match cmd.get_arguments().find(|a| a.get_long() == Some(name)) {
                Some(arg) => {
                    let value = inline.or_else(|| args.get(i + 1).map(String::as_str));
                    if name == "kind"
                        && RETIRED_KIND_COMMANDS.contains(&here.as_str())
                        && hits.is_empty()
                    {
                        if let Some(old) = value.and_then(retired_kind) {
                            return Some(Removed {
                                command: here,
                                used: format!("--kind {old}"),
                                replacement: String::new(),
                                note: "",
                                field: "--kind".into(),
                                since: "0.39.0",
                                line: None,
                                retired_kind: true,
                                removed_value: None,
                            });
                        }
                    }
                    if name == "kind" && KIND_COMMANDS.contains(&here.as_str()) && hits.is_empty() {
                        if let Some(new) = value.and_then(kind_replacement) {
                            return Some(Removed {
                                command: here,
                                used: format!("--kind {new}_record"),
                                replacement: format!("--kind {new}"),
                                note: "",
                                field: "--kind".into(),
                                since: "0.24.0",
                                line: None,
                                retired_kind: false,
                                removed_value: None,
                            });
                        }
                    }
                    if arg.get_action().takes_values() && inline.is_none() {
                        i += 1;
                    }
                }
                None => {
                    if let Some(row) = option_row(&format!("--{name}"), &here) {
                        let (renamed, replace, unfixable) = if row.old == "--providers" {
                            let value = inline.or_else(|| {
                                args.get(i + 1)
                                    .map(String::as_str)
                                    .filter(|value| !value.starts_with("--"))
                            });
                            match value.and_then(harness_words) {
                                Some(words) => (
                                    None,
                                    Some((if inline.is_some() { 1 } else { 2 }, words)),
                                    false,
                                ),
                                None => (None, None, true),
                            }
                        } else {
                            let renamed = single_option(row.new).map(|new| match inline {
                                Some(value) => format!("{new}={value}"),
                                None => new.to_string(),
                            });
                            (renamed, None, false)
                        };
                        hits.push(Hit {
                            row,
                            command: here,
                            at: i,
                            used: format!("--{name}"),
                            renamed,
                            replace,
                            unfixable,
                        });
                        // The removed option's own value is not an option, unless it is missing.
                        if inline.is_none()
                            && args
                                .get(i + 1)
                                .is_some_and(|value| !value.starts_with("--"))
                        {
                            i += 1;
                        }
                    }
                }
            }
        } else if let Some(shorts) = token.strip_prefix('-').filter(|s| !s.is_empty()) {
            let first = shorts.chars().next();
            match first.and_then(|c| cmd.get_arguments().find(|a| a.get_short() == Some(c))) {
                Some(arg) => {
                    if arg.get_action().takes_values() && shorts.chars().count() == 1 {
                        i += 1;
                    }
                }
                None => {
                    if let Some(row) = first.and_then(|c| option_row(&format!("-{c}"), &here)) {
                        if hits.is_empty() {
                            return Some(Removed::from_row(
                                row,
                                here,
                                format!("-{}", first.unwrap_or_default()),
                                format!("-{}", first.unwrap_or_default()),
                            ));
                        }
                    }
                }
            }
        } else if let Some(sub) = cmd.find_subcommand(token) {
            path.push(sub.get_name().to_string());
            path_at.push(i);
            cmd = sub;
        } else if cmd.has_subcommands() {
            stray = true;
            let following: Vec<&str> = args[i + 1..]
                .iter()
                .map(String::as_str)
                .take_while(|a| !a.starts_with('-'))
                .collect();
            if let Some(row) = command_row(&here, token, &following) {
                if hits.is_empty() {
                    return Some(Removed::from_row(
                        row,
                        here,
                        row.old.to_string(),
                        row.old.to_string(),
                    ));
                }
            }
        }
        i += 1;
    }
    if let Some(first) = hits.first() {
        // Every removed option on the line that is renamed in place, the first one included: the corrected line.
        let renamed: Vec<(usize, String)> = hits
            .iter()
            .filter(|hit| !hit.row.operand)
            .filter_map(|hit| hit.renamed.clone().map(|token| (hit.at, token)))
            .collect();
        let (row, command, used) = (first.row, first.command.clone(), first.used.clone());
        // A value that became an operand moves wherever its option stands on the line; the error still names the
        // first removed spelling, and its hint is the line with every transformation applied.
        if let Some(moved) = hits.iter().find(|hit| hit.row.operand) {
            let others: Vec<(usize, String)> = renamed
                .into_iter()
                .filter(|(at, _)| *at != moved.at)
                .collect();
            let corrected = Removed::operand_row(
                moved.row,
                moved.command.clone(),
                moved.used.clone(),
                args,
                &path_at,
                &others,
            );
            match corrected.line {
                Some(line) if moved.at != first.at => {
                    let mut removed = Removed::from_row(row, command, used.clone(), used);
                    removed.line = Some(line);
                    return Some(removed);
                }
                _ => return Some(corrected),
            }
        }
        if hits.iter().any(|hit| hit.unfixable) {
            return Some(Removed::from_row(row, command, used.clone(), used));
        }
        let expanded: Vec<(usize, usize, &[String])> = hits
            .iter()
            .filter_map(|hit| {
                hit.replace
                    .as_ref()
                    .map(|(span, words)| (hit.at, *span, words.as_slice()))
            })
            .collect();
        if row.since == V31
            || (renamed.len() > 1 && first.renamed.is_some())
            || !expanded.is_empty()
        {
            return Some(Removed::renamed_line(
                row, command, used, args, &renamed, &expanded,
            ));
        }
        return Some(Removed::from_row(row, command, used.clone(), used));
    }
    let here = path.join(" ");
    if cmd.has_subcommands() && !stray {
        if let Some(row) = ROWS
            .iter()
            .find(|row| row.kind == Kind::Bare && row.old == here)
        {
            return Some(Removed::from_row(
                row,
                here.clone(),
                format!("canon {here} without a subcommand"),
                here,
            ));
        }
    }
    None
}

/// The step a 0.49 refusal hints (ATIP-0021 2.1): the operation that replaced what `args` (argv without the program name)
/// typed, with the arguments the line already gives it by their catalog names, and the required ones it does not give in
/// `missing`. `None` when the replacement does not name a current operation.
pub fn step_hint(root: &Command, removed: &Removed, args: &[String]) -> Option<atip::Hint> {
    if removed.used == "--providers" && removed.line.is_none() {
        return None;
    }
    let typed_command = if removed.used.starts_with('-') || removed.is_bare() {
        removed.command.as_str()
    } else {
        removed.used.as_str()
    };
    let replacement = if removed.replacement.starts_with('-') {
        removed.command.as_str()
    } else {
        removed.replacement.as_str()
    };
    let (path, prescribed) = replacement
        .split_once(" --")
        .map_or((replacement, None), |(path, tail)| (path, Some(tail)));
    let renamed = ROWS
        .iter()
        .find(|row| row.since == V49 && row.kind == Kind::Command && row.old == path)
        .map_or(path, |row| row.new);
    let target = args
        .iter()
        .take_while(|word| word.as_str() != "--")
        .filter_map(|word| option_row(word.split('=').next().unwrap_or(word), renamed))
        .find(|row| row.operand && !row.scope.contains(&row.new))
        .map_or(renamed, |row| row.new);
    let operation = crate::spec::op_id(target);
    if !crate::spec::structure().is_operation(&operation) {
        return None;
    }
    let mut root = root.clone();
    root.build();
    let leaf = target
        .split(' ')
        .try_fold(&root, |cmd, word| cmd.find_subcommand(word))?;
    let (args, typed_command) = removed
        .line
        .as_deref()
        .map_or((args, typed_command), |argv| (argv, path));
    let mut words = typed_command.split(' ').peekable();
    let mut operands: Vec<String> = Vec::new();
    let mut arguments = Map::new();
    let mut finding: (Option<String>, Option<String>) = (None, None);
    let mut prompt: (Option<String>, Option<String>) = (None, None);
    let mut i = 0;
    while i < args.len() {
        let token = args[i].as_str();
        i += 1;
        if token == "--" {
            operands.extend(args[i..].iter().cloned());
            break;
        }
        let (typed, inline) = if let Some(rest) = token.strip_prefix("--") {
            match rest.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (rest, None),
            }
        } else if let Some(short) = removed_short(token, typed_command) {
            short
        } else {
            if words.peek() == Some(&token) {
                words.next();
            } else {
                operands.push(token.to_string());
            }
            continue;
        };
        let spelling = format!("--{typed}");
        let row = option_row(&spelling, typed_command).or_else(|| option_row(&spelling, renamed));
        let name = row
            .filter(|row| row.new.starts_with("--"))
            .map_or(typed, |row| &row.new[2..]);
        let value = |i: &mut usize| {
            inline.clone().or_else(|| {
                args.get(*i)
                    .filter(|value| !value.starts_with("--"))
                    .inspect(|_| *i += 1)
                    .cloned()
            })
        };
        if matches!(typed, "round" | "seq") && target == "findings close" {
            let held = value(&mut i);
            if typed == "round" {
                finding.0 = held;
            } else {
                finding.1 = held;
            }
            continue;
        }
        if row.is_some_and(|row| row.operand) {
            if let Some(text) = value(&mut i) {
                match (target, typed) {
                    ("prompts create" | "prompts get", "name") => prompt.0 = Some(text),
                    ("prompts create" | "prompts get", "version") => prompt.1 = Some(text),
                    _ => operands.push(text),
                }
            }
            continue;
        }
        let Some(arg) = leaf
            .get_arguments()
            .find(|arg| arg.get_long() == Some(name) && !matches!(name, "json" | "input"))
        else {
            continue;
        };
        let catalog = atip::id::clap_argument_name(arg);
        if !arg.get_action().takes_values() {
            arguments.insert(catalog, Value::Bool(true));
            continue;
        }
        let Some(mut text) = value(&mut i) else {
            continue;
        };
        if typed == "kind" && removed.field == "--kind" {
            if let Some(kind) = kind_replacement(&text) {
                text = kind.to_string();
            }
        }
        let typed_value = if crate::input::is_integer(arg) {
            text.parse::<i64>()
                .map_or_else(|_| Value::String(text.clone()), Value::from)
        } else {
            Value::String(text)
        };
        let repeatable = matches!(arg.get_action(), clap::ArgAction::Append)
            || arg
                .get_num_args()
                .is_some_and(|range| range.max_values() > 1);
        if repeatable {
            if let Value::Array(held) = arguments
                .entry(catalog)
                .or_insert_with(|| Value::Array(Vec::new()))
            {
                held.push(typed_value);
            }
        } else {
            arguments.insert(catalog, typed_value);
        }
    }
    if let Some(prescribed) = prescribed {
        for option in prescribed.split(" --") {
            let Some((name, value)) = option.split_once(' ') else {
                continue;
            };
            if let Some(arg) = leaf
                .get_arguments()
                .find(|arg| arg.get_long() == Some(name))
            {
                arguments
                    .entry(atip::id::clap_argument_name(arg))
                    .or_insert_with(|| Value::String(value.to_string()));
            }
        }
    }
    if let (Some(name), Some(version)) = prompt {
        operands.push(format!("{name}@{version}"));
    }
    let mut operands = operands.into_iter();
    if target == "tasks done" {
        if let Some(operand) = operands.next() {
            if let Some((parent, number)) = operand.split_once('#') {
                arguments.insert("id".into(), Value::String(number.to_string()));
                arguments.insert("parent".into(), Value::String(parent.to_string()));
            } else {
                arguments.insert("id".into(), Value::String(operand));
            }
        }
    } else if target == "findings close" {
        if let Some(operand) = operands.next() {
            match &finding {
                (Some(round), Some(seq)) => {
                    arguments.insert(
                        "id".into(),
                        Value::String(format!("{operand}_{round}_{seq}")),
                    );
                }
                _ if operand.split('_').count() == 3 => {
                    arguments.insert("id".into(), Value::String(operand));
                }
                _ => {}
            }
        }
    } else {
        let mut positionals: Vec<&clap::Arg> = leaf.get_positionals().collect();
        positionals.sort_by_key(|arg| arg.get_index());
        if positionals.is_empty() && leaf.get_arguments().any(|arg| arg.get_long() == Some("id")) {
            if let Some(id) = operands.next() {
                arguments.insert("id".into(), Value::String(id));
            }
        }
        for arg in positionals {
            let name = atip::id::clap_argument_name(arg);
            if arg
                .get_num_args()
                .is_some_and(|range| range.max_values() > 1)
            {
                let values: Vec<Value> = operands.by_ref().map(Value::String).collect();
                if !values.is_empty() {
                    arguments.insert(name, Value::Array(values));
                }
            } else if let Some(value) = operands.next() {
                arguments.insert(name, Value::String(value));
            }
        }
    }
    // The step carries the caller's values only as arguments that parse on the replacement leaf: a hint's step holds arguments
    // that were checked (ATIP-0006@2.0 1.1). A line that does not parse leaves the step with the operation alone.
    let arguments = if parses(leaf, &arguments) {
        arguments
    } else {
        Map::new()
    };
    let required: &[&str] = crate::spec::REQUIRED
        .iter()
        .find(|(command, _)| *command == target)
        .map_or(&[], |(_, names)| names);
    let missing: Vec<String> = required
        .iter()
        .filter(|name| !arguments.contains_key(**name))
        .map(|name| (*name).to_string())
        .collect();
    let hint = atip::Hint::operation(operation, arguments).missing(missing);
    Some(if path == target {
        hint.with_text(removed.hint())
    } else {
        hint.with_text(format!("{}; use `canon {target}`", removed.message()))
    })
}

/// Whether `arguments` parse on `leaf`: every value through its parser and no two that conflict. A required argument the step
/// leaves out is no fault here: the step names it in `missing`, and clap checks it after the values and the conflicts.
fn parses(leaf: &Command, arguments: &Map<String, Value>) -> bool {
    let line = crate::input::render(leaf, &[], arguments, false);
    match leaf
        .clone()
        .try_get_matches_from(std::iter::once(leaf.get_name().to_string()).chain(line))
    {
        Ok(_) => true,
        Err(error) => matches!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
                | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        ),
    }
}

/// `canon schema` with more than one word (`canon schema evidence add`): the 0.48 path of a command, which 0.49 names by one
/// operation id. The message names no word of the call (ATIP-0006@2.0 1.1); the refusal's step is `schema` with the id the words
/// spell (through the 0.49 table when they are an old spelling) only when that id is an operation or a collection of the catalog,
/// an argument checked before it is carried. `None` when the call is no such line.
pub fn schema_words(args: &[String]) -> Option<(String, atip::Hint)> {
    let at = args.iter().position(|arg| arg == "schema")?;
    if args[..at].iter().any(|arg| !arg.starts_with('-')) {
        return None;
    }
    let words: Vec<&str> = args[at + 1..]
        .iter()
        .map(String::as_str)
        .take_while(|arg| !arg.starts_with('-'))
        .collect();
    if words.len() < 2 {
        return None;
    }
    let spelled = words.join(" ");
    let path = ROWS
        .iter()
        .find(|row| row.since == V49 && row.kind == Kind::Command && row.old == spelled)
        .map_or(spelled.as_str(), |row| row.new);
    let id = crate::spec::op_id(path);
    let structure = crate::spec::structure();
    let hint = if structure.is_operation(&id) || structure.is_collection(&id) {
        atip::Hint::operation(
            "schema",
            Map::from_iter([("operation".to_string(), Value::String(id.clone()))]),
        )
        .with_text(format!("canon schema {id} --json"))
    } else {
        atip::Hint::text(
            "canon schema --json lists the operation ids: `canon schema <OPERATION> --json`",
        )
    };
    Some((
        "`schema` names one operation or collection by its id (`briefs.get`), not by command words"
            .to_string(),
        hint,
    ))
}

/// `canon tasks done <change>#<n>`: the 0.48 task id on the 0.49 command, which takes `<n>` and `--parent <change>`. The message
/// and the hint's text name neither part (ATIP-0006@2.0 1.1); the step carries them only when both have the form of their argument
/// (a change id, a task number).
pub fn task_operand(args: &[String]) -> Option<(String, atip::Hint)> {
    let at = args
        .windows(2)
        .position(|pair| pair[0] == "tasks" && pair[1] == "done")?;
    let operand = args[at + 2..].iter().find(|arg| !arg.starts_with('-'))?;
    let (parent, number) = operand.split_once('#')?;
    let is_number = !number.is_empty()
        && number
            .split('.')
            .all(|level| !level.is_empty() && level.bytes().all(|byte| byte.is_ascii_digit()));
    const SPELLING: &str = "canon tasks done <N> --parent <CHANGE>";
    let hint = if is_number && canon_model::ChangeId::parse(parent).is_ok() {
        atip::Hint::operation(
            "tasks.done",
            Map::from_iter([
                ("id".to_string(), Value::String(number.to_string())),
                ("parent".to_string(), Value::String(parent.to_string())),
            ]),
        )
        .with_text(SPELLING)
    } else {
        atip::Hint::text(SPELLING)
    };
    Some(("the operand is a 0.48 task id (`<change>#<n>`): the task is `<n>`, and its change is `--parent <change>`".to_string(), hint))
}

/// `new` when it is one long option and nothing else (`--actor`), the only replacement a token can be rewritten to in place.
fn single_option(new: &str) -> Option<&str> {
    (new.starts_with("--") && !new.contains(' ')).then_some(new)
}

/// What a `--providers` value is typed as in the 0.38 spelling: `--no-harness` for `none`, else `--harness` before each name; `None` for a value
/// the 0.37 spelling did not take (a name that is none of the four, upper case, white space, an empty item, `none` beside a name).
fn harness_words(value: &str) -> Option<Vec<String>> {
    const NAMES: [&str; 4] = ["claude", "codex", "omp", "pi"];
    if value == "none" {
        return Some(vec!["--no-harness".to_string()]);
    }
    let names: Vec<&str> = value.split(',').collect();
    names.iter().all(|name| NAMES.contains(name)).then(|| {
        names
            .iter()
            .flat_map(|name| ["--harness".to_string(), (*name).to_string()])
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_model::envelope::RecordKind;

    #[test]
    fn every_record_kind_has_exactly_one_removed_spelling() {
        for kind in RecordKind::ALL {
            let new = kind.as_str();
            assert_eq!(
                kind_replacement(&format!("{new}_record")),
                Some(new),
                "{new}"
            );
        }
        assert_eq!(kind_replacement("nonsense_record"), None);
        assert_eq!(kind_replacement("evidence"), None);
    }

    /// 0.39: `--kind session|event` on the reading commands is refused with the thirteen kinds that remain and a pointer to `migrate`;
    /// `purge` takes only `run` and `trajectory`, so it is refused as any unknown value.
    #[test]
    fn tier_retired_09_a_retired_record_kind_is_refused_on_the_reading_commands_only() {
        use clap::Arg;
        let tree = Command::new("canon")
            .subcommand(Command::new("query").arg(Arg::new("kind").long("kind")))
            .subcommand(Command::new("export").arg(Arg::new("kind").long("kind")))
            .subcommand(
                Command::new("search")
                    .arg(Arg::new("text"))
                    .arg(Arg::new("kind").long("kind")),
            )
            .subcommand(Command::new("purge").arg(Arg::new("kind").long("kind")));
        let args = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();
        for (words, command) in [
            (&["query", "--kind", "session"][..], "query"),
            (&["export", "--kind=event"], "export"),
            (&["search", "x", "--kind", "session"], "search"),
        ] {
            let removed =
                find(&tree, &args(words)).unwrap_or_else(|| panic!("{words:?} is refused"));
            assert_eq!(
                (
                    removed.command.as_str(),
                    removed.field.as_str(),
                    removed.since
                ),
                (command, "--kind", "0.39.0")
            );
            assert_eq!(
                removed.expected_values(),
                RecordKind::ALL
                    .iter()
                    .map(|k| k.as_str().to_string())
                    .collect::<Vec<_>>(),
                "the thirteen kinds that remain"
            );
            assert!(
                removed.hint().contains("`canon migrate` deletes them"),
                "{}",
                removed.hint()
            );
        }
        assert_eq!(
            find(&tree, &args(&["purge", "--kind", "session"])),
            None,
            "purge refuses it as an unknown value, not as a removed spelling"
        );
        assert_eq!(find(&tree, &args(&["query", "--kind", "run"])), None);
        assert_eq!(find(&tree, &args(&["query", "--kind", "evidence"])), None);
    }

    /// A tree shaped like the real one: `changes create` renamed `--subject`, and
    /// `--title` takes a value that may look like an option.
    fn tree() -> Command {
        use clap::Arg;
        Command::new("canon").subcommand(
            Command::new("changes").subcommand(
                Command::new("create")
                    .arg(Arg::new("id").long("id"))
                    .arg(Arg::new("subject").long("subject"))
                    .arg(Arg::new("title").long("title").allow_hyphen_values(true))
                    .arg(
                        Arg::new("json")
                            .long("json")
                            .action(clap::ArgAction::SetTrue),
                    ),
            ),
        )
    }

    fn find_in(args: &[&str]) -> Option<Removed> {
        find(
            &tree(),
            &args
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn a_removed_option_is_found_in_both_value_forms() {
        let found =
            find_in(&["changes", "create", "--id", "x", "--subject-id", "demo"]).expect("removed");
        assert_eq!(
            (found.used.as_str(), found.replacement.as_str(), found.since),
            ("--subject-id", "--subject", "0.31.0")
        );
        assert_eq!(
            found.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("changes create --id x --subject demo")
        );
        let joined = find_in(&[
            "changes",
            "create",
            "--id",
            "x",
            "--subject-id=demo",
            "--json",
        ])
        .expect("removed");
        assert_eq!(
            joined.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("changes create --id x --subject=demo --json")
        );
        assert_eq!(
            find_in(&["changes", "create", "--id", "x", "--subject", "demo"]),
            None
        );
    }

    #[test]
    fn a_missing_value_is_refused_the_same_way() {
        let found = find_in(&["changes", "create", "--id", "x", "--subject-id", "--json"])
            .expect("removed");
        assert_eq!(
            (found.used.as_str(), found.field.as_str()),
            ("--subject-id", "--subject-id")
        );
        assert_eq!(
            found.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("changes create --id x --subject --json")
        );
    }

    #[test]
    fn a_value_or_a_token_after_the_separator_is_never_an_option() {
        assert_eq!(
            find_in(&[
                "changes",
                "create",
                "--id",
                "x",
                "--title",
                "--subject-id",
                "--subject",
                "demo"
            ]),
            None
        );
        assert_eq!(
            find_in(&["changes", "create", "--id", "x", "--title=--subject-id"]),
            None
        );
        assert_eq!(
            find_in(&[
                "changes",
                "create",
                "--id",
                "x",
                "--",
                "--subject-id",
                "demo"
            ]),
            None
        );
    }

    #[test]
    fn an_option_is_removed_only_on_the_commands_the_table_names() {
        let tree = Command::new("canon").subcommand(Command::new("other"));
        assert_eq!(
            find(
                &tree,
                &[
                    "other".to_string(),
                    "--subject-id".to_string(),
                    "x".to_string()
                ]
            ),
            None
        );
    }

    #[test]
    fn the_hint_names_the_replacement_and_no_value_the_caller_typed() {
        let removed = find_in(&[
            "changes",
            "create",
            "--id",
            "x",
            "--subject-id",
            "demo",
            "--title",
            "Add search",
        ])
        .unwrap();
        assert!(
            removed.hint().contains("`--subject`")
                && !removed.hint().contains("demo")
                && !removed.hint().contains("Add search"),
            "{}",
            removed.hint()
        );
        assert_eq!(removed.expected(), "--subject");
    }

    #[test]
    fn a_0_48_task_id_is_named_only_in_the_hints_step() {
        let args: Vec<String> = ["tasks", "done", "add-login#2", "--json"]
            .iter()
            .map(ToString::to_string)
            .collect();
        let (message, hint) = task_operand(&args).expect("a 0.48 task id");
        let hint = serde_json::to_value(&hint).unwrap();
        assert_eq!(
            hint["arguments"],
            serde_json::json!({"id": "2", "parent": "add-login"}),
            "{hint}"
        );
        for said in [message.as_str(), hint["text"].as_str().unwrap_or_default()] {
            assert!(
                !said.contains("add-login") && !said.contains(" 2 "),
                "{said}"
            );
        }
    }

    /// A tree with `init` (a leaf that once took `--providers`) and `skills-install`, which also renamed `--source`.
    fn init_tree() -> Command {
        use clap::Arg;
        Command::new("canon")
            .subcommand(
                Command::new("init").arg(Arg::new("repo").long("repo")).arg(
                    Arg::new("json")
                        .long("json")
                        .action(clap::ArgAction::SetTrue),
                ),
            )
            .subcommand(
                Command::new("skills-install")
                    .arg(Arg::new("skills-source").long("skills-source"))
                    .arg(
                        Arg::new("json")
                            .long("json")
                            .action(clap::ArgAction::SetTrue),
                    ),
            )
    }

    fn find_init(args: &[&str]) -> Option<Removed> {
        find(
            &init_tree(),
            &args
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn a_providers_list_becomes_one_harness_option_for_each_name() {
        let found = find_init(&["init", "--providers", "claude,omp", "--json"]).expect("removed");
        assert_eq!(
            (found.used.as_str(), found.since),
            ("--providers", "0.38.0")
        );
        assert_eq!(
            found.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("init --harness claude --harness omp --json")
        );
        assert!(
            found.hint().contains("`--harness`") && !found.hint().contains("omp"),
            "{}",
            found.hint()
        );
        let joined = find_init(&["init", "--providers=pi,pi", "--repo", "r"]).expect("removed");
        assert_eq!(
            joined.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("init --harness pi --harness pi --repo r")
        );
        let none = find_init(&["init", "--providers", "none"]).expect("removed");
        assert_eq!(
            none.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("init --no-harness")
        );
    }

    #[test]
    fn a_providers_list_the_old_spelling_did_not_take_has_no_corrected_line() {
        for value in [
            "Claude",
            "claude,",
            "claude, pi",
            "gemini",
            "none,claude",
            "",
            "NONE",
        ] {
            let found = find_init(&["init", &format!("--providers={value}")]).expect("removed");
            assert_eq!(
                (found.line.as_deref(), found.expected().as_str()),
                (None, "--harness"),
                "{value:?}"
            );
            assert!(
                found.hint().contains("`--harness`") && found.hint().contains("`--no-harness`"),
                "{}",
                found.hint()
            );
        }
        let missing = find_init(&["init", "--providers", "--json"]).expect("removed");
        assert_eq!(missing.line, None);
    }

    #[test]
    fn a_providers_list_is_corrected_beside_another_renamed_option() {
        let found = find_init(&[
            "skills-install",
            "--providers",
            "codex,pi",
            "--source",
            "dir",
        ])
        .expect("removed");
        assert_eq!(
            found.line.as_ref().map(|words| words.join(" ")).as_deref(),
            Some("skills-install --harness codex --harness pi --skills-source dir")
        );
    }
}
