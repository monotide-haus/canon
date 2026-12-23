//! The fixture `atip check` reads for canon (0.34, `canon-0-34-atip-check-1-1` F6; 0.33 `canon-0-33-atip-check`; 0.36 `canon-0-36-atip-dep`; 0.49 `canon-0-49-atip-2`).
//!
//! `tests/atip/canon.fixture.json` is the fixture the checker (`@monotide/atip-check` 0.18.0) reads for canon: `prepare` makes a git repository with one commit, a strict policy with no review round cap (a cap refuses
//! the upper bound of `round` at `/round`, which `L1.domains` sends), and the files the dashboard and the artifact store need; `env` selects the canon server of the `remote-fake` build (`CANON_REMOTE=fake`), which the previews and commits of the remote moves reach; `setup` is `init`, two subjects (so a listing has a second page) and what the findings, scenarios and divergences of the
//! entries need, each a request `{operation, arguments}`; `probe` is `status`; `registry` is `"from-schema"` (the checker reads canon's own registry, so no copy of it can drift);
//! `operations` holds, per operation id, the requests the checks send (`ok`, `paged`, `preview`, `missingValue`, `fields`, `domainRejects`, `allowedEffects`, `batchFailsAt`, `emptyScope`, `keyedBatches`).
//! The fixture is written by hand; this test holds it to the catalog it is a fixture for. `emptyScope` asks `gate check`
//! and `format` over nothing, which answer `UNVERIFIABLE`. `workflows check` with no workflow and `roadmap check` without
//! a `roadmap:` answer ok there and have no entry: workflows and a roadmap are optional.
//!
//! The checker is not canon's: it lives in the atip repository (https://github.com/monotide-haus/atip) and canon runs it once, in the
//! CI job `atip` and in `just atip-deep`, on the canon binary and this fixture (`just atip` runs it without `--deep`); the version it runs is pinned in `tools/atip-check/`. No test of canon runs the checker.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/atip/canon.fixture.json")
}

const KEYS: [&str; 9] = [
    "prepare",
    "env",
    "sessionEnv",
    "setup",
    "timeoutSeconds",
    "probe",
    "notRun",
    "registry",
    "operations",
];
const ENTRY_KEYS: [&str; 8] = [
    "ok",
    "paged",
    "preview",
    "missingValue",
    "fields",
    "domainRejects",
    "allowedEffects",
    "batchFailsAt",
];

/// The name of the input schema of an operation: the one `schemas` has that ends in `Input`.
fn input_schema(operation: &str) -> Option<String> {
    canon_cli::spec::operation_schemas(harness::spec(), operation)?["schemas"]
        .as_object()?
        .keys()
        .find(|name| name.ends_with("Input"))
        .cloned()
}

/// What is wrong with `fixture` as a fixture for canon's catalog: a key the checker does not read, a request that names no operation of the catalog or sits under another
/// operation, arguments the operation's input schema refuses, a `domainRejects` for an argument the operation lacks.
fn problems(fixture: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let Some(object) = fixture.as_object() else {
        return vec!["the fixture is not an object".to_string()];
    };
    for key in object.keys() {
        if !KEYS.contains(&key.as_str()) {
            found.push(format!("`{key}` is no member canon's fixture uses"));
        }
    }
    if fixture["registry"] != "from-schema" {
        found.push(
            "`registry` is `from-schema`: the checker reads canon's own registry".to_string(),
        );
    }
    let known = |operation: &str| canon_cli::spec::operation(harness::spec(), operation).is_some();
    let request_problems =
        |at: &str, request: &Value, under: Option<&str>, found: &mut Vec<String>| {
            let Some(operation) = request["operation"].as_str() else {
                found.push(format!("{at}: a request names no operation"));
                return;
            };
            if !known(operation) {
                found.push(format!(
                    "{at}: `{operation}` is no operation of the catalog"
                ));
                return;
            }
            if under.is_some_and(|key| key != operation) {
                found.push(format!(
                    "{at}: the request is for `{operation}`, under `{}`",
                    under.unwrap_or_default()
                ));
            }
            if let Some(name) = input_schema(operation) {
                if !harness::schema_validator(harness::leaf(&operation.replace('.', " ")), &name)
                    .is_valid(&request["arguments"])
                {
                    found.push(format!(
                        "{at}: the arguments {} are no input of `{operation}`",
                        request["arguments"]
                    ));
                }
            }
        };
    for (at, request) in fixture["setup"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        request_problems(&format!("setup[{at}]"), request, None, &mut found);
    }
    request_problems("probe", &fixture["probe"], None, &mut found);
    for operation in fixture["notRun"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !known(operation) {
            found.push(format!(
                "notRun: `{operation}` is no operation of the catalog"
            ));
        }
    }
    for (operation, entry) in fixture["operations"].as_object().into_iter().flatten() {
        if !known(operation) {
            found.push(format!(
                "operations.{operation}: no operation of the catalog"
            ));
            continue;
        }
        for (key, value) in entry.as_object().into_iter().flatten() {
            if !ENTRY_KEYS.contains(&key.as_str()) {
                found.push(format!(
                    "operations.{operation}.{key}: no member the checker reads"
                ));
                continue;
            }
            let at = format!("operations.{operation}.{key}");
            match key.as_str() {
                "ok" | "paged" | "preview" => {
                    for request in value.as_array().into_iter().flatten() {
                        request_problems(&at, request, Some(operation), &mut found);
                    }
                }
                "missingValue" => {
                    for request in value.as_array().into_iter().flatten() {
                        if request["operation"] != operation.as_str() {
                            found.push(format!("{at}: the request is not for `{operation}`"));
                        }
                    }
                }
                "domainRejects" => {
                    let arguments: BTreeSet<String> = harness::arguments(
                        canon_cli::spec::operation(harness::spec(), operation)
                            .unwrap_or_else(|| panic!("unknown operation `{operation}`")),
                    )
                    .iter()
                    .filter_map(|argument| argument["name"].as_str().map(str::to_string))
                    .collect();
                    for name in value
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(name, _)| name)
                    {
                        if !arguments.contains(name) {
                            found.push(format!("{at}: `{name}` is no argument of `{operation}`"));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    found
}

fn committed() -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(fixture_path()).expect("tests/atip/canon.fixture.json"),
    )
    .expect("the fixture is JSON")
}

#[test]
fn atip_check_39_the_canon_fixture_is_a_fixture_for_the_catalog() {
    let fixture = committed();
    assert_eq!(problems(&fixture), Vec::<String>::new());
    assert_eq!(
        (
            fixture["probe"]["operation"].clone(),
            fixture["registry"].clone(),
            fixture.get("warnings").cloned()
        ),
        (json!("status"), json!("from-schema"), None)
    );
    let mut keys: Vec<&String> = fixture.as_object().expect("object").keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "env",
            "notRun",
            "operations",
            "prepare",
            "probe",
            "registry",
            "sessionEnv",
            "setup",
            "timeoutSeconds"
        ]
    );
    // the remote moves run against the canon server in the process of the `remote-fake` build (src/remote/fake.rs)
    assert_eq!(fixture["env"], json!({"CANON_REMOTE": "fake"}));
    // The calls the L0 and L1 checks need: a page and a next step, and a refusal of a missing value.
    assert!(fixture["operations"]["query"]["ok"]
        .as_array()
        .is_some_and(|calls| !calls.is_empty()));
    assert!(fixture["operations"]["query"]["paged"]
        .as_array()
        .is_some_and(|calls| !calls.is_empty()));
    assert!(fixture["operations"]["findings.close"]["missingValue"]
        .as_array()
        .is_some_and(|calls| !calls.is_empty()));
    for operation in [
        "artifacts.prune",
        "findings.settle",
        "ledger.compact",
        "migrate",
        "purge",
        "workflows.retire",
    ] {
        assert!(
            fixture["operations"][operation]["preview"]
                .as_array()
                .is_some_and(|calls| !calls.is_empty()),
            "{operation} has a preview"
        );
    }
    // `notRun` is what does not end on its own: the dashboard server, and nothing else
    assert_eq!(fixture["notRun"], json!(["dashboard"]));
    for operation in harness::leaves_with_effect(&["destructive"])
        .iter()
        .map(|node| node["operation"].as_str().expect("operation"))
    {
        assert!(
            fixture["operations"][operation]["preview"].is_array(),
            "the destructive operation {operation} has a preview"
        );
    }
}

#[test]
fn atip_check_40_a_fixture_that_is_not_one_for_the_catalog_is_found() {
    let stale = |change: &dyn Fn(&mut Value)| {
        let mut fixture = committed();
        change(&mut fixture);
        problems(&fixture)
    };
    for (name, found) in [
        (
            "an operation the catalog lacks",
            stale(&|f| f["operations"]["finding.close"] = json!({})),
        ),
        (
            "a request under another operation",
            stale(&|f| {
                f["operations"]["query"]["ok"] =
                    json!([{ "operation": "status", "arguments": {} }]);
            }),
        ),
        (
            "an argument the operation does not take",
            stale(&|f| f["operations"]["query"]["ok"][0]["arguments"]["nosuch"] = json!(1)),
        ),
        (
            "an entry member the checker does not read",
            stale(&|f| f["operations"]["query"]["rejects"] = json!([])),
        ),
        (
            "a key the fixture does not use",
            stale(&|f| f["warnings"] = json!({})),
        ),
        (
            "a registry copied by hand",
            stale(&|f| {
                f["registry"] =
                    json!([{ "code": "INTERNAL", "refused": false, "retryable": false }]);
            }),
        ),
        (
            "domainRejects for an argument that is not there",
            stale(&|f| f["operations"]["query"]["domainRejects"]["nosuch"] = json!(["x"])),
        ),
        (
            "a setup request for an operation the catalog lacks",
            stale(&|f| f["setup"][1]["operation"] = json!("subject.new")),
        ),
    ] {
        assert!(!found.is_empty(), "{name} must be noticed");
    }
    assert_eq!(problems(&committed()), Vec::<String>::new());
}
