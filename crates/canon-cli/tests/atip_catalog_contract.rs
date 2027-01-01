#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

const COMMAND_TABLE: &str =
    include_str!("../../../.canon/changes/canon-0-49-atip-2/command-table.md");
fn call(repo: &Path, args: &[&str], exit: i32) -> Value {
    let output = hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn atip_claim20_01_the_live_catalog_matches_the_approved_command_table() {
    let dir = tempfile::tempdir().unwrap();
    let tree = call(dir.path(), &["schema"], 0);
    let mut operations = BTreeSet::new();
    let mut collections = BTreeSet::new();
    let mut singletons = BTreeSet::new();
    for row in COMMAND_TABLE.lines().filter(|line| line.starts_with("| ")) {
        let columns: Vec<_> = row.split('|').skip(1).map(str::trim).collect();
        let (id, kind) = if columns[0].parse::<u8>().is_ok() {
            (columns[3], columns[4])
        } else if columns[0].starts_with("`canon ") {
            (columns[1], columns[2])
        } else {
            continue;
        };
        let id = id.trim_matches('`');
        assert!(operations.insert(id), "duplicate {id}");
        if let Some((name, _)) = id.split_once('.') {
            match kind {
                "collection" => {
                    collections.insert(name);
                }
                "singleton" => {
                    singletons.insert(name);
                }
                _ => panic!("unexpected scope {kind} for {id}"),
            }
        }
    }
    // 0.56 added `briefs attribute` (`canon-0-56-self-approval`), which the 0.49 table cannot list.
    assert!(
        operations.insert("briefs.attribute"),
        "duplicate briefs.attribute"
    );
    // 0.58 added the `workflows` collection (`canon-0-58-workflow-step`).
    for id in [
        "workflows.check",
        "workflows.lock",
        "workflows.get",
        "workflows.status",
        "workflows.done",
        "workflows.skip",
        "workflows.judge",
        "workflows.verify",
    ] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    collections.insert("workflows");
    // 0.58 added `scenarios retire` and `scenarios supersede` (`canon-0-58-scenario-lifecycle`).
    for id in ["scenarios.retire", "scenarios.supersede"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.59 added `workflows waive` (`canon-0-59-workflow-gates`).
    assert!(
        operations.insert("workflows.waive"),
        "duplicate workflows.waive"
    );
    // 0.70 added `workflows unwaive` (`canon-0-70-waiver-reason`).
    assert!(
        operations.insert("workflows.unwaive"),
        "duplicate workflows.unwaive"
    );
    // 0.60 added `roadmap check` (`canon-0-60-roadmap-gates`).
    assert!(
        operations.insert("roadmap.check"),
        "duplicate roadmap.check"
    );
    collections.insert("roadmap");
    // 0.63 added `login` and `logout` (`canon-0-63-server`).
    for id in ["login", "logout"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.63 added what a server's callers read and write: whole changes, links, texts and files.
    for id in [
        "briefs.list",
        "changes.get",
        "changes.link",
        "changes.list",
        "changes.unlink",
        "files.get",
        "files.list",
        "files.put",
        "texts.get",
        "texts.list",
        "texts.put",
    ] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    collections.extend(["files", "texts"]);
    // 0.63 added `records missing` (`canon-0-63-1-records-host`).
    assert!(
        operations.insert("records.missing"),
        "duplicate records.missing"
    );
    collections.insert("records");
    // 0.64 added `items list`, `works` and the two commands a server runs for them (`canon-0-64-works`).
    for id in [
        "items.list",
        "works.ask",
        "works.block",
        "works.claim",
        "works.close",
        "works.get",
        "works.hand",
        "works.list",
        "works.look",
        "works.open",
        "works.release",
        "works.save",
        "works.search",
        "works.settle",
        "works.take-over",
        "works.wait",
        "works.withdraw",
        "works-backup",
        "works-import",
        "works-index",
    ] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    collections.extend(["items", "works"]);
    // 0.65 added `works describe` (`canon-0-65-moving-in`).
    assert!(
        operations.insert("works.describe"),
        "duplicate works.describe"
    );
    // 0.69 added `works searched` (`canon-0-69-leftover-works`).
    assert!(
        operations.insert("works.searched"),
        "duplicate works.searched"
    );
    // 0.76.2 added `works align` for direct milestone and off-roadmap alignment on open works.
    assert!(operations.insert("works.align"), "duplicate works.align");
    // 0.68 added `items replace`, `items defer` and `items mark` (`canon-0-66-milestones`).
    for id in ["items.replace", "items.defer", "items.mark"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.68 added `milestones list` and `milestones get` (`canon-0-66-milestones`).
    for id in ["milestones.list", "milestones.get"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    collections.insert("milestones");
    // 0.68 added `directives list`, `directives get` and `directives mark` (`canon-0-67-directives`).
    for id in ["directives.list", "directives.get", "directives.mark"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    collections.insert("directives");
    // 0.62 added `findings settle` (`canon-0-62-dangling-findings`) and `workflows retire` (`canon-0-62-workflow-retire`).
    for id in ["findings.settle", "workflows.retire"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.74 added `ci-runs add` (`canon-0-74-ci-run-staleness`).
    assert!(operations.insert("ci-runs.add"), "duplicate ci-runs.add");
    collections.insert("ci-runs");
    // 0.75 added `board` (`canon-0-75-board`).
    assert!(operations.insert("board"), "duplicate board");
    // 0.76 added `milestones reschedule`, `milestones health`, `graph audit` and `works calibrate` (`plan-graph-tracking`).
    for id in [
        "milestones.reschedule",
        "milestones.health",
        "graph.audit",
        "works.calibrate",
    ] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    singletons.insert("graph");
    // 0.77 added `docs check` and `reviews surface` (`exception-status-and-guards`).
    for id in ["docs.check", "reviews.surface"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    singletons.insert("docs");
    // 0.78 added `works settle-released`, `works verify` and `works report`.
    for id in ["works.settle-released", "works.verify", "works.report"] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.81 added `works check-dispatch`; 0.82 added `works check-directive`; 0.82.1 added `directives register`.
    for id in [
        "works.check-dispatch",
        "works.check-directive",
        "directives.register",
    ] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.83 added `directives migrate-links`, `scenarios amend`, and `workflows close`.
    for id in [
        "directives.migrate-links",
        "scenarios.amend",
        "workflows.close",
    ] {
        assert!(operations.insert(id), "duplicate {id}");
    }
    // 0.85.5 added `docs number`.
    assert!(operations.insert("docs.number"), "duplicate docs.number");
    assert_eq!(
        (operations.len(), collections.len(), singletons.len()),
        (163, 27, 7)
    );
    assert_eq!(
        tree["data"]["operations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|op| op["operation"].as_str().unwrap())
            .collect::<BTreeSet<_>>(),
        operations
    );
    let actual = tree["data"]["collections"].as_array().unwrap();
    for (singleton, expected) in [(false, collections), (true, singletons)] {
        assert_eq!(
            actual
                .iter()
                .filter(|row| row["singleton"].as_bool().unwrap_or(false) == singleton)
                .map(|row| row["collection"].as_str().unwrap())
                .collect::<BTreeSet<_>>(),
            expected
        );
    }
    assert_eq!(tree["data"]["arguments"].as_array().unwrap().len(), 33);
}

#[test]
fn atip_claim20_03_collection_verbs_cannot_be_change_ids() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    for id in [
        "approve", "check", "create", "defer", "drop", "get", "reopen",
    ] {
        let reply = call(
            repo,
            &[
                "changes",
                "create",
                "--actor",
                "test-author",
                "--session",
                "test-author-session",
                "--id",
                id,
                "--subject",
                "example",
                "--title",
                "Example",
            ],
            2,
        );
        assert_eq!(reply["error"]["code"], "INPUT_INVALID", "{reply}");
        assert_eq!(reply["error"]["reason"], "INVALID_VALUE", "{reply}");
        assert_eq!(reply["error"]["field"], "/id", "{reply}");
    }
    for args in [
        ["briefs", "get", "approve"],
        ["briefs", "check", "approve"],
        ["runs", "end", "diff"],
    ] {
        let reply = call(repo, &args, 2);
        assert_eq!(reply["error"]["code"], "INPUT_INVALID", "{reply}");
        assert_eq!(reply["error"]["field"], "/id", "{reply}");
    }
    let reply = call(repo, &["briefs"], 2);
    assert_eq!(reply["error"]["code"], "OPERATION_REQUIRED");
    assert_eq!(reply["meta"]["operation"], "briefs");
    assert_eq!(repo.read_dir().unwrap().count(), 0);
}

#[test]
fn atip_claim20_05_batch_output_schemas_declare_only_items() {
    let spec = canon_cli::spec::generate();
    let mut checked = false;
    for (id, operation) in canon_cli::spec::operations(&spec) {
        for output in operation["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|output| output["batch"] == true)
        {
            let name = output["schemaRef"]
                .as_str()
                .unwrap()
                .strip_prefix("#/schemas/")
                .unwrap();
            let schema = &canon_cli::spec::operation_schemas(&spec, id).unwrap()["schemas"][name];
            let properties = schema["properties"].as_object().unwrap();
            assert_eq!(
                properties.keys().map(String::as_str).collect::<Vec<_>>(),
                ["items"],
                "{id}: {name}"
            );
            checked = true;
        }
    }
    assert!(checked);
    let dir = tempfile::tempdir().unwrap();
    call(dir.path(), &["init"], 0);
    let reply = call(
        dir.path(),
        &[
            "features",
            "create",
            "--input",
            r#"[{"id":"auth.login","title":"Login"}]"#,
        ],
        0,
    );
    let output = reply["meta"]["output"].as_str().unwrap();
    let schema = serde_json::json!({"$ref": format!("#/schemas/{output}"), "schemas": canon_cli::spec::operation_schemas(&spec, "features.create").unwrap()["schemas"]});
    assert!(
        atip::schema::compile(&schema)
            .unwrap()
            .is_valid(&reply["data"]),
        "{reply}"
    );
    assert_eq!(
        reply["data"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["items"]
    );
}

#[test]
fn atip_claim20_06_legacy_input_names_and_invalid_numbers_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    for (args, reason, field) in [
        (
            &["briefs", "get", "a", "--input", r#"{"operands":["a"]}"#][..],
            "UNKNOWN_ARGUMENT",
            "/operands",
        ),
        (
            &[
                "divergences",
                "add",
                "auth.login.01",
                "--actor",
                "alice",
                "--input",
                r#"{"round":"1"}"#,
            ][..],
            "INVALID_VALUE",
            "/round",
        ),
        (
            &["findings", "list", "--input", r#"{"limit":5}"#][..],
            "CONTROL_IN_DOCUMENT",
            "/limit",
        ),
        (
            &[
                "divergences",
                "add",
                "auth.login.01",
                "--actor",
                "alice",
                "--round",
                "+1",
            ][..],
            "INVALID_VALUE",
            "/round",
        ),
        (
            &[
                "divergences",
                "add",
                "auth.login.01",
                "--actor",
                "alice",
                "--round",
                "01",
            ][..],
            "INVALID_VALUE",
            "/round",
        ),
        (
            &["search", "x", "--limit", "3"][..],
            "UNKNOWN_ARGUMENT",
            "/limit",
        ),
        (
            &["gate", "install-hooks", "--timeout", "30"][..],
            "UNKNOWN_ARGUMENT",
            "/timeout",
        ),
        (
            &["artifacts", "verify", "--full"][..],
            "UNKNOWN_ARGUMENT",
            "/full",
        ),
    ] {
        let reply = call(dir.path(), args, 2);
        assert_eq!(reply["error"]["code"], "INPUT_INVALID", "{reply}");
        assert_eq!(reply["error"]["reason"], reason, "{reply}");
        assert_eq!(reply["error"]["field"], field, "{reply}");
    }
}

#[test]
fn atip_claim20_12_the_envelope_schema_rejects_data_on_a_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let mut reply = call(dir.path(), &["nosuch"], 2);
    let problems = |answer: &Value| {
        atip::check::envelope_problems(&canon_cli::spec::projection().catalog, answer, None)
    };
    assert!(problems(&reply).is_empty());
    reply["data"] = serde_json::json!({"items": []});
    assert!(
        problems(&reply)
            .iter()
            .any(|problem| problem.contains("a refusal carries no data"))
    );
}

#[test]
fn ci_refusals_are_declared_by_evidence_add_all_only() {
    let dir = tempfile::tempdir().unwrap();
    let add = call(dir.path(), &["schema", "evidence.add"], 0);
    let add_all = call(dir.path(), &["schema", "evidence.add-all"], 0);
    for code in ["CI_ENV_REQUIRED", "CI_WORKTREE_CONFLICT"] {
        assert!(
            !add["data"]["errors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|error| error == code)
        );
        assert!(
            add_all["data"]["errors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|error| error == code)
        );
        let entry = call(dir.path(), &["schema", "--error", code], 0);
        assert!(
            entry["data"]["error"]["meaning"]
                .as_str()
                .unwrap()
                .contains("`evidence add-all --from-ci`")
        );
    }
}

fn assert_expected(op: &str, reply: &Value, reason: &str) {
    assert_eq!(reply["error"]["code"], "INPUT_INVALID", "{op}: {reply}");
    assert_eq!(reply["error"]["reason"], reason, "{op}: {reply}");
    assert_eq!(reply["error"]["refused"], true);
    let expected = canon_cli::spec::input_spec(op)
        .unwrap()
        .arguments
        .iter()
        .map(|arg| arg.name.as_str())
        .collect::<BTreeSet<_>>();
    let actual = reply["error"]["expected"]
        .as_array()
        .unwrap_or_else(|| panic!("{op}: no expected list in {reply}"))
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(expected, actual, "{op}");
}

#[test]
fn atip_claim20_10_unknown_and_missing_arguments_list_the_operations_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    for op in &canon_cli::spec::projection().operations {
        let mut args: Vec<_> = op.operation.split('.').collect();
        args.push("--unrecognized-claim20-option");
        assert_expected(&op.operation, &call(repo, &args, 2), "UNKNOWN_ARGUMENT");
    }
    assert_expected(
        "skills.get",
        &call(repo, &["skills", "get"], 2),
        "MISSING_ARGUMENT",
    );
    assert_expected(
        "export",
        &call(
            repo,
            &[
                "export",
                "--fields",
                "id",
                "--input",
                r#"[{"kind":"change"}]"#,
            ],
            2,
        ),
        "UNKNOWN_ARGUMENT",
    );
    call(repo, &["init"], 0);
    assert_expected(
        "evidence.add",
        &call(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                "x.y.01",
                "--class",
                "test-run",
                "--ref",
                "run",
            ],
            2,
        ),
        "MISSING_ARGUMENT",
    );
    assert_expected(
        "schema",
        &call(repo, &["schema", "evidence", "add"], 2),
        "UNKNOWN_ARGUMENT",
    );
}

#[test]
fn atip_claim20_15_discovery_refusals_identify_the_bad_request() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    for args in [&["briefs", "get", "--help"][..], &["--version"][..]] {
        let reply = call(repo, args, 2);
        assert_eq!(reply["error"]["code"], "INPUT_INVALID");
        assert_eq!(reply["error"]["field"], "");
        assert!(reply["error"]["hint"].is_object());
    }
    let reply = call(repo, &["skills", "get", "nosuch"], 2);
    assert_eq!(reply["error"]["code"], "SKILL_NOT_FOUND");
    assert_eq!(reply["error"]["field"], "/id");
    let reply = call(repo, &["schema", "evidence", "add"], 2);
    assert_eq!(reply["error"]["hint"]["operation"], "schema");
    assert_eq!(
        reply["error"]["hint"]["arguments"]["operation"],
        "evidence.add"
    );
    assert_expected("schema", &reply, "UNKNOWN_ARGUMENT");
    assert_eq!(repo.read_dir().unwrap().count(), 0);
}

const FIXTURE: &str = include_str!("atip/canon.fixture.json");
const CI: &str = include_str!("../../../.github/workflows/test.yml");

fn check_declaration(contract: &str, fixture: &str, ci: &str) -> Result<(), &'static str> {
    if contract != "atip/2" {
        return Err("constant");
    }
    let Ok(document) = serde_json::from_str::<Value>(fixture) else {
        return Err("fixture");
    };
    if fixture.contains("atip/1")
        || document["registry"] != "from-schema"
        || document["probe"]["operation"] != "status"
        || !document["operations"].is_object()
    {
        return Err("fixture");
    }
    if ci.contains("atip/1") || !ci.contains("ATIP 2.1 CLI L2") || !ci.contains("atip check --bin target/debug/canon --level L2 --jobs 4 --deep --fixture crates/canon-cli/tests/atip/canon.fixture.json") {
        return Err("CI");
    }
    Ok(())
}

#[test]
fn atip_claim20_19_the_declaration_fixture_and_ci_agree() {
    use canon_cli::json_out::{CONTRACT, DECLARED_MINOR};
    assert_eq!(DECLARED_MINOR, "2.1");
    assert_eq!(canon_cli::spec::LEVEL, atip::doc::Level::L2);
    assert_eq!(check_declaration(CONTRACT, FIXTURE, CI), Ok(()));
    let checker: Value =
        serde_json::from_str(include_str!("../../../tools/atip-check/package.json")).unwrap();
    assert_eq!(checker["dependencies"]["@monotide/atip-check"], "0.18.0");
    let lock = include_str!("../../../Cargo.lock");
    let atip = lock
        .split("[[package]]")
        .find(|package| package.contains("\nname = \"atip\"\n"))
        .unwrap();
    assert!(atip.contains("\nversion = \"0.20.1\"\n"));
    // Every place that names a version names the same two: the manifest, both lockfiles, the CI comment and the README.
    assert!(include_str!("../../../Cargo.toml").contains("\natip = \"0.20.1\"\n"));
    let bun_lock = include_str!("../../../tools/atip-check/bun.lock");
    assert!(
        bun_lock.contains("\"@monotide/atip-check\": \"0.18.0\"")
            && bun_lock.contains("@monotide/atip-check@0.18.0")
            && !bun_lock.contains("0.7.0")
    );
    assert!(CI.contains("@monotide/atip-check 0.18.0") && CI.contains("linked with atip 0.20.1"));
    let readme = include_str!("../../../README.md");
    assert!(
        readme.contains("`atip` crate at 0.20.1")
            && readme.contains("`@monotide/atip-check` 0.18.0")
    );
    assert!(
        atip.contains("\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n")
    );
}

#[test]
fn atip_claim20_20_a_leftover_atip_one_declaration_is_rejected() {
    assert_eq!(check_declaration("atip/1", FIXTURE, CI), Err("constant"));
    let fixture = FIXTURE.replace("\"from-schema\"", "\"atip/1\"");
    assert_eq!(check_declaration("atip/2", &fixture, CI), Err("fixture"));
    let ci = CI.replace("ATIP 2.1 CLI L2", "atip/1");
    assert_eq!(check_declaration("atip/2", FIXTURE, &ci), Err("CI"));
}

#[test]
fn atip_claim20_04_the_input_document_can_supply_repo_role_and_operands() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    call(repo, &["init"], 0);
    let path = repo.to_str().unwrap();
    call(
        repo,
        &[
            "subjects", "create", "--id", "example", "--domain", "core", "--title", "Example",
        ],
        0,
    );
    let document = serde_json::json!({"id": "example", "repo": path, "as": "planner"}).to_string();
    let argv = call(
        repo,
        &[
            "subjects", "get", "example", "--repo", path, "--as", "planner",
        ],
        0,
    );
    let input = call(repo, &["subjects", "get", "--input", &document], 0);
    assert_eq!(input["data"], argv["data"]);
    assert_eq!(input["meta"]["context"]["as"], "planner");
    assert_eq!(input["meta"]["operation"], "subjects.get");
    assert!(input["meta"].get("command").is_none());
}

#[test]
fn atip_claim20_07_a_successful_listing_returns_a_runnable_next_step() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let first = call(repo, &["skills", "list", "--limit", "1"], 0);
    assert_eq!(first["meta"]["operation"], "skills.list");
    assert!(first["meta"].get("command").is_none());
    let step = &first["meta"]["next"][0];
    assert!(
        atip::check::contract_problem(atip::schema::Shape::Step, step).is_none(),
        "{step}"
    );
    let argv = atip::Step::new(
        step["operation"].as_str().unwrap(),
        step["arguments"].as_object().unwrap().clone(),
    )
    .to_argv();
    let args: Vec<_> = argv
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != "--json")
        .collect();
    let second = call(repo, &args, 0);
    assert_ne!(
        first["data"]["items"][0]["id"],
        second["data"]["items"][0]["id"]
    );
}

#[test]
fn atip_claim20_11_registry_declares_outcomes_without_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let registry = call(dir.path(), &["schema", "--errors"], 0);
    let mut verdicts = BTreeSet::new();
    for row in registry["data"]["errors"].as_array().unwrap() {
        let code = row["code"].as_str().unwrap();
        assert!(
            !["USAGE", "UNKNOWN_COMMAND", "COMMAND_REQUIRED"].contains(&code),
            "{row}"
        );
        assert!(row.get("exit").is_none(), "{row}");
        assert!(row["refused"].is_boolean(), "{row}");
        if row["verdict"] == true {
            verdicts.insert(code);
        }
    }
    assert_eq!(
        verdicts,
        BTreeSet::from([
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
        ])
    );
    assert_eq!(
        call(dir.path(), &["briefs"], 2)["meta"]["operation"],
        "briefs"
    );
    assert!(
        call(dir.path(), &["nosuch"], 2)["meta"]
            .get("operation")
            .is_none()
    );
}

#[test]
fn atip_claim20_13_the_live_catalog_matches_the_generated_spec_and_filters_roles() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let spec = canon_cli::spec::generate();
    assert_eq!(
        call(repo, &["schema"], 0)["data"],
        *canon_cli::spec::tree(&spec).unwrap()
    );
    assert_eq!(
        call(repo, &["schema", "--errors"], 0)["data"],
        *canon_cli::spec::errors(&spec).unwrap()
    );
    assert_eq!(
        call(repo, &["schema", "changes.create"], 0)["data"],
        *canon_cli::spec::operation(&spec, "changes.create").unwrap()
    );
    let reviewer = call(repo, &["schema", "--as", "reviewer"], 0);
    let ids: BTreeSet<_> = reviewer["data"]["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| op["operation"].as_str().unwrap())
        .collect();
    let expected: BTreeSet<_> = canon_cli::spec::operations(&spec)
        .into_iter()
        .filter_map(|(id, doc)| {
            let roles = &doc["x-canon"]["roles"];
            (matches!(id, "schema" | "skills.list" | "skills.get")
                || roles == "all"
                || roles
                    .as_array()
                    .is_some_and(|roles| roles.iter().any(|role| role == "reviewer")))
            .then_some(id)
        })
        .collect();
    assert_eq!(ids, expected);
}
