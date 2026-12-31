//! The removed-spellings table (0.27 → 0.28 and the 0.31 id options), run row by row against the built `canon`
//! binary: every old spelling the clap tree no longer parses exits 2 with an
//! `error.hint` that names the replacement; `error.expected` is the current catalog vocabulary.

#[path = "support/hermetic.rs"]
mod hermetic;

use canon_cli::removed_028::{Kind, NONE, ROWS, Row};
use serde_json::Value;

fn tree() -> clap::Command {
    let mut root = canon_cli::cli::command();
    root.build();
    root
}

fn resolve<'a>(root: &'a clap::Command, path: &str) -> Option<&'a clap::Command> {
    path.split(' ')
        .filter(|word| !word.is_empty())
        .try_fold(root, |node, word| node.find_subcommand(word))
}

fn defines_option(node: &clap::Command, old: &str) -> bool {
    match old.strip_prefix("--") {
        Some(long) => node.get_arguments().any(|arg| arg.get_long() == Some(long)),
        None => old.chars().nth(1).is_some_and(|short| {
            node.get_arguments()
                .any(|arg| arg.get_short() == Some(short))
        }),
    }
}

/// The argv that types the removed spelling of `row`, once per place it applies,
/// for those the tree no longer parses.
fn invocations(root: &clap::Command, row: &Row) -> Vec<Vec<String>> {
    let words = |path: &str| {
        path.split(' ')
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    match row.kind {
        Kind::Command => {
            if resolve(root, row.old).is_some() {
                return Vec::new();
            }
            vec![words(row.old)]
        }
        // a file is no spelling of the command line: its refusal is `STORAGE_MIGRATION_REQUIRED` (tests/migrate_progress.rs)
        Kind::File => Vec::new(),
        // a value the clap tree accepts as any text: its refusal is read where the value is (tests/plans_dialect_removed.rs)
        Kind::Value => Vec::new(),
        Kind::Bare => match resolve(root, row.old) {
            Some(group) if group.has_subcommands() => vec![words(row.old)],
            _ => Vec::new(),
        },
        Kind::Option => row
            .scope
            .iter()
            .filter_map(|scope| {
                let node = resolve(root, scope)?;
                if defines_option(node, row.old) {
                    return None;
                }
                let mut argv = words(scope);
                argv.push(row.old.to_string());
                argv.push("value".to_string());
                Some(argv)
            })
            .collect(),
    }
}

#[test]
fn atip_claim20_02_every_removed_spelling_exits_2_with_a_hint_naming_its_replacement() {
    let root = tree();
    let dir = tempfile::tempdir().unwrap();
    let mut exercised = 0;
    for row in ROWS {
        for argv in invocations(&root, row) {
            let out = hermetic::canon()
                .args(&argv)
                .arg("--json")
                .current_dir(dir.path())
                .output()
                .expect("spawn canon");
            let shown = argv.join(" ");
            assert_eq!(
                out.status.code(),
                Some(2),
                "canon {shown}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                out.stderr.is_empty(),
                "canon {shown}: JSON mode writes nothing on stderr"
            );
            let body: Value = serde_json::from_slice(&out.stdout)
                .unwrap_or_else(|e| panic!("canon {shown}: stdout is not JSON ({e})"));
            assert_eq!(body["ok"], Value::Bool(false), "canon {shown}: {body}");
            let hint = body["error"]["hint"]["text"].as_str().unwrap_or_default();
            let expected: Vec<&str> = body["error"]["expected"]
                .as_array()
                .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
            // What nothing replaces has its reason in the hint.
            let successor = if row.new == NONE { row.note } else { row.new };
            // A group that once ran bare is the contract's OPERATION_REQUIRED, with the replacement in its hint.
            if row.kind == Kind::Bare {
                assert_eq!(
                    body["error"]["code"], "OPERATION_REQUIRED",
                    "canon {shown}: {body}"
                );
                assert!(
                    hint.contains(row.new),
                    "canon {shown}: hint lacks {:?}: {hint}",
                    row.new
                );
                exercised += 1;
                continue;
            }
            if row.kind == Kind::Command {
                assert_eq!(
                    body["error"]["code"], "OPERATION_NOT_FOUND",
                    "canon {shown}: {body}"
                );
                let catalog = &canon_cli::spec::projection().catalog;
                assert!(
                    !expected.is_empty()
                        && expected
                            .iter()
                            .all(|id| catalog.operations.contains_key(*id)
                                || catalog.collections.contains_key(*id)),
                    "canon {shown}: {expected:?}"
                );
                if let Some(target) = body["error"]["hint"]["operation"].as_str() {
                    assert!(
                        catalog.operations.contains_key(target),
                        "canon {shown}: {body}"
                    );
                    // 0.50 (#168): the operation the hint names is one of `expected`.
                    assert!(
                        expected.contains(&target),
                        "canon {shown}: {target} is not in expected {expected:?}"
                    );
                } else {
                    assert!(hint.contains(successor), "canon {shown}: {hint}");
                }
                exercised += 1;
                continue;
            }
            assert_eq!(
                body["error"]["code"], "INPUT_INVALID",
                "canon {shown}: {body}"
            );
            let spec = canon_cli::spec::input_spec(&canon_cli::spec::op_id(
                &argv[..argv.len() - 2].join(" "),
            ));
            if let Some(spec) = spec.filter(|_| body["error"]["reason"] == "UNKNOWN_ARGUMENT") {
                assert_eq!(
                    expected,
                    spec.arguments
                        .iter()
                        .map(|argument| argument.name.as_str())
                        .collect::<Vec<_>>(),
                    "canon {shown}: {body}"
                );
            }
            let step = &body["error"]["hint"];
            assert!(
                step["operation"].is_string() || hint.contains(successor),
                "canon {shown}: {body}"
            );
            exercised += 1;
        }
    }
    // Rows another slice has not landed yet (the old spelling still parses) are skipped.
    assert!(exercised > 0, "no removed spelling was exercised");
}

/// A replacement the table names is a spelling the tree has: a command path
/// resolves, an option is defined on the leaf the row's scope names.
#[test]
fn every_replacement_the_table_names_exists() {
    let root = tree();
    for row in ROWS {
        let new = row.new;
        if new == NONE {
            continue;
        }
        if row.kind == Kind::File {
            // a file canon writes is named by the constant that names it, not by a command
            assert_eq!(new, canon_store::storage::PROGRESS_DB, "{row:?}");
            continue;
        }
        if new.starts_with("--") {
            let options: Vec<&str> = new.split(' ').filter(|w| w.starts_with("--")).collect();
            for scope in row.scope {
                let Some(node) = resolve(&root, scope) else {
                    continue;
                };
                for option in &options {
                    // A replacement option is on the same leaf, or (`--input`, `--commit`) shared by write leaves.
                    if !defines_option(node, option) {
                        assert!(
                            [
                                "--input",
                                "--commit",
                                "--plan-digest",
                                "--rev",
                                "--resolution-rev",
                                "--introduced-rev",
                                "--plan-source",
                                "--output"
                            ]
                            .contains(option),
                            "`{scope}` has no {option}: {row:?}"
                        );
                    }
                }
            }
        } else {
            let path: Vec<&str> = new.split(' ').take_while(|w| !w.starts_with('-')).collect();
            let found = resolve(&root, &path.join(" ")).is_some();
            // Rows for leaves another slice lands (`artifacts store`, `ingest records`) resolve after the merge.
            let landing_elsewhere = ["artifacts store", "ingest records"]
                .iter()
                .any(|p| path.join(" ") == *p);
            assert!(
                found || landing_elsewhere,
                "`canon {}` does not exist: {row:?}",
                path.join(" ")
            );
        }
    }
}

/// An old spelling a clap parse refuses but the table does not know stays an
/// ordinary usage error: no invented hint.
#[test]
fn an_unknown_spelling_is_an_ordinary_usage_error() {
    let dir = tempfile::tempdir().unwrap();
    let out = hermetic::canon()
        .args(["gate", "check", "--no-such-option", "--json"])
        .current_dir(dir.path())
        .output()
        .expect("spawn canon");
    assert_eq!(out.status.code(), Some(2));
    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
}

/// The spec's `removed` section is the table, row for row.
#[test]
fn the_spec_carries_the_whole_table() {
    let spec = canon_cli::spec::generate();
    let removed = spec["removed"].as_array().expect("removed section");
    assert_eq!(removed.len(), ROWS.len());
    for (spec_row, row) in removed.iter().zip(ROWS) {
        assert_eq!(spec_row["old"], row.old);
        assert_eq!(spec_row["new"], row.new);
    }
}

/// Old command words and options retain the caller's values in the replacement's named arguments.
#[test]
fn an_operand_hint_names_the_current_operation_with_the_typed_values() {
    let cases = [
        (
            "workflows show delivery@1.0.0 --effective",
            "workflows.get",
            serde_json::json!({"id":"delivery@1.0.0","effective":true}),
        ),
        (
            "export --kind evidence -o out.json",
            "export",
            serde_json::json!({"kind":"evidence","output":"out.json"}),
        ),
        (
            "export --kind evidence -oout.json",
            "export",
            serde_json::json!({"kind":"evidence","output":"out.json"}),
        ),
        (
            "brief show --change-id pause-menu",
            "briefs.get",
            serde_json::json!({"id":"pause-menu"}),
        ),
        (
            "brief check --change-id pause-menu",
            "briefs.check",
            serde_json::json!({"id":"pause-menu"}),
        ),
        (
            "brief check --change=pause-menu",
            "briefs.check",
            serde_json::json!({"id":"pause-menu"}),
        ),
        (
            "brief approve --change-id pause-menu --approver alice --note ok",
            "briefs.approve",
            serde_json::json!({"changes":["pause-menu"],"approver":"alice","note":"ok"}),
        ),
        (
            "brief approve --change pause-menu --approver alice --note ok",
            "briefs.approve",
            serde_json::json!({"changes":["pause-menu"],"approver":"alice","note":"ok"}),
        ),
        (
            "subject adopt --subject-id cart --change-id add-cart",
            "subjects.adopt",
            serde_json::json!({"id":"cart","change":"add-cart"}),
        ),
        (
            "subject unadopt --subject-id cart --change-id add-cart",
            "subjects.unadopt",
            serde_json::json!({"id":"cart","change":"add-cart"}),
        ),
        (
            "dispatch end --run-id 01ARZ3NDEKTSV4RRFFQ69G5FAV --run-outcome succeeded",
            "runs.end",
            serde_json::json!({"id":"01ARZ3NDEKTSV4RRFFQ69G5FAV","runOutcome":"succeeded"}),
        ),
        (
            "prompt show --name p --version 1",
            "prompts.get",
            serde_json::json!({"id":"p@1"}),
        ),
        (
            "prompt show --version 1 --name p",
            "prompts.get",
            serde_json::json!({"id":"p@1"}),
        ),
        (
            "prompt add --name p --version 1 --manifest m.json",
            "prompts.create",
            serde_json::json!({"id":"p@1","manifest":"m.json"}),
        ),
        (
            "divergence add --scenario-id a.b.01 --actor-id x",
            "divergences.add",
            serde_json::json!({"scenario":"a.b.01","actor":"x"}),
        ),
        (
            "divergence defer --scenario-id a.b.01 --actor-id x --reason r --expiry 2030-01-01",
            "divergences.defer",
            serde_json::json!({"scenario":"a.b.01","actor":"x","reason":"r","expiry":"2030-01-01"}),
        ),
        (
            "divergence resolve --scenario-id a.b.01 --actor-id x",
            "divergences.resolve",
            serde_json::json!({"scenario":"a.b.01","actor":"x"}),
        ),
        (
            "divergence accept --scenario-id a.b.01 --reason r --tracking t --actor-id x",
            "divergences.accept",
            serde_json::json!({"scenarios":["a.b.01"],"reason":"r","tracking":"t","actor":"x"}),
        ),
        (
            "finding close --change-id c1 --round 1 --seq 1 --disposition fixed",
            "findings.close",
            serde_json::json!({"id":"c1_1_1","disposition":"fixed"}),
        ),
        (
            "review scenario --scenario-id a.b.01 --actor-id x --upstream-ref u",
            "reviews.scenario",
            serde_json::json!({"scenarios":["a.b.01"],"actor":"x","upstreamRef":"u"}),
        ),
        (
            "review change --change-id c1 --actor-id x --upstream-ref u",
            "reviews.change",
            serde_json::json!({"change":"c1","actor":"x","upstreamRef":"u"}),
        ),
        (
            "review scenario --change-id c1 --actor-id x --upstream-ref u",
            "reviews.change",
            serde_json::json!({"change":"c1","actor":"x","upstreamRef":"u"}),
        ),
        (
            "review change --scenario-id a.b.01 --actor-id x --upstream-ref u",
            "reviews.scenario",
            serde_json::json!({"scenarios":["a.b.01"],"actor":"x","upstreamRef":"u"}),
        ),
        (
            "report --snapshot out",
            "report.snapshot",
            serde_json::json!({"dir":"out"}),
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (typed, operation, arguments) in cases {
        let argv: Vec<&str> = typed.split(' ').collect();
        let out = hermetic::canon()
            .args(&argv)
            .arg("--json")
            .current_dir(dir.path())
            .output()
            .expect("spawn canon");
        assert_eq!(
            out.status.code(),
            Some(2),
            "canon {typed}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let body: Value = serde_json::from_slice(&out.stdout).unwrap();
        let hint = &body["error"]["hint"];
        assert_eq!(hint["operation"], operation, "canon {typed}: {body}");
        assert_eq!(hint["arguments"], arguments, "canon {typed}: {body}");
    }
}

/// The 0.30 id options became bare nouns: every row's leaf has the new option and not the old one, and every row is of release 0.31.0.
#[test]
fn the_bare_noun_rows_have_the_new_option_and_not_the_old_one_in_every_scope() {
    let root = tree();
    let rows: Vec<&Row> = ROWS
        .iter()
        .filter(|row| row.since == canon_cli::removed_028::V31)
        .collect();
    assert!(!rows.is_empty(), "one row per option");
    for row in &rows {
        assert_eq!(row.kind, Kind::Option, "{row:?}");
        assert_eq!(
            row.new,
            format!(
                "--{}",
                row.old
                    .trim_start_matches("--")
                    .strip_suffix("-id")
                    .expect("every old spelling ends in -id")
            ),
            "{row:?}"
        );
        for scope in row.scope {
            let node = resolve(&root, scope)
                .unwrap_or_else(|| panic!("`{scope}` does not exist: {row:?}"));
            assert!(
                defines_option(node, row.new),
                "`{scope}` has no {}",
                row.new
            );
            assert!(
                !defines_option(node, row.old),
                "`{scope}` still has {}",
                row.old
            );
        }
    }
}

/// No option of any command ends in `-id`, and a removed row names an old spelling only on commands that no longer parse it.
#[test]
fn no_option_of_the_tree_ends_in_id() {
    fn walk(node: &clap::Command, path: &str, found: &mut Vec<String>) {
        for arg in node.get_arguments() {
            if let Some(long) = arg.get_long().filter(|long| long.ends_with("-id")) {
                found.push(format!("{path}: --{long}"));
            }
        }
        for sub in node.get_subcommands() {
            walk(sub, &format!("{path} {}", sub.get_name()), found);
        }
    }
    let mut found = Vec::new();
    walk(&tree(), "canon", &mut found);
    assert!(found.is_empty(), "{found:#?}");
}

/// A line with several removed spellings is refused once, and the hint line is the typed line with all of them
/// replaced: it parses against the tree, one 0.28 operand move included.
#[test]
fn the_hint_of_a_line_with_several_removed_spellings_parses() {
    let cases = [
        (
            "evidence add --scenario-id a.b.01 --project-id root --actor-id x --session-id s --class test-run --ref r",
            Some("/scenarioId"),
            "evidence.add",
        ),
        (
            "finding add --change-id c --round 1 --seq 1 --severity note --actor-id x --scenario-id a.b.01 --scenario-id a.b.02 --review-id 01ARZ3NDEKTSV4RRFFQ69G5FAV --summary s --introduced-unknown",
            None,
            "findings.create",
        ),
        (
            "scenario new a.b.01 --title T --subject-id s --change-id=c --flow F1 --actor-id x",
            None,
            "scenarios.create",
        ),
        (
            "review scenario --scenario-id a.b.01 --project-id root --actor-id x --session-id s --upstream-ref u",
            None,
            "reviews.scenario",
        ),
        (
            "subject adopt --subject-id cart --change-id add-cart",
            None,
            "subjects.adopt",
        ),
        (
            "evidence audit a.b.01 --ref r --evaluator-id e --evaluator-version 1 --evaluator-digest 0000000000000000000000000000000000000000000000000000000000000000 --audit-result confirmed --run-id 01ARZ3NDEKTSV4RRFFQ69G5FAV",
            Some("/evaluatorId"),
            "evidence.audit",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (typed, first, operation) in cases {
        let argv: Vec<&str> = typed.split(' ').collect();
        let out = hermetic::canon()
            .args(&argv)
            .arg("--json")
            .current_dir(dir.path())
            .output()
            .expect("spawn canon");
        assert_eq!(
            out.status.code(),
            Some(2),
            "canon {typed}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let body: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(body["error"]["field"].as_str(), first, "{body}");
        let hint = &body["error"]["hint"];
        assert_eq!(hint["operation"], operation, "{body}");
        let arguments = hint["arguments"].as_object().expect("named arguments");
        let input = canon_cli::spec::input_spec(operation).expect("current operation");
        assert!(
            arguments
                .keys()
                .all(|name| input.arguments.iter().any(|arg| &arg.name == name)),
            "{body}"
        );
    }
}

/// #385: no error or warning canon can say names the removed `workflows show`.
#[test]
fn no_printed_error_or_warning_says_workflows_show() {
    for selector in ["--errors", "--warnings"] {
        let out = hermetic::canon()
            .args(["schema", selector, "--json"])
            .output()
            .expect("spawn canon");
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{said}");
        assert_eq!(
            said.contains("workflows get"),
            selector == "--errors",
            "{selector}: {said}"
        );
        assert!(!said.contains("workflows show"), "{selector}: {said}");
    }
}
