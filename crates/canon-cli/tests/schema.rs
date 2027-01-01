//! `canon schema` (0.20 D1) through the built binary, run from a directory
//! that is not a canon repo.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::process::Output;

fn canon(args: &[&str]) -> Output {
    let dir = tempfile::tempdir().expect("tempdir");
    hermetic::canon()
        .args(args)
        .current_dir(dir.path())
        .output()
        .expect("spawn canon binary")
}

fn canon_env(args: &[&str], role: &str) -> Output {
    let dir = tempfile::tempdir().expect("tempdir");
    hermetic::canon()
        .args(args)
        .env("CANON_ROLE", role)
        .current_dir(dir.path())
        .output()
        .expect("spawn canon binary")
}

fn listing_len(out: &Output) -> usize {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
    v["data"]["operations"].as_array().unwrap().len()
}

fn json(args: &[&str]) -> serde_json::Value {
    let out = canon(args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
    assert_eq!(v["meta"]["operation"], "schema", "{v}");
    v["data"].clone()
}

/// The declaration of an operation, from the catalog `canon schema` answers from.
fn operation(id: &str) -> serde_json::Value {
    let catalog = &canon_cli::spec::projection().catalog;
    catalog
        .operation(id)
        .unwrap_or_else(|| panic!("no operation {id}"))
        .clone()
}

/// The arguments of an operation as objects: its own, the tree's shared ones and the reserved ones.
fn arguments_of(doc: &serde_json::Value) -> Vec<serde_json::Value> {
    canon_cli::spec::projection().catalog.full_arguments(doc)
}

fn argument_of(doc: &serde_json::Value, name: &str) -> serde_json::Value {
    arguments_of(doc)
        .into_iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no argument {name}"))
}

/// The names an operation document lists: a string names a shared or reserved argument, an object is the operation's own.
fn argument_names(doc: &serde_json::Value) -> Vec<String> {
    doc["arguments"].as_array().map_or_default(|list| {
        list.iter()
            .map(|a| {
                a.as_str()
                    .map_or_else(|| a["name"].as_str().unwrap().to_string(), str::to_string)
            })
            .collect()
    })
}

#[test]
fn bare_schema_lists_every_collection_and_operation_with_an_effect_in_a_stable_order() {
    let first = json(&["schema", "--json"]);
    assert_eq!(first, json(&["schema", "--json"]));
    let operations = first["operations"].as_array().unwrap();
    let names: Vec<&str> = operations
        .iter()
        .map(|c| c["operation"].as_str().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    assert!(names.contains(&"evidence.add") && names.contains(&"schema"));
    let purge = operations
        .iter()
        .find(|c| c["operation"] == "purge")
        .unwrap();
    assert_eq!(purge["effect"], "destructive");
    let collections = first["collections"].as_array().unwrap();
    let group = collections
        .iter()
        .find(|c| c["collection"] == "evidence")
        .unwrap();
    assert!(
        group.get("effect").is_none() && group["summary"].is_string(),
        "{group}"
    );
}

#[test]
fn one_operation_shows_its_arguments_with_their_shape() {
    // What the operation DECLARES, with the arguments the catalog gives it.
    let m = operation("evidence.add");
    assert_eq!(m["operation"], "evidence.add");
    assert_eq!(argument_of(&m, "report")["repeatable"], true);
    assert!(
        argument_of(&m, "report").get("valueType").is_none(),
        "string is the default: {}",
        argument_of(&m, "report")
    );
    assert_eq!(argument_of(&m, "promote")["valueType"], "boolean");
    let codes: Vec<&str> = m["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    for code in [
        "EVIDENCE_NOTE_INVALID",
        "BRIEF_APPROVAL_REQUIRED",
        "BRIEF_APPROVAL_STALE",
        "EVIDENCE_ARGUMENT_REQUIRED",
    ] {
        assert!(codes.contains(&code), "{code} missing from {codes:?}");
    }
    assert!(
        !codes.contains(&"ARTIFACTS_STORE_FAILED"),
        "a sibling operation's code leaked in: {codes:?}"
    );
    // What `canon schema` ANSWERS is the same document: the call surface only.
    let v = json(&["schema", "evidence.add", "--json"]);
    assert_eq!(v["operation"], "evidence.add");
    assert_eq!(v["effect"], "write");
    let names = argument_names(&v);
    assert!(
        names.contains(&"report".to_string()) && names.contains(&"promote".to_string()),
        "{names:?}"
    );
    assert!(
        !names.contains(&"json".to_string()) && !names.contains(&"input".to_string()),
        "implied arguments are not listed: {names:?}"
    );
    let answered: Vec<&str> = v["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    for code in [
        "EVIDENCE_NOTE_INVALID",
        "BRIEF_APPROVAL_REQUIRED",
        "BRIEF_APPROVAL_STALE",
    ] {
        assert!(answered.contains(&code), "{code} missing from {answered:?}");
    }
    for implied in ["INPUT_INVALID", "BATCH_INCOMPLETE", "INTERNAL"] {
        assert!(
            !answered.contains(&implied),
            "{implied} is implied and is not listed: {answered:?}"
        );
    }
    assert!(
        !answered.contains(&"ARTIFACTS_STORE_FAILED"),
        "a sibling operation's code leaked in: {answered:?}"
    );
    assert!(
        v.get("exits").is_none()
            && v.get("errorCodes").is_none()
            && v.get("path").is_none()
            && v.get("schemas").is_none()
    );
}

#[test]
fn an_operation_lists_the_codes_it_can_emit_and_a_read_lists_no_writes_codes() {
    let errors = |id: &str| {
        operation(id)["errors"].as_array().map_or_default(|list| {
            list.iter()
                .map(|c| c.as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        })
    };
    let answered = |id: &str| {
        json(&["schema", id, "--json"])["errors"]
            .as_array()
            .map_or_default(|list| {
                list.iter()
                    .map(|c| c.as_str().unwrap().to_string())
                    .collect::<Vec<_>>()
            })
    };
    let context = errors("context");
    let finding_list = errors("skills.list");
    assert!(
        !finding_list.contains(&"CURSOR_INVALID".to_string()),
        "the declared cursor input implies its refusal"
    );
    assert!(
        !context.contains(&"CURSOR_INVALID".to_string()),
        "{context:?}"
    );
    // `PROMOTION_FAILED` and `FINDING_INCOMPLETE` (exit 1) are codes `findings create` lists.
    assert!(errors("findings.create").contains(&"PROMOTION_FAILED".to_string()));
    assert!(errors("findings.create").contains(&"FINDING_INCOMPLETE".to_string()));
    assert!(errors("purge").contains(&"RETENTION_PURGE_INCOMPLETE".to_string()));
    assert!(
        !errors("purge").contains(&"PLAN_STALE".to_string()),
        "the plan digest implies PLAN_STALE"
    );
    // The answer lists what the operation emits besides the implied codes.
    assert!(answered("findings.create").contains(&"PROMOTION_FAILED".to_string()));
    assert!(answered("findings.create").contains(&"FINDING_INCOMPLETE".to_string()));
    for implied in ["INPUT_INVALID", "INTERNAL"] {
        assert!(
            !answered("findings.list").contains(&implied.to_string())
                && !answered("purge").contains(&implied.to_string()),
            "{implied} is implied and is not listed"
        );
    }
}

#[test]
fn atip_codestable_06_the_schema_registry_distinguishes_verdicts_from_execution_failures() {
    let v = json(&["schema", "--errors", "--json"]);
    let listed: Vec<&str> = v["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["code"].as_str().unwrap())
        .collect();
    let registry: Vec<&str> = canon_cli::cli_error::all_codes()
        .iter()
        .map(|info| info.code)
        .collect();
    assert_eq!(listed, registry);
    assert_eq!(listed.len(), 330);
    assert!(
        v["errors"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry.get("exit").is_none())
    );
    let verdicts: Vec<&str> = v["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["verdict"] == true)
        .map(|entry| entry["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        verdicts,
        [
            "ADAPTER_AUTHORIZATION_FAILED",
            "ADAPTER_VALIDATION_FAILED",
            "ARTIFACTS_VERIFY_FAILED",
            "BRIEF_CHECK_FAILED",
            "CONFIG_CHECK_FAILED",
            "CONTEXT_PACK_VERIFY_FAILED",
            "DOCS_CHECK_FAILED",
            "FORMAT_CHECK_FAILED",
            "GATE_CHECK_FAILED",
            "REPORT_CHECK_FAILED",
            "ROADMAP_CHECK_FAILED",
            "SELFTEST_FAILED",
            "SKILLS_CHECK_FAILED",
            "WORKFLOW_CHECK_FAILED",
            "WORKS_IMPORT_FAILED"
        ]
    );
    assert!(
        v["errors"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| !e["meaning"].as_str().unwrap().is_empty())
    );
    let human = canon(&["schema", "--errors"]);
    assert!(
        human.status.success()
            && String::from_utf8_lossy(&human.stdout).contains("BRIEF_APPROVAL_STALE")
    );
    assert_eq!(
        canon(&["schema", "--errors", "evidence.add"]).status.code(),
        Some(2)
    );
}

#[test]
fn enum_arguments_list_their_values_and_defaults() {
    let m = operation("init");
    let policy = argument_of(&m, "policy");
    assert!(
        policy["possibleValues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "strict")
    );
    // `init` sets up the directory as given (default `.`); every other operation has no `--repo` default: absent means discovery.
    assert_eq!(argument_of(&m, "repo")["default"], ".");
    let gate = operation("gate.check");
    let repo = argument_of(&gate, "repo");
    assert!(repo["default"].is_null(), "{repo}");
    assert!(
        repo["defaultNote"].as_str().unwrap().contains("canon.yaml"),
        "{repo}"
    );
    // `init` and `gate.check` declare their distinct repository defaults.
    let v = json(&["schema", "init", "--json"]);
    let own = v["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "repo")
        .expect("init defines its own --repo");
    assert_eq!(own["default"], ".");
    let answered_policy = v["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "policy")
        .unwrap();
    assert!(
        answered_policy["possibleValues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "strict")
            && answered_policy["default"] == "strict"
    );
    let tree = json(&["schema", "--json"]);
    assert!(
        argument_names(&tree).contains(&"repo".to_string()),
        "the discovery form is shared in the tree"
    );
    assert!(
        !argument_names(&json(&["schema", "skills.list", "--json"])).contains(&"repo".to_string()),
        "sharing does not add --repo to operations that do not take it"
    );
    let declared = json(&["schema", "gate.check", "--json"]);
    assert!(
        declared["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|argument| argument == "repo")
    );
    assert!(
        argument_of(&declared, "repo")["defaultNote"]
            .as_str()
            .unwrap()
            .contains("canon.yaml")
    );
}

#[test]
fn an_unknown_operation_is_a_refusal_naming_the_nearest_matches() {
    let out = canon(&["schema", "evidence.ad"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("OPERATION_NOT_FOUND")
            && stderr.contains("field: /operation")
            && stderr.contains("expected: ")
            && stderr.contains("evidence"),
        "{stderr}"
    );
}

#[test]
fn error_returns_that_codes_row_and_an_unknown_code_exits_2() {
    let v = json(&["schema", "--error", "CONFIG_REQUIRED", "--json"]);
    assert_eq!(v["error"]["code"], "CONFIG_REQUIRED", "{v}");
    assert_eq!(v["error"]["refused"], true, "{v}");
    let out = canon(&["schema", "--error", "NOPE", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let body: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
    assert_eq!(body["ok"], false);
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/error")),
        "{body}"
    );
}

#[test]
fn the_registry_selectors_exclude_each_other_and_an_operation() {
    assert_eq!(
        canon(&["schema", "--errors", "--error", "CONFIG_REQUIRED"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        canon(&[
            "schema",
            "--warnings",
            "--warning",
            "STORAGE_ROWS_NOT_CARRIED"
        ])
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        canon(&[
            "schema",
            "--warning",
            "STORAGE_ROWS_NOT_CARRIED",
            "evidence.add"
        ])
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        canon(&["schema", "--error", "CONFIG_REQUIRED", "evidence.add"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        canon(&[
            "schema",
            "--errors",
            "--error",
            "CONFIG_REQUIRED",
            "evidence.add"
        ])
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn schema_does_not_read_canon_role_so_a_bogus_one_is_neither_a_warning_nor_a_failure() {
    for args in [
        &["schema", "--json"][..],
        &["schema", "--errors", "--json"][..],
        &["schema", "findings", "--json"][..],
    ] {
        let out = canon_env(args, "bogus");
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
        assert_eq!(v["ok"], true, "{v}");
        assert!(
            v["meta"].get("warnings").is_none(),
            "schema reads no CANON_ROLE, so it has nothing to warn about: {v}"
        );
        assert_eq!(
            out.stdout,
            canon(args).stdout,
            "{args:?}: the answer is the same with and without the variable"
        );
    }
}

#[test]
fn canon_role_never_filters_the_listing_but_as_does() {
    assert_eq!(
        canon_env(&["schema", "--json"], "reviewer").stdout,
        canon(&["schema", "--json"]).stdout
    );
    let all = listing_len(&canon(&["schema", "--json"]));
    assert_eq!(
        listing_len(&canon_env(&["schema", "--json"], "implementer")),
        all
    );
    let filtered = listing_len(&canon(&["schema", "--as", "implementer", "--json"]));
    assert!(
        filtered < all,
        "--as implementer must filter: {filtered} of {all}"
    );
}
