//! The derived documentation blocks (0.28 T14): text between
//! `canon:generated <name> begin|end` markers that is rendered from the
//! command spec, never hand-written.
//!
//! Marker convention. A block starts on a line holding
//! `canon:generated <name> begin` and ends on a line holding
//! `canon:generated <name> end`; in `.md` the markers are HTML comments, in
//! `.mdx` JSX comments (`{/* … */}`). Everything between them is replaced;
//! everything outside is hand-written. Names:
//!
//! - `commands-<role>`: the role's leaves, each with its full syntax line and one runnable example
//!   (`canon/skills/reference/role-<role>.md`);
//! - `cli-<group>` (`cli-top` for the top-level leaves): one table per command
//!   group (`packages/website/src/content/docs/{,ko/}cli.mdx`);
//! - `removed`: the 0.27 → 0.28 table, and `removed-031`: the 0.30 → 0.31 table of id options that became bare nouns
//!   (`CHANGELOG.md`, in the Upgrading section of 0.28.0 and 0.31.0).
//!
//! `tests/docs_generated.rs` rewrites (`CANON_BLESS_DOCS=1`) or drift-checks
//! every file; `tests/docs_lint.rs` lints the result.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every text file that may carry generated blocks, repo-relative and sorted.
pub fn doc_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut out = vec![root.join("CHANGELOG.md")];
    walk(&root.join("canon/skills"), "md", &mut out);
    walk(
        &root.join("packages/website/src/content/docs"),
        "mdx",
        &mut out,
    );
    walk(&root.join("examples"), "md", &mut out);
    out.sort();
    out
}

pub fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "node_modules") {
                continue;
            }
            walk(&path, ext, out);
        } else if path.extension().is_some_and(|e| e == ext) {
            out.push(path);
        }
    }
}

/// The marker text of `name` at `edge` (`begin` or `end`) for a file of kind `mdx`.
pub fn marker(name: &str, edge: &str, mdx: bool) -> String {
    if mdx {
        format!("{{/* canon:generated {name} {edge} */}}")
    } else {
        format!("<!-- canon:generated {name} {edge} -->")
    }
}

/// The command words of an operation (`evidence add`, `migrate-revert`): its id with the dots spaces.
fn words_of(leaf: &Value) -> String {
    canon_cli::spec::path_of(leaf["operation"].as_str().expect("operation"))
}

/// The group an operation belongs to: its collection, or `top` for an operation with none.
fn group_of(leaf: &Value) -> String {
    leaf["operation"]
        .as_str()
        .expect("operation")
        .split_once('.')
        .map_or_else(
            || "top".to_string(),
            |(collection, _)| collection.to_string(),
        )
}

/// Every operation, in the order of its command words.
fn leaves(spec: &Value) -> Vec<&Value> {
    let mut all: Vec<&Value> = canon_cli::spec::operations(spec).into_values().collect();
    all.sort_by_key(|leaf| words_of(leaf));
    all
}

/// The name an argument has as an option: `planDigest` is `plan-digest`.
fn kebab(name: &str) -> String {
    name.chars()
        .flat_map(|c| {
            if c.is_ascii_uppercase() {
                vec!['-', c.to_ascii_lowercase()]
            } else {
                vec![c]
            }
        })
        .collect()
}

/// The value name of an argument: the one its `cli` gives, else the upper-cased name (`planDigest` is `PLAN_DIGEST`).
fn value_name(argument: &Value) -> String {
    argument["cli"]["valueName"].as_str().map_or_else(
        || {
            argument["name"]
                .as_str()
                .expect("argument name")
                .chars()
                .flat_map(|c| {
                    if c.is_ascii_uppercase() {
                        vec!['_', c]
                    } else {
                        vec![c.to_ascii_uppercase()]
                    }
                })
                .collect()
        },
        str::to_string,
    )
}

/// The arguments of an operation as objects, in its own order: an own argument as it stands, a name as the tree's shared argument or the
/// reserved one (ATIP-0019 4.1) it stands for.
fn arguments_of(leaf: &Value) -> Vec<Value> {
    let operation = leaf["operation"].as_str().expect("the operation id");
    let input = canon_cli::spec::input_spec(operation).expect("the operation input specification");
    leaf["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .map(|argument| match argument.as_str() {
            Some(name) => serde_json::to_value(
                input
                    .arguments
                    .iter()
                    .find(|arg| arg.name == name)
                    .unwrap_or_else(|| panic!("`{name}` is neither shared nor reserved")),
            )
            .expect("serializable argument"),
            None => argument.clone(),
        })
        .collect()
}

fn is_positional(argument: &Value) -> bool {
    !argument["cli"]["position"].is_null()
}

/// How the arguments of an operation go together: the `constraints` of its document, as the guides write them (`a | b` and `[--a --b <V>]`).
#[derive(Default)]
struct Relations {
    required_one_of: Vec<Vec<String>>,
    conflicts_with: BTreeMap<String, Vec<String>>,
    requires: BTreeMap<String, Vec<String>>,
}

fn relations(leaf: &Value) -> Relations {
    let mut found = Relations::default();
    let names = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .map_or_default(std::vec::Vec::as_slice)
            .iter()
            .filter_map(|n| n.as_str().map(str::to_string))
            .collect()
    };
    let conflict = |found: &mut Relations, a: &str, b: &str| {
        found
            .conflicts_with
            .entry(a.to_string())
            .or_default()
            .push(b.to_string());
        found
            .conflicts_with
            .entry(b.to_string())
            .or_default()
            .push(a.to_string());
    };
    for constraint in leaf["constraints"]
        .as_array()
        .map_or_default(std::vec::Vec::as_slice)
    {
        let group = names(&constraint["names"]);
        match constraint["rule"]
            .as_str()
            .expect("a constraint has a rule")
        {
            "atLeastOne" => found.required_one_of.push(group),
            "exactlyOne" => {
                for (at, a) in group.iter().enumerate() {
                    for b in &group[at + 1..] {
                        conflict(&mut found, a, b);
                    }
                }
                found.required_one_of.push(group);
            }
            "atMostOne" => {
                for (at, a) in group.iter().enumerate() {
                    for b in &group[at + 1..] {
                        conflict(&mut found, a, b);
                    }
                }
            }
            "requires" => {
                let given = constraint["if"]["name"]
                    .as_str()
                    .expect("if.name")
                    .to_string();
                found
                    .requires
                    .entry(given)
                    .or_default()
                    .extend(names(&constraint["require"]));
            }
            "forbids" => {
                let given = constraint["if"]["name"]
                    .as_str()
                    .expect("if.name")
                    .to_string();
                for other in names(&constraint["forbid"]) {
                    conflict(&mut found, &given, &other);
                }
            }
            other => panic!("a rule canon does not draw: {other}"),
        }
    }
    found
}

/// Every group name that has a table, sorted (`top` first).
pub fn groups(spec: &Value) -> Vec<String> {
    let mut out: Vec<String> = leaves(spec).into_iter().map(group_of).collect();
    out.sort_by(|a, b| (a != "top", a).cmp(&(b != "top", b)));
    out.dedup();
    out
}

/// The first clause of an `about`: all of it when short, else up to its first `. ` or `: `.
fn short(about: &str) -> &str {
    if about.len() <= 100 {
        return about.trim_end_matches('.');
    }
    let cut = [". ", ": "]
        .iter()
        .filter_map(|m| about.find(m))
        .min()
        .unwrap_or(about.len());
    about[..cut].trim_end_matches('.')
}

/// `text` safe in MDX prose: outside backtick spans `<`, `>`, `{` and `}` are entities.
fn mdx_safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut code = false;
    for c in text.chars() {
        match c {
            '`' => {
                code = !code;
                out.push(c);
            }
            '<' if !code => out.push_str("&lt;"),
            '>' if !code => out.push_str("&gt;"),
            '{' if !code => out.push_str("&#123;"),
            '}' if !code => out.push_str("&#125;"),
            c => out.push(c),
        }
    }
    out
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn kind_word(kind: &str) -> String {
    format!("<{}>", kind.to_ascii_lowercase().replace('_', "-"))
}

/// The operands of an operation, in the order of their positions.
fn operands_of(leaf: &Value) -> Vec<Value> {
    let mut operands: Vec<Value> = arguments_of(leaf)
        .into_iter()
        .filter(is_positional)
        .collect();
    operands.sort_by_key(|operand| operand["cli"]["position"].as_u64());
    operands
}

/// The arguments the guides name by their flag: not the ones every operation takes (`--repo`, `--as`) nor the controls the intro states once.
const SHARED: [&str; 4] = ["repo", "as", "commit", "planDigest"];

fn options_of(leaf: &Value) -> Vec<Value> {
    arguments_of(leaf)
        .into_iter()
        .filter(|argument| !is_positional(argument) && argument["name"] != "fields")
        .collect()
}

fn operand_cell(leaf: &Value) -> String {
    let parts: Vec<String> = operands_of(leaf)
        .iter()
        .map(|o| {
            let word = kind_word(&value_name(o));
            let mut text = format!("`{word}`");
            if o["required"] != true {
                text.push_str(" (optional)");
            }
            if o["cli"]["variadic"] == true {
                text.push_str(" (repeatable)");
            }
            text
        })
        .collect();
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join(", ")
    }
}

fn option_syntax(o: &Value) -> String {
    let name = kebab(o["name"].as_str().expect("option name"));
    if o["valueType"] == "boolean" {
        format!("`--{name}`")
    } else {
        format!("`--{name} <{}>`", value_name(o))
    }
}

fn required_cell(leaf: &Value) -> String {
    let mut parts: Vec<String> = options_of(leaf)
        .iter()
        .filter(|o| {
            o["required"] == true && !SHARED.contains(&o["name"].as_str().unwrap_or_default())
        })
        .map(option_syntax)
        .collect();
    for group in relations(leaf).required_one_of {
        let names: Vec<String> = group.iter().map(|n| format!("`--{}`", kebab(n))).collect();
        parts.push(format!("one of {}", names.join(" or ")));
    }
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join(", ")
    }
}

/// One word of a command line: bare when a shell would read it as one word, else in double quotes.
fn word(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+".contains(c))
    {
        text.to_string()
    } else {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// The first example of an operation as a command line: its operands, then its arguments as options in the order the operation declares them, then `--json`.
fn example(leaf: &Value) -> String {
    let document = leaf["examples"][0]
        .as_object()
        .unwrap_or_else(|| panic!("{} has no example", leaf["operation"]));
    let text = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string)
    };
    let mut line = vec!["canon".to_string()];
    line.extend(words_of(leaf).split(' ').map(str::to_string));
    for operand in operands_of(leaf) {
        let Some(value) = document.get(operand["name"].as_str().expect("name")) else {
            continue;
        };
        match value.as_array() {
            Some(items) => line.extend(items.iter().map(|item| word(&text(item)))),
            None => line.push(word(&text(value))),
        }
    }
    for option in options_of(leaf) {
        let name = option["name"].as_str().expect("option name");
        let Some(value) = document.get(name) else {
            continue;
        };
        if name == "repo" {
            continue;
        }
        let flag = format!("--{}", kebab(name));
        match value {
            Value::Bool(true) => line.push(flag),
            Value::Bool(false) => {}
            Value::Array(items) => {
                for item in items {
                    line.push(flag.clone());
                    line.push(word(&text(item)));
                }
            }
            other => {
                line.push(flag);
                line.push(word(&text(other)));
            }
        }
    }
    line.push("--json".to_string());
    line.join(" ")
}

fn effect_label(leaf: &Value, ko: bool) -> &'static str {
    match (leaf["effect"].as_str(), ko) {
        (Some("read"), false) => "read",
        (Some("write"), false) => "write",
        (Some("destructive"), false) => "destructive (preview, then `--commit --plan-digest`)",
        (Some("read"), true) => "읽기",
        (Some("write"), true) => "쓰기",
        (Some("destructive"), true) => "파괴적 (미리보기 후 `--commit --plan-digest`)",
        (other, _) => panic!("unknown effect {other:?}"),
    }
}

/// One table of the command reference: a group's operations.
pub fn cli_table(spec: &Value, group: &str, ko: bool) -> String {
    let header = if ko {
        "| 명령 | 피연산자 | 필수 옵션 | 효과 | 예시 |"
    } else {
        "| Command | Operands | Required options | Effect | Example |"
    };
    let about = canon_cli::spec::collections(spec)
        .get(group)
        .and_then(|c| c["summary"].as_str())
        .unwrap_or("Commands without a group word");
    let mut out = format!(
        "{}.\n\n{header}\n|---|---|---|---|---|\n",
        mdx_safe(short(about))
    );
    for leaf in leaves(spec).into_iter().filter(|l| group_of(l) == group) {
        let command = words_of(leaf);
        let _ = writeln!(
            out,
            "| `canon {command}` | {} | {} | {}: {} | `{}` |",
            operand_cell(leaf),
            required_cell(leaf),
            effect_label(leaf, ko),
            cell(&mdx_safe(short(leaf["summary"].as_str().expect("summary")))),
            cell(&example(leaf))
        );
    }
    out
}

/// `--name <VALUE>` (a closed set shows its members), or `--name` for a flag.
fn atom(o: &Value) -> String {
    let name = kebab(o["name"].as_str().expect("option name"));
    if o["valueType"] == "boolean" {
        return format!("--{name}");
    }
    format!("--{name} {}", value(o))
}

/// `<VALUE>`, or the members of a closed set.
fn value(argument: &Value) -> String {
    let set: Vec<&str> = argument["possibleValues"]
        .as_array()
        .map_or_default(std::vec::Vec::as_slice)
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if set.is_empty() {
        format!("<{}>", value_name(argument))
    } else {
        format!("<{}>", set.join("|"))
    }
}

/// The words of an operand that ask for the option `name`.
fn asked_by<'l>(leaf: &'l Value, operands: &[Value], name: &str) -> Vec<&'l str> {
    let rules = leaf["constraints"].as_array().into_iter().flatten();
    rules
        .filter(|rule| {
            operands.iter().any(|o| o["name"] == rule["if"]["name"])
                && rule["require"]
                    .as_array()
                    .is_some_and(|names| names.iter().any(|held| held == name))
        })
        .filter_map(|rule| rule["if"]["in"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn is_required(relations: &Relations, o: &Value) -> bool {
    let name = o["name"].as_str().unwrap_or_default();
    o["required"] == true
        || relations
            .required_one_of
            .iter()
            .any(|group| group.iter().any(|n| n == name))
}

/// The syntax line of an operation: operands, required options, then the optional ones with their value names and closed sets; the arguments
/// every operation takes are left to the block's header.
fn syntax_line(leaf: &Value) -> String {
    let relations = relations(leaf);
    let all = options_of(leaf);
    let find_option = |name: &str| all.iter().find(|o| o["name"] == name);
    let conflicts = |name: &str| -> Vec<&str> {
        relations
            .conflicts_with
            .get(name)
            .map_or_default(|names| names.iter().map(String::as_str).collect())
    };
    let needs = |name: &str| -> Vec<&str> {
        relations
            .requires
            .get(name)
            .map_or_default(|names| names.iter().map(String::as_str).collect())
    };
    let mut parts: Vec<String> = vec![format!("canon {}", words_of(leaf))];
    let operands = operands_of(leaf);
    for o in &operands {
        let word = value(o);
        let (required, repeatable) = (o["required"] == true, o["cli"]["variadic"] == true);
        parts.push(match (required, repeatable) {
            (true, false) => word,
            (true, true) => format!("{word}+"),
            (false, false) => format!("[{word}]"),
            (false, true) => format!("[{word}]*"),
        });
    }
    let opts: Vec<&Value> = all
        .iter()
        .filter(|o| !SHARED.contains(&o["name"].as_str().unwrap_or_default()))
        .collect();
    for o in opts.iter().filter(|o| o["required"] == true) {
        parts.push(atom(o));
    }
    for group in &relations.required_one_of {
        let alts: Vec<String> = group
            .iter()
            .filter_map(|n| find_option(n))
            .map(atom)
            .collect();
        parts.push(format!("({})", alts.join(" | ")));
    }
    let mut used: Vec<&str> = Vec::new();
    for o in opts.iter().filter(|o| !is_required(&relations, o)) {
        let name = o["name"].as_str().expect("option name");
        if used.contains(&name) {
            continue;
        }
        let follows = |a: &str, b: &str| find_option(a).is_some() && conflicts(a).contains(&b);
        let rivals: Vec<&str> = conflicts(name)
            .into_iter()
            .filter(|r| {
                follows(r, name) && find_option(r).is_some_and(|x| !is_required(&relations, x))
            })
            .collect();
        let clique = !rivals.is_empty()
            && rivals
                .iter()
                .all(|a| rivals.iter().all(|b| a == b || follows(a, b)));
        let partners: Vec<&str> = needs(name)
            .into_iter()
            .filter(|r| {
                find_option(r)
                    .is_some_and(|x| !is_required(&relations, x) && needs(r).contains(&name))
            })
            .collect();
        let repeat = if o["repeatable"] == true { "*" } else { "" };
        let words = asked_by(leaf, &operands, name);
        if !words.is_empty() {
            parts.push(format!(
                "[{} (with {})]{repeat}",
                atom(o),
                words.join(" or ")
            ));
        } else if clique {
            let mut members = vec![atom(o)];
            members.extend(rivals.iter().filter_map(|r| find_option(r)).map(atom));
            used.extend(rivals.iter().copied());
            parts.push(format!("[{}]{repeat}", members.join(" | ")));
        } else if !partners.is_empty() {
            let mut members = vec![atom(o)];
            members.extend(partners.iter().filter_map(|r| find_option(r)).map(atom));
            used.extend(partners.iter().copied());
            parts.push(format!("[{}]{repeat}", members.join(" ")));
        } else if let Some(needs) = needs(name).first() {
            parts.push(format!("[{} (with --{})]{repeat}", atom(o), kebab(needs)));
        } else {
            parts.push(format!("[{}]{repeat}", atom(o)));
        }
        used.push(name);
    }
    parts.join(" ")
}

/// `short(about)` without a dangling parenthesis or code span: cut back to the last ` (` when the clause is unbalanced.
fn gist(about: &str) -> &str {
    let s = short(about);
    if s.matches('`').count() % 2 == 1 || s.matches('(').count() != s.matches(')').count() {
        s.rfind(" (").map_or(s, |at| &s[..at])
    } else {
        s
    }
}

/// The **Commands** block of a role's reference: every operation of the role with its full syntax (each option, value names, closed sets) and one
/// runnable example.
pub fn role_commands(spec: &Value, role: &str) -> String {
    let mine: Vec<&Value> = leaves(spec)
        .into_iter()
        .filter(|l| match &l["x-canon"]["roles"] {
            Value::Null => true,
            Value::String(all) => all == "all",
            Value::Array(roles) => roles.iter().any(|x| x == role),
            other => panic!("`roles` is `all` or an array of role names, not {other}"),
        })
        .collect();
    let no_repo: Vec<String> = mine
        .iter()
        .filter(|l| {
            !l["arguments"]
                .as_array()
                .expect("arguments")
                .iter()
                .any(|a| a == "repo" || a["name"] == "repo")
        })
        .map(|l| format!("`{}`", words_of(l)))
        .collect();
    let mut out = String::from("Every operation takes `--as <ROLE>` and `--json`");
    if no_repo.is_empty() {
        out.push_str(" and `--repo <DIR>`");
    } else {
        let _ = write!(out, "; `--repo <DIR>` too, except {}", no_repo.join(", "));
    }
    out.push_str(". `--input <JSON|FILE|->` runs an operation from one JSON document (an array is a batch) and is on every operation. Its keys are the argument names in camelCase, operands included (`id`), singular even when the argument repeats (the value is then an array; `[]` is equivalent to leaving the key out), and a number is a JSON number. An argv integer is `-?(0|[1-9][0-9]*)`: `+1` and `01` are refused. `--fields <FIELDS>` is a comma list of the paths `canon schema <OPERATION> --json` declares under `outputs[].fields.paths`; a path is the record's own key, spelled as the answer spells it.\n");
    out.push_str("A `usage:` line shows the syntax and is not itself a command to run (the runnable example under it is): `<X>` is a value, `[x]` optional, `a | b` a choice, `(a | b)` exactly one is required, `[--x <V>]*` may repeat, `<X>+` is one or more, `[--a --b <V>]` go together. An argument that is not on the line does not exist: it is refused (`INPUT_INVALID`, reason `UNKNOWN_ARGUMENT`).\n\n");
    for leaf in mine {
        let about = gist(leaf["summary"].as_str().expect("summary"));
        let _ = writeln!(out, "```text\n# {about}\nusage: {}", syntax_line(leaf));
        if leaf["effect"] == "destructive" {
            out.push_str("# a bare run previews and prints planDigest; `--commit --plan-digest <PLAN_DIGEST>` with that digest acts\n");
        }
        let _ = writeln!(out, "```\n```bash\n{}\n```", example(leaf));
    }
    out
}

/// The removed-spellings table of a release (`0.28.0`, `0.31.0`, `0.49.0`): the rows of `since`, the columns headed by the two
/// releases the table in code says they compare (`removed_028::releases`). A row whose spelling nothing replaced prints `none` and the
/// reason (`removed_028::NONE`).
pub fn removed_table(spec: &Value, since: &str) -> String {
    let rows: Vec<&Value> = spec["removed"]
        .as_array()
        .expect("removed")
        .iter()
        .filter(|row| row["since"] == since)
        .collect();
    let first = rows
        .first()
        .unwrap_or_else(|| panic!("no removed row of {since}"));
    let (old_release, new_release) = (
        first["from"].as_str().expect("from"),
        first["to"].as_str().expect("to"),
    );
    let mut out = format!(
        "| {old_release} spelling | {new_release} spelling | What changed |\n|---|---|---|\n"
    );
    for row in rows {
        let old = row["old"].as_str().expect("old");
        let new = row["new"].as_str().expect("new");
        let scope: Vec<&str> = row["scope"]
            .as_array()
            .map_or_default(std::vec::Vec::as_slice)
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let none = new == "none";
        let (old, new) = match row["kind"].as_str() {
            Some("option") => {
                let on = scope
                    .iter()
                    .map(|s| format!("`canon {s}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let new_shown = if none {
                    "none".to_string()
                } else if new.starts_with('-') {
                    format!("`{new}`")
                } else {
                    format!("`canon {new}`")
                };
                (format!("`{old}` on {on}"), new_shown)
            }
            Some("bare") => (
                format!("`canon {old}` (bare)"),
                if none {
                    "none".to_string()
                } else {
                    format!("`canon {new}`")
                },
            ),
            Some("file") => (format!("`{old}`"), format!("`{new}`")),
            Some("value") => {
                let at = scope
                    .iter()
                    .map(|s| match s.strip_prefix("canon.yaml ") {
                        Some(key) => format!("`{key}` in canon.yaml"),
                        None => format!("`canon {s}`"),
                    })
                    .collect::<Vec<_>>()
                    .join(" and ");
                (
                    format!("the value `{old}` of {at}"),
                    if none {
                        "none".to_string()
                    } else {
                        format!("`{new}`")
                    },
                )
            }
            _ => (
                format!("`canon {old}`"),
                if none {
                    "none".to_string()
                } else {
                    format!("`canon {new}`")
                },
            ),
        };
        let note = row["note"].as_str().unwrap_or_default();
        let _ = writeln!(out, "| {} | {} | {} |", cell(&old), cell(&new), cell(note));
    }
    out
}

/// The body of the generated block `name` in `text`, as it stands (`None` when the file has no such block).
pub fn block_body(text: &str, name: &str, mdx: bool) -> Option<String> {
    let end = marker(name, "end", mdx);
    let mut lines = text.split_inclusive('\n');
    lines
        .by_ref()
        .find(|line| begin_name(line, mdx) == Some(name))?;
    let mut body = String::new();
    for line in lines {
        if line.trim() == end {
            return Some(body);
        }
        body.push_str(line);
    }
    None
}

/// The text of block `name`, or `None` when the name is not one the spec defines.
pub fn render(spec: &Value, name: &str, ko: bool) -> Option<String> {
    if let Some(role) = name.strip_prefix("commands-") {
        return Some(role_commands(spec, role));
    }
    if let Some(group) = name.strip_prefix("cli-") {
        return groups(spec)
            .iter()
            .any(|g| g == group)
            .then(|| cli_table(spec, group, ko));
    }
    match name {
        "removed" => Some(removed_table(spec, "0.28.0")),
        "removed-031" => Some(removed_table(spec, "0.31.0")),
        "removed-049" => Some(removed_table(spec, "0.49.0")),
        "removed-051" => Some(removed_table(spec, "0.51.0")),
        "removed-054" => Some(removed_table(spec, "0.54.0")),
        "removed-063" => Some(removed_table(spec, "0.63.0")),
        "removed-071" => Some(removed_table(spec, "0.71.0")),
        "format-workflow" => Some(format_table("workflow.schema.json")),
        "format-scale" => Some(format_table("scale.schema.json")),
        _ => None,
    }
}

/// The fields of a file format canon publishes (0.58: `workflow/1`, `scale/1`), from the same schema `canon schema
/// workflow|scale --json` prints and `crates/canon-model/schemas/` commits: one table for the document and one per
/// object it defines, in the schema's order of definitions.
fn format_table(file: &str) -> String {
    let schema = canon_model::schema_export::file_schemas()
        .into_iter()
        .find(|(name, _)| *name == file)
        .map_or_else(
            || panic!("canon-model publishes no {file}"),
            |(_, schema)| serde_json::to_value(schema).expect("a schema serializes"),
        );
    let mut out = String::new();
    let title = schema["title"].as_str().unwrap_or(file);
    let _ = writeln!(out, "Generated from `{file}` ({title}).\n");
    object_table(&mut out, "The document", &schema);
    if let Some(defs) = schema["$defs"].as_object() {
        for (name, def) in defs {
            if def["properties"].is_object() {
                object_table(&mut out, &format!("`{name}`"), def);
            } else {
                let _ = writeln!(out, "`{name}`: {} — {}\n", type_of(def), one_line(def));
            }
        }
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

fn object_table(out: &mut String, heading: &str, object: &Value) {
    let required: Vec<&str> = object["required"]
        .as_array()
        .map_or_default(|r| r.iter().filter_map(Value::as_str).collect());
    let _ = writeln!(out, "{heading}:\n");
    let _ = writeln!(out, "| Field | Type | Required | Meaning |");
    let _ = writeln!(out, "|---|---|---|---|");
    for (field, value) in object["properties"].as_object().into_iter().flatten() {
        let _ = writeln!(
            out,
            "| `{field}` | {} | {} | {} |",
            type_of(value),
            if required.contains(&field.as_str()) {
                "yes"
            } else {
                "no"
            },
            one_line(value).replace('|', "\\|")
        );
    }
    out.push('\n');
}

/// The type of a schema in words: `string`, `list of StepEntry`, `RoleNames`, `string or null`.
fn type_of(schema: &Value) -> String {
    if let Some(target) = schema["$ref"].as_str() {
        return format!("`{}`", target.rsplit('/').next().unwrap_or(target));
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(arms) = schema[key].as_array() {
            return arms.iter().map(type_of).collect::<Vec<_>>().join(" or ");
        }
    }
    if let Some(values) = schema["enum"].as_array() {
        return values
            .iter()
            .map(|v| {
                format!(
                    "`{}`",
                    v.as_str().map_or_else(|| v.to_string(), str::to_string)
                )
            })
            .collect::<Vec<_>>()
            .join(" or ");
    }
    if let Some(constant) = schema["const"].as_str() {
        return format!("`{constant}`");
    }
    let kinds: Vec<String> = match &schema["type"] {
        Value::String(kind) => vec![kind.clone()],
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    kinds
        .iter()
        .map(|kind| match kind.as_str() {
            "array" => format!("list of {}", type_of(&schema["items"])),
            "object" if schema["additionalProperties"].is_object() => {
                format!("map of {}", type_of(&schema["additionalProperties"]))
            }
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" or ")
}

/// A schema's description on one line.
fn one_line(schema: &Value) -> String {
    schema["description"]
        .as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The block name a line opens, if it is a `begin` marker.
fn begin_name(line: &str, mdx: bool) -> Option<&str> {
    let (open, close) = if mdx {
        ("{/* canon:generated ", " begin */}")
    } else {
        ("<!-- canon:generated ", " begin -->")
    };
    line.trim().strip_prefix(open)?.strip_suffix(close)
}

/// `text` with every generated block re-rendered; `Err` names a marker problem.
pub fn splice(text: &str, mdx: bool, ko: bool, spec: &Value) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut lines = text.split_inclusive('\n');
    while let Some(line) = lines.next() {
        out.push_str(line);
        let Some(name) = begin_name(line, mdx) else {
            continue;
        };
        let end = marker(name, "end", mdx);
        let body =
            render(spec, name, ko).ok_or_else(|| format!("unknown generated block `{name}`"))?;
        let mut closed = false;
        for old in lines.by_ref() {
            if old.trim() == end {
                out.push_str(&body);
                out.push_str(old);
                closed = true;
                break;
            }
        }
        if !closed {
            return Err(format!("block `{name}` has no `{end}` line"));
        }
    }
    Ok(out)
}

/// The cells of a table row, split at the `|` that are not escaped (`\|`); the first and last are the empty pieces outside the row's bars.
fn row_cells(row: &str) -> Vec<&str> {
    let (mut cells, mut start, mut escaped) = (Vec::new(), 0, false);
    for (at, c) in row.char_indices() {
        match c {
            '\\' => escaped = !escaped,
            '|' if !escaped => {
                cells.push(&row[start..at]);
                start = at + 1;
            }
            _ => escaped = false,
        }
    }
    cells.push(&row[start..]);
    cells
}

/// What block `name` says that a reader copying a command depends on, without the sentences the spec's `summary` lines supply (0.43 I14).
///
/// - `commands-<role>`: the `usage:` lines, the example invocations and the fences between them; not the `# …` comment lines and not the
///   introduction before the first fence.
/// - `cli-<group>`: every table row, each `Effect` cell cut to its effect word (`read`, `write`, ...); not the introduction before the table.
/// - `removed`, `removed-031`: the old and the new spelling of each row, in order; not the `What changed` column.
///
/// Any other block is kept whole.
fn machine_block(name: &str, body: &str) -> String {
    let mut out = String::new();
    if name.starts_with("commands-") {
        let mut fenced = false;
        for line in body.lines() {
            fenced |= line.starts_with("```");
            if fenced && !line.starts_with('#') {
                out.push_str(line);
                out.push('\n');
            }
        }
    } else if name.starts_with("cli-") {
        for row in body.lines().filter(|line| line.starts_with('|')) {
            let mut cells = row_cells(row);
            if let Some(effect) = cells.get_mut(4) {
                *effect = effect.split_once(':').map_or(*effect, |(word, _)| word);
            }
            out.push_str(&cells.join("|"));
            out.push('\n');
        }
    } else if name.starts_with("removed") {
        for row in body.lines().filter(|line| line.starts_with('|')) {
            out.push_str(
                &row_cells(row)
                    .into_iter()
                    .take(3)
                    .collect::<Vec<_>>()
                    .join("|"),
            );
            out.push('\n');
        }
    } else {
        out.push_str(body);
    }
    out
}

/// `text` with the body of every generated block cut down to its machine content ([`machine_block`]); the hand-written text stays whole.
pub fn machine(text: &str, mdx: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = text.split_inclusive('\n');
    while let Some(line) = lines.next() {
        out.push_str(line);
        let Some(name) = begin_name(line, mdx) else {
            continue;
        };
        let end = marker(name, "end", mdx);
        let mut body = String::new();
        for inner in lines.by_ref() {
            if inner.trim() == end {
                out.push_str(&machine_block(name, &body));
                out.push_str(inner);
                break;
            }
            body.push_str(inner);
        }
    }
    out
}

/// The generated blocks a file must carry, by repo-relative path.
pub fn required_blocks(spec: &Value, rel: &str) -> Vec<String> {
    if let Some(role) = rel
        .strip_prefix("canon/skills/reference/role-")
        .and_then(|r| r.strip_suffix(".md"))
    {
        return vec![format!("commands-{role}")];
    }
    if rel.ends_with("docs/cli.mdx") {
        return groups(spec)
            .iter()
            .map(|g| format!("cli-{g}"))
            .chain([
                "removed-049".to_string(),
                "removed-051".to_string(),
                "removed-054".to_string(),
                "removed-063".to_string(),
            ])
            .collect();
    }
    if rel == "CHANGELOG.md" {
        return vec![
            "removed".into(),
            "removed-031".into(),
            "removed-049".into(),
            "removed-051".into(),
            "removed-054".into(),
            "removed-063".into(),
        ];
    }
    if rel == "canon/skills/reference/canon-workflows.md" {
        return vec!["format-workflow".into(), "format-scale".into()];
    }
    Vec::new()
}

/// The file's contents with its blocks rendered; `Err` when a required block is missing.
pub fn regenerate(spec: &Value, path: &Path) -> Result<String, String> {
    let rel = rel_of(path);
    let text = fs::read_to_string(path).map_err(|e| format!("{rel}: {e}"))?;
    let mdx = path.extension().is_some_and(|e| e == "mdx");
    for block in required_blocks(spec, &rel) {
        if !text
            .lines()
            .any(|l| begin_name(l, mdx) == Some(block.as_str()))
        {
            return Err(format!(
                "{rel}: missing the `{}` line",
                marker(&block, "begin", mdx)
            ));
        }
    }
    splice(&text, mdx, rel.contains("/ko/"), spec).map_err(|e| format!("{rel}: {e}"))
}

/// The path relative to the repository root, with `/` separators.
pub fn rel_of(path: &Path) -> String {
    let root = fs::canonicalize(repo_root()).expect("repo root");
    let full = fs::canonicalize(path).expect("doc file");
    full.strip_prefix(&root)
        .expect("inside the repo")
        .to_string_lossy()
        .replace('\\', "/")
}
