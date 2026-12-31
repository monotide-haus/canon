//! T5 (0.28 D3, D4): the error registry, the spec and the sources agree.
//!
//! - the registry is the spec's `errors` list, row for row;
//! - every code a source file builds is registered (the other half, every
//!   registered code is emitted by some command, is `tests/schema_codes.rs`,
//!   and the `CANON_*` variables the crates read are accounted for in
//!   `tests/cli_spec.rs`);
//! - `canon schema --error <CODE>` explains every code, and `--errors` lists them all;
//! - every `*_NOT_FOUND`, `*_UNREADABLE` and `*_INVALID_ARGUMENT` exits 2 (D4);
//! - every code and exit a leaf lists is a registered code and a row of the exit table.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeSet;
use std::path::Path;

use canon_cli::cli_error::all_codes;
use harness::*;

#[test]
fn the_specs_error_list_is_the_registry() {
    let listed = canon_cli::spec::errors(spec()).expect("errors")["errors"]
        .as_array()
        .expect("errors");
    assert_eq!(listed.len(), all_codes().len());
    for (row, info) in listed.iter().zip(all_codes()) {
        assert_eq!(row["code"], info.code);
        assert_eq!(row["refused"], info.refused);
        assert_eq!(row["retryable"], info.retryable);
    }
    let warnings = canon_cli::spec::warnings(spec()).expect("warnings")["warnings"]
        .as_array()
        .expect("warnings");
    assert_eq!(warnings.len(), canon_cli::cli_error::all_warnings().len());
    for (row, info) in warnings.iter().zip(canon_cli::cli_error::all_warnings()) {
        assert_eq!(row["code"].as_str(), Some(info.code));
        assert!(
            row.get("exit").is_none() && row.get("retryable").is_none(),
            "a warning row has no exit and no retryability"
        );
    }
    let mut sorted: Vec<&str> = all_codes().iter().map(|i| i.code).collect();
    let before = sorted.len();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(before, sorted.len(), "a code is registered twice");
}

fn live_sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            live_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).expect("read source");
            let live = text
                .split("#[cfg(test)]")
                .next()
                .expect("a piece")
                .to_string();
            out.push((path.display().to_string(), live));
        }
    }
}

/// Every string literal a source hands to `canon_cli::cli_error::refused(` / `::failed(` (the constructors of a coded error), to a local `refuse(` helper
/// (`brief_approve/mod.rs`) and to the `Cause::new("CODE", …)` of a gate's refusal (`gate_refusal.rs`, `run/ingest.rs`).
#[test]
fn every_code_a_source_builds_is_registered() {
    let registry: BTreeSet<&str> = all_codes().iter().map(|i| i.code).collect();
    let mut sources = Vec::new();
    live_sources(&repo_root().join("crates/canon-cli/src"), &mut sources);
    let (mut seen, mut problems) = (0, Vec::new());
    for (file, text) in &sources {
        for needle in [
            "canon_cli::cli_error::refused(\"",
            "canon_cli::cli_error::failed(\"",
            "refused(\"",
            "failed(\"",
            "refuse(\"",
            "Cause::new(\"",
        ] {
            for (at, _) in text.match_indices(needle) {
                let rest = &text[at + needle.len()..];
                let code: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                    .collect();
                if code.is_empty() || !rest[code.len()..].starts_with('"') {
                    continue;
                }
                seen += 1;
                if !registry.contains(code.as_str()) {
                    problems.push(format!(
                        "{file}: `{code}` is built but not registered in cli_error::all_codes()"
                    ));
                }
            }
        }
    }
    assert!(seen > 0, "the scan saw the constructors ({seen})");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn not_found_unreadable_and_invalid_argument_exit_2() {
    let mut checked = 0;
    for info in all_codes() {
        if ["_NOT_FOUND", "_UNREADABLE", "_INVALID_ARGUMENT"]
            .iter()
            .any(|suffix| info.code.ends_with(suffix))
        {
            checked += 1;
            assert!(info.refused, "{} must exit 2 (D4)", info.code);
        }
    }
    assert!(checked > 0, "the registry has the families ({checked})");
}

#[test]
fn a_leaf_lists_only_registered_codes_and_the_exits_of_the_table() {
    let registry: BTreeSet<&str> = all_codes().iter().map(|i| i.code).collect();
    let table = [
        0,
        u64::from(atip::EXIT_FAILED),
        u64::from(atip::EXIT_REFUSED),
    ];
    for node in leaves() {
        let path = path_of(node);
        // A command's exits are 0 and the exit of each code it lists (spec 8): the document says no more.
        let mut exits: BTreeSet<u64> = BTreeSet::from([0]);
        for code in strings(&node["errors"]) {
            assert!(
                registry.contains(code.as_str()),
                "`{path}` lists {code}, which is not registered"
            );
            exits.insert(u64::from(exit_of(
                all_codes().iter().find(|i| i.code == code).unwrap(),
            )));
        }
        assert!(
            exits.iter().all(|e| table.contains(e)),
            "`{path}` exits {exits:?}"
        );
        assert!(
            node.get("exits").is_none(),
            "`{path}` has no `exits` member: the registry says what a code exits"
        );
    }
}

#[test]
fn schema_explains_every_code_and_lists_them_all() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let listing = document(&canon_in(
        dir.path(),
        home.path(),
        &strs(&["schema", "--errors", "--json"]),
        &[],
    ));
    let listed: Vec<String> = listing["data"]["errors"]
        .as_array()
        .expect("--errors lists the codes")
        .iter()
        .map(|e| e["code"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        listed,
        all_codes()
            .iter()
            .map(|i| i.code.to_string())
            .collect::<Vec<_>>()
    );
    for info in all_codes() {
        let out = canon_in(
            dir.path(),
            home.path(),
            &strs(&["schema", "--error", info.code, "--json"]),
            &[],
        );
        assert!(
            out.status.success(),
            "schema --error {}: {}",
            info.code,
            String::from_utf8_lossy(&out.stdout)
        );
        let body = document(&out);
        assert_eq!(body["data"]["error"]["code"], info.code);
        assert_eq!(body["data"]["error"]["refused"], info.refused);
        assert_eq!(body["data"]["error"]["retryable"], info.retryable);
    }
    let unknown = canon_in(
        dir.path(),
        home.path(),
        &strs(&["schema", "--error", "NO_SUCH_CODE", "--json"]),
        &[],
    );
    assert_eq!(unknown.status.code(), Some(2));
    let refused = document(&unknown);
    assert_eq!(
        (
            refused["error"]["code"].as_str(),
            refused["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/error")),
        "an unknown code is a usage error naming `--error`: {refused}"
    );
    assert!(refused["error"].get("received").is_none(), "{refused}");
}

/// The warning registry answers like the error registry: the same entries from the list and from `--warning <CODE>`.
#[test]
fn atip_contract11_05_schema_lists_every_warning_and_explains_each() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let listing = document(&canon_in(
        dir.path(),
        home.path(),
        &strs(&["schema", "--warnings", "--json"]),
        &[],
    ));
    assert_eq!(listing["data"]["kind"], "warnings");
    assert_eq!(
        listing["meta"]["schemaVersion"],
        canon_cli::json_out::DECLARED_MINOR
    );
    let listed = listing["data"]["warnings"]
        .as_array()
        .expect("--warnings lists the codes")
        .clone();
    assert_eq!(
        listed
            .iter()
            .map(|e| e["code"].as_str().unwrap().to_string())
            .collect::<Vec<_>>(),
        canon_cli::cli_error::all_warnings()
            .iter()
            .map(|i| i.code.to_string())
            .collect::<Vec<_>>()
    );
    for entry in &listed {
        assert_eq!(
            atip::check::contract_problem(atip::schema::Shape::WarningEntry, entry)
                .into_iter()
                .collect::<Vec<String>>(),
            Vec::<String>::new(),
            "{entry}"
        );
        let one = document(&canon_in(
            dir.path(),
            home.path(),
            &strs(&[
                "schema",
                "--warning",
                entry["code"].as_str().unwrap(),
                "--json",
            ]),
            &[],
        ));
        assert_eq!(one["data"]["kind"], "warning");
        assert_eq!(
            &one["data"]["warning"], entry,
            "the list and the single answer hold the same entry"
        );
        assert!(
            atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &one, None)
                .is_empty()
        );
    }
    let errors = document(&canon_in(
        dir.path(),
        home.path(),
        &strs(&["schema", "--errors", "--json"]),
        &[],
    ));
    assert_eq!(
        (
            errors["data"]["kind"].as_str(),
            errors["meta"]["schemaVersion"].as_str()
        ),
        (Some("errors"), Some(canon_cli::json_out::DECLARED_MINOR))
    );
    let error_codes: Vec<&str> = errors["data"]["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["code"].as_str().unwrap())
        .collect();
    let warning_codes: Vec<&str> = listed.iter().map(|e| e["code"].as_str().unwrap()).collect();
    assert!(
        warning_codes.contains(&"OLD_LAYOUT_FOUND") && !error_codes.contains(&"OLD_LAYOUT_FOUND"),
        "a code that is only a warning left the error registry"
    );
    assert!(
        warning_codes.contains(&"CONFIG_MISSING")
            && error_codes.contains(&"CONFIG_REQUIRED")
            && !error_codes.contains(&"CONFIG_MISSING"),
        "the warning kept its name; the error was renamed"
    );
    let one = document(&canon_in(
        dir.path(),
        home.path(),
        &strs(&["schema", "--error", "INPUT_INVALID", "--json"]),
        &[],
    ));
    assert_eq!(one["data"]["kind"], "error");
    assert!(
        !one["data"]["error"]["reasons"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn atip_contract11_06_a_registry_option_the_other_registry_owns_or_does_not_know_is_usage() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let out = canon_in(dir.path(), home.path(), &strs(args), &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        document(&out)
    };
    let unknown = run(&["schema", "--warning", "NOSUCH", "--json"]);
    assert_eq!(
        (
            unknown["error"]["code"].as_str(),
            unknown["error"]["field"].as_str(),
            unknown["error"].get("received")
        ),
        (Some("INPUT_INVALID"), Some("/warning"), None),
        "{unknown}"
    );
    let warning_only = run(&["schema", "--error", "OLD_LAYOUT_FOUND", "--json"]);
    assert_eq!(
        (
            warning_only["error"]["code"].as_str(),
            warning_only["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/error")),
        "{warning_only}"
    );
    assert!(
        warning_only["error"].get("received").is_none(),
        "{warning_only}"
    );
    let nothing = run(&["schema", "--error", "NOSUCH", "--json"]);
    assert_eq!(
        (
            nothing["error"]["code"].as_str(),
            nothing["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/error")),
        "{nothing}"
    );
    for exclusive in [
        vec!["schema", "--errors", "--warnings"],
        vec![
            "schema",
            "--error",
            "INPUT_INVALID",
            "--warning",
            "OLD_LAYOUT_FOUND",
        ],
        vec!["schema", "--warnings", "--warning", "OLD_LAYOUT_FOUND"],
        vec!["schema", "status", "--warnings"],
        vec!["schema", "status", "--warning", "OLD_LAYOUT_FOUND"],
        vec!["schema", "--errors", "--warning", "OLD_LAYOUT_FOUND"],
    ] {
        let mut args = exclusive.clone();
        args.push("--json");
        let document = run(&args);
        assert_eq!(
            document["error"]["code"], "INPUT_INVALID",
            "{args:?}: {document}"
        );
    }
}

/// atip.codeexit.12: the scan above reads a `refuse("CODE", …)` helper call and a `Cause::new("CODE", …)`, so a typo in either is found.
#[test]
fn atip_codeexit_12_the_scan_reads_the_refuse_helper_and_the_cause_literal() {
    let registry: BTreeSet<&str> = all_codes().iter().map(|i| i.code).collect();
    let needles = ["refuse(\"", "Cause::new(\""];
    for (text, code) in [
        (
            "return refuse(\"BRIEF_INVALID\", &message);",
            "BRIEF_INVALID",
        ),
        (
            "Cause::new(\"INGEST_SOURCE_INVALID\", message)",
            "INGEST_SOURCE_INVALID",
        ),
    ] {
        let read: Vec<String> = needles
            .iter()
            .flat_map(|needle| {
                text.match_indices(needle).map(move |(at, _)| {
                    text[at + needle.len()..]
                        .chars()
                        .take_while(|c| c.is_ascii_uppercase() || *c == '_')
                        .collect::<String>()
                })
            })
            .collect();
        assert_eq!(read, [code], "{text}");
        assert!(registry.contains(code));
    }
    // And the real sources hold at least one call of each shape: the scan is not reading nothing.
    let mut sources = Vec::new();
    live_sources(&repo_root().join("crates/canon-cli/src"), &mut sources);
    for needle in needles {
        assert!(
            sources.iter().any(|(_, text)| text.contains(needle)),
            "no source holds `{needle}`: the scan has nothing to read"
        );
    }
}

/// The exit of a registry row: 2 when the code is a refusal, 1 when the command ran and stopped.
fn exit_of(info: &canon_cli::cli_error::CodeInfo) -> u8 {
    if info.refused {
        atip::EXIT_REFUSED
    } else {
        atip::EXIT_FAILED
    }
}
