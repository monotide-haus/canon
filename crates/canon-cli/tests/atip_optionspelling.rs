//! A word that is the schema name of an option (`canon-0-61-2-cli-guards`, scenarios `atip.optionspelling.01-05`):
//! `canon schema` names arguments in camel case, and a caller types one as an option. Against the built binary and the
//! documents it declares.
//!
//! Tests are named by scenario id (`atip_optionspelling_01_…` proves `atip.optionspelling.01`).

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;

use serde_json::{json, Value};
use tempfile::TempDir;

/// A `workflows done` call that lacks nothing the parser reads before the words a test appends.
const DONE: [&str; 7] = [
    "workflows",
    "done",
    "add-login",
    "--workflow",
    "delivery@1.0.0",
    "--step",
    "build",
];

/// `canon <args> --json` in `dir`: the exit status and the answer.
fn canon(dir: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .output()
        .expect("spawn canon binary");
    let answer = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "canon {args:?}: stdout is not JSON ({e}): {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), answer)
}

/// `canon <call> <tail>`.
fn appended(dir: &Path, call: &[&str], tail: &[&str]) -> (Option<i32>, Value) {
    canon(dir, &[call, tail].concat())
}

/// Whether the call was refused as taking no option of that name.
fn unknown(exit: Option<i32>, answer: &Value) -> bool {
    exit == Some(2)
        && answer["error"]["code"] == "INPUT_INVALID"
        && answer["error"]["reason"] == "UNKNOWN_ARGUMENT"
}

fn hint(answer: &Value) -> &str {
    answer["error"]["hint"]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no hint text: {answer}"))
}

/// Whether the refusal names `option` as the one to type: first in the hint and first of the suggestions.
fn led_by(answer: &Value, option: &str) -> bool {
    answer["error"]["suggestions"][0] == option && hint(answer).starts_with(&format!("{option} "))
}

/// The entry named `name` among the arguments `canon schema <words>` answers with.
fn entry(dir: &Path, words: &[&str], name: &str) -> Value {
    let (exit, answer) = appended(dir, &["schema"], words);
    assert_eq!(exit, Some(0), "{answer}");
    answer["data"]["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .find(|argument| argument["name"] == name)
        .unwrap_or_else(|| panic!("no entry `{name}` in {answer}"))
        .clone()
}

/// atip.optionspelling.01 (F2, failure path): `workflows done` given `--workflowRole`, with or without a value, is
/// refused as before, and the hint and the suggestions lead with `--workflow-role`.
#[test]
fn atip_optionspelling_01_the_schema_name_typed_as_an_option_is_answered_with_its_spelling() {
    let dir = TempDir::new().unwrap();
    for tail in [
        &["--workflowRole", "reviewer"][..],
        &["--workflowRole=reviewer"],
        &["--workflowRole"],
    ] {
        let (exit, answer) = appended(dir.path(), &DONE, tail);
        assert!(unknown(exit, &answer), "{tail:?}: {answer}");
        assert_eq!(answer["error"]["field"], "/workflowRole", "{answer}");
        assert!(led_by(&answer, "--workflow-role"), "{tail:?}: {answer}");
        assert!(hint(&answer).contains("`--input` key"), "{answer}");
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "a refused call wrote"
    );
}

/// atip.optionspelling.02 (F2, failure path): on every command, each option whose schema name is not its spelling,
/// typed by that name, is answered with the option first.
#[test]
fn atip_optionspelling_02_every_command_answers_each_schema_name_with_its_option() {
    let cases: Vec<(String, String, String)> = harness::leaves()
        .into_iter()
        .flat_map(|leaf| {
            let path = harness::path_of(leaf);
            harness::options(leaf)
                .into_iter()
                .filter_map(move |argument| {
                    let name = argument["name"].as_str()?.to_string();
                    let flag = atip::id::flag_name(&name);
                    (flag != name).then(|| (path.clone(), name, format!("--{flag}")))
                })
        })
        .collect();
    assert!(
        cases
            .iter()
            .any(|(path, name, _)| path == "workflows done" && name == "workflowRole"),
        "the sweep sees the renamed options: {cases:?}"
    );
    let dir = TempDir::new().unwrap();
    let dir = dir.path();
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = cases
            .chunks(cases.len().div_ceil(8))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|(path, name, option)| {
                            let typed = format!("--{name}");
                            let mut args: Vec<&str> = path.split(' ').collect();
                            args.push(&typed);
                            let (exit, answer) = canon(dir, &args);
                            (!(unknown(exit, &answer) && led_by(&answer, option)))
                                .then(|| format!("canon {path} {typed}: {answer}"))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a sweep thread"))
            .collect()
    });
    assert_eq!(wrong, Vec::<String>::new());
}

/// atip.optionspelling.03 (F2): `canon schema` states how every option with an entry of its own is typed, shared ones in
/// their shared entry; the parser accepts each spelling, and no operand states one.
#[test]
fn atip_optionspelling_03_every_option_entry_states_an_accepted_spelling_and_no_operand_does() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        entry(dir.path(), &["workflows.done"], "workflowRole")["x-canon"]["option"],
        "--workflow-role"
    );
    assert_eq!(
        entry(dir.path(), &[], "noPromote")["x-canon"]["option"],
        "--no-promote"
    );

    let shared = canon_cli::spec::tree(harness::spec()).expect("tree")["arguments"]
        .as_array()
        .expect("the tree's shared arguments");
    let command = canon_cli::cli::command();
    let mut wrong = Vec::new();
    for leaf in harness::leaves() {
        let path = harness::path_of(leaf);
        for listed in leaf["arguments"].as_array().expect("arguments") {
            let argument = match listed.as_str() {
                Some(name) => match shared.iter().find(|s| s["name"] == name) {
                    Some(shared_entry) => shared_entry,
                    // A reserved argument listed by name only has no entry.
                    None => continue,
                },
                None => listed,
            };
            let option = argument["x-canon"]["option"].as_str();
            if !argument["cli"]["position"].is_null() {
                if option.is_some() {
                    wrong.push(format!("{path}: the operand {argument} states an option"));
                }
                continue;
            }
            let Some(option) = option else {
                wrong.push(format!("{path}: {argument} states no spelling"));
                continue;
            };
            // Parsing alone runs nothing; a switch given a value is refused for the value, not as unknown.
            let typed = format!("{option}=x");
            let words = std::iter::once("canon")
                .chain(path.split(' '))
                .chain([typed.as_str()]);
            if command
                .clone()
                .try_get_matches_from(words)
                .is_err_and(|e| e.kind() == clap::error::ErrorKind::UnknownArgument)
            {
                wrong.push(format!("{path}: `{option}` is not accepted"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// atip.optionspelling.04 (F2): `skills list` still lists its paging arguments by name only and takes each as named,
/// while a command that describes `limit` states its spelling.
#[test]
fn atip_optionspelling_04_paging_arguments_listed_by_name_are_typed_as_named() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        entry(dir.path(), &["query"], "limit")["x-canon"]["option"],
        "--limit"
    );

    let (exit, schema) = canon(dir.path(), &["schema", "skills.list"]);
    assert_eq!(exit, Some(0), "{schema}");
    let listed = schema["data"]["arguments"].as_array().expect("arguments");
    for name in ["limit", "cursor", "all"] {
        assert!(listed.contains(&json!(name)), "{name}: {schema}");
    }

    let (exit, page) = canon(dir.path(), &["skills", "list", "--limit", "1"]);
    assert_eq!(exit, Some(0), "{page}");
    let cursor = page["meta"]["page"]["nextCursor"]
        .as_str()
        .unwrap_or_else(|| panic!("no next page: {page}"));
    for args in [
        &["skills", "list", "--limit", "1", "--cursor", cursor][..],
        &["skills", "list", "--all"],
    ] {
        let (exit, answer) = canon(dir.path(), args);
        assert_eq!(exit, Some(0), "{args:?}: {answer}");
    }
}

/// atip.optionspelling.05 (F2, failure path): only an argument of the command is answered. The schema name of another
/// command's option, a misspelling and a word that names nothing are refused as before.
#[test]
fn atip_optionspelling_05_a_word_that_names_no_argument_of_the_command_is_refused_as_before() {
    let dir = TempDir::new().unwrap();
    let (_, led) = appended(dir.path(), &DONE, &["--workflowRole", "reviewer"]);
    assert!(led_by(&led, "--workflow-role"), "{led}");

    let skip = [
        "workflows",
        "skip",
        "add-login",
        "--workflow",
        "delivery@1.0.0",
        "--step",
        "build",
    ];
    for (call, word) in [
        (&skip, "--workflowRole"),
        (&DONE, "--workflowrole"),
        (&DONE, "--workFlowRole"),
        (&DONE, "--nonsenseWord"),
    ] {
        let (exit, answer) = appended(dir.path(), call, &[word, "reviewer"]);
        assert!(unknown(exit, &answer), "{word}: {answer}");
        assert!(!hint(&answer).starts_with("--"), "{word}: {answer}");
    }
}
