//! T3 (0.28 D1): the options of every leaf obey one grammar.
//!
//! - every option says what it is (help) and, when it takes a value, names it
//!   from the placeholder list; a closed set lists its `possibleValues`; a
//!   default is a real one and matches the per-leaf table;
//! - one option name keeps one value name, arity and value set on every leaf
//!   (a leaf may declare a subset of a shared set: [`DECLARED_SUBSETS`]);
//! - no valued option is named like a verb, no leaf like `update|get|delete`;
//! - short aliases are `-h -V -o -q` only; `--json`, `--repo`, `--as` mean the
//!   same thing everywhere;
//! - (every conflict and requirement the rule tables declare is driven through the binary by `tests/arg_rules.rs`.)

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
mod rule_support;

use std::collections::{BTreeMap, BTreeSet};

use harness::*;
use serde_json::Value;

/// D1's placeholders and the names the per-leaf table adds (`docs/design/cli-commands-0.28.md`, "Value names");
/// the table's rows also use `STATUS`, `HASH`, `ID`, `LIMIT`, the typed forms `JSON|FILE|-` and `FORMAT:PATH`, and the concept ids (`*_ID`).
const PLACEHOLDERS: &[&str] = &[
    "DIR",
    "FILE",
    "PATH",
    "SHA",
    "N",
    "TIMESTAMP",
    "NAME",
    "TEXT",
    "URL",
    "KIND",
    "FIELDS", // D1
    "REV",
    "REF",
    "DIGEST",
    "PLAN_DIGEST",
    "LIST",
    "TAG",
    "LEVEL",
    "TIER",
    "STATE",
    "SHELL",
    "KEY",
    "CURSOR",
    "CLASS",
    "CODE",
    "SEVERITY",
    "DISPOSITION",
    "RUN_OUTCOME",
    "REVIEW_OUTCOME",
    "RESULT",
    "VERDICT",
    "ROLE",
    "CHANGE_KIND",
    "FLOW_ID",
    "PATH_OR_EFFECT",
    "NAME@VERSION", // the table
    "STATUS",
    "HASH",
    "ID",
    "LIMIT",
    "MEANING",
    "SHA256",
    "PULL_REQUEST",
    "JSON|FILE|-",
    "FORMAT:PATH", // used by table rows
    "COLLECTION",
    "TASK", // ATIP's schema command
    "POINTER",
];

/// A leaf that takes an option's value from a subset of the shared set: (option, leaf).
/// `finding close --disposition` takes the three that close a finding, not `open` (0.37 `canon-0-37-option-values`: a finding is not reopened).
/// `purge` and `gate promote` accept subsets of the record kinds `query` and `export` read.
const DECLARED_SUBSETS: &[(&str, &str)] = &[
    ("kind", "purge"),
    ("kind", "gate promote"),
    ("disposition", "findings close"),
];

/// Options that name an act, not a mode; a mode is a flag, never a valued option.
const VERBS: &[&str] = &[
    "add", "new", "list", "show", "check", "verify", "validate", "approve", "accept", "move",
    "update", "get", "delete", "remove", "create", "set",
];

/// Leaves with no `--repo`: they need no repo (`docs/design/cli-commands-0.28.md`, Shared; 0.51: `remote login` and `remote
/// logout` keep the user's credential for a server, in no repository).
const NO_REPO: &[&str] = &[
    "schema",
    "selftest",
    "completion",
    "regime-show",
    "skills get",
    "skills list",
    "login",
    "logout",
];

/// Short aliases the grammar allows; `-h` and `-V` are clap's own, `-o` is `--output`.
const SHORTS: &[(char, Option<&str>)] =
    &[('h', None), ('V', None), ('o', Some("output")), ('q', None)];

/// An option that is repeatable on one leaf and single on another, by the per-leaf table's own rows:
/// `finding add --scenario <SCENARIO_ID>...` names every scenario a finding is about, `evidence add` takes one;
/// `search --kind <KIND>...` keeps hits of several kinds, `query` reads one. `--ref` (0.42): `change defer|drop|reopen` take one `--ref` per
/// piece of evidence for the decision, `evidence add` and `evidence audit` one reference.
/// `--change` and `--review` (0.62): `findings settle` narrows its list to several missing sources, every other leaf names one.
const REPEATABLE_DIFFERS: &[&str] = &["scenario", "kind", "ref", "digest", "change", "review"];

/// An option name a leaf uses for its own meaning, with a value set the other leaves of the name do not share (0.46): `review brief --verdict` is
/// the plan review's `approve|revise`, where `evidence add --verdict` is the evidence's `faithful|not-applicable|divergent`. The leaf keeps the
/// value name (`VERDICT`) and is left out of the shared value set. `--digest` (`brief approve` repeats it, once per change; `review brief`
/// takes the one) is in [`REPEATABLE_DIFFERS`]. The words for an item (0.66: `canon-0-66-milestones`) are named by that brief: `--note`,
/// `--changed` and `--looked` of `items mark` are what the line says and take no value, and `--by` of `items replace` is an item.
const OWN_MEANING: &[(&str, &str)] = &[
    ("verdict", "reviews brief"),
    ("by", "items replace"),
    ("changed", "items mark"),
    ("looked", "items mark"),
    ("note", "items mark"),
];

fn all_options() -> Vec<(String, &'static Value)> {
    let mut out = Vec::new();
    for doc in rule_support::docs() {
        for option in doc["options"].as_array().into_iter().flatten() {
            out.push((
                doc["command"].as_str().expect("a command").to_string(),
                option,
            ));
        }
    }
    out
}

/// The value name an option shows: the one its document gives, else the default one (the upper-cased name, `_` for `-`).
fn value_name(option: &Value) -> Option<String> {
    option["valueName"]
        .as_str()
        .map(str::to_string)
        .or_else(|| (!is_flag(option)).then(|| name(option).to_uppercase().replace('-', "_")))
}

fn name(option: &Value) -> &str {
    option["name"].as_str().expect("an option has a name")
}

#[test]
fn every_option_says_what_it_is() {
    let mut problems = Vec::new();
    for (leaf, option) in all_options() {
        if option["reserved"] != true && option["help"].as_str().is_none_or(|h| h.trim().is_empty())
        {
            problems.push(format!("`{leaf}` --{}: no help", name(option)));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_value_is_named_from_the_placeholder_list_and_a_flag_names_none() {
    let mut problems = Vec::new();
    for (leaf, option) in all_options() {
        match (is_flag(option), value_name(option).as_deref()) {
            (false, Some(value)) => {
                if !PLACEHOLDERS.contains(&value) && !value.ends_with("_ID") {
                    problems.push(format!(
                        "`{leaf}` --{}: value name {value} is not in the placeholder list",
                        name(option)
                    ));
                }
            }
            (false, None) => problems.push(format!(
                "`{leaf}` --{}: a valued option without a value name",
                name(option)
            )),
            (true, Some(value)) => problems.push(format!(
                "`{leaf}` --{}: a flag names the value {value}",
                name(option)
            )),
            _ => {}
        }
    }
    for doc in rule_support::docs() {
        for operand in doc["operands"].as_array().unwrap() {
            let Some(kind) = operand["valueName"].as_str() else {
                continue;
            };
            // D1 r1 names `feature new <SURFACE>`.
            if !PLACEHOLDERS.contains(&kind) && !kind.ends_with("_ID") && kind != "SURFACE" {
                problems.push(format!(
                    "`{}` operand {}: kind {kind} is not in the placeholder list",
                    doc["command"], operand["name"]
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Every `{a,b}` the per-leaf table writes after an option, in a table row (the shared-options
/// table and the leaf rows; the prose paragraphs under them describe). `--as` is a closed set; attribution `--role` is an open
/// slug (owner decision 2026-10-23), so it has no possible values and is never listed here.
fn closed_options() -> BTreeSet<String> {
    let text =
        std::fs::read_to_string(repo_root().join("docs/design/cli-commands-0-28.gen.md")).unwrap();
    let mut out = BTreeSet::new();
    for line in text
        .lines()
        .take_while(|l| !l.starts_with("## 0.27"))
        .filter(|l| l.starts_with('|'))
    {
        for (i, span) in line.split('`').enumerate() {
            if i % 2 == 1 {
                if let Some(option) = span
                    .trim()
                    .split_once(", ")
                    .map_or(span.trim(), |(_, rest)| rest)
                    .strip_prefix("--")
                {
                    if option.contains('{') {
                        out.insert(
                            option
                                .split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
                                .next()
                                .unwrap()
                                .to_string(),
                        );
                    }
                }
            }
        }
    }
    out
}

#[test]
fn a_closed_set_lists_its_possible_values_and_a_default_is_a_real_one() {
    let closed = closed_options();
    assert!(
        !closed.is_empty(),
        "the table names closed sets: {closed:?}"
    );
    let mut problems = Vec::new();
    for (leaf, option) in all_options() {
        let n = name(option);
        let values = strings(&option["possibleValues"]);
        if closed.contains(n) && values.is_empty() {
            problems.push(format!(
                "`{leaf}` --{n}: the table writes a closed set, the spec lists no possibleValues"
            ));
        }
        let default = default_strings(option);
        if default.iter().any(std::string::String::is_empty) {
            problems.push(format!(
                "`{leaf}` --{n}: the default is the empty string, which is no default"
            ));
        }
        if !values.is_empty() && !default.is_empty() && !default.iter().all(|d| values.contains(d))
        {
            problems.push(format!(
                "`{leaf}` --{n}: default {default:?} is outside {values:?}"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn one_name_has_one_value_name_arity_and_value_set_on_every_leaf() {
    let mut by_name: BTreeMap<String, Vec<(String, &Value)>> = BTreeMap::new();
    for (leaf, option) in all_options() {
        // A reserved argument is the library's, with its own text and value type (ATIP-0019 4.1).
        if option["reserved"] == true
            || OWN_MEANING
                .iter()
                .any(|(o, l)| *o == name(option) && *l == leaf)
        {
            continue;
        }
        by_name
            .entry(name(option).to_string())
            .or_default()
            .push((leaf, option));
    }
    let mut problems = Vec::new();
    for (n, uses) in &by_name {
        let shape = |option: &Value| {
            (
                option["valueType"].clone(),
                serde_json::json!(value_name(option)),
                if REPEATABLE_DIFFERS.contains(&n.as_str()) {
                    Value::Null
                } else {
                    option["repeatable"].clone()
                },
            )
        };
        let first = shape(uses[0].1);
        for (leaf, option) in uses {
            if shape(option) != first {
                problems.push(format!(
                    "--{n}: `{}` is {first:?} but `{leaf}` is {:?}",
                    uses[0].0,
                    shape(option)
                ));
            }
        }
        // Value sets: equal, except a declared subset of the shared (largest) set.
        let largest: BTreeSet<String> = uses
            .iter()
            .map(|(_, o)| {
                strings(&o["possibleValues"])
                    .into_iter()
                    .collect::<BTreeSet<_>>()
            })
            .max_by_key(BTreeSet::len)
            .unwrap();
        for (leaf, option) in uses {
            let set: BTreeSet<String> = strings(&option["possibleValues"]).into_iter().collect();
            let declared = DECLARED_SUBSETS.iter().any(|(o, l)| o == n && l == leaf);
            if declared {
                if !(set.is_subset(&largest) && set.len() < largest.len()) {
                    problems.push(format!("--{n} on `{leaf}` is a declared subset but is not a strict subset of {largest:?}: {set:?}"));
                }
            } else if set != largest {
                problems.push(format!("--{n}: `{leaf}` has the value set {set:?}, the shared set is {largest:?} (declare a subset in DECLARED_SUBSETS only with a reason in the plan)"));
            }
        }
    }
    for (option, leaf) in DECLARED_SUBSETS {
        assert!(
            by_name
                .get(*option)
                .is_some_and(|uses| uses.iter().any(|(l, _)| l == leaf)),
            "DECLARED_SUBSETS names --{option} on `{leaf}`, which does not exist"
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn no_valued_option_is_a_verb_and_no_leaf_is_update_or_delete() {
    let mut problems = Vec::new();
    for (leaf, option) in all_options() {
        if !is_flag(option) && VERBS.contains(&name(option)) {
            problems.push(format!(
                "`{leaf}` --{}: a valued option named like a verb (a mode is a flag)",
                name(option)
            ));
        }
    }
    for doc in rule_support::docs() {
        let path = doc["command"].as_str().expect("a command").to_string();
        let last = path.rsplit(' ').next().unwrap();
        if ["update", "delete"].contains(&last) {
            problems.push(format!("`{path}`: D1 does not use `{last}`"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn short_aliases_are_h_v_o_and_q_only() {
    fn walk(cmd: &clap::Command, path: &str, problems: &mut Vec<String>, shorts: &mut usize) {
        for arg in cmd.get_arguments() {
            let Some(short) = arg.get_short() else {
                continue;
            };
            *shorts += 1;
            match SHORTS.iter().find(|(c, _)| *c == short) {
                None => problems.push(format!(
                    "`{path}` -{short} (--{}): not an allowed short alias",
                    arg.get_long().unwrap_or_default()
                )),
                Some((_, Some(long))) if arg.get_long() != Some(*long) => problems.push(format!(
                    "`{path}` -{short} is --{}, the grammar gives it to --{long}",
                    arg.get_long().unwrap_or_default()
                )),
                _ => {}
            }
        }
        for sub in cmd.get_subcommands() {
            walk(sub, &format!("{path} {}", sub.get_name()), problems, shorts);
        }
    }
    let mut root = canon_cli::cli::command();
    root.build();
    let (mut problems, mut shorts) = (Vec::new(), 0);
    walk(&root, "canon", &mut problems, &mut shorts);
    assert!(shorts > 2, "the walk found the short aliases ({shorts})");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn json_repo_and_as_mean_the_same_everywhere() {
    let mut problems = Vec::new();
    for node in rule_support::docs() {
        let path = node["command"].as_str().expect("a command").to_string();
        match (
            rule_support::view::option(node, "repo"),
            NO_REPO.contains(&path.as_str()),
        ) {
            (Some(repo), false) => {
                if repo["valueName"] != "DIR"
                    || repo["repeatable"] == true
                    || repo["required"] == true
                {
                    problems.push(format!(
                        "`{path}`: --repo is not the optional single <DIR>: {repo}"
                    ));
                }
            }
            (None, false) => {
                problems.push(format!("`{path}`: no --repo (only {NO_REPO:?} take none)"));
            }
            (Some(_), true) => problems.push(format!("`{path}`: takes --repo, but needs no repo")),
            (None, true) => {}
        }
        match rule_support::view::option(node, "as") {
            Some(role)
                if harness::strings(&role["possibleValues"])
                    == ["planner", "implementer", "reviewer", "orchestrator"]
                    && role["valueName"] == "ROLE" => {}
            other => problems.push(format!(
                "`{path}`: --as is {other:?}, the one closed set of roles"
            )),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Attribution `--role` is an open slug (owner decision 2026-10-23): policies may require custom
/// roles, so it lists no possible values; the declared role `--as` is the closed set.
#[test]
fn attribution_role_is_open_and_the_declared_role_is_closed() {
    let mut roles = 0;
    for (leaf, option) in all_options() {
        match name(option) {
            "role" => {
                roles += 1;
                assert!(
                    option["possibleValues"]
                        .as_array()
                        .is_none_or(std::vec::Vec::is_empty),
                    "`{leaf}` --role is an open slug: {option}"
                );
            }
            "as" => assert_eq!(
                harness::strings(&option["possibleValues"]),
                ["planner", "implementer", "reviewer", "orchestrator"],
                "`{leaf}` --as"
            ),
            _ => {}
        }
    }
    assert!(roles >= 8, "the attribution leaves take --role ({roles})");
}
