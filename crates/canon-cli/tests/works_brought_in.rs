//! Bringing in the works of another tool, and the works of a repository without code, through the real binary.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::paths;
use serde_json::{Value, json};
use works_shop::*;

const WORK: &str = "acme/work";
const ELSEWHERE: &str = "acme/elsewhere";

/// An open work that bo holds since long ago, under the number 7.
fn held(id: &str) -> Value {
    json!({
        "id": id, "formerIds": [format!("{id}-old"), format!("{id}-older")], "title": format!("The work {id}"),
        "openedAt": "2026-11-01T10:00:00.123Z", "forRepositories": [ELSEWHERE], "receiver": "bo",
        "holder": {"actor": "bo", "session": "session-of-bo", "number": 7, "seenAt": "2026-11-05T10:00:00.456Z"},
        "shifts": 3, "draft": {"by": "bo", "at": "2026-11-05T09:00:00Z", "text": "  half\n\ndone \n"},
        "brief": {"from": "ada", "at": "2026-11-02T10:00:00Z", "text": "go on\n"},
        "asks": [{"whom": "the owner", "note": "which one?", "at": "2026-11-03T10:00:00Z"}],
        "waits": [{"what": "the release", "until": "2026-11-20"}, {"what": "the review"}],
        "directives": ["41"], "branches": ["acme/elsewhere:feat/login"]
    })
}

fn released(id: &str) -> Value {
    json!({
        "id": id, "title": "Let go of", "openedAt": "2026-11-01T10:00:00Z", "forRepositories": [], "lastNumber": 4,
        "released": {"at": "2026-11-04T10:00:00Z", "note": "the day is over"}, "brief": {"from": "ada", "to": "cy", "at": "2026-11-02T10:00:00Z", "text": "go on"},
        "receiver": "cy"
    })
}

fn finished(id: &str) -> Value {
    json!({
        "id": id, "title": "Lantern repair", "openedAt": "2026-10-01T10:00:00Z", "forRepositories": [ELSEWHERE], "lastNumber": 2,
        "ended": {"at": "2026-10-04T10:00:00Z", "how": "closed", "reason": "it shines", "results": ["acme/elsewhere#12"]}
    })
}

fn without(mut line: Value, field: &str) -> Value {
    line.as_object_mut().unwrap().remove(field);
    line
}

fn with(mut line: Value, field: &str, value: Value) -> Value {
    line[field] = value;
    line
}

/// The arguments that bring in `lines`.
fn bring<'a>(shop: &Shop, file: &'a str, lines: &[Value]) -> [&'a str; 3] {
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    write(shop.repo(), file, &(text.join("\n") + "\n"));
    ["works-import", "--file", file]
}

const FILE: &str = ".home/works.ndjson";

fn brought_in(lines: &[Value]) -> Shop {
    let shop = shop();
    let report = shop.ok("importer", &bring(&shop, FILE, lines));
    assert_eq!(report["added"], lines.len(), "{report}");
    shop
}

fn draft(shop: &Shop) -> String {
    shop.list("draft", ["further".to_string()])
}

/// The problems of a file that is kept out, as (line, field).
fn problems(shop: &Shop, more: &[&str], lines: &[Value]) -> Vec<(u64, String)> {
    let before = shop.records();
    let out = shop.run(
        "importer",
        &[&bring(shop, FILE, lines)[..], more, &["--json"]].concat(),
    );
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["error"]["code"], "WORKS_IMPORT_FAILED", "{answer:#}");
    assert_eq!(answer["data"]["added"], 0);
    assert_eq!(shop.records(), before);
    let problems = answer["data"]["problems"].as_array().unwrap();
    assert!(
        problems
            .iter()
            .all(|one| !one["reason"].as_str().unwrap().is_empty())
    );
    problems
        .iter()
        .map(|one| {
            (
                one["line"].as_u64().unwrap(),
                one["field"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn works_movein_01_one_wrong_line_keeps_the_whole_file_out_and_each_is_named_with_its_field() {
    let shop = shop();
    let own_words = with(
        held("w5"),
        "asks",
        json!([{"whom": "the owner", "quote": "do it"}]),
    );
    let lines = [
        held("w1"),
        without(held("w2"), "title"),
        with(held("w3"), "originQuote", json!("do it")),
        with(held("w4"), "private", json!(true)),
        own_words,
        without(released("w6"), "lastNumber"),
        with(held("w7"), "ended", finished("x")["ended"].clone()),
        with(released("w8"), "formerIds", json!(["w1-old"])),
        with(held("w9"), "directives", json!(["please do it"])),
        with(held("w10"), "openedAt", json!("yesterday")),
        with(held("w11"), "receiver", Value::Null),
    ];
    let expected: Vec<(u64, String)> = [
        (2, "title"),
        (3, "originQuote"),
        (4, "private"),
        (5, "asks.0.quote"),
        (6, "lastNumber"),
        (7, "ended"),
        (8, "formerIds.0"),
        (9, "directives.0"),
        (10, "openedAt"),
        (11, "receiver"),
    ]
    .map(|(line, field)| (line, field.to_string()))
    .into();
    assert_eq!(problems(&shop, &["--dry-run"], &lines), expected);
    assert_eq!(problems(&shop, &[], &lines), expected);

    write(shop.repo(), FILE, "{\"id\": \"w1\"\nno json\n");
    let out = shop.run("importer", &["works-import", "--file", FILE]);
    assert!(
        said(&out).contains("line 2: it is no JSON"),
        "{}",
        said(&out)
    );
}

#[test]
fn works_movein_02_the_same_file_again_adds_nothing_and_another_content_names_what_differs() {
    let lines = [held("w1"), released("w2"), finished("w3")];
    let shop = shop();
    let preview = shop.ok(
        "importer",
        &[&bring(&shop, FILE, &lines)[..], &["--dry-run"]].concat(),
    );
    assert_eq!(preview["added"], 3);
    assert!(shop.records().is_empty());

    let report = shop.ok("importer", &bring(&shop, FILE, &lines));
    let counted = json!({
        "works": 3, "open": 2, "held": 1, "drafts": 1, "asks": 1, "waits": 2, "added": 3, "same": 0, "sha256": preview["sha256"]
    });
    assert_eq!(report, counted);
    let before = shop.records();
    for more in [&["--dry-run"][..], &[]] {
        let again = shop.answer(
            "importer",
            &[&bring(&shop, FILE, &lines)[..], more].concat(),
        );
        assert_eq!(
            (&again["data"]["added"], &again["data"]["same"]),
            (&json!(0), &json!(3))
        );
        assert_eq!(again["data"]["unchanged"], true, "{again:#}");
    }
    assert_eq!(shop.records(), before);

    let other = with(
        with(held("w1"), "title", json!("Another")),
        "shifts",
        json!(4),
    );
    let wrong = problems(&shop, &[], &[other, released("w9")]);
    assert_eq!(wrong, [(1, "title".to_string()), (1, "shifts".to_string())]);
    let mut other = held("w1");
    other["holder"]["number"] = json!(8);
    other["draft"]["text"] = json!("done");
    let wrong = problems(&shop, &[], &[other]);
    assert_eq!(
        wrong,
        [
            (1, "holder.number".to_string()),
            (1, "draft.text".to_string())
        ]
    );
    let wrong = problems(&shop, &[], &[without(held("w1"), "holder")]);
    assert_eq!(
        wrong,
        [(1, "lastNumber".to_string())],
        "a line that is wrong in itself says that first"
    );
    let taken = with(released("w9"), "formerIds", json!(["w1-old", "w3"]));
    let wrong = problems(&shop, &[], &[taken]);
    assert_eq!(
        wrong,
        [
            (1, "formerIds.0".to_string()),
            (1, "formerIds.1".to_string())
        ]
    );
}

#[test]
fn works_movein_03_the_holder_goes_on_with_its_number_and_the_one_before_cannot_save() {
    let shop = brought_in(&[held("w1")]);
    let work = shop.ok("cy", &["works", "get", "w1"]);
    let holder = json!({
        "actor": "bo", "session": "session-of-bo", "number": 7, "since": "2026-11-02T10:00:00Z", "seen": "2026-11-05T10:00:00Z", "silent": true
    });
    assert_eq!(
        work["holder"], holder,
        "not whoever brought it in: {work:#}"
    );
    assert_eq!(work["openedAt"], "2026-11-01T10:00:00Z");
    assert_eq!(work["draft"]["text"], "  half\n\ndone \n");
    assert_eq!(
        (&work["brief"]["text"], &work["brief"]["to"]),
        (&json!("go on\n"), &Value::Null)
    );
    assert_eq!(work["shifts"], 3);

    let draft = draft(&shop);
    let now = ["works", "save", "w1", "--file", &draft, "--number", "7"];
    let before = ["works", "save", "w1", "--file", &draft, "--number", "6"];
    shop.refused("bo", &before, "WORK_HOLD_STALE");
    shop.refused(
        "ada",
        &["works", "save", "w1", "--file", &draft],
        "WORK_HOLD_REQUIRED",
    );
    assert_eq!(shop.ok("bo", &now)["hold"], 7);
    assert_eq!(
        shop.ok("cy", &["works", "get", "w1"])["draft"]["text"],
        "further"
    );

    let release = ["works", "release", "w1", "--note", "the day is over"];
    shop.ok("bo", &release);
    let listed = shop.ok("cy", &["works", "list"]);
    assert_eq!(listed["works"][0]["released"]["note"], "the day is over");
    let next = shop.ok("cy", &["works", "claim", "w1"]);
    assert_eq!(next["hold"], 8);
    assert_eq!(next["draft"]["text"], "further");
    assert_eq!(
        next["released"]["note"], "the day is over",
        "whoever goes on is told why it was let go of"
    );
    shop.refused("bo", &now, "WORK_HOLD_STALE");
    let listed = shop.ok("cy", &["works", "list"]);
    assert_eq!(
        (
            &listed["works"][0]["shifts"],
            &listed["works"][0]["holder"]["number"]
        ),
        (&json!(4), &json!(8))
    );

    // the database is lost: the record brings back the holder, its number and the draft it came with
    std::fs::remove_file(shop.repo().join(paths::WORKS_DB_FILE)).unwrap();
    let again = shop.ok("cy", &["works", "get", "w1"]);
    assert_eq!(
        (&again["holder"], &again["draft"]["text"]),
        (&holder, &json!("  half\n\ndone \n"))
    );
}

#[test]
fn works_movein_04_a_former_id_names_the_work_and_what_it_waits_for_can_be_settled() {
    let shop = brought_in(&[held("w1"), released("w2")]);
    for id in ["w1-old", "w1-older"] {
        let work = shop.ok("cy", &["works", "get", id]);
        assert_eq!(
            (&work["id"], &work["formerIds"]),
            (&json!("w1"), &json!(["w1-old", "w1-older"]))
        );
    }
    shop.ok("bo", &["works", "save", "w1-old", "--file", &draft(&shop)]);

    let work = shop.ok("bo", &["works", "get", "w1"]);
    let waits = work["waits"].as_array().unwrap();
    let came: Vec<_> = waits
        .iter()
        .map(|wait| ["kind", "on", "note", "until"].map(|field| wait[field].as_str()))
        .collect();
    assert_eq!(
        came,
        [
            [Some("ask"), Some("the owner"), Some("which one?"), None],
            [
                Some("wait"),
                Some("the release"),
                None,
                Some("2026-11-20T00:00:00Z")
            ],
            [Some("wait"), Some("the review"), None, None],
        ]
    );
    let listed = shop.ok("bo", &["works", "list", "--receiver", "bo"]);
    assert_eq!(listed["works"].as_array().unwrap().len(), 1);
    for field in ["formerIds", "openedAt", "directives"] {
        assert!(!work[field].is_null(), "{field} in {work:#}");
        assert_eq!(listed["works"][0][field], work[field], "{field}");
    }
    let overdue = listed["works"][0]["overdue"].as_array().unwrap();
    assert_eq!(
        (overdue.len(), &overdue[0]["on"]),
        (1, &json!("the release"))
    );

    for wait in waits {
        let event = wait["event"].as_str().unwrap();
        shop.ok(
            "bo",
            &["works", "settle", "w1", "--event", event, "--note", "done"],
        );
    }
    let work = shop.ok("bo", &["works", "get", "w1"]);
    assert!(
        work["waits"]
            .as_array()
            .unwrap()
            .iter()
            .all(|wait| wait["settled"]["by"] == "bo")
    );
    assert_eq!(
        shop.ok("bo", &["works", "list", "--receiver", "bo"])["works"][0]["overdue"],
        Value::Null
    );
}

#[test]
fn works_movein_05_a_work_that_nobody_described_is_neither_handed_over_nor_closed() {
    let mut server = Server::of([WORK.to_string()]);
    server.without_code = Some(WORK);
    let shop = server.shop(WORK);
    let place = server.place(WORK, "importer");
    let answer = shop.on_server(
        &place,
        "importer",
        &bring(shop, FILE, &[held("w1"), held("w2"), released("w3")]),
    );
    assert_eq!(answer["ok"], true, "{answer:#}");
    let run = |who: &str, args: &[&str]| server.run(WORK, who, args);
    let code = |answer: &Value| {
        answer["error"]["code"]
            .as_str()
            .unwrap_or("none")
            .to_string()
    };

    let listed = run("bo", &["works", "list", "--mine"]);
    assert_eq!(
        listed["data"]["works"][0]["undescribed"], true,
        "{listed:#}"
    );
    let hand = ["works", "hand", "w1", "--receiver", "cy"];
    let close = [
        "works",
        "close",
        "w1",
        "--delivered",
        "code=acme/elsewhere#7",
        "--what-changed",
        "Delivered login changes in elsewhere repository",
    ];
    for refused in [&hand[..], &close] {
        let answer = run("bo", refused);
        assert_eq!(code(&answer), "WORK_DESCRIPTION_REQUIRED", "{answer:#}");
        assert!(
            answer["error"]["hint"]["text"]
                .as_str()
                .unwrap()
                .contains("canon works describe w1")
        );
    }
    let describe = ["works", "describe", "w1", "design#login"];
    assert_eq!(
        code(&run("cy", &["works", "describe", "w3", "design#login"])),
        "INPUT_INVALID",
        "it is for no repository"
    );
    let described = run("bo", &describe);
    assert_eq!(
        (&described["data"]["hold"], &described["data"]["title"]),
        (&json!(7), &json!("The work w1")),
        "{described:#}"
    );
    assert_eq!(
        described["data"]["notVerified"],
        json!(["acme/elsewhere:design#login"])
    );
    assert_eq!(code(&run("bo", &describe)), "WORK_STATE_CONFLICT");

    let second = ["works", "describe", "w2", "design#login"];
    let asked = run("bo", &second);
    assert_eq!(code(&asked), "WORK_ANSWER_REQUIRED", "{asked:#}");
    let answered = run("bo", &[&second[..], &["--answer", "split:w1"]].concat());
    assert_eq!(answered["ok"], true, "{answered:#}");

    assert_eq!(
        code(&run("bo", &["works", "close", "w1"])),
        "WORK_RESULT_REQUIRED"
    );
    assert_eq!(
        code(&run(
            "bo",
            &["works", "close", "w1", "--delivered", "code=docs/design.md"]
        )),
        "WORK_RESULT_INVALID"
    );
    let closed = run("bo", &close);
    assert_eq!(
        closed["data"]["results"],
        json!(["code: reference acme/elsewhere#7"]),
        "{closed:#}"
    );
    let handed = run("bo", &["works", "hand", "w2", "--receiver", "cy"]);
    assert_eq!(handed["data"]["hold"], 9, "{handed:#}");
    let next = run("cy", &["works", "claim", "w2"]);
    assert_eq!(
        next["data"]["brief"]["text"], "  half\n\ndone \n",
        "the draft it came with is the brief: {next:#}"
    );
    let work = run("cy", &["works", "get", "w2"]);
    assert_eq!(
        (
            &work["data"]["directives"],
            &work["data"]["branches"][0]["name"]
        ),
        (&json!(["41"]), &json!("acme/elsewhere:feat/login"))
    );
}

#[test]
fn works_movein_06_a_finished_work_is_found_by_its_words_and_asks_for_nothing() {
    let shop = brought_in(&[finished("w3")]);
    let found = shop.ok("cy", &["works", "search", "lantern"]);
    let work = &found["works"][0];
    assert_eq!(
        (&work["id"], &work["state"], &work["reason"]),
        (&json!("w3"), &json!("closed"), &json!("it shines"))
    );
    assert_eq!(work["results"], json!(["acme/elsewhere#12"]));
    assert_eq!(work["undescribed"], Value::Null);
    shop.refused("cy", &["works", "claim", "w3"], "WORK_STATE_CONFLICT");
    // of the same name, and still nobody is asked about the finished one
    let open = ["works", "open", "design#login", "--title", "Lantern repair"];
    shop.ok("cy", &open);
}

#[test]
fn works_movein_07_a_repository_without_code_compares_the_works_of_repositories_the_server_does_not_have()
 {
    let mut server = Server::of([WORK, "acme/shop"].map(str::to_string));
    server.without_code = Some(WORK);
    let run = |who: &str, args: &[&str]| server.run(WORK, who, args);
    let code = |answer: &Value| {
        answer["error"]["code"]
            .as_str()
            .unwrap_or("none")
            .to_string()
    };
    let open = |who: &str, more: &[&str]| run(who, &[&["works", "open"], more].concat());

    assert_eq!(
        code(&open("ada", &["design#login"])),
        "WORK_REPOSITORY_REQUIRED"
    );
    let first = open("ada", &["design#login", "--for-repository", ELSEWHERE]);
    let id = first["data"]["id"].as_str().unwrap();
    assert_eq!(
        first["data"]["notVerified"],
        json!(["acme/elsewhere:design#login"]),
        "{first:#}"
    );
    let same = open("bo", &["design#login", "--for-repository", ELSEWHERE]);
    assert_eq!(code(&same), "WORK_ANSWER_REQUIRED", "{same:#}");
    assert!(same["error"]["message"].as_str().unwrap().contains(id));
    let other = open("bo", &["design#login", "--for-repository", "acme/another"]);
    assert_eq!(
        other["ok"], true,
        "the same name in another repository is another item: {other:#}"
    );

    // what the server has is looked at
    let there = open("cy", &["design#login", "--for-repository", "acme/shop"]);
    assert_eq!(
        (&there["data"]["title"], &there["data"]["notVerified"]),
        (&json!("Login"), &Value::Null),
        "{there:#}"
    );
    assert_eq!(
        code(&open(
            "cy",
            &["design#gone", "--for-repository", "acme/shop"]
        )),
        "ITEM_NOT_FOUND"
    );
    let own = server.run("acme/shop", "dan", &["works", "open", "design#login"]);
    assert_eq!(
        code(&own),
        "WORK_ANSWER_REQUIRED",
        "both places are compared: {own:#}"
    );
    let foreign = server.run(
        "acme/shop",
        "dan",
        &[
            "works",
            "open",
            "design#payment",
            "--for-repository",
            ELSEWHERE,
        ],
    );
    assert_eq!(code(&foreign), "INPUT_INVALID");

    // several repositories: each item says of which it is
    let both = [
        "--for-repository",
        ELSEWHERE,
        "--for-repository",
        "acme/another",
    ];
    assert_eq!(
        code(&open("cy", &[&["design#payment"], &both[..]].concat())),
        "INPUT_INVALID"
    );
    let named = open(
        "cy",
        &[&["acme/another:design#payment"], &both[..]].concat(),
    );
    assert_eq!(named["ok"], true, "{named:#}");

    // none: the directive that asked, or an address
    let none = ["--for-repository", "none"];
    assert_eq!(
        code(&open("cy", &[&["design#login"], &none[..]].concat())),
        "INPUT_INVALID"
    );
    assert_eq!(
        code(&open(
            "cy",
            &["directive:41", "--for-repository", ELSEWHERE]
        )),
        "INPUT_INVALID"
    );
    let asked = open("cy", &[&["directive:41"], &none[..]].concat());
    assert_eq!(asked["ok"], true, "{asked:#}");
    assert_eq!(
        code(&open("bo", &[&["directive:41"], &none[..]].concat())),
        "WORK_ANSWER_REQUIRED"
    );
    assert_eq!(
        open("bo", &[&["https://example.com/a#b"], &none[..]].concat())["ok"],
        true
    );

    let count = |more: &[&str]| {
        let listed = run("ada", &[&["works", "list"], more].concat());
        listed["data"]["works"].as_array().unwrap().len()
    };
    assert_eq!(count(&["--for-repository", ELSEWHERE]), 2);
    assert_eq!(count(&["--for-repository", "none"]), 2);
    let either = ["--for-repository", ELSEWHERE, "--for-repository", "none"];
    assert_eq!(count(&either), 4);
    assert_eq!(
        count(&["--for-repository", ELSEWHERE, "--item", "design#login"]),
        1
    );
    assert_eq!(count(&["--item", "directive:41"]), 1);
    let found = run("ada", &["works", "search", "--item", "directive:41"]);
    assert_eq!(
        found["data"]["works"].as_array().unwrap().len(),
        1,
        "{found:#}"
    );
}

#[test]
fn works_movein_08_the_rows_of_a_list_are_of_the_repository_the_work_is_for() {
    let mut server = Server::of([WORK.to_string()]);
    server.without_code = Some(WORK);
    let rows = server
        .shop(WORK)
        .list("rows", ["row-1".to_string(), "row-2".to_string()]);
    let survey = [
        "--work-kind",
        "survey",
        "--deliver=rows=ada",
        "--deliver=table=none",
        "--closest=rows=docs",
    ];
    let open = |who: &str, item: &str, whose: &[&str]| {
        server.run(
            WORK,
            who,
            &[
                &["works", "open", item, "--rows", &rows],
                &survey[..],
                whose,
            ]
            .concat(),
        )
    };
    let first = open("ada", "design#login", &["--for-repository", ELSEWHERE]);
    assert_eq!(first["ok"], true, "{first:#}");
    let other = open(
        "bo",
        "design#payment",
        &["--for-repository", "acme/another"],
    );
    assert_eq!(
        other["ok"], true,
        "rows of the same name in two repositories are two: {other:#}"
    );
    let same = open("cy", "design#payment", &["--for-repository", ELSEWHERE]);
    assert_eq!(same["error"]["code"], "WORK_ANSWER_REQUIRED", "{same:#}");
    let none = open("cy", "directive:41", &["--for-repository", "none"]);
    assert_eq!(none["error"]["code"], "WORK_FILE_INVALID", "{none:#}");
}

#[test]
fn works_open_25_a_described_work_is_not_said_to_lack_a_search() {
    let mut server = Server::of([WORK.to_string()]);
    server.without_code = Some(WORK);
    let shop = server.shop(WORK);
    let place = server.place(WORK, "importer");
    let brought = bring(shop, FILE, &[held("w1")]);
    shop.on_server(&place, "importer", &brought);
    let run = |args: &[&str]| server.run(WORK, "bo", args);

    let described = run(&["works", "describe", "w1", "design#login"]);
    assert_eq!(described["ok"], true, "{described:#}");
    let warnings = described["meta"]["warnings"].to_string();
    assert!(!warnings.contains("WORK_SEARCH_NOT_GIVEN"), "{described:#}");
    let got = run(&["works", "get", "w1"]);
    assert_eq!(got["data"]["searchNotGiven"], Value::Null, "{got:#}");
    let picked = run(&["works", "list", "--search-not-given"]);
    assert_eq!(picked["data"]["works"], json!([]), "{picked:#}");
}

#[test]
fn works_open_26_the_spellings_of_one_issue_are_one_item() {
    let mut server = Server::of([WORK.to_string()]);
    server.without_code = Some(WORK);
    // recorded before this canon, in the spelling it was given
    server.shop(WORK).record(
        "old",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "for_repositories": ["acme/shop"], "targets": ["acme/shop#7"]}),
    );
    let run = |who: &str, args: &[&str]| server.run(WORK, who, args);
    let open = |who: &str, item: &str| {
        let whose = ["--for-repository", "acme/shop", "--title", "t"];
        run(who, &[&["works", "open", item], &whose[..]].concat())
    };
    let about = |item: &str| {
        let listed = run("ada", &["works", "list", "--item", item]);
        let works = listed["data"]["works"].as_array().unwrap();
        works
            .iter()
            .map(|work| work["about"].clone())
            .collect::<Vec<_>>()
    };

    let asked = open("bo", "acme/shop:issues#7");
    assert_eq!(asked["error"]["code"], "WORK_ANSWER_REQUIRED", "{asked:#}");
    assert_eq!(about("acme/shop:issues#7"), [json!(["acme/shop:issues#7"])]);

    let first = open("ada", "acme/shop#2382");
    assert_eq!(first["ok"], true, "{first:#}");
    // as an earlier canon recorded `acme/shop#8` given to a works repository
    server.shop(WORK).record(
        "older",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "t", "for_repositories": ["acme/shop"], "targets": ["acme/shop:acme/shop#8"]}),
    );
    let asked = open("bo", "acme/shop:issues#8");
    assert_eq!(asked["error"]["code"], "WORK_ANSWER_REQUIRED", "{asked:#}");
    assert_eq!(about("acme/shop#8"), [json!(["acme/shop:issues#8"])]);
    for spelling in [
        "acme/shop:acme/shop#2382",
        "https://github.com/acme/shop/pull/2382/files",
        "https://github.com/acme/shop/pull/2382/commits?diff=split",
        "acme/shop:issues#2382",
        "https://github.com/acme/shop/issues/2382",
        "https://github.com/acme/shop/pull/2382/#issuecomment-1",
    ] {
        let again = open("bo", spelling);
        assert_eq!(again["error"]["code"], "WORK_ANSWER_REQUIRED", "{again:#}");
        assert_eq!(about(spelling), [json!(["acme/shop:issues#2382"])]);
        let found = run("ada", &["works", "search", "--item", spelling]);
        assert_eq!(
            found["data"]["works"].as_array().unwrap().len(),
            1,
            "{found:#}"
        );
    }
    let id = first["data"]["id"].as_str().unwrap();
    assert_eq!(
        server.shop(WORK).event(id, "open")["targets"],
        json!(["acme/shop:issues#2382"])
    );
}

#[test]
fn works_open_27_a_work_of_no_repository_keeps_the_address_of_an_issue() {
    let mut server = Server::of([WORK.to_string()]);
    server.without_code = Some(WORK);
    let shop = server.shop(WORK);
    let place = server.place(WORK, "importer");
    let line = with(held("w1"), "forRepositories", json!([]));
    shop.on_server(&place, "importer", &bring(shop, FILE, &[line]));
    let run = |who: &str, args: &[&str]| server.run(WORK, who, args);
    let open = |who: &str, item: &str, whose: &str| {
        let more = ["--for-repository", whose, "--title", "t"];
        run(who, &[&["works", "open", item], &more[..]].concat())
    };
    let address = "https://github.com/acme/shop/issues/12";

    let opened = open("ada", address, "none");
    assert_eq!(opened["ok"], true, "{opened:#}");
    let id = opened["data"]["id"].as_str().unwrap();
    assert_eq!(shop.event(id, "open")["targets"], json!([address]));
    let item = open("ada", "acme/shop#13", "none");
    assert_eq!(item["error"]["code"], "INPUT_INVALID", "{item:#}");
    let same = open("cy", "acme/shop#12", "acme/shop");
    assert_eq!(same["error"]["code"], "WORK_ANSWER_REQUIRED", "{same:#}");

    let other = "https://github.com/acme/shop/pull/14";
    let described = run("bo", &["works", "describe", "w1", other]);
    assert_eq!(described["ok"], true, "{described:#}");
    assert_eq!(shop.event("w1", "describe")["targets"], json!([other]));
    let delivered = format!("code={other}");
    let closed = run(
        "bo",
        &[
            "works",
            "close",
            "w1",
            "--delivered",
            &delivered,
            "--what-changed",
            "Delivered pull request changes",
        ],
    );
    assert_eq!(closed["ok"], true, "{closed:#}");
    assert_eq!(closed["data"]["about"], json!(["acme/shop:issues#14"]));
}

#[test]
fn works_open_28_an_issue_of_a_held_repository_is_taken_without_being_looked_up() {
    // `acme/shop` is on the server, and its canon.yaml names no source `issues`
    let mut server = Server::of([WORK.to_string(), "acme/shop".to_string()]);
    server.without_code = Some(WORK);
    let works = server.shop(WORK);
    let place = server.place(WORK, "importer");
    let line = with(held("w1"), "forRepositories", json!(["acme/shop"]));
    works.on_server(&place, "importer", &bring(works, FILE, &[line]));
    write(
        server.shop("acme/shop").repo(),
        "spec/roadmap.json",
        r#"{"schemaVersion":2,"milestones":[{"id":"first","title":"First","order":1,"links":{"items":["issues#12"]}}]}"#,
    );
    let run = |who: &str, args: &[&str]| {
        let answer = server.run(WORK, who, args);
        assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
        answer["data"].clone()
    };

    let whose = ["--for-repository", "acme/shop", "--title", "t"];
    let opened = run(
        "ada",
        &[&["works", "open", "acme/shop:issues#12"], &whose[..]].concat(),
    );
    assert_eq!(opened["notVerified"], json!(["acme/shop:issues#12"]));
    // in the repository itself
    let there = server.run("acme/shop", "cy", &["works", "open", "acme/shop#12"]);
    assert_eq!(there["error"]["code"], "WORK_ANSWER_REQUIRED", "{there:#}");
    let own = server.run("acme/shop", "cy", &["works", "open", "issues#13"]);
    assert_eq!(own["data"]["notVerified"], json!(["issues#13"]), "{own:#}");
    for spelling in [
        "acme/shop:issues#12",
        "acme/shop#12",
        "https://github.com/acme/shop/issues/12",
    ] {
        for read in ["search", "list"] {
            let found = run("ada", &["works", read, "--item", spelling]);
            assert_eq!(
                found["works"].as_array().unwrap().len(),
                1,
                "{spelling}: {found:#}"
            );
        }
    }
    let got = run("ada", &["works", "get", opened["id"].as_str().unwrap()]);
    assert_eq!(got["milestones"][0]["id"], "first", "{got:#}");
    assert_eq!(got["milestonesUnknown"], Value::Null, "{got:#}");

    run("bo", &["works", "describe", "w1", "acme/shop#14"]);
    assert_eq!(
        works.event("w1", "describe")["targets"],
        json!(["acme/shop:issues#14"])
    );
    let closed = run(
        "bo",
        &[
            "works",
            "close",
            "w1",
            "--delivered",
            "code=acme/shop#15",
            "--what-changed",
            "Delivered issue fix",
        ],
    );
    assert_eq!(closed["about"], json!(["acme/shop:issues#14"]));
}

#[test]
fn works_open_29_what_canon_can_look_up_is_still_refused_when_it_is_not_there() {
    let shop = shop();
    // no number, and a repository canon does not see from here
    for item in ["issues#abc", "acme/other:issues#1"] {
        shop.refused("ada", &["works", "open", item], "ITEM_NOT_FOUND");
    }
    write(
        shop.repo(),
        "spec/roadmap.json",
        r#"{"schemaVersion":2,"milestones":[{"id":"first","title":"First","order":1,"links":{"items":["issues#12"]}}]}"#,
    );
    shop.ok("ada", &["roadmap", "check"]);
    shop.opened("ada", &["issues#12"]);

    // a source `issues` of the repository's own is looked up
    let own = "    - {id: issues, json: issues.json, title: title}\n";
    write(shop.repo(), "canon.yaml", &format!("{SETTINGS}{own}"));
    write(
        shop.repo(),
        "issues.json",
        r#"[{"id":"1","title":"Known"}]"#,
    );
    let known = shop.ok("ada", &["works", "open", "issues#1"]);
    assert_eq!(known["title"], "Known", "{known:#}");
    shop.refused("bo", &["works", "open", "issues#2"], "ITEM_NOT_FOUND");
}
