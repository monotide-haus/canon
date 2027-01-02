//! `canon items replace`, `defer` and `mark`, and the six states `canon items list` gives, through the real binary.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use std::path::{Path, PathBuf};

use canon_cli::items::States;
use canon_cli::works::items::Items;
use canon_model::{
    ChangeDecision, ChangeId, ChangeState, EvidenceRecord, EvidenceVerdict, ItemEvent, ProjectId,
    RecordKind, ScenarioId, paths,
};
use canon_store::store::Store;
use chrono::SecondsFormat;
use serde_json::{Value, json};
use works_shop::{Shop, envelope, git, review, said, served, ship, ship_at, shop, write};

const LINES: &str = "kind=item_event";

/// The files of the lines, in path order.
fn files(repo: &Path) -> Vec<PathBuf> {
    let folder = repo.join(paths::LEDGER_DIR).join(LINES);
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    let mut files: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

/// Records a line another canon wrote.
fn line(shop: &Shop, seq: u32, said: &Value) {
    let mut event = json!({
        "schema": 1, "kind": "item_event", "at": "2026-12-20T10:00:00Z", "actor": {"agent_id": "ada"},
        "authority": "unapproved-policy", "event_id": ulid::Ulid::new().to_string(), "seq": seq
    });
    let members = said.as_object().unwrap().clone();
    event.as_object_mut().unwrap().extend(members);
    let event: ItemEvent = serde_json::from_value(event).unwrap();
    Store::new(shop.repo(), false).persist(&event).unwrap();
}

/// The error of a call that is refused and writes no line.
fn refused(shop: &Shop, args: &[&str], code: &str) -> Value {
    let before = files(shop.repo());
    let out = shop.run("ada", &[args, &["--json"]].concat());
    assert_eq!(out.status.code(), Some(2), "{args:?}: {}", said(&out));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["error"]["code"], code, "{args:?}: {answer:#}");
    assert_eq!(files(shop.repo()), before, "{args:?}");
    answer["error"].clone()
}

/// What a repeat answers: the first answer, marked as recorded before.
fn repeated(first: &Value) -> Value {
    let mut again = first.clone();
    again["unchanged"] = json!(true);
    again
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

/// The design after a rewrite: the login is a sign-in in two parts.
const REWRITTEN: &str = "# Shop {#shop}\n\n## Sign in {#sign-in}\n\n### Code {#code}\n\n### Link {#link}\n\n## Payment {#payment}\n";

/// A shop whose design is rewritten on a branch, so that `login` and `lockout` are gone.
fn rewritten() -> Shop {
    let shop = shop();
    git(shop.repo(), &["switch", "-qc", "design"]);
    write(shop.repo(), "docs/design.md", REWRITTEN);
    git(shop.repo(), &["add", "docs"]);
    git(shop.repo(), &["commit", "-qm", "rewrite"]);
    shop
}

#[test]
fn milestones_lines_10_an_item_that_left_the_files_gets_a_line_that_says_where_it_went() {
    let shop = rewritten();
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let said = shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--same",
            "design#sign-in",
        ],
    );
    assert_eq!(
        (&said["event"], &said["item"], &said["to"]),
        (
            &json!("same"),
            &json!("design#login"),
            &json!(["design#sign-in"])
        )
    );
    let [file] = files(shop.repo()).try_into().unwrap();
    let record: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        [
            &record["item"],
            &record["to"],
            &record["seq"],
            &record["code_commit"],
            &record["actor"]["agent_id"]
        ],
        [
            &json!("design#login"),
            &json!("design#sign-in"),
            &json!(1),
            &json!(commit),
            &json!("ada")
        ]
    );
    let name = file.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("design_login_"), "{name}");

    // the others in one go: split, changed into another, dropped for another
    let split = [
        "items",
        "replace",
        "design#lockout",
        "--split",
        "design#code",
        "--split",
        "design#link",
    ];
    assert_eq!(
        shop.ok("bo", &split)["to"],
        json!(["design#code", "design#link"])
    );
    // an id that is gone is in no list; a word about it is refused with where it leads
    let leads_to = || {
        let note = ["items", "mark", "design#lockout", "note", "--reason", "why"];
        let error = refused(&shop, &note, "ITEM_LINE_CONFLICT");
        error["message"].as_str().unwrap().to_string()
    };
    let said = leads_to();
    assert!(
        said.contains("is split into `design#code`, `design#link`"),
        "{said}"
    );
    // a later line wins, and every line stays
    let dropped = [
        "items",
        "replace",
        "design#lockout",
        "--dropped",
        "--decision",
        "#412",
        "--instead",
        "design#code",
    ];
    let dropped = shop.ok("cy", &dropped);
    assert_eq!(dropped["event"], "dropped");
    let said = leads_to();
    assert!(said.contains("is dropped for `design#code`"), "{said}");
    assert!(!said.contains("design#link"), "{said}");
    // each record says who wrote it, and on which commit
    let mut written: Vec<[Value; 3]> = files(shop.repo())
        .iter()
        .map(|file| {
            let record: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            [
                record["event"].clone(),
                record["actor"]["agent_id"].clone(),
                record["code_commit"].clone(),
            ]
        })
        .collect();
    written.sort_by_key(|[event, ..]| event.to_string());
    let by = |event: &str, who: &str| [json!(event), json!(who), json!(commit)];
    assert_eq!(
        written,
        [by("dropped", "cy"), by("same", "ada"), by("split", "bo")]
    );
    // when the section is in the file again, the list shows the state its last line gave it
    write(
        shop.repo(),
        "docs/design.md",
        &format!("{REWRITTEN}\n## Lockout {{#lockout}}\n"),
    );
    let listed = item(&shop, "design#lockout");
    assert_eq!(
        (&listed["state"], &listed["grounds"]),
        (
            &json!("dropped"),
            &json!([{"kind": "line", "id": dropped["id"], "event": "dropped"}])
        )
    );
}

#[test]
fn milestones_lines_11_a_line_that_nobody_could_follow_or_check_is_refused() {
    let shop = rewritten();
    let replace = |more: &[&'static str], code: &str| {
        refused(
            &shop,
            &[&["items", "replace", "design#login"], more].concat(),
            code,
        )
    };
    let missing = replace(&["--same", "design#nowhere"], "ITEM_NOT_FOUND");
    assert_eq!(missing["field"], "/same");
    let missing = replace(
        &[
            "--dropped",
            "--decision",
            "#1",
            "--instead",
            "design#nowhere",
        ],
        "ITEM_NOT_FOUND",
    );
    assert_eq!(missing["field"], "/instead");
    for decision in [
        "",
        "  ",
        "<decision>",
        "decision:<reference>",
        "decision:reference",
        "https://...",
        "because",
    ] {
        let given = format!("--decision={decision}");
        let args = ["items", "replace", "design#login", "--dropped", &given];
        assert_eq!(
            refused(&shop, &args, "INPUT_INVALID")["field"],
            "/decision",
            "{decision}"
        );
        let args = ["items", "mark", "design#payment", "changed", &given];
        refused(&shop, &args, "INPUT_INVALID");
    }
    // a word without what it needs
    replace(&["--dropped"], "INPUT_INVALID");
    replace(&["--split", "design#code"], "INPUT_INVALID");
    replace(&[], "INPUT_INVALID");
    replace(
        &["--same", "design#code", "--changed", "design#link"],
        "INPUT_INVALID",
    );

    // an id that is in no file, no line and not where the branch began
    let unknown = ["items", "replace", "design#never", "--same", "design#code"];
    assert_eq!(refused(&shop, &unknown, "ITEM_NOT_FOUND")["field"], "/item");
    for args in [
        &[
            "items",
            "defer",
            "design#never",
            "--until",
            "2099-01-01",
            "--reason",
            "later",
        ][..],
        &["items", "mark", "design#never", "note", "--reason", "why"],
        // it stood there once, and nobody said yet where it went
        &["items", "mark", "design#login", "note", "--reason", "why"],
    ] {
        refused(&shop, args, "ITEM_NOT_FOUND");
    }
    // what is said of an item is one of three words, each with what it needs and nothing of another
    for (args, field) in [
        (&["--reason", "why"][..], "/mark"),
        (&["note"], "/reason"),
        (
            &["note", "--reason", "why", "--decision", "#1"],
            "/decision",
        ),
        (&["changed"], "/decision"),
        (&["looked"], "/for"),
    ] {
        let args = [&["items", "mark", "design#payment"], args].concat();
        assert_eq!(refused(&shop, &args, "INPUT_INVALID")["field"], field);
    }
    let past = [
        "items",
        "defer",
        "design#payment",
        "--until",
        "2020-01-01",
        "--reason",
        "later",
    ];
    assert_eq!(
        refused(&shop, &past, "ITEM_DATE_INVALID")["field"],
        "/until"
    );
}

#[test]
fn milestones_lines_12_a_line_that_leads_back_is_refused_until_the_old_item_is_said_to_be_back() {
    let shop = shop();
    write(shop.repo(), "docs/more.md", "## Sign in {#sign-in}\n");
    let replace = |from: &'static str, to: &'static str| ["items", "replace", from, "--same", to];
    shop.ok("ada", &replace("design#login", "design#sign-in"));
    let back = replace("design#sign-in", "design#login");
    let error = refused(&shop, &back, "ITEM_LINE_CONFLICT");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("canon items replace design#login --same design#login"),
        "{hint}"
    );
    shop.ok("ada", &replace("design#login", "design#login"));
    shop.ok("ada", &back);
    // an item does not become itself with another meaning
    let itself = [
        "items",
        "replace",
        "design#payment",
        "--changed",
        "design#payment",
    ];
    refused(&shop, &itself, "ITEM_LINE_CONFLICT");
    // a part may keep the id
    let part = [
        "items",
        "replace",
        "design#payment",
        "--split",
        "design#payment",
        "--split",
        "design#shop",
    ];
    shop.ok("ada", &part);
}

#[test]
fn milestones_lines_14_a_source_that_leaves_the_settings_is_dropped_in_one_line() {
    let shop = shop();
    let one = shop.opened("ada", &["design#login"]);
    git(shop.repo(), &["switch", "-qc", "design"]);
    write(shop.repo(), "canon.yaml", "storage: { mode: local }\n");
    let drop = |source: &'static str| {
        [
            "items",
            "replace",
            "--source",
            source,
            "--dropped",
            "--decision",
            "decision:77",
        ]
    };
    refused(&shop, &drop("screens"), "ITEM_NOT_FOUND");
    let said = shop.ok("ada", &drop("design"));
    assert_eq!(
        (&said["event"], &said["source"], &said["item"]),
        (&json!("source_dropped"), &json!("design"), &Value::Null)
    );
    assert_eq!(said["works"][0]["id"], json!(one));
    // it stands alone: an item and a source are not named together
    let both = [&drop("design")[..], &["design#login"]].concat();
    refused(&shop, &both, "INPUT_INVALID");
}

#[test]
fn milestones_lines_17_the_same_key_records_one_line_and_another_call_with_it_is_refused() {
    let shop = shop();
    let note = |reason: &'static str| {
        [
            "items",
            "mark",
            "design#shop",
            "note",
            "--reason",
            reason,
            "--idempotency-key",
            "k1",
        ]
    };
    let first = shop.ok("ada", &note("it only explains"));
    let again = shop.ok("ada", &note("it only explains"));
    assert_eq!(again, first);
    assert_eq!(files(shop.repo()).len(), 1);
    refused(&shop, &note("another reason"), "IDEMPOTENCY_KEY_CONFLICT");
    // what the lines say counts when the note of the key was lost
    std::fs::remove_dir_all(shop.repo().join(".canon/migrate/idempotency")).unwrap();
    assert_eq!(shop.ok("ada", &note("it only explains")), repeated(&first));
    assert_eq!(files(shop.repo()).len(), 1);
    // without a key a second call is a second line
    for _ in 0..2 {
        shop.ok("ada", &note("it only explains")[..6]);
    }
    assert_eq!(files(shop.repo()).len(), 3);
}

#[test]
fn milestones_lines_17_a_repeat_on_a_server_finds_its_line_and_records_nothing() {
    let shop = shop();
    let mut place = served(&shop, true);
    let args = [
        "items",
        "defer",
        "design#payment",
        "--until",
        "2099-01-31",
        "--reason",
        "later",
        "--idempotency-key",
        "k1",
    ];
    let first = shop.on_server(&place, "ada", &args);
    assert_eq!(first["ok"], true, "{first}");
    place["repeat"] = json!(true);
    let again = shop.on_server(&place, "ada", &args);
    assert_eq!(again["data"], repeated(&first["data"]), "{again}");
    assert_eq!(files(shop.repo()).len(), 1);
}

#[test]
fn milestones_lines_20_and_21_a_changed_item_names_its_works_scenarios_and_milestones_and_whoever_works_on_it_looks_again()
 {
    let shop = shop();
    write(
        shop.repo(),
        ".canon/changes/add-login/brief.md",
        "# Add login\n\nSource: [Login](docs/design.md#login)\n\n## Intent\n\nLogin.\n",
    );
    write(
        shop.repo(),
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\n  @flow:add-login.F1\n  @auth.login.01\n  Scenario: A valid sign-in opens a session\n    Given a visitor\n",
    );
    write(
        shop.repo(),
        "spec/roadmap.json",
        r#"{"milestones": [{"id": "m1", "links": {"items": ["design#login"]}}, {"id": "m2", "links": {"items": "design#login"}}, {"id": "m3"}]}"#,
    );
    let work = shop.opened("ada", &["design#login"]);
    shop.opened("bo", &["design#payment"]);
    let mark = |more: &[&str]| -> Vec<String> {
        [&["items", "mark", "design#login"], more]
            .concat()
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    let call = |who: &str, args: &[String]| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        shop.ok(who, &args)
    };
    let said = call("cy", &mark(&["changed", "--decision", "acme/shop#12"]));
    let scenario = "scenario#root/auth.login.01";
    assert_eq!(
        (
            &said["works"][0]["id"],
            &said["works"][1],
            &said["scenarios"],
            &said["milestones"]
        ),
        (
            &json!(work),
            &Value::Null,
            &json!([scenario]),
            &json!(["m1"])
        )
    );
    let listed = item(&shop, "design#login");
    assert_eq!(
        listed["notLookedAtSince"],
        json!([{"kind": "work", "id": work}, {"kind": "scenario", "id": scenario}])
    );
    assert_eq!(listed["state"], "in_work");
    // nobody else looks at a work somebody holds, and no work about something else is looked at for it
    let looked = mark(&["looked", "--for", &work]);
    let theirs: Vec<&str> = looked.iter().map(String::as_str).collect();
    let error = shop.refused("bo", &theirs, "WORK_HOLD_CONFLICT");
    assert_eq!(error["field"], "/for");
    refused(
        &shop,
        &["items", "mark", "design#payment", "looked", "--for", &work],
        "WORK_NOT_FOUND",
    );
    call("ada", &looked);
    assert_eq!(
        item(&shop, "design#login")["notLookedAtSince"],
        json!([{"kind": "scenario", "id": scenario}])
    );
    // once nobody holds it, anybody may
    call("cy", &mark(&["changed", "--decision", "acme/shop#13"]));
    shop.ok("ada", &["works", "release", &work]);
    call("bo", &looked);
    assert_eq!(
        item(&shop, "design#login")["notLookedAtSince"],
        json!([{"kind": "scenario", "id": scenario}])
    );
}

#[test]
fn milestones_lines_01_each_word_shows_in_the_state_with_the_line_it_stands_on() {
    let shop = shop();
    let defer = |item: &'static str| {
        [
            "items",
            "defer",
            item,
            "--until",
            "2099-01-31",
            "--reason",
            "after the release",
        ]
    };
    let line_of =
        |said: &Value, event: &str| json!([{"kind": "line", "id": said["id"], "event": event}]);
    let put_off = shop.ok("ada", &defer("design#login"));
    let listed = item(&shop, "design#login");
    assert_eq!(listed["state"], "deferred");
    assert_eq!(
        listed["grounds"],
        json!([{"kind": "line", "id": put_off["id"], "event": "deferred", "until": "2099-01-31"}])
    );
    // a work that opens on it takes it up again
    let work = shop.opened("ada", &["design#login"]);
    let listed = item(&shop, "design#login");
    assert_eq!(
        (&listed["state"], &listed["grounds"]),
        (&json!("in_work"), &json!([{"kind": "work", "id": work}]))
    );
    let dropped = shop.ok(
        "bo",
        &[
            "items",
            "replace",
            "design#login",
            "--dropped",
            "--decision",
            "3f2a91bc",
        ],
    );
    assert_eq!(dropped["works"][0]["id"], json!(work));
    let listed = item(&shop, "design#login");
    assert_eq!(
        (&listed["state"], &listed["grounds"]),
        (&json!("dropped"), &line_of(&dropped, "dropped"))
    );
    // a word that would change nothing is refused with the one that has to come first
    refused(&shop, &defer("design#login"), "ITEM_LINE_CONFLICT");
    shop.ok(
        "bo",
        &["items", "replace", "design#login", "--same", "design#login"],
    );
    assert_eq!(state(&shop, "design#login"), "in_work");

    let note = shop.ok(
        "ada",
        &[
            "items",
            "mark",
            "design#shop",
            "note",
            "--reason",
            "it only explains",
        ],
    );
    assert_eq!(
        item(&shop, "design#shop")["grounds"],
        line_of(&note, "note")
    );
    for (wanted, ids) in [
        ("note", json!(["design#shop"])),
        ("in_work", json!(["design#login"])),
        ("deferred", json!([])),
        ("dropped", json!([])),
    ] {
        let data = shop.ok("ada", &["items", "list", "--item-state", wanted]);
        let found: Vec<&Value> = data["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| &item["id"])
            .collect();
        assert_eq!(json!(found), ids, "{wanted}");
    }
}

#[test]
fn milestones_lines_02_a_deferral_that_ran_out_leaves_the_item_open() {
    let shop = shop();
    line(
        &shop,
        1,
        &json!({"event": "deferred", "item": "design#login", "until": "2026-01-31", "reason": "later"}),
    );
    let listed = item(&shop, "design#login");
    assert_eq!(
        (&listed["state"], &listed["grounds"]),
        (&json!("open"), &Value::Null)
    );
}

#[test]
fn milestones_lines_03_a_built_item_with_a_new_open_work_is_in_work_and_a_new_name_keeps_what_was_built()
 {
    let shop = shop();
    let build = |id: &str, item: &str, seq: u32| {
        shop.record(
            id,
            seq,
            &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": [item]}),
        );
        shop.record(
            id,
            seq + 1,
            &json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}]}),
        );
    };
    build("w1", "design#login", 1);
    assert_eq!(
        item(&shop, "design#login")["grounds"],
        json!([{"kind": "work", "id": "w1"}])
    );
    write(
        shop.repo(),
        "docs/more.md",
        "## Sign in {#sign-in}\n\n## Other {#other}\n",
    );
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--same",
            "design#sign-in",
        ],
    );
    let listed = item(&shop, "design#sign-in");
    assert_eq!(
        (&listed["state"], &listed["grounds"]),
        (&json!("built"), &json!([{"kind": "work", "id": "w1"}]))
    );
    shop.record(
        "w2",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": ["design#sign-in"]}),
    );
    assert_eq!(state(&shop, "design#sign-in"), "in_work");

    // what became another item is to be looked at again, and is not done
    build("w3", "design#payment", 1);
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#payment",
            "--changed",
            "design#other",
        ],
    );
    let listed = item(&shop, "design#other");
    assert_eq!(
        (&listed["state"], &listed["notLookedAtSince"]),
        (&json!("open"), &json!([{"kind": "work", "id": "w3"}]))
    );
}

#[test]
fn milestones_lines_16_an_id_a_source_has_retired_hands_its_results_on_until_a_line_says_otherwise()
{
    let shop = shop();
    write(
        shop.repo(),
        "canon.yaml",
        "storage: { mode: local }\nitems:\n  sources:\n    - {id: screens, json: docs/screens.json, list: /screens, retired: old}\n",
    );
    write(
        shop.repo(),
        "docs/screens.json",
        r#"{"screens": [{"id": "sign-in"}, {"id": "help"}], "old": {"login": "sign-in", "about": null}}"#,
    );
    shop.record(
        "w1",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": ["screens#login"]}),
    );
    shop.record(
        "w1",
        2,
        &json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}]}),
    );
    assert_eq!(state(&shop, "screens#sign-in"), "built");
    // nobody can put off what is not built any more, and a retired id is an old id a line may speak of
    let later = [
        "items",
        "defer",
        "screens#about",
        "--until",
        "2099-01-31",
        "--reason",
        "later",
    ];
    refused(&shop, &later, "ITEM_LINE_CONFLICT");
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "screens#login",
            "--changed",
            "screens#help",
        ],
    );
    assert_eq!(state(&shop, "screens#sign-in"), "open");
    let help = item(&shop, "screens#help");
    assert_eq!(
        help["notLookedAtSince"],
        json!([{"kind": "work", "id": "w1"}])
    );
}

#[test]
fn milestones_lines_04_of_two_surveys_the_row_of_the_last_one_counts() {
    let shop = shop();
    let survey = |id: &str, day: u32, state: &str| {
        let list = json!([{"id": "design#login"}, {"id": "scenario#root/auth.login.01"}, {"id": "standing#tests"}]);
        shop.record(id, 1, &json!({"event": "open", "work_kind": "survey", "title": "t", "targets": ["standing#features"], "list": list}));
        let rows: Vec<Value> = [
            "design#login",
            "scenario#root/auth.login.01",
            "standing#tests",
        ]
        .into_iter()
        .map(|row| match state {
            "open" => json!({"id": row, "state": state}),
            _ => json!({"id": row, "state": state, "proof": "docs/found.md"}),
        })
        .collect();
        shop.record(
            id,
            2,
            &json!({"event": "close", "at": format!("2026-12-{day}T10:00:00Z"), "results": [], "rows": rows}),
        );
    };
    write(
        shop.repo(),
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\n  @auth.login.01\n  Scenario: A valid sign-in opens a session\n    Given a visitor\n",
    );
    survey("w9", 10, "done");
    let listed = item(&shop, "design#login");
    assert_eq!(
        (&listed["state"], &listed["grounds"]),
        (
            &json!("built"),
            &json!([{"kind": "row", "work": "w9", "proof": "docs/found.md"}])
        )
    );
    // a scenario and a standing subject are found by their rows too
    assert_eq!(state(&shop, "scenario#root/auth.login.01"), "built");
    assert_eq!(state(&shop, "standing#tests"), "built");
    survey("w2", 11, "open");
    assert_eq!(state(&shop, "design#login"), "open");
    survey("w1", 12, "done");
    assert_eq!(state(&shop, "design#login"), "built");
    // "not applicable" shows nothing that was built
    survey("w0", 13, "not_applicable");
    assert_eq!(state(&shop, "design#login"), "open");
}

/// Records the survey `id`, which found the login of the design built by `src/session.rs` as `commit` had it.
fn survey_login(shop: &Shop, id: &str, day: u32, commit: &str) {
    let at = format!("2026-12-{day}T10:00:00Z");
    let list = json!([{"id": "design#login"}]);
    shop.record(id, 1, &json!({"event": "open", "work_kind": "survey", "title": "t", "targets": ["standing#features"], "list": list}));
    let rows = json!([{"id": "design#login", "state": "done", "proof": "read: session.rs:1"}]);
    shop.record(id, 2, &json!({"event": "close", "at": at, "results": [], "rows": rows, "as_of": {"commit": commit, "at": at}}));
}

#[test]
fn works_items_15_a_surveyed_section_whose_code_changed_alone_is_out_of_step() {
    let shop = shop();
    let commit = |message: &str| {
        git(shop.repo(), &["add", "docs", "src"]);
        git(shop.repo(), &["commit", "-qm", message]);
    };
    let head = || git(shop.repo(), &["rev-parse", "HEAD"]);
    let apart = || {
        let listed = shop.ok("ada", &["items", "list", "--out-of-step"]);
        listed["items"].as_array().unwrap().clone()
    };
    survey_login(&shop, "w1", 10, &head());
    assert!(apart().is_empty());

    write(shop.repo(), "src/session.rs", "fn session() { open() }\n");
    commit("the code alone");
    let found = apart();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(
        found[0]["design"],
        json!({"progress": "built", "codeChanged": ["src/session.rs"]})
    );
    let board = shop.ok("ada", &["board"]);
    assert_eq!(board["design"]["codeChangedSince"], 1);

    // whoever changed the text as well worked on both
    let design = std::fs::read_to_string(shop.repo().join("docs/design.md")).unwrap();
    let written = design.replace("{#login}\n", "{#login}\n\nA sign-in opens a session.\n");
    write(shop.repo(), "docs/design.md", &written);
    commit("the text too");
    assert!(apart().is_empty());

    // the next survey starts again from its own commit
    survey_login(&shop, "w2", 11, &head());
    write(shop.repo(), "src/session.rs", "fn session() {}\n");
    commit("the code again");
    assert_eq!(apart().len(), 1);

    // a section added below it, and another name of the file, leave its own text as it was
    let below = written.replace(
        "opens a session.\n",
        "opens a session.\n\n### Codes {#codes}\n",
    );
    assert_ne!(below, written);
    write(shop.repo(), "docs/design.md", &below);
    commit("a section below");
    assert_eq!(apart().len(), 1);
    write(shop.repo(), "docs/design.md", &written);
    git(shop.repo(), &["mv", "docs/design.md", "docs/shop.md"]);
    commit("another name");
    assert_eq!(apart().len(), 1);
}

#[test]
fn works_items_17_a_built_section_whose_text_was_changed_is_listed_until_somebody_looked() {
    let shop = shop();
    let finish = |id: &str, kind: &str, day: u32, result: &Value| {
        let about = json!({"event": "open", "at": format!("2026-12-{day}T08:00:00Z"), "work_kind": kind, "title": "t", "targets": ["design#login"]});
        shop.record(id, 1, &about);
        shop.record(id, 2, &json!({"event": "close", "at": format!("2026-12-{day}T09:00:00Z"), "results": [result]}));
    };
    let apart = || {
        let listed = shop.ok("ada", &["items", "list", "--out-of-step"]);
        listed["items"].as_array().unwrap().clone()
    };
    finish(
        "w1",
        "build",
        10,
        &json!({"row": "code", "commit": "3f2a91bc"}),
    );
    assert!(apart().is_empty());

    finish(
        "w2",
        "documentation",
        11,
        &json!({"row": "text", "commit": "4f2a91bc"}),
    );
    let found = apart();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["state"], "built");
    let wrote = json!([{"kind": "work", "id": "w2"}]);
    assert_eq!(
        found[0]["design"],
        json!({"progress": "built", "textAhead": wrote})
    );
    let board = shop.ok("ada", &["board"]);
    assert_eq!(board["design"]["textChangedSince"], 1);
    assert_eq!(board["design"]["outOfStep"][0]["id"], "design#login");

    let head = git(shop.repo(), &["rev-parse", "HEAD"]);
    survey_login(&shop, "w3", 12, &head);
    assert!(apart().is_empty());

    let mut mark = vec!["items", "mark", "design#login", "changed"];
    mark.extend(["--decision", "decision:login-steps"]);
    shop.ok("ada", &mark);
    let found = apart();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["design"]["textAhead"][0]["kind"], "line");

    let later = json!({"event": "open", "at": "2099-01-01T08:00:00Z", "work_kind": "build", "title": "t", "targets": ["design#login"]});
    shop.record("w4", 1, &later);
    shop.record("w4", 2, &json!({"event": "close", "at": "2099-01-01T09:00:00Z", "results": [{"row": "code", "commit": "5f2a91bc"}]}));
    assert!(apart().is_empty());
}

#[test]
fn works_items_16_a_commit_that_does_not_read_is_named_and_lists_no_section() {
    let shop = shop();
    let gone = "0".repeat(40);
    survey_login(&shop, "w1", 10, &gone);
    write(shop.repo(), "src/session.rs", "fn session() { open() }\n");
    git(shop.repo(), &["commit", "-qam", "the code alone"]);
    let listed = shop.ok("ada", &["items", "list", "--out-of-step"]);
    assert_eq!(listed["items"], json!([]));
    let unread = listed["notCompared"][0]["reason"].as_str().unwrap();
    assert!(unread.contains(&gone), "{unread}");
    let board = shop.ok("ada", &["board"]);
    assert_eq!(board["design"]["codeChangedSince"], 0);
    assert!(board["unread"].to_string().contains(&gone), "{board:#}");

    // what a record holds there never reaches git as an option
    survey_login(&shop, "w2", 11, "--output=taken");
    let listed = shop.ok("ada", &["items", "list", "--out-of-step"]);
    let unread = listed["notCompared"][0]["reason"].as_str().unwrap();
    assert!(unread.contains("no full commit id"), "{unread}");
    let mut files = std::fs::read_dir(shop.repo()).unwrap();
    assert!(files.all(|file| {
        !file
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("taken")
    }));
}

/// The scenarios of the change `add-login`, whose brief links the login of the design: `count` of them, each with evidence, and
/// the change approved. None is reviewed yet and nothing shipped.
fn with_scenarios(count: u32) -> Shop {
    let shop = shop();
    let repo = shop.repo();
    write(
        repo,
        ".canon/changes/add-login/brief.md",
        "# Add login\n\nSource: [Login](docs/design.md#login)\n\n## Intent\n\nLogin.\n",
    );
    let made = r#"  # canon: {"schema":1,"at":"2026-12-01T00:00:00Z","actor":{"agent_id":"plan"}}"#;
    let scenarios: String = (1..=count)
        .map(|n| {
            format!(
                "{made}\n  @subject:shop\n  @case:happy\n  @flow:add-login.F1\n  @auth.login.0{n}\n  Scenario: Sign-in {n}\n    Given a visitor\n    When they sign in\n    Then a session opens\n\n"
            )
        })
        .collect();
    write(
        repo,
        ".canon/specs/kind=feature/area=auth/login.feature",
        &format!("Feature: auth login\n{made}\n\n{scenarios}"),
    );
    shop.ok("ada", &["inventory", "sync"]);
    let store = Store::new(repo, false);
    for n in 1..=count {
        let record = EvidenceRecord::new(
            envelope(
                RecordKind::Evidence,
                "2026-12-03T00:00:00Z",
                "impl",
                "implementer",
            ),
            None,
            Some(ScenarioId::parse(format!("auth.login.0{n}")).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("root").unwrap());
        store.persist(&record).unwrap();
    }
    let approved = ChangeState::new(
        envelope(
            RecordKind::ChangeState,
            "2026-12-02T00:00:00Z",
            "journey",
            "planner",
        ),
        ChangeId::parse("add-login").unwrap(),
        ChangeDecision::Approved,
        "go",
        Vec::new(),
        "Journey",
    );
    store.persist(&approved).unwrap();
    shop
}

#[test]
fn milestones_lines_05_a_section_is_built_when_every_scenario_right_below_it_is_proven_reviewed_and_shipped()
 {
    let shop = with_scenarios(2);
    review(&shop, "auth.login.01");
    // proven and reviewed, and not shipped
    assert_eq!(state(&shop, "scenario#root/auth.login.01"), "open");
    ship(&shop);
    let built = item(&shop, "scenario#root/auth.login.01");
    assert_eq!(built["state"], "built");
    assert_eq!(built["grounds"][0]["kind"], "scenario");
    assert!(
        built["grounds"][0]["evidence"].as_str().unwrap().len() > 8,
        "{built}"
    );
    // one of the two is not reviewed
    assert_eq!(state(&shop, "scenario#root/auth.login.02"), "open");
    assert_eq!(state(&shop, "design#login"), "open");
    review(&shop, "auth.login.02");
    let section = item(&shop, "design#login");
    assert_eq!(section["state"], "built");
    assert_eq!(section["grounds"].as_array().unwrap().len(), 2, "{section}");
    // only what lies right below it counts
    assert_eq!(state(&shop, "design#shop"), "open");
}

#[test]
fn milestones_lines_06_a_section_that_moved_keeps_the_scenarios_whose_brief_links_its_old_place() {
    let shop = with_scenarios(1);
    let repo = shop.repo();
    review(&shop, "auth.login.01");
    ship(&shop);
    let scenario = "scenario#root/auth.login.01";
    let is_built = |id: &str| {
        let section = item(&shop, id);
        assert_eq!(section["state"], "built", "{section}");
        assert_eq!(section["grounds"][0]["id"], scenario, "{section}");
    };
    is_built("design#login");
    // into another file, under the same id
    write(repo, "docs/design.md", "# Shop {#shop}\n");
    write(repo, "docs/more.md", "## Login {#login}\n");
    is_built("design#login");
    // under another name, which a line says
    line(
        &shop,
        1,
        &json!({"event": "same", "item": "design#login", "to": "design#sign-in"}),
    );
    write(repo, "docs/more.md", "## Sign in {#sign-in}\n");
    is_built("design#sign-in");
    // out of the folder the settings name
    write(
        repo,
        "canon.yaml",
        "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"design/*.md\"}\n",
    );
    write(repo, "design/more.md", "## Sign in {#sign-in}\n");
    std::fs::remove_file(repo.join("docs/design.md")).unwrap();
    is_built("design#sign-in");
    // and is named when the item means something else
    let changed = shop.ok(
        "ada",
        &[
            "items",
            "mark",
            "design#sign-in",
            "changed",
            "--decision",
            "#7",
        ],
    );
    assert_eq!(changed["scenarios"], json!([scenario]));
    assert_eq!(
        item(&shop, "design#sign-in")["notLookedAtSince"],
        json!([{"kind": "scenario", "id": scenario}])
    );
}

#[test]
fn milestones_lines_13_a_word_about_an_id_that_went_elsewhere_is_refused_with_the_id_it_has_now() {
    let shop = shop();
    write(
        shop.repo(),
        "docs/more.md",
        "## Sign in {#sign-in}\n\n## Code {#code}\n\n## Link {#link}\n",
    );
    let went = |item: &str, more: &[&str]| {
        shop.ok("ada", &[&["items", "replace", item], more].concat());
    };
    let refusals = |item: &str| -> Vec<String> {
        let later = ["--until", "2099-01-31", "--reason", "later"];
        [
            [&["items", "defer", item][..], &later].concat(),
            vec!["items", "mark", item, "note", "--reason", "why"],
            vec!["items", "mark", item, "changed", "--decision", "#1"],
            vec!["items", "mark", item, "looked", "--for", "w1"],
        ]
        .iter()
        .map(|args| {
            let error = refused(&shop, args, "ITEM_LINE_CONFLICT");
            assert_eq!(error["field"], "/item");
            error["message"].as_str().unwrap().to_string()
        })
        .collect()
    };
    went("design#login", &["--same", "design#sign-in"]);
    // a later word about the new id was lost under one about the old
    shop.ok(
        "ada",
        &["items", "mark", "design#sign-in", "note", "--reason", "why"],
    );
    for said in refusals("design#login") {
        assert!(said.contains("`design#sign-in`"), "{said}");
    }
    assert_eq!(state(&shop, "design#sign-in"), "note");
    went("design#payment", &["--changed", "design#link"]);
    for said in refusals("design#payment") {
        assert!(said.contains("`design#link`"), "{said}");
    }
    went(
        "design#lockout",
        &["--split", "design#code", "--split", "design#link"],
    );
    for said in refusals("design#lockout") {
        assert!(
            said.contains("`design#code`") && said.contains("`design#link`"),
            "{said}"
        );
    }
    went("design#shop", &["--dropped", "--decision", "#2"]);
    for said in refusals("design#shop") {
        assert!(said.contains("dropped"), "{said}");
    }
}

#[test]
fn milestones_lines_04_the_last_row_counts_under_whichever_name_a_survey_had_the_item() {
    let shop = shop();
    write(shop.repo(), "docs/more.md", "## Sign in {#sign-in}\n");
    let survey = |id: &str, day: u32, item: &str, state: &str| {
        let row = match state {
            "open" => json!({"id": item, "state": state}),
            _ => json!({"id": item, "state": state, "proof": "docs/found.md"}),
        };
        shop.record(id, 1, &json!({"event": "open", "work_kind": "survey", "title": "t", "targets": ["standing#features"], "list": [{"id": item}]}));
        shop.record(
            id,
            2,
            &json!({"event": "close", "at": format!("2026-12-{day}T10:00:00Z"), "results": [], "rows": [row]}),
        );
    };
    line(
        &shop,
        1,
        &json!({"event": "same", "item": "design#login", "to": "design#sign-in"}),
    );
    survey("w1", 10, "design#login", "open");
    survey("w2", 11, "design#login", "done");
    assert_eq!(state(&shop, "design#sign-in"), "built");
    survey("w3", 12, "design#sign-in", "open");
    assert_eq!(state(&shop, "design#sign-in"), "open");
}

#[test]
fn milestones_lines_15_a_dropped_source_drops_what_is_gone_and_nothing_that_stands_in_the_design() {
    let shop = shop();
    let settings = std::fs::read_to_string(shop.repo().join("canon.yaml")).unwrap();
    let drop = [
        "items",
        "replace",
        "--source",
        "design",
        "--dropped",
        "--decision",
        "#1",
    ];
    let error = refused(&shop, &drop, "ITEM_LINE_CONFLICT");
    assert_eq!(error["field"], "/source");
    write(shop.repo(), "canon.yaml", "storage: { mode: local }\n");
    shop.ok("ada", &drop);
    // the source comes back with another design
    write(shop.repo(), "canon.yaml", &settings);
    write(shop.repo(), "docs/design.md", "# Kiosk {#kiosk}\n");
    assert_eq!(state(&shop, "design#kiosk"), "open");
    shop.ok(
        "ada",
        &[
            "items",
            "defer",
            "design#kiosk",
            "--until",
            "2099-01-31",
            "--reason",
            "later",
        ],
    );
    assert_eq!(state(&shop, "design#kiosk"), "deferred");
    // what is gone stays dropped
    let gone = ["items", "mark", "design#login", "note", "--reason", "why"];
    let error = refused(&shop, &gone, "ITEM_LINE_CONFLICT");
    assert!(
        error["message"].as_str().unwrap().contains("dropped"),
        "{error}"
    );
}

#[test]
fn milestones_lines_18_an_item_that_left_the_default_branch_is_found_where_the_range_begins() {
    let shop = shop();
    let repo = shop.repo();
    write(repo, "docs/design.md", REWRITTEN);
    git(repo, &["add", "docs"]);
    git(repo, &["commit", "-qm", "rewrite on the default branch"]);
    let replace = [
        "items",
        "replace",
        "design#login",
        "--same",
        "design#sign-in",
    ];
    let error = refused(&shop, &replace, "ITEM_NOT_FOUND");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("--diff <base>..<head>"), "{hint}");
    let within = |range: &'static str| [&replace[..], &["--diff", range]].concat();
    let error = refused(&shop, &within("no-such..HEAD"), "GATE_DIFF_INVALID");
    assert_eq!(error["field"], "/diff");
    refused(&shop, &within("HEAD..HEAD"), "ITEM_NOT_FOUND");
    let said = shop.ok("ada", &within("HEAD~1..HEAD"));
    assert_eq!(
        (&said["event"], &said["item"]),
        (&json!("same"), &json!("design#login"))
    );
}

#[test]
fn milestones_lines_22_a_part_that_keeps_the_id_of_what_was_split_is_looked_at_again_too() {
    let shop = shop();
    write(shop.repo(), "docs/more.md", "## Link {#link}\n");
    shop.record(
        "w1",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": ["design#login"]}),
    );
    shop.record(
        "w1",
        2,
        &json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}]}),
    );
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--split",
            "design#login",
            "--split",
            "design#link",
        ],
    );
    let work = json!([{"kind": "work", "id": "w1"}]);
    for part in ["design#login", "design#link"] {
        assert_eq!(item(&shop, part)["notLookedAtSince"], work, "{part}");
    }
    // it has no other name, so a word about it is taken
    shop.ok(
        "ada",
        &["items", "mark", "design#login", "looked", "--for", "w1"],
    );
    assert_eq!(item(&shop, "design#login")["notLookedAtSince"], Value::Null);
}

#[test]
fn milestones_lines_07_a_repository_without_lines_answers_as_before() {
    let shop = shop();
    let listed = item(&shop, "design#login");
    assert_eq!(
        listed,
        json!({
            "id": "design#login", "source": "design", "title": "Login", "above": ["design#shop"],
            "path": "docs/design.md", "line": 3, "state": "open", "design": {"progress": "unchecked"}
        })
    );
    assert!(!shop.repo().join(paths::LEDGER_DIR).join(LINES).exists());
}

#[test]
fn milestones_lines_08_a_line_that_does_not_read_is_named_and_hides_no_other() {
    let shop = shop();
    shop.ok(
        "ada",
        &["items", "mark", "design#shop", "note", "--reason", "why"],
    );
    let folder = shop.repo().join(paths::LEDGER_DIR).join(LINES);
    std::fs::write(folder.join("design_x_y_00000000.json"), "{}").unwrap();
    let data = shop.ok("ada", &["items", "list"]);
    assert!(
        data["notCompared"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("design_x_y"),
        "{data}"
    );
    assert_eq!(state(&shop, "design#shop"), "note");
}

#[test]
fn milestones_lines_19_a_line_git_would_ignore_is_refused_with_the_rule_to_change() {
    let shop = shop();
    write(shop.repo(), ".gitignore", ".canon/ledger/*\n");
    let args = ["items", "mark", "design#shop", "note", "--reason", "why"];
    let error = refused(&shop, &args, "WORK_RECORD_CONFLICT");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(hint.contains(paths::ITEM_EVENTS_KEPT), "{hint}");
}

/// Counted by the binary itself: a clock would tell the machine, not the command.
#[test]
fn milestones_lines_09_opening_a_work_reads_no_line_however_many_there_are() {
    let shop = shop();
    for n in 0..30 {
        line(
            &shop,
            n + 1,
            &json!({"event": "note", "item": "design#shop", "reason": "why"}),
        );
    }
    let folder = shop.repo().join(paths::LEDGER_DIR).join(LINES);
    let counts = shop.repo().join(".home/reads");
    let read = |args: &[&str]| {
        let _ = std::fs::remove_file(&counts);
        std::fs::create_dir_all(counts.parent().unwrap()).unwrap();
        let out = shop
            .command("ada", args)
            .env("CANON_TEST_READS_UNDER", folder.canonicalize().unwrap())
            .env("CANON_TEST_READS_TO", &counts)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", said(&out));
        let text = std::fs::read_to_string(&counts).unwrap();
        text.lines()
            .map(|line| line.rsplit(' ').next().unwrap().parse::<usize>().unwrap())
            .sum::<usize>()
    };
    assert_eq!(read(&["works", "open", "design#login"]), 0);
    assert_eq!(read(&["works", "list"]), 0);
    assert_eq!(
        read(&["items", "list"]),
        30,
        "the count sees the files that are read"
    );
}

/// [`States::built_at`] of `id`, as the parts of canon that ask when something was built get it.
fn built_at(shop: &Shop, id: &str) -> Option<String> {
    let items = Items::read(shop.repo()).unwrap();
    let states = States::read(shop.repo(), &items, &[]).unwrap();
    states
        .built_at(id)
        .map(|at| at.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// The work `id` about `item`, finished on `day` of December with code.
fn finished(shop: &Shop, id: &str, item: &str, day: u32) {
    shop.record(
        id,
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": [item]}),
    );
    shop.record(
        id,
        2,
        &json!({"event": "close", "at": format!("2026-12-{day:02}T10:00:00Z"), "results": [{"row": "code", "commit": "3f2a91bc"}]}),
    );
}

#[test]
fn an_item_was_built_when_the_last_work_that_delivered_ended() {
    let shop = shop();
    assert_eq!(built_at(&shop, "design#login"), None);
    finished(&shop, "w1", "design#login", 10);
    finished(&shop, "w2", "design#login", 12);
    finished(&shop, "w3", "design#login", 11);
    assert_eq!(
        built_at(&shop, "design#login").as_deref(),
        Some("2026-12-12T10:00:00Z")
    );
    // one that is at it again is not built
    shop.record(
        "w4",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "targets": ["design#login"]}),
    );
    assert_eq!(built_at(&shop, "design#login"), None);
}

#[test]
fn a_scenario_keeps_the_time_its_change_shipped_when_it_is_evidenced_again() {
    let shop = with_scenarios(1);
    review(&shop, "auth.login.01");
    let scenario = "scenario#root/auth.login.01";
    assert_eq!(built_at(&shop, scenario), None);
    ship(&shop);
    let shipped = Some("2026-12-04T00:00:00Z".to_string());
    assert_eq!(built_at(&shop, scenario), shipped);
    assert_eq!(built_at(&shop, "design#login"), shipped);

    let again = EvidenceRecord::new(
        envelope(
            RecordKind::Evidence,
            "2026-12-20T00:00:00Z",
            "impl",
            "implementer",
        ),
        None,
        Some(ScenarioId::parse("auth.login.01").unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse("root").unwrap());
    Store::new(shop.repo(), false).persist(&again).unwrap();
    review(&shop, "auth.login.01");
    assert_eq!(state(&shop, "design#login"), "built");
    assert_eq!(built_at(&shop, "design#login"), shipped);

    // the later of a work and a shipped change is when the last of it came about
    finished(&shop, "w1", "design#login", 3);
    assert_eq!(built_at(&shop, "design#login"), shipped);
    finished(&shop, "w2", "design#login", 24);
    assert_eq!(
        built_at(&shop, "design#login").as_deref(),
        Some("2026-12-24T10:00:00Z")
    );
}

#[test]
fn the_row_of_a_survey_says_no_time_of_building() {
    let shop = shop();
    shop.record(
        "s1",
        1,
        &json!({"event": "open", "work_kind": "survey", "title": "t", "targets": ["standing#features"], "list": [{"id": "design#login"}]}),
    );
    shop.record(
        "s1",
        2,
        &json!({"event": "close", "at": "2026-12-10T10:00:00Z", "results": [], "rows": [{"id": "design#login", "state": "done", "proof": "docs/found.md"}]}),
    );
    assert_eq!(state(&shop, "design#login"), "built");
    assert_eq!(built_at(&shop, "design#login"), None);
}

#[test]
fn a_renamed_item_keeps_its_time_and_a_split_one_has_none() {
    let shop = shop();
    finished(&shop, "w1", "design#login", 10);
    finished(&shop, "w2", "design#payment", 11);
    write(
        shop.repo(),
        "docs/design.md",
        "# Shop {#shop}\n\n## Sign in {#sign-in}\n\n## Card {#card}\n\n## Cash {#cash}\n",
    );
    line(
        &shop,
        1,
        &json!({"event": "same", "item": "design#login", "to": "design#sign-in"}),
    );
    line(
        &shop,
        2,
        &json!({"event": "split", "item": "design#payment", "to": ["design#card", "design#cash"]}),
    );
    let ten = Some("2026-12-10T10:00:00Z".to_string());
    assert_eq!(built_at(&shop, "design#sign-in"), ten);
    for part in ["design#card", "design#cash"] {
        assert_eq!(built_at(&shop, part), None, "{part}");
    }
    // the same id with another meaning is still what was built then
    line(
        &shop,
        3,
        &json!({"event": "changed", "item": "design#sign-in", "decision": "#2"}),
    );
    assert_eq!(built_at(&shop, "design#sign-in"), ten);
}

/// Proves the scenario `directives.items.03`; it is here for the scenarios this file makes.
#[test]
fn directives_items_03_a_directive_is_done_when_the_change_of_a_scenario_ships_after_the_line() {
    let settle = [
        "directives",
        "mark",
        "41",
        "settled",
        "--into",
        "scenario#root/auth.login.01",
    ];
    let state =
        |shop: &Shop| shop.ok("ada", &["directives", "get", "41"])["directive"]["state"].clone();
    let shop = with_scenarios(1);
    review(&shop, "auth.login.01");
    shop.ok("ada", &settle);
    assert_eq!(state(&shop), "settled");
    ship_at(&shop, &chrono::Utc::now().to_rfc3339());
    assert_eq!(state(&shop), "done");

    // one that shipped before stays settled, however often it is evidenced and reviewed again
    let shop = with_scenarios(1);
    review(&shop, "auth.login.01");
    ship(&shop);
    let line = shop.ok("ada", &settle);
    assert_eq!(
        line["builtBefore"],
        json!(["scenario#root/auth.login.01"]),
        "{line:#}"
    );
    let now = chrono::Utc::now().to_rfc3339();
    let again = EvidenceRecord::new(
        envelope(RecordKind::Evidence, &now, "impl", "implementer"),
        None,
        Some(ScenarioId::parse("auth.login.01").unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse("root").unwrap());
    Store::new(shop.repo(), false).persist(&again).unwrap();
    review(&shop, "auth.login.01");
    assert_eq!(state(&shop), "settled");
}
