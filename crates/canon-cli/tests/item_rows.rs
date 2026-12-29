//! Entries of a JSON source that are built by the evidence of their scenarios (`canon-0-67-directives`, F4), through the real
//! binary. A test named `works_items_NN_…` proves the scenario `works.items.NN`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_cli::items::States;
use canon_cli::works::items::Items;
use canon_model::works_place::WorksNote;
use canon_model::{
    ChangeDecision, ChangeId, ChangeState, EvidenceAttachment, EvidenceRecord, EvidenceVerdict,
    ProjectId, RecordKind, ScenarioDecision, ScenarioId, ScenarioState, TaskId,
};
use canon_store::store::Store;
use chrono::SecondsFormat;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use works_shop::{
    envelope, git, review, said, served, ship, ship_at, ship_changes, shop, write, Shop,
};

const SETTINGS: &str = "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\n    - {id: research, json: research.json, list: /items, item: id, title: title, built_by: scenarios, scenarios: scenarios, open_while: lacks}\n";

const BRIEF: &str = ".canon/changes/add-login/brief.md";

/// A repository whose research entries are `entries`, with four scenarios of the change `add-login`, approved and shipped. None
/// is evidenced yet.
fn research(entries: &Value) -> Shop {
    let shop = unshipped(entries);
    ship(&shop);
    shop
}

/// [`research`] before its change ships.
fn unshipped(entries: &Value) -> Shop {
    let shop = shop();
    let repo = shop.repo();
    write(repo, "canon.yaml", SETTINGS);
    listed(&shop, entries);
    write(repo, BRIEF, "# Add login\n\n## Intent\n\nLogin.\n");
    features(&shop, ".canon/specs", ["add-login"; 4]);
    approved(&shop, "add-login");
    shop
}

/// Writes the four scenarios of the spec root at `root`, each of the change `changes` names, and syncs them.
fn features(shop: &Shop, root: &str, changes: [&str; 4]) {
    let made = r#"  # canon: {"schema":1,"at":"2026-12-01T00:00:00Z","actor":{"agent_id":"plan"}}"#;
    let scenarios: String = (1..)
        .zip(changes)
        .map(|(n, change)| {
            format!(
                "{made}\n  @subject:shop\n  @case:happy\n  @flow:{change}.F1\n  @auth.login.0{n}\n  Scenario: Sign-in {n}\n    Given a visitor\n    When they sign in\n    Then a session opens\n\n"
            )
        })
        .collect();
    write(
        shop.repo(),
        &format!("{root}/kind=feature/area=auth/login.feature"),
        &format!("Feature: auth login\n{made}\n\n{scenarios}"),
    );
    shop.ok("ada", &["inventory", "sync"]);
}

fn approved(shop: &Shop, change: &str) {
    let approved = ChangeState::new(
        envelope(
            RecordKind::ChangeState,
            "2026-12-02T00:00:00Z",
            "journey",
            "planner",
        ),
        ChangeId::parse(change).unwrap(),
        ChangeDecision::Approved,
        "go",
        Vec::new(),
        "Journey",
    );
    Store::new(shop.repo(), false).persist(&approved).unwrap();
}

fn listed(shop: &Shop, entries: &Value) {
    let document = json!({"items": entries});
    write(shop.repo(), "research.json", &document.to_string());
}

fn entry(id: u32, scenarios: &[&str]) -> Value {
    json!({"id": id, "title": format!("Entry {id}"), "scenarios": scenarios})
}

/// Records the implementer's evidence of the scenario `auth.login.0<n>` with `verdict` on `day` of December.
fn evidenced(shop: &Shop, n: u32, verdict: EvidenceVerdict, day: u32) {
    evidenced_as(shop, "implementer", n, verdict, day);
}

fn evidenced_as(shop: &Shop, role: &str, n: u32, verdict: EvidenceVerdict, day: u32) {
    let record = EvidenceRecord::new(
        envelope(
            RecordKind::Evidence,
            &format!("2026-12-{day:02}T00:00:00Z"),
            role,
            role,
        ),
        None,
        Some(ScenarioId::parse(format!("auth.login.0{n}")).unwrap()),
        None,
        verdict,
    )
    .with_project_id(ProjectId::parse("root").unwrap());
    Store::new(shop.repo(), false).persist(&record).unwrap();
}

/// Records faithful evidence of the scenario `auth.login.01` of the spec root `project` that binds the file at `path`.
fn bound(shop: &Shop, project: &str, task: Option<&str>, path: &str) {
    write(shop.repo(), path, "ok\n");
    let file = EvidenceAttachment {
        path: path.to_string(),
        sha256: format!("{:x}", Sha256::digest("ok\n")),
        format: None,
        case: None,
        outcome: None,
        test_file: None,
        test_symbol: None,
    };
    let record = EvidenceRecord::new(
        envelope(
            RecordKind::Evidence,
            "2026-12-03T00:00:00Z",
            "implementer",
            "implementer",
        ),
        task.map(|task| TaskId::parse(task).unwrap()),
        Some(ScenarioId::parse("auth.login.01").unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse(project).unwrap())
    .with_attachments(vec![file]);
    Store::new(shop.repo(), false).persist(&record).unwrap();
}

/// The scenario `auth.login.0<n>` evidenced and reviewed.
fn proven(shop: &Shop, n: u32) {
    evidenced(shop, n, EvidenceVerdict::Faithful, 3);
    review(shop, &format!("auth.login.0{n}"));
}

/// The person retires the scenario `auth.login.0<n>`, or puts `by` in its place.
fn closed(shop: &Shop, n: u32, by: &[u32]) {
    let id = |n: u32| ScenarioId::parse(format!("auth.login.0{n}")).unwrap();
    let decision = if by.is_empty() {
        ScenarioDecision::Retired
    } else {
        ScenarioDecision::Superseded
    };
    let state = ScenarioState::new(
        envelope(
            RecordKind::ScenarioState,
            "2026-12-05T00:00:00Z",
            "journey",
            "planner",
        ),
        ProjectId::parse("root").unwrap(),
        id(n),
        decision,
        "gone",
        Vec::new(),
        "Journey",
        by.iter().copied().map(id).collect(),
    );
    Store::new(shop.repo(), false).persist(&state).unwrap();
}

/// The work `id` about `item`, finished with code.
fn finished(shop: &Shop, id: &str, item: &str) {
    shop.record(
        id,
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": [item]}),
    );
    shop.record(
        id,
        2,
        &json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}]}),
    );
}

fn item(shop: &Shop, id: &str) -> Value {
    let data = shop.ok("ada", &["items", "list"]);
    let mut items = data["items"].as_array().unwrap().iter();
    let item = items.find(|item| item["id"] == id);
    item.unwrap_or_else(|| panic!("no {id} in {data}")).clone()
}

fn state(shop: &Shop, id: &str) -> String {
    item(shop, id)["state"].as_str().unwrap().to_string()
}

/// The ids of the scenarios `items list` puts below `id`.
fn below(shop: &Shop, id: &str) -> Vec<String> {
    let data = shop.ok("ada", &["items", "list", "--below", id]);
    let items = data["items"].as_array().unwrap().iter();
    items
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

fn scenario(n: u32) -> String {
    format!("scenario#root/auth.login.0{n}")
}

#[test]
fn works_items_04_a_setting_or_a_member_that_does_not_fit_is_refused_with_its_place() {
    let shop = research(&json!([entry(1, &["auth.login.01"])]));
    let source = |keys: &str| {
        format!("storage: {{ mode: local }}\nitems:\n  sources:\n    - {{id: research, {keys}}}\n")
    };
    let headings = "headings: \"docs/*.md\", ";
    let json_keys = "json: research.json, list: /items, ";
    let refused = |keys: &str, parts: &[&str]| {
        write(shop.repo(), "canon.yaml", &source(keys));
        let error = shop.refused("ada", &["items", "list"], "ITEM_SOURCE_INVALID");
        let message = error["message"].as_str().unwrap();
        for part in parts {
            assert!(message.contains(part), "{keys}: {part}: {message}");
        }
    };
    for key in ["built_by", "scenarios", "open_while"] {
        let value = if key == "built_by" {
            "scenarios"
        } else {
            "lacks"
        };
        refused(
            &format!("{headings}{key}: {value}"),
            &[&format!("items.sources[0]`.{key}")],
        );
    }
    refused(
        &format!("{json_keys}built_by: works"),
        &["items.sources[0]`.built_by", "`works`"],
    );
    let keys = format!("{json_keys}built_by: scenarios, scenarios: scenarios, open_while: lacks");
    for (member, value) in [
        ("scenarios", json!(4)),
        ("scenarios", json!(true)),
        ("scenarios", json!("auth.login.01")),
        ("scenarios", json!(["auth.login.01", 2])),
        ("lacks", json!(0)),
        ("lacks", json!(false)),
    ] {
        listed(&shop, &json!([{"id": 1, "title": "One", member: value}]));
        refused(&keys, &["research.json /items/0", &format!("`{member}`")]);
    }
}

#[test]
fn works_items_05_the_scenarios_an_entry_lists_are_below_it() {
    let shop = research(&json!([
        entry(1, &["auth.login.01", &scenario(2)]),
        entry(2, &[])
    ]));
    assert_eq!(below(&shop, "research#1"), [scenario(1), scenario(2)]);
    assert!(below(&shop, "research#2").is_empty());
    assert_eq!(item(&shop, &scenario(1))["above"], json!(["research#1"]));

    // with two roots of specs the short id says no root
    let roots = "specs:\n  roots:\n    - {id: root, root: .canon/specs}\n    - {id: web, root: web/specs}\n";
    write(shop.repo(), "canon.yaml", &format!("{SETTINGS}{roots}"));
    write(
        shop.repo(),
        "web/specs/kind=feature/area=web/page.feature",
        "Feature: web page\n\n  @web.page.01\n  Scenario: A page\n    Given a visitor\n",
    );
    assert_eq!(below(&shop, "research#1"), [scenario(2)]);
    let one = item(&shop, "research#1");
    assert_eq!(
        one["rowEvidence"]["unknownScenarios"],
        json!(["auth.login.01"]),
        "{one}"
    );
}

#[test]
fn works_items_06_an_entry_built_by_scenarios_stands_on_their_evidence_alone() {
    let shop = research(&json!([
        entry(1, &["auth.login.01", "auth.login.02"]),
        entry(2, &[])
    ]));
    for id in ["research#1", "research#2"] {
        finished(&shop, &id.replace("research#", "w"), id);
    }
    shop.record(
        "s1",
        1,
        &json!({"event": "open", "work_kind": "survey", "title": "t", "targets": ["standing#features"], "list": [{"id": "research#2"}]}),
    );
    shop.record(
        "s1",
        2,
        &json!({"event": "close", "results": [], "rows": [{"id": "research#2", "state": "done", "proof": "docs/found.md"}]}),
    );
    let two = item(&shop, "research#2");
    assert_eq!(
        (
            &two["state"],
            &two["grounds"],
            &two["rowEvidence"]["beside"]
        ),
        (
            &json!("open"),
            &Value::Null,
            &json!([{"kind": "work", "id": "w2"}, {"kind": "row", "work": "s1", "proof": "docs/found.md"}])
        )
    );
    proven(&shop, 1);
    assert_eq!(state(&shop, "research#1"), "open");
    proven(&shop, 2);
    let one = item(&shop, "research#1");
    assert_eq!(one["state"], "built", "{one}");
    let grounds: Vec<&Value> = one["grounds"].as_array().unwrap().iter().collect();
    assert_eq!(
        grounds.iter().map(|g| &g["id"]).collect::<Vec<_>>(),
        [&json!(scenario(1)), &json!(scenario(2))],
        "{one}"
    );
    assert_eq!(
        one["rowEvidence"]["beside"],
        json!([{"kind": "work", "id": "w1"}])
    );
    // the finished work ended long after the change shipped, and is no part of when the entry was built
    let items = Items::read(shop.repo()).unwrap();
    let states = States::read(shop.repo(), &items, &[]).unwrap();
    assert_eq!(
        states
            .built_at("research#1")
            .map(|at| at.to_rfc3339_opts(SecondsFormat::Secs, true))
            .as_deref(),
        Some("2026-12-04T00:00:00Z")
    );

    // without `built_by` the scenarios are one ground among the others
    let listed_only = SETTINGS.replace("built_by: scenarios, ", "");
    write(shop.repo(), "canon.yaml", &listed_only);
    assert_eq!(state(&shop, "research#2"), "built");
    assert_eq!(below(&shop, "research#1"), [scenario(1), scenario(2)]);
}

#[test]
fn works_items_07_the_last_evidence_of_each_role_decides() {
    let shop = research(&json!([entry(1, &["auth.login.01", "auth.login.02"])]));
    proven(&shop, 1);
    proven(&shop, 2);
    assert_eq!(state(&shop, "research#1"), "built");
    for (day, verdict) in [
        (10, EvidenceVerdict::Divergent),
        (12, EvidenceVerdict::NotApplicable),
    ] {
        evidenced(&shop, 2, verdict, day);
        review(&shop, "auth.login.02");
        assert_eq!(state(&shop, "research#1"), "open", "{verdict:?}");
        finished(&shop, &format!("w{day}"), "research#1");
        assert_eq!(state(&shop, "research#1"), "open", "{verdict:?}");
        evidenced(&shop, 2, EvidenceVerdict::Faithful, day + 1);
        review(&shop, "auth.login.02");
        assert_eq!(state(&shop, "research#1"), "built", "{verdict:?}");
    }
    // what one role said last stands, however late another role speaks
    for (role, day, verdict, wanted) in [
        ("tester", 20, EvidenceVerdict::Divergent, "open"),
        ("implementer", 21, EvidenceVerdict::Faithful, "open"),
        ("tester", 22, EvidenceVerdict::Faithful, "built"),
    ] {
        evidenced_as(&shop, role, 2, verdict, day);
        review(&shop, "auth.login.02");
        assert_eq!(state(&shop, "research#1"), wanted, "{role} {day}");
    }
}

#[test]
fn works_items_08_a_retired_scenario_is_left_out_and_a_successor_counts_for_a_superseded_one() {
    let shop = research(&json!([
        entry(1, &["auth.login.01", "auth.login.02", "auth.login.03"]),
        entry(2, &["auth.login.02"])
    ]));
    closed(&shop, 2, &[]);
    closed(&shop, 3, &[4]);
    proven(&shop, 1);
    assert_eq!(state(&shop, "research#1"), "open");
    proven(&shop, 4);
    let one = item(&shop, "research#1");
    assert_eq!(one["state"], "built", "{one}");
    assert_eq!(
        (
            &one["rowEvidence"]["retiredScenarios"],
            &one["rowEvidence"]["supersededScenarios"]
        ),
        (
            &json!([scenario(2)]),
            &json!([{"id": scenario(3), "by": [scenario(4)]}])
        )
    );
    assert_eq!(below(&shop, "research#1"), [scenario(1), scenario(4)]);
    // nothing is left below one whose only scenario is retired
    let two = item(&shop, "research#2");
    assert_eq!(two["state"], "open", "{two}");
    assert_eq!(two["rowEvidence"]["retiredScenarios"], json!([scenario(2)]));
}

#[test]
fn works_items_08_a_successor_counts_below_an_entry_renamed_since_a_brief_named_it() {
    let shop = unshipped(&json!([entry(1, &[])]));
    // only the first and the third scenario are of the change whose brief names the entry
    features(
        &shop,
        ".canon/specs",
        ["add-login", "sign-up", "add-login", "sign-up"],
    );
    approved(&shop, "sign-up");
    ship_changes(&shop, &["add-login", "sign-up"]);
    write(
        shop.repo(),
        BRIEF,
        "# Add login\n\nSource: research#1.\n\n## Intent\n\nLogin.\n",
    );
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "research"]);
    listed(&shop, &json!([entry(10, &[])]));
    shop.ok(
        "ada",
        &["items", "replace", "research#1", "--same", "research#10"],
    );
    closed(&shop, 3, &[4]);
    proven(&shop, 1);
    let renamed = item(&shop, "research#10");
    assert_eq!(
        (
            &renamed["state"],
            &renamed["rowEvidence"]["supersededScenarios"]
        ),
        (
            &json!("open"),
            &json!([{"id": scenario(3), "by": [scenario(4)]}])
        ),
        "{renamed}"
    );
    proven(&shop, 4);
    assert_eq!(state(&shop, "research#10"), "built");
}

#[test]
fn works_items_09_an_id_that_is_no_scenario_leaves_the_entry_open_and_is_named() {
    let shop = research(&json!([entry(1, &["auth.login.01", "auth.login.99"])]));
    proven(&shop, 1);
    let one = item(&shop, "research#1");
    assert_eq!(
        (&one["state"], &one["rowEvidence"]["unknownScenarios"]),
        (&json!("open"), &json!(["auth.login.99"]))
    );
    let advisory = |shop: &Shop| -> Vec<Value> {
        let out = shop.run("ada", &["gate", "check", "--json"]);
        let answer: Value =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", said(&out)));
        let violations = answer["data"]["violations"].to_string();
        assert!(!violations.contains("research"), "{violations}");
        let advisories = answer["data"]["advisories"].as_array().unwrap().iter();
        advisories
            .filter(|advisory| advisory["kind"] == "unknown_scenarios")
            .flat_map(|advisory| advisory["items"].as_array().unwrap().clone())
            .collect()
    };
    assert_eq!(advisory(&shop), [json!("research#1: auth.login.99")]);
    listed(&shop, &json!([entry(1, &["auth.login.01"])]));
    assert_eq!(state(&shop, "research#1"), "built");
    assert!(advisory(&shop).is_empty());
}

#[test]
fn works_items_10_an_entry_that_still_lacks_something_is_not_built() {
    let shop = research(&json!([entry(1, &["auth.login.01"])]));
    proven(&shop, 1);
    let lacking = |lacks: Value| {
        let mut one = entry(1, &["auth.login.01"]);
        one["lacks"] = lacks;
        listed(&shop, &json!([one]));
        item(&shop, "research#1")
    };
    for lacks in [json!("the error path"), json!(["errors"]), json!({"a": 1})] {
        let one = lacking(lacks.clone());
        assert_eq!(
            (&one["state"], &one["rowEvidence"]["stillOpen"]),
            (&json!("open"), &json!("lacks")),
            "{lacks}"
        );
    }
    for lacks in [Value::Null, json!(""), json!([]), json!({})] {
        let one = lacking(lacks.clone());
        assert_eq!(one["state"], "built", "{lacks}: {one}");
        assert_eq!(one["rowEvidence"], Value::Null, "{lacks}: {one}");
    }
    // without `built_by` a finished work does not build what still lacks something either
    let open_only = SETTINGS.replace("built_by: scenarios, scenarios: scenarios, ", "");
    write(shop.repo(), "canon.yaml", &open_only);
    finished(&shop, "w1", "research#1");
    let one = lacking(json!("the error path"));
    assert_eq!(
        (&one["state"], &one["rowEvidence"]["beside"]),
        (&json!("open"), &json!([{"kind": "work", "id": "w1"}]))
    );
    assert_eq!(lacking(json!(""))["state"], "built");
}

#[test]
fn works_items_11_a_brief_that_names_an_entry_puts_its_scenarios_below_it() {
    let shop = research(&json!([entry(1, &[]), entry(2, &[]), entry(3, &[])]));
    let settings =
        format!("{SETTINGS}    - {{id: notes, json: research.json, list: /items, item: id}}\n");
    write(shop.repo(), "canon.yaml", &settings);
    write(
        shop.repo(),
        BRIEF,
        "# Add login\n\nSource: the owner asks for `research#1`.\n\n## Intent\n\nresearch#3 is another matter.\n\n## Materials\n\n- research#2를 따른다 (notes#2)\n",
    );
    let all: Vec<String> = (1..=4).map(scenario).collect();
    assert_eq!(below(&shop, "research#1"), all);
    assert_eq!(below(&shop, "research#2"), all);
    assert!(below(&shop, "research#3").is_empty());
    assert!(below(&shop, "notes#2").is_empty());
    for n in 1..=4 {
        proven(&shop, n);
    }
    assert_eq!(state(&shop, "research#1"), "built");
    assert_eq!(state(&shop, "notes#2"), "open");

    // a renamed entry keeps what a brief said under its old id
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "research"]);
    listed(
        &shop,
        &json!([entry(10, &[]), entry(2, &[]), entry(3, &[])]),
    );
    shop.ok(
        "ada",
        &["items", "replace", "research#1", "--same", "research#10"],
    );
    assert_eq!(state(&shop, "research#10"), "built");
}

#[test]
fn works_items_11_only_a_particle_after_an_id_is_no_part_of_it() {
    let shop = research(&json!([]));
    let row = |id: &str| json!({"id": id, "title": id});
    listed(&shop, &json!([row("결제"), row("환불")]));
    write(
        shop.repo(),
        BRIEF,
        "# Add login\n\nSource: research#결제취소, research#환불에서도.\n\n## Intent\n\nLogin.\n",
    );
    // `결제취소` is another entry, which is gone; it is not `결제` with something written against it
    assert!(below(&shop, "research#결제").is_empty());
    let all: Vec<String> = (1..=4).map(scenario).collect();
    assert_eq!(below(&shop, "research#환불"), all);
}

#[test]
fn works_items_12_a_bound_file_that_is_gone_is_no_ground_when_its_record_names_a_task_too() {
    let shop = research(&json!([entry(1, &["auth.login.01"])]));
    bound(&shop, "root", Some("add-login#1"), "run.log");
    review(&shop, "auth.login.01");
    assert_eq!(state(&shop, "research#1"), "built");
    std::fs::remove_file(shop.repo().join("run.log")).unwrap();
    let one = item(&shop, "research#1");
    assert_eq!(
        (&one["state"], &one["rowEvidence"]["staleEvidence"]),
        (&json!("open"), &json!([scenario(1)])),
        "{one}"
    );
}

#[test]
fn works_items_12_a_scenario_is_not_stale_for_what_another_root_has_under_its_short_id() {
    let app = "scenario#app/auth.login.01";
    let shop = unshipped(&json!([entry(1, &[&scenario(1)]), entry(2, &[app])]));
    let roots = "specs:\n  roots:\n    - {id: root, root: .canon/specs}\n    - {id: app, root: app/specs}\n";
    write(shop.repo(), "canon.yaml", &format!("{SETTINGS}{roots}"));
    features(&shop, "app/specs", ["add-login"; 4]);
    ship(&shop);
    proven(&shop, 1);
    bound(&shop, "app", None, "app.log");
    shop.ok(
        "rev",
        &[
            "reviews",
            "scenario",
            "auth.login.01",
            "--actor",
            "rev",
            "--project",
            "app",
            "--original-spec-ref",
            "docs/design.md",
            "--role",
            "reviewer",
        ],
    );
    assert_eq!(
        (state(&shop, "research#1"), state(&shop, "research#2")),
        ("built".to_string(), "built".to_string())
    );
    std::fs::remove_file(shop.repo().join("app.log")).unwrap();
    assert_eq!(
        (state(&shop, "research#1"), state(&shop, "research#2")),
        ("built".to_string(), "open".to_string())
    );
}

#[test]
fn works_items_12_stale_evidence_is_no_ground_and_a_test_the_gate_only_misses_counts() {
    let shop = unshipped(&json!([entry(1, &["auth.login.01"])]));
    let repo = shop.repo();
    write(
        repo,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    );
    write(
        repo,
        "src/lib.rs",
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn auth_login_01_signs_in() {}\n}\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "the test"]);
    // what `evidence add` records is in the ledger at once
    write(
        repo,
        "canon.yaml",
        &format!("{SETTINGS}write:\n  promote: auto\n"),
    );
    write(
        repo,
        ".home/junit.xml",
        "<testsuites><testsuite name=\"demo\"><testcase classname=\"demo\" name=\"tests::auth_login_01_signs_in\"/></testsuite></testsuites>",
    );
    shop.ok(
        "impl",
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--report",
            "junit:.home/junit.xml",
            "--role",
            "implementer",
            "--actor",
            "impl",
        ],
    );
    review(&shop, "auth.login.01");
    ship(&shop);
    let one = item(&shop, "research#1");
    assert_eq!(
        (&one["state"], &one["rowEvidence"]),
        (&json!("built"), &Value::Null)
    );

    // the gate only says that the test is missing, so it counts
    write(repo, "src/lib.rs", "");
    let one = item(&shop, "research#1");
    assert_eq!(one["state"], "built", "{one}");
    let missing = one["rowEvidence"]["missingTests"][0].as_str().unwrap();
    assert!(
        missing.contains("tests::auth_login_01_signs_in"),
        "{missing}"
    );

    // and refuses it once the policy requires the test
    policy::put(repo, "lint:\n  rules:\n    test-missing: error\n");
    let one = item(&shop, "research#1");
    assert_eq!(
        (&one["state"], &one["rowEvidence"]["staleEvidence"]),
        (&json!("open"), &json!([scenario(1)])),
        "{one}"
    );
    // the scenario itself is judged as before
    assert_eq!(state(&shop, &scenario(1)), "built");

    // evidence of code that has moved on is stale too
    policy::put(repo, "lint:\n  rules:\n    evidence-stale: { level: error, options: { max_commits_behind: 0 } }\n");
    assert_eq!(state(&shop, "research#1"), "built");
    write(repo, "src/session.rs", "fn session() { }\n");
    git(repo, &["commit", "-qam", "moved on"]);
    assert_eq!(state(&shop, "research#1"), "open");
}

#[test]
fn works_items_13_milestones_the_list_and_a_work_follow_without_a_rule_of_their_own() {
    let shop = research(&json!([entry(1, &["auth.login.01"])]));
    write(
        shop.repo(),
        "spec/roadmap.json",
        &json!({"schemaVersion": 2, "milestones": [{"id": "m1", "title": "Research", "order": 1, "links": {"items": ["research#1"]}}]}).to_string(),
    );
    let milestone = || {
        let got = shop.ok("ada", &["milestones", "get", "m1"]);
        let all = shop.ok("ada", &["milestones", "list"]);
        let state = got["milestone"]["state"].clone();
        assert_eq!(all["milestones"][0]["state"], state, "{all}");
        state
    };
    finished(&shop, "w1", "research#1");
    assert_eq!(milestone(), "planned");
    assert_eq!(state(&shop, "research#1"), "open");
    let work = shop.ok("ada", &["works", "get", "w1"]);
    assert_eq!(work["about"], json!(["research#1"]), "{work}");
    proven(&shop, 1);
    assert_eq!(milestone(), "done");
    assert_eq!(state(&shop, "research#1"), "built");
    assert_eq!(shop.ok("ada", &["works", "get", "w1"]), work);
}

#[test]
fn works_list_03_an_entry_built_by_the_scenarios_that_shipped_since_is_done() {
    let shop = unshipped(&json!([entry(1, &["auth.login.01"])]));
    let id = shop.ok("ada", &["works", "open", "research#1", "--no-claim"])["id"].clone();
    let id = id.as_str().unwrap();
    proven(&shop, 1);
    ship_at(&shop, "2099-01-01T00:00:00Z");
    let shown = shop.ok("ada", &["works", "get", id]);
    assert_eq!(
        shown["alreadyDone"],
        json!({"answer": "yes", "by": [scenario(1)]}),
        "{shown:#}"
    );
}

#[test]
fn server_reads_09_an_answer_judged_by_the_age_of_a_record_says_nothing_of_what_it_stands_on() {
    let shop = unshipped(&json!([entry(1, &["auth.login.01"])]));
    let id = shop.ok("ada", &["works", "open", "research#1", "--no-claim"])["id"].clone();
    let id = id.as_str().unwrap();
    proven(&shop, 1);
    ship_at(&shop, "2099-01-01T00:00:00Z");
    let mut place = served(&shop, true);
    place["asks"] = json!(true);
    // the note a server gets with the answer, which it keeps only with a ground
    let write_stale = |field: &str| {
        let rule = format!("evidence-stale: {{ level: error, options: {{ {field} }} }}");
        write(
            shop.repo(),
            ".canon/policy.yaml",
            &format!("lint:\n  rules:\n    {rule}\n"),
        );
    };
    let has_ground = || {
        let out = shop
            .command("ada", &["works", "get", id, "--json"])
            .env("CANON_WORKS", place.to_string())
            .output()
            .unwrap();
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["data"]["alreadyDone"]["answer"], "yes", "{answer:#}");
        let mut stderr = String::from_utf8(out.stderr).unwrap();
        WorksNote::take(&mut stderr).unwrap().answer.is_some()
    };
    let flat = "max_commits_behind: 20";
    write_stale(flat);
    assert!(has_ground());
    let by_age = "max_commits_behind: { cel: \"age_days(record.at) > 9000 ? 0 : 20\" }";
    for field in [
        by_age,
        "surface_scoped: { cel: \"age_days(record.at) > 9000\" }",
    ] {
        write_stale(field);
        assert!(!has_ground(), "{field}");
    }
    // what was approved before still judges the records written under it
    for field in [by_age, flat] {
        write_stale(field);
        shop.ok("ada", &["policy", "approve", "--approver", "ada"]);
    }
    assert!(!has_ground(), "an earlier approval asks by the age");
}
