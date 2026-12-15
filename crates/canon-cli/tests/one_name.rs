//! One name per concept (0.24 D1-D3, #85) through the built binary.
//!
//! The contract: a concept has one flag spelling across every command, the
//! bare noun (`--change`; no option ends in `-id`, 0.31), a `--kind` value
//! names a record kind without the `_record` suffix, and the spellings 0.24
//! deprecated (0.25 D6) and the id-suffixed ones 0.31 renamed are refused as
//! usage errors whose hint names the spelling that replaced them.
//! The checker is a function over (command path, flags, `--kind` values), so
//! its own test can feed it a synthetic split and prove it would catch one.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

// ── the checker ──────────────────────────────────────────────────────────

/// One command as the checker sees it: its path, its visible flags (long
/// names without `--`) and the values of its `--kind` option, when it has a
/// closed set.
struct Surface {
    path: String,
    flags: Vec<String>,
    kind_values: Vec<String>,
}

/// Every way `commands` breaks the one-name rule: (a) two flags that differ
/// only by an `-id` suffix, (b) a flag that ends in `-id` (an option that takes
/// an id is the bare noun), (c) a `--kind` value that ends in `_record`.
fn one_name_problems(commands: &[Surface]) -> Vec<String> {
    let mut carriers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for command in commands {
        for flag in &command.flags {
            carriers
                .entry(flag.as_str())
                .or_default()
                .push(command.path.as_str());
        }
    }
    let mut problems = Vec::new();
    for (flag, with_id) in &carriers {
        let Some(stem) = flag.strip_suffix("-id") else {
            continue;
        };
        if let Some(without) = carriers.get(stem) {
            problems.push(format!(
                "--{stem} ({}) and --{flag} ({}) name one concept two ways",
                without.join(", "),
                with_id.join(", ")
            ));
        }
    }
    for (flag, paths) in &carriers {
        if let Some(stem) = flag.strip_suffix("-id") {
            problems.push(format!(
                "--{flag} ({}) ends in -id: use --{stem}",
                paths.join(", ")
            ));
        }
    }
    for command in commands {
        for value in command
            .kind_values
            .iter()
            .filter(|v| v.ends_with("_record"))
        {
            problems.push(format!(
                "`{}` --kind value `{value}` ends in _record: use `{}`",
                command.path,
                value.trim_end_matches("_record")
            ));
        }
    }
    problems
}

fn surface(path: &str, flags: &[&str], kind_values: &[&str]) -> Surface {
    Surface {
        path: path.to_string(),
        flags: flags.iter().map(std::string::ToString::to_string).collect(),
        kind_values: kind_values
            .iter()
            .map(std::string::ToString::to_string)
            .collect(),
    }
}

/// context.capability.22: the checker reports a split, an `-id` option and a
/// `_record` value, and stays quiet on a tree without them.
#[test]
fn context_capability_22_the_checker_reports_a_concept_spelled_two_ways() {
    let split = [
        surface("briefs check", &["change", "json"], &[]),
        surface("findings list", &["change-id", "json"], &[]),
    ];
    let problems = one_name_problems(&split);
    assert_eq!(problems.len(), 2, "{problems:?}");

    let suffixed = [surface("retrieve", &["subject-id"], &[])];
    assert_eq!(one_name_problems(&suffixed).len(), 1);

    let record = [surface("query", &["json"], &["evidence", "review_record"])];
    assert_eq!(one_name_problems(&record).len(), 1);

    let clean = [
        surface("briefs check", &["change", "json"], &[]),
        surface("query", &["change", "kind"], &["evidence", "review"]),
        surface("evidence add", &["kind"], &[]),
    ];
    assert!(one_name_problems(&clean).is_empty());

    // Flags that merely share a stem are not a split: `--evaluator` and `--evaluator-version` are one concept's properties.
    let shared = [surface(
        "evidence audit",
        &[
            "evaluator",
            "evaluator-version",
            "evaluator-digest",
            "scenario",
        ],
        &[],
    )];
    assert!(one_name_problems(&shared).is_empty());
}

/// context.capability.58: the checker reports an option that ends in `-id` on its own, and a concept spelled two ways with
/// the commands that carry each spelling.
#[test]
fn context_capability_58_the_checker_reports_an_id_option_and_a_concept_spelled_two_ways() {
    let tree = [
        surface("findings create", &["change", "actor-id"], &[]),
        surface("findings list", &["change-id"], &[]),
        surface("query", &["change-id", "change"], &[]),
    ];
    let problems = one_name_problems(&tree);
    assert_eq!(problems.len(), 3, "{problems:?}");
}

// ── the real tree ────────────────────────────────────────────────────────

fn canon_in(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .env_remove("CANON_ROLE")
        .current_dir(dir)
        .output()
        .expect("spawn canon")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn schema_json(args: &[&str]) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let out = canon_in(dir.path(), args);
    assert!(out.status.success(), "canon {args:?}: {}", stderr(&out));
    serde_json::from_slice::<Value>(&out.stdout).expect("stdout is JSON")["data"].clone()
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

/// Every operation of the catalog, read from what canon declares: its full argument set (its own, the shared and the reserved ones), named as options.
fn command_tree() -> Vec<Surface> {
    let catalog = &canon_cli::spec::projection().catalog;
    catalog
        .operations
        .iter()
        .map(|(id, doc)| {
            let arguments = catalog.full_arguments(doc);
            let flags: Vec<String> = arguments
                .iter()
                .filter(|argument| argument["cli"]["position"].is_null())
                .map(|argument| kebab(argument["name"].as_str().unwrap()))
                .collect();
            let kind_values = arguments
                .iter()
                .filter(|argument| argument["name"] == "kind")
                .flat_map(|argument| {
                    argument["possibleValues"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|value| value.as_str().unwrap().to_string())
                })
                .collect();
            Surface {
                path: canon_cli::spec::path_of(id),
                flags,
                kind_values,
            }
        })
        .collect()
}

/// context.capability.14 and .15: `canon schema --all` shows no concept spelled
/// two ways, no option ending in `-id`, and no `--kind` value ending in `_record`.
#[test]
fn context_capability_14_one_concept_has_one_flag_spelling_across_every_command() {
    let tree = command_tree();
    assert!(!tree.is_empty(), "the walk covers the tree");
    let problems = one_name_problems(&tree);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    for concept in [
        "change", "project", "subject", "actor", "scenario", "session", "run",
    ] {
        assert!(
            tree.iter().any(|c| c.flags.iter().any(|f| f == concept)),
            "--{concept} is a bare noun somewhere in the tree"
        );
    }
}

#[test]
fn context_capability_15_a_kind_value_never_carries_the_record_suffix() {
    let tree = command_tree();
    let purge = &tree.iter().find(|c| c.path == "purge").unwrap().kind_values;
    assert_eq!(
        purge,
        &["run", "trajectory"],
        "purge takes only the kinds it can remove"
    );
    for command in ["query", "export"] {
        let values = &tree.iter().find(|c| c.path == command).unwrap().kind_values;
        assert!(
            values.contains(&"evidence".to_string())
                && values.contains(&"strategy_item".to_string()),
            "{command}: {values:?}"
        );
        assert!(
            values.iter().all(|v| !v.ends_with("_record")),
            "{command}: {values:?}"
        );
    }

    // One name everywhere (0.30): the record's own `kind` and the ledger directory both say `evidence`.
    let dir = repo_with_change();
    let repo = dir.path();
    let out = canon_in(
        repo,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "demo.login.01",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
        ],
    );
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
    let ledger = repo.join(".canon/ledger/kind=evidence");
    let files: Vec<_> = std::fs::read_dir(&ledger)
        .expect("the ledger directory is named evidence")
        .flatten()
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let record: Value =
        serde_json::from_str(&std::fs::read_to_string(files[0].path()).unwrap()).unwrap();
    assert_eq!(record["kind"], "evidence", "{record}");
    assert!(
        !std::fs::read_to_string(repo.join("canon.yaml"))
            .unwrap()
            .contains("evidence_record"),
        "canon.yaml carries no record-suffixed kind"
    );
}

// ── the removed spellings ───────────────────────────────────────────────

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo with one subject `demo` and one change `add-login` (brief skeleton).
fn repo_with_change() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    for args in [
        &["init", "--repo", ".", "--no-policy", "--no-harness"][..],
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    ] {
        let out = canon_in(dir.path(), args);
        assert!(
            out.status.success(),
            "canon {args:?}: {}{}",
            stdout(&out),
            stderr(&out)
        );
    }
    git(
        dir.path(),
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    );
    dir
}

/// The usage error of a refused run: exit 2, code `USAGE`, one JSON document.
fn usage_error(out: &Output) -> Value {
    assert_eq!(out.status.code(), Some(2), "{}{}", stdout(out), stderr(out));
    let body: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
    assert!(
        !body["error"]["hint"]["text"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "{body}"
    );
    body
}

/// context.capability.16: a removed flag is a usage error naming the flag that
/// replaced it; the canonical spelling runs and the envelope has no `deprecated`.
#[test]
fn context_capability_16_a_removed_flag_spelling_is_refused_with_the_flag_that_replaced_it() {
    let dir = repo_with_change();
    let repo = dir.path();

    let old = canon_in(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-search",
            "--subject-id",
            "demo",
            "--title",
            "Add search",
            "--json",
        ],
    );
    let body = usage_error(&old);
    assert_eq!(
        body["error"]["hint"]["arguments"]["subject"], "demo",
        "{body}"
    );
    assert_eq!(body["error"]["field"], "/subjectId", "{body}");
    assert_eq!(
        (
            body["error"]["hint"]["operation"].as_str(),
            &body["error"]["hint"]["arguments"]
        ),
        (
            Some("changes.create"),
            &serde_json::json!({"actor": "test-author", "id": "add-search", "session": "test-author-session", "subject": "demo", "title": "Add search"})
        ),
        "{body}"
    );
    assert!(
        body["error"]["hint"]["text"]
            .as_str()
            .unwrap()
            .contains("`--subject`")
            && !body["error"]["hint"]["text"]
                .as_str()
                .unwrap()
                .contains("Add search"),
        "{body}"
    );
    assert!(
        !repo.join(".canon/changes/add-search").exists(),
        "a refused spelling runs nothing"
    );

    let new = canon_in(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-cart",
            "--subject",
            "demo",
            "--title",
            "Add cart",
            "--json",
        ],
    );
    assert!(new.status.success(), "{}", stderr(&new));
    assert!(
        serde_json::from_slice::<Value>(&new.stdout).unwrap()["meta"]
            .get("deprecated")
            .is_none()
    );

    // The `=` form, and a flag missing its value.
    for args in [
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id=add-login",
            "--json",
        ][..],
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id",
            "add-login",
            "--json",
        ],
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id",
            "--json",
        ],
    ] {
        let body = usage_error(&canon_in(repo, args));
        assert_eq!(
            body["error"]["hint"]["operation"], "scenarios.create",
            "{args:?}: {body}"
        );
        if args.iter().any(|arg| arg.contains("add-login")) {
            assert_eq!(
                body["error"]["hint"]["arguments"]["change"], "add-login",
                "{args:?}: {body}"
            );
        }
        assert_eq!(body["error"]["field"], "/changeId", "{args:?}: {body}");
    }
    let canonical = canon_in(repo, &["briefs", "check", "add-login", "--json"]);
    let report: Value = serde_json::from_slice(&canonical.stdout).expect("one JSON document");
    assert_eq!(report["data"]["change"], "add-login", "{report}");
    assert!(report["meta"].get("deprecated").is_none(), "{report}");

    // Every removed flag, on a command that renamed it.
    for (args, field, operation, argument, value) in [
        (
            &[
                "scenarios",
                "create",
                "--id",
                "demo.login.01",
                "--title",
                "A",
                "--actor-id",
                "alice",
                "--json",
            ][..],
            "/actorId",
            "scenarios.create",
            "actor",
            "alice",
        ),
        (
            &[
                "scenarios",
                "create",
                "--id",
                "demo.login.01",
                "--title",
                "A",
                "--project-id",
                "root",
                "--json",
            ],
            "/projectId",
            "scenarios.create",
            "project",
            "root",
        ),
        (
            &[
                "ingest-records",
                "--run-id",
                "01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "--json",
            ],
            "/runId",
            "ingest-records",
            "run",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV",
        ),
    ] {
        let body = usage_error(&canon_in(repo, args));
        assert_eq!(body["error"]["field"], field, "{args:?}: {body}");
        assert_eq!(
            body["error"]["hint"]["operation"], operation,
            "{args:?}: {body}"
        );
        assert_eq!(
            body["error"]["hint"]["arguments"][argument], value,
            "{args:?}: {body}"
        );
    }

    // Without --json the refusal is still exit 2, on stderr, with the hint.
    let human = canon_in(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id",
            "add-login",
        ],
    );
    assert_eq!(human.status.code(), Some(2));
    assert!(stderr(&human).contains("--change"), "{}", stderr(&human));
}

/// context.capability.17: a removed `--kind` value is a usage error naming the
/// value that replaced it.
#[test]
fn context_capability_17_a_removed_kind_value_is_refused_with_the_value_that_replaced_it() {
    let dir = repo_with_change();
    let repo = dir.path();

    for (args, old, new) in [
        (
            &["query", "--kind", "review_record", "--json"][..],
            "review_record",
            "review",
        ),
        (
            &["export", "--kind", "evidence_record", "--json"],
            "evidence_record",
            "evidence",
        ),
        (
            &["query", "--kind=finding_record", "--json"],
            "finding_record",
            "finding",
        ),
        (
            &[
                "purge",
                "--kind=run_record",
                "--before",
                "2020-01-01T00:00:00Z",
                "--json",
            ],
            "run_record",
            "run",
        ),
    ] {
        let body = usage_error(&canon_in(repo, args));
        assert_eq!(body["error"]["field"], "/kind", "{args:?}: {body}");
        assert_eq!(
            body["error"]["expected"],
            serde_json::json!([format!("--kind {new}")]),
            "{args:?}: {body}"
        );
        let _ = old;
    }

    let canonical = canon_in(repo, &["query", "--kind", "evidence", "--json"]);
    assert!(canonical.status.success(), "{}", stderr(&canonical));
    assert!(
        serde_json::from_slice::<Value>(&canonical.stdout).unwrap()["meta"]
            .get("deprecated")
            .is_none()
    );

    // An unknown value that was never a spelling gets no rename hint.
    let unknown = usage_error(&canon_in(repo, &["query", "--kind", "nonsense", "--json"]));
    assert!(
        !unknown["error"]["expected"].to_string().contains("--kind "),
        "{unknown}"
    );
}

/// context.capability.18: help and schema show only the one name.
#[test]
fn context_capability_18_help_and_schema_show_only_the_one_name() {
    let dir = tempfile::tempdir().unwrap();
    for (args, canonical) in [
        (&["briefs", "approve", "--help"][..], "CHANGE_ID"),
        (
            &[
                "changes",
                "create",
                "--actor",
                "test-author",
                "--session",
                "test-author-session",
                "--help",
            ],
            "--subject <SUBJECT_ID>",
        ),
        (&["query", "--help"], "--kind <KIND>"),
        (&["scenarios", "create", "--help"], "--subject <SUBJECT_ID>"),
    ] {
        let help = stdout(&canon_in(dir.path(), args));
        assert!(
            help.contains(canonical),
            "{args:?} help shows the canonical `{canonical}`:\n{help}"
        );
        for old in [
            "--change-id",
            "--subject-id",
            "--project-id",
            "--actor-id",
            "--session-id",
            "--run-id",
            "--plugin-id",
        ] {
            assert!(
                !help.contains(old),
                "{args:?} help shows the removed `{old}`:\n{help}"
            );
        }
        assert!(
            !help.contains("_record"),
            "{args:?} help shows a _record kind:\n{help}"
        );
        if args[0] == "query" {
            assert!(
                help.contains("evidence") && help.contains("review"),
                "query help lists the kinds without the suffix:\n{help}"
            );
        }
    }

    for command in [
        &["briefs", "approve"][..],
        &["scenarios", "create"],
        &["runs", "end"],
        &["query"],
        &["export"],
        &["purge"],
    ] {
        let catalog = &canon_cli::spec::projection().catalog;
        let schema = catalog
            .operation(&command.join("."))
            .unwrap_or_else(|| panic!("no operation {command:?}"));
        for option in &catalog.full_arguments(schema) {
            assert!(
                option.get("deprecatedAliases").is_none()
                    && option.get("deprecatedValues").is_none(),
                "{command:?}: {option}"
            );
            assert!(
                option.get("aliases").is_none(),
                "{command:?}: no alias keeps an old spelling: {option}"
            );
            assert!(
                !option["name"].as_str().unwrap().ends_with("-id"),
                "{command:?}: {option}"
            );
        }
        // What `canon schema` answers names no old spelling either: a name or an option object.
        let mut args = vec!["schema"];
        let id = command.join(".");
        args.push(&id);
        args.push("--json");
        let answered = schema_json(&args);
        for option in answered["arguments"].as_array().unwrap() {
            let name = option
                .as_str()
                .unwrap_or_else(|| option["name"].as_str().unwrap());
            assert!(
                !name.ends_with("-id") && option.get("aliases").is_none(),
                "{command:?}: {option}"
            );
        }
    }
    let catalog = &canon_cli::spec::projection().catalog;
    let kind = catalog
        .full_arguments(catalog.operation("query").unwrap())
        .into_iter()
        .find(|o| o["name"] == "kind")
        .unwrap();
    let possible: Vec<&str> = kind["possibleValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        possible.contains(&"evidence") && possible.iter().all(|v| !v.ends_with("_record")),
        "{possible:?}"
    );
    let answered_kind = schema_json(&["schema", "query", "--json"])["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "kind")
        .unwrap()
        .clone();
    assert_eq!(answered_kind["possibleValues"], kind["possibleValues"]);
}

/// context.capability.19: only a token clap reads as a flag is a removed spelling.
#[test]
fn context_capability_19_a_token_after_the_separator_or_an_option_value_is_never_a_removed_spelling(
) {
    let dir = repo_with_change();
    let repo = dir.path();

    // A value that is spelled like a removed flag.
    let value = canon_in(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-search",
            "--subject",
            "demo",
            "--title=--subject-id",
            "--json",
        ],
    );
    assert!(value.status.success(), "{}", stderr(&value));
    let brief = std::fs::read_to_string(repo.join(".canon/changes/add-search/brief.md")).unwrap();
    assert!(
        brief.contains("--subject-id"),
        "the value reached the brief untouched: {brief}"
    );

    // Lines clap refuses for another reason (`--bogus`), so the removed-spelling
    // scan runs: a removed spelling after `--` or as an option's value is not
    // reported.
    for args in [
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--bogus",
            "--json",
            "--",
            "--change-id",
        ][..],
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--bogus",
            "--lane",
            "--change-id",
            "--json",
        ],
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--bogus",
            "--lane=--change-id",
            "--json",
        ],
    ] {
        let refused = usage_error(&canon_in(repo, args));
        assert_ne!(
            refused["error"]["field"], "/changeId",
            "{args:?}: {refused}"
        );
    }
    // The same line with the spelling as a real flag is reported.
    let flagged = usage_error(&canon_in(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--bogus",
            "--change-id",
            "x",
            "--json",
        ],
    ));
    assert_eq!(
        flagged["error"]["hint"]["arguments"]["change"], "x",
        "{flagged}"
    );

    // As a flag it is refused, with a space or an equals sign.
    for args in [
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id=add-login",
            "--json",
        ][..],
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id",
            "add-login",
            "--json",
        ],
    ] {
        usage_error(&canon_in(repo, args));
    }
}

/// context.capability.20: a removed spelling is refused only on the commands
/// that renamed it.
#[test]
fn context_capability_20_a_removed_spelling_is_refused_only_on_the_commands_that_renamed_it() {
    let dir = repo_with_change();
    let other = usage_error(&canon_in(
        dir.path(),
        &["status", "--subject-id", "demo", "--json"],
    ));
    assert!(other["error"]["hint"]["operation"].is_null(), "{other}");
    let renamed = usage_error(&canon_in(
        dir.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "demo.login.01",
            "--title",
            "A",
            "--change-id",
            "--json",
        ],
    ));
    assert_eq!(
        renamed["error"]["hint"]["operation"], "scenarios.create",
        "{renamed}"
    );
}

/// context.capability.21: a batch element with a removed key name is refused, and the refusal
/// names the key to use; the renamed keys write.
#[test]
fn context_capability_21_a_batch_element_with_a_removed_key_name_refuses_the_batch() {
    let dir = repo_with_change();
    let repo = dir.path();
    for new in ["subject", "project", "change"] {
        let key = format!("{new}Id");
        let doc = format!(
            r#"[{{"id":"demo.login.01","title":"One","subject":"demo"}},{{"id":"demo.login.02","title":"Two","{key}":"x"}}]"#
        );
        let out = canon_in(repo, &["scenarios", "create", "--input", &doc, "--json"]);
        assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
        let body: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
        assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
        assert_eq!(body["error"]["field"], format!("/1/{key}"), "{body}");
        assert!(
            body["error"]["expected"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k == new),
            "{body}"
        );
        assert_eq!(body["error"]["suggestions"][0], new, "{body}");
        assert!(
            !repo
                .join(".canon/specs/kind=feature/area=demo/login.feature")
                .exists(),
            "a refused batch writes nothing, the first element included"
        );
    }

    let brief_path = repo.join(".canon/changes/add-login/brief.md");
    let brief = std::fs::read_to_string(&brief_path).unwrap().replace(
        "## User flow\n",
        "## User flow\n\n1. F1 The visitor submits credentials → lands on the catalog.\n",
    );
    std::fs::write(&brief_path, brief).unwrap();
    let doc = r#"[{"id":"demo.login.01","title":"One","subject":"demo","project":"root"},{"id":"demo.login.02","title":"Two","subject":"demo","case":"failure","flow":"F1","change":"add-login"}]"#;
    let out = canon_in(repo, &["scenarios", "create", "--input", doc, "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let feature =
        std::fs::read_to_string(repo.join(".canon/specs/kind=feature/area=demo/login.feature"))
            .unwrap();
    assert_eq!(feature.matches("@subject:demo").count(), 2, "{feature}");
}
