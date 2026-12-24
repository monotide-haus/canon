//! atip/1 1.1 adoption (canon 0.34, `canon-0-34-atip-1-1`), the parts that need the built binary:
//! `meta.contractVersion` on every envelope, no `received` of what the caller sent, the `USAGE` hint when no argument can be
//! named, and the tool-wide options after a group word. Tests are named after the scenario they prove
//! (`atip.contract11.NN`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::Output;

use canon_cli::cli_error::CliErrorExt as _;
use serde_json::Value;
use tempfile::TempDir;

fn canon(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "atip-contract11")
        .output()
        .expect("spawn canon binary")
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let out = canon(dir.path(), &["init", "--no-harness"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    dir
}

#[test]
fn atip_contract11_01_every_envelope_declares_the_contract_and_its_version_and_a_registry_answer_names_its_kind(
) {
    let dir = repo();
    for args in [
        vec!["status", "--json"],
        vec!["nosuch", "--json"],
        vec!["findings", "nosuch", "--json"],
        vec!["--json"],
        vec!["schema", "--json"],
        vec!["schema", "status", "--json"],
        vec!["schema", "--errors", "--json"],
        vec!["schema", "--warnings", "--json"],
        vec!["gate", "check", "--json"],
    ] {
        let document = json(&canon(dir.path(), &args));
        assert_eq!(
            document["meta"]["contract"], "atip/2",
            "{args:?}: {document}"
        );
        assert_eq!(
            document["meta"]["contractVersion"],
            canon_cli::json_out::DECLARED_MINOR,
            "{args:?}: the same build says the same version everywhere: {document}"
        );
        assert_eq!(
            atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &document, None),
            Vec::<String>::new(),
            "{args:?}"
        );
    }
    for (flag, kind) in [("--errors", "errors"), ("--warnings", "warnings")] {
        let document = json(&canon(dir.path(), &["schema", flag, "--json"]));
        assert_eq!(document["data"]["kind"], kind);
        assert_eq!(
            document["meta"]["schemaVersion"],
            canon_cli::json_out::DECLARED_MINOR,
            "{document}"
        );
        assert_eq!(document["meta"]["operation"], "schema");
    }
    for (flag, code, kind) in [
        ("--error", "INPUT_INVALID", "error"),
        ("--warning", "OLD_LAYOUT_FOUND", "warning"),
    ] {
        let document = json(&canon(dir.path(), &["schema", flag, code, "--json"]));
        assert_eq!(
            (
                document["data"]["kind"].as_str(),
                document["meta"]["schemaVersion"].as_str()
            ),
            (Some(kind), Some(canon_cli::json_out::DECLARED_MINOR)),
            "{document}"
        );
    }
    // The output of another command keeps its own version: only the registry answers and `schema` itself follow the declared minor.
    assert_eq!(
        json(&canon(dir.path(), &["nosuch", "--json"]))["meta"]["schemaVersion"],
        "1.0"
    );
}

#[test]
fn atip_contract11_08_a_value_the_caller_sent_empty_or_not_is_never_repeated() {
    let dir = repo();
    let empty = json(&canon(
        dir.path(),
        &[
            "findings",
            "create",
            "--change",
            "",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "a",
            "--summary",
            "s",
            "--json",
        ],
    ));
    assert_eq!(empty["error"]["code"], "INPUT_INVALID", "{empty}");
    assert_eq!(empty["error"]["field"], "/change", "{empty}");
    assert!(
        empty["error"].get("received").is_none(),
        "a value the caller sent is not repeated (ATIP-0006@2.0 1.1): {empty}"
    );
    assert_eq!(
        atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &empty, None),
        Vec::<String>::new()
    );
    let absent = json(&canon(dir.path(), &["findings", "create", "--json"]));
    assert_eq!(absent["error"]["code"], "INPUT_INVALID", "{absent}");
    assert!(
        absent["error"].get("received").is_none(),
        "a value never sent has no received: {absent}"
    );
    // An option with no value is a value never sent: clap reports it as an empty value, canon leaves `received` out.
    for args in [
        vec!["findings", "create", "--change", "--json"],
        vec!["findings", "create", "--json", "--change"],
    ] {
        let missing = json(&canon(dir.path(), &args));
        assert_eq!(
            (
                missing["error"]["code"].as_str(),
                missing["error"]["field"].as_str()
            ),
            (Some("INPUT_INVALID"), Some("/change")),
            "{args:?}: {missing}"
        );
        assert!(
            missing["error"].get("received").is_none(),
            "{args:?}: a value never sent has no received: {missing}"
        );
    }
    // The value is judged by the domain stage (after `required`, spec 11.7 step 6), so the rest of the call is whole.
    let equals = json(&canon(
        dir.path(),
        &[
            "findings",
            "create",
            "--change=",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "a",
            "--summary",
            "s",
            "--json",
        ],
    ));
    assert_eq!(
        (
            equals["error"]["field"].as_str(),
            equals["error"].get("received")
        ),
        (Some("/change"), None),
        "{equals}"
    );
    // An empty key is distinct from the document root; this refusal names that key, not an argument value.
    let document = json(&canon(
        dir.path(),
        &[
            "scenarios",
            "create",
            "--input",
            r#"{"id":"auth.login.01","title":"t","":1}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (
            document["error"]["code"].as_str(),
            document["error"]["reason"].as_str(),
            document["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("UNKNOWN_ARGUMENT"), Some("/")),
        "{document}"
    );
    assert!(document["error"].get("received").is_none(), "{document}");
}

#[test]
fn atip_contract11_09_an_input_invalid_that_cannot_name_its_argument_has_no_field_and_points_at_the_schema_of_the_command(
) {
    let hint = |envelope: &Value| {
        envelope["error"]["hint"]["text"]
            .as_str()
            .map(str::to_string)
    };
    let unnamed = canon_cli::cli_error::refused(
        "INPUT_INVALID",
        "the request breaks a rule no single argument owns",
    );
    let under_command = unnamed.envelope("canon findings create");
    assert_eq!(
        hint(&under_command).as_deref(),
        Some("canon schema findings.create --json"),
        "{under_command}"
    );
    assert!(
        under_command["error"].get("field").is_none(),
        "{under_command}"
    );
    let group = unnamed.envelope("canon findings");
    assert_eq!(
        hint(&group).as_deref(),
        Some("canon schema findings --json")
    );
    let unresolved = unnamed.envelope("canon");
    assert_eq!(
        hint(&unresolved).as_deref(),
        Some("canon schema --json"),
        "{unresolved}"
    );
    for document in [&under_command, &group, &unresolved] {
        assert_eq!(
            atip::check::envelope_problems(&canon_cli::spec::projection().catalog, document, None),
            Vec::<String>::new()
        );
    }
    // An error that names its argument keeps its own hint.
    let named = canon_cli::cli_error::refused("INPUT_INVALID", "bad")
        .field("/x")
        .hint(canon_cli::cli_error::Hint::text("pass --x 1"))
        .envelope("canon findings create");
    assert_eq!(hint(&named).as_deref(), Some("pass --x 1"));
    // In text mode the same hint is printed.
    let text =
        canon_cli::cli_error::with_usage_hint(&unnamed, "canon findings create").human_text();
    assert!(
        text.ends_with("hint: canon schema findings.create --json"),
        "{text}"
    );
}

#[test]
fn atip_contract11_10_a_retrieve_with_no_scope_hints_a_template_and_not_prose_that_starts_with_canon(
) {
    let dir = repo();
    let document = json(&canon(
        dir.path(),
        &["retrieve", "--for-role", "reviewer", "--json"],
    ));
    assert_eq!(document["error"]["code"], "INPUT_INVALID", "{document}");
    assert_eq!(
        (
            document["error"]["reason"].as_str(),
            document["error"]["field"].as_str()
        ),
        (Some("CONSTRAINT"), Some("/regime")),
        "{document}"
    );
    assert!(
        document["error"].get("hint").is_none(),
        "a constraint the library refuses carries no hint: {document}"
    );
}

#[test]
fn atip_contract11_11_a_tool_wide_option_after_a_group_word_is_command_required_and_an_unknown_one_is_usage(
) {
    let dir = repo();
    for args in [
        vec!["findings", "--repo", ".", "--json"],
        vec!["findings", "--as", "planner", "--json"],
        vec!["findings", "--repo=.", "--as=reviewer", "--json"],
        vec!["--repo", ".", "--json"],
        vec!["briefs", "--as", "planner", "--json"],
    ] {
        let out = canon(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let document = json(&out);
        assert_eq!(
            document["error"]["code"], "OPERATION_REQUIRED",
            "{args:?}: {document}"
        );
        assert!(
            document["error"]["expected"]
                .as_array()
                .is_some_and(|e| !e.is_empty()),
            "{args:?}: expected holds the commands of that level: {document}"
        );
        assert!(
            document["error"].get("received").is_none(),
            "{args:?}: {document}"
        );
    }
    assert_eq!(
        json(&canon(dir.path(), &["findings", "--json"]))["error"]["expected"],
        json(&canon(dir.path(), &["findings", "--repo", ".", "--json"]))["error"]["expected"],
        "the group's own commands"
    );
    let bogus = json(&canon(dir.path(), &["findings", "--bogus", "--json"]));
    assert_eq!(
        (
            bogus["error"]["code"].as_str(),
            bogus["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/bogus")),
        "{bogus}"
    );
    // With a command after the group word the option reaches the leaf that takes it.
    let listed = json(&canon(
        dir.path(),
        &[
            "findings",
            "--repo",
            ".",
            "list",
            "--change",
            "add-login",
            "--json",
        ],
    ));
    assert_eq!(listed["ok"], true, "{listed}");
    assert_eq!(listed["meta"]["operation"], "findings.list");
    assert_eq!(listed["meta"]["context"]["repo"], ".");
    // A leaf that does not take the option still refuses it as USAGE, naming it.
    let refused = json(&canon(
        dir.path(),
        &["skills", "--repo", ".", "get", "canon", "--json"],
    ));
    assert_eq!(
        (
            refused["error"]["code"].as_str(),
            refused["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/repo")),
        "{refused}"
    );
}

#[test]
fn atip_contract11_16_a_group_option_that_is_not_tool_wide_or_has_no_value_is_still_usage_naming_the_option(
) {
    let dir = repo();
    // An option no command of the group has stays a USAGE, naming it: the hoist only moves `--repo` and `--as`.
    for args in [
        vec!["findings", "--bogus", "--json"],
        vec!["findings", "--repo", ".", "--bogus", "--json"],
        vec!["--bogus", "--json"],
    ] {
        let out = canon(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let document = json(&out);
        assert_eq!(
            (
                document["error"]["code"].as_str(),
                document["error"]["field"].as_str()
            ),
            (Some("INPUT_INVALID"), Some("/bogus")),
            "{args:?}: {document}"
        );
        assert_eq!(
            atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &document, None),
            Vec::<String>::new(),
            "{args:?}"
        );
    }
    // A malformed tool-wide option with no value is refused before the group can run.
    for (args, field, reason) in [
        (
            vec!["findings", "--repo", "--json"],
            "/repo",
            "UNKNOWN_ARGUMENT",
        ),
        (vec!["findings", "--as", "--json"], "", "INVALID_VALUE"),
    ] {
        let out = canon(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let document = json(&out);
        assert_eq!(
            (
                document["error"]["code"].as_str(),
                document["error"]["field"].as_str(),
                document["error"]["reason"].as_str(),
                document["error"].get("received")
            ),
            (Some("INPUT_INVALID"), Some(field), Some(reason), None),
            "{args:?}: {document}"
        );
        assert_ne!(document["error"]["code"], "OPERATION_REQUIRED", "{args:?}");
    }
    // After a leaf nothing is hoisted: a leaf that does not take the option refuses it as USAGE, naming it.
    let refused = json(&canon(
        dir.path(),
        &["skills", "--repo", ".", "get", "canon", "--json"],
    ));
    assert_eq!(
        (
            refused["error"]["code"].as_str(),
            refused["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/repo")),
        "{refused}"
    );
}

/// atip.contract11.17 (the failure path of F1): an envelope a caller would read that has `contractVersion` without `contract`, says `"1.0"` or names another
/// contract is refused by the envelope schema, so a build that drops `contract` or lowers the version in a success, a refusal or a registry answer
/// fails the test, and the version every shipped envelope names is the one canon declares; the shipped envelopes
/// of each kind pass.
#[test]
fn atip_contract11_17_an_envelope_without_the_contract_or_with_version_1_0_or_another_contract_fails_the_envelope_schema(
) {
    let dir = repo();
    for args in [
        vec!["status", "--json"],
        vec!["nosuch", "--json"],
        vec!["schema", "--errors", "--json"],
    ] {
        let envelope = json(&canon(dir.path(), &args));
        assert_eq!(
            atip::check::envelope_problems(&canon_cli::spec::projection().catalog, &envelope, None),
            Vec::<String>::new(),
            "{args:?}: the shipped envelope passes"
        );
        assert_eq!(
            (
                envelope["meta"]["contract"].as_str(),
                envelope["meta"]["contractVersion"].as_str()
            ),
            (Some("atip/2"), Some(canon_cli::json_out::DECLARED_MINOR)),
            "{args:?}"
        );
        for (fault, change) in [
            (
                "contract removed",
                Box::new(|meta: &mut serde_json::Map<String, Value>| drop(meta.remove("contract")))
                    as Box<dyn Fn(&mut serde_json::Map<String, Value>)>,
            ),
            (
                "contractVersion 1.0",
                Box::new(|meta| drop(meta.insert("contractVersion".into(), Value::from("1.0")))),
            ),
            (
                "contract of another family",
                Box::new(|meta| drop(meta.insert("contract".into(), Value::from("atip/9")))),
            ),
        ] {
            let mut broken = envelope.clone();
            change(broken["meta"].as_object_mut().expect("meta is an object"));
            assert!(
                !atip::check::envelope_problems(
                    &canon_cli::spec::projection().catalog,
                    &broken,
                    None
                )
                .is_empty(),
                "{args:?}: an envelope with {fault} must fail the envelope schema: {broken}"
            );
        }
    }
}
