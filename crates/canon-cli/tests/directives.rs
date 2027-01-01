//! `canon directives list`, `get` and `mark` through the real binary, in one repository and in those of a server. A test named
//! `directives_<area>_NN_…` proves the scenario `directives.<area>.NN`; those of the rule itself are beside it
//! (`src/directives/rule.rs`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::paths;
use serde_json::{Value, json};
use works_shop::{Server, Shop, git, said, shop, write};

fn get(shop: &Shop, number: &str) -> Value {
    let id = number.replace('/', "~");
    shop.ok("ada", &["directives", "get", &id])["directive"].clone()
}

fn state(shop: &Shop, number: &str) -> String {
    get(shop, number)["state"].as_str().unwrap().to_string()
}

fn mark(shop: &Shop, number: &str, more: &[&str]) -> Value {
    shop.ok("ada", &[&["directives", "mark", number], more].concat())
}

/// The lines about directives in the records.
fn lines(shop: &Shop) -> Vec<Value> {
    let folder = shop
        .repo()
        .join(paths::LEDGER_DIR)
        .join("kind=directive_event");
    let files = std::fs::read_dir(folder).into_iter().flatten();
    files
        .map(|file| serde_json::from_slice(&std::fs::read(file.unwrap().path()).unwrap()).unwrap())
        .collect()
}

/// The error of a refused `directives mark`, which writes no line.
fn refused(shop: &Shop, number: &str, more: &[&str], code: &str) -> Value {
    let before = lines(shop).len();
    let args = [&["directives", "mark", number], more].concat();
    let error = shop.refused("ada", &args, code);
    assert_eq!(lines(shop).len(), before);
    error
}

/// Opens a fix of `item` that answers `number`.
fn open(shop: &Shop, item: &str, number: &str) -> String {
    shop.opened("ada", &[item, "--directive", number])
}

fn close(shop: &Shop, work: &str) {
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented item changes",
        ],
    );
}

/// Builds `item` with a work that names no directive.
fn build(shop: &Shop, item: &str) {
    let work = shop.opened("ada", &[item]);
    close(shop, &work);
}

/// A work of another canon that was finished on the tenth of December: `kind`, what it answers, and the rows it gave.
fn finished(shop: &Shop, id: &str, kind: &str, directives: &[&str], results: &Value) {
    let about = "standing#tests";
    shop.record(
        id,
        1,
        &json!({"event": "open", "at": "2026-12-09T10:00:00Z", "work_kind": kind, "title": "t", "targets": [about], "directives": directives}),
    );
    shop.record(
        id,
        2,
        &json!({"event": "close", "at": "2026-12-10T10:00:00Z", "results": results}),
    );
}

fn ids(works: &Value) -> Vec<&str> {
    let works = works.as_array().map_or_default(Vec::as_slice);
    works
        .iter()
        .map(|work| work["id"].as_str().unwrap())
        .collect()
}

fn states(answer: &Value) -> Vec<(&str, &str)> {
    let lines = answer["directives"].as_array().unwrap();
    lines
        .iter()
        .map(|line| {
            (
                line["directive"].as_str().unwrap(),
                line["state"].as_str().unwrap(),
            )
        })
        .collect()
}

#[test]
fn directives_parts_02_a_number_with_a_prefix_is_refused_with_the_number_to_write() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    let given = "directive:41";
    let taking: [(&str, &[&str]); 6] = [
        ("/directives", &["directives", "list", "40", given]),
        ("/id", &["directives", "get", given]),
        (
            "/directive",
            &["directives", "mark", given, "answered", "--decision", "#12"],
        ),
        (
            "/directive",
            &["works", "open", "design#payment", "--directive", given],
        ),
        (
            "/directive",
            &[
                "works",
                "describe",
                &work,
                "design#login",
                "--directive",
                given,
            ],
        ),
        ("/directive", &["works", "list", "--directive", given]),
    ];
    for (field, args) in taking {
        let error = shop.refused("ada", args, "INPUT_INVALID");
        assert!(
            error["field"].as_str().unwrap().starts_with(field),
            "{args:?}: {error:#}"
        );
        let hint = error["hint"]["text"].as_str().unwrap();
        assert!(
            hint.contains("`41`") && !hint.contains("directive:"),
            "{args:?}: {hint}"
        );
    }
    assert_eq!(lines(&shop), Vec::<Value>::new());
}

#[test]
fn directives_works_01_a_work_on_one_part_moves_that_part_alone() {
    let shop = shop();
    assert_eq!(
        (state(&shop, "41/1"), state(&shop, "41/2")),
        ("open".into(), "open".into())
    );
    let work = open(&shop, "design#login", "41/1");
    let part = get(&shop, "41/1");
    assert_eq!(part["state"], "in_work");
    assert_eq!(ids(&part["works"]), [&work]);
    assert_eq!(state(&shop, "41/2"), "open");
    close(&shop, &work);
    let part = get(&shop, "41/1");
    assert_eq!(
        (&part["state"], ids(&part["works"])),
        (&json!("needs_verification"), vec![&*work])
    );
    assert_eq!(part["movedAt"], part["works"][0]["endedAt"], "{part:#}");
    assert_eq!(state(&shop, "41/2"), "open");
}

#[test]
fn directives_works_02_a_work_on_the_whole_finishes_no_part_and_is_shown_beside_it() {
    let shop = shop();
    let work = open(&shop, "design#login", "41");
    let gone = open(&shop, "design#payment", "41/2");
    shop.ok("ada", &["works", "withdraw", &gone, "--reason", "not now"]);
    assert_eq!(
        state(&shop, "41/2"),
        "in_work",
        "it is in work with the whole"
    );
    close(&shop, &work);
    let part = get(&shop, "41/2");
    assert_eq!(part["state"], "open", "{part:#}");
    assert_eq!(ids(&part["beside"]), [&*gone, &*work]);
    assert_eq!(part["beside"][1]["directive"], "41");
    let whole = get(&shop, "41");
    assert_eq!(whole["state"], "open", "a part of it is open: {whole:#}");
    assert_eq!(
        whole["parts"],
        json!([{"directive": "41/2", "state": "open"}])
    );
    // a directive whose parts nobody named moves to needs_verification on work close
    let other = open(&shop, "design#lockout", "42");
    close(&shop, &other);
    assert_eq!(state(&shop, "42"), "needs_verification");
}

#[test]
fn directives_works_03_only_a_build_a_documentation_or_a_fix_that_delivered_makes_it_done() {
    let shop = shop();
    let code = json!([{"row": "code", "commit": "3f2a91bc"}]);
    let text = json!([{"row": "text", "file": "docs/a.md"}]);
    finished(&shop, "w1", "documentation", &["1"], &text);
    finished(&shop, "w2", "research", &["2"], &text);
    finished(&shop, "w3", "survey", &["3"], &text);
    finished(
        &shop,
        "w4",
        "fix",
        &["4"],
        &json!([{"row": "code", "passed_to": "w1"}]),
    );
    finished(&shop, "w5", "build", &["5"], &code);
    finished(&shop, "w7", "fix", &["7"], &code);
    let brought = json!({
        "id": "w6", "title": "Lantern repair", "openedAt": "2026-10-01T10:00:00Z", "forRepositories": [], "directives": ["6"], "lastNumber": 1,
        "ended": {"at": "2026-10-04T10:00:00Z", "how": "closed", "results": ["acme/shop#12"]}
    });
    write(shop.repo(), ".home/works.ndjson", &format!("{brought}\n"));
    shop.ok("ada", &["works-import", "--file", ".home/works.ndjson"]);
    for (number, wanted) in [
        ("1", "needs_verification"),
        ("2", "open"),
        ("3", "open"),
        ("4", "open"),
        ("5", "needs_verification"),
        ("6", "open"),
        ("7", "needs_verification"),
    ] {
        let line = get(&shop, number);
        assert_eq!(line["state"], wanted, "{line:#}");
        let shown = if wanted == "needs_verification" {
            "works"
        } else {
            "beside"
        };
        assert_eq!(ids(&line[shown]), [format!("w{number}")], "{line:#}");
    }
    assert_eq!(
        get(&shop, "6")["movedAt"],
        "2026-10-04T10:00:00Z",
        "that it was brought in moved nothing"
    );
}

#[test]
fn directives_works_04_the_last_thing_that_happened_decides_and_open_forgets_what_came_before() {
    let shop = shop();
    let work = open(&shop, "design#login", "41/1");
    mark(&shop, "41/1", &["nothing", "--reason", "it is so already"]);
    assert_eq!(state(&shop, "41/1"), "in_work", "a work that is open wins");
    close(&shop, &work);
    assert_eq!(state(&shop, "41/1"), "needs_verification");
    let line = mark(
        &shop,
        "41/1",
        &["open", "--reason", "the second screen is missing"],
    );
    let part = get(&shop, "41/1");
    assert_eq!(part["state"], "open");
    assert_eq!(part["line"]["id"], line["id"]);
    assert_eq!(part["line"]["reason"], "the second screen is missing");
    assert_eq!(
        ids(&part["beside"]),
        [&work],
        "what no longer counts is shown"
    );
    mark(&shop, "41/1", &["answered", "--decision", "#12"]);
    assert_eq!(state(&shop, "41/1"), "answered");
    mark(&shop, "41", &["open", "--reason", "all of it again"]);
    let part = get(&shop, "41/1");
    assert_eq!(part["state"], "open", "{part:#}");
    assert_eq!(part["line"]["directive"], "41");
}

#[test]
fn directives_works_06_a_work_of_no_repository_whose_target_is_the_number_counts() {
    let shop = shop();
    let targets = ["directive:41/2"];
    shop.record(
        "w1",
        1,
        &json!({"event": "open", "at": "2026-12-09T10:00:00Z", "work_kind": "fix", "title": "t", "for_repositories": [], "targets": targets}),
    );
    let part = get(&shop, "41/2");
    assert_eq!(part["state"], "in_work", "{part:#}");
    assert_eq!(ids(&part["works"]), ["w1"]);
    shop.record(
        "w1",
        2,
        &json!({"event": "close", "at": "2026-12-10T10:00:00Z", "results": [{"row": "code", "commit": "3f2a91bc"}]}),
    );
    assert_eq!(state(&shop, "41/2"), "needs_verification");
    assert_eq!(state(&shop, "41/1"), "open");
}

#[test]
fn directives_works_05_a_recorded_number_with_the_prefix_is_read_without_it_and_none_is_written() {
    let shop = shop();
    let code = json!([{"row": "code", "commit": "3f2a91bc"}]);
    finished(&shop, "w1", "fix", &["directive:41"], &code);
    assert_eq!(state(&shop, "41"), "needs_verification");
    let listed = shop.ok("ada", &["works", "list", "--directive", "41"]);
    assert_eq!(
        listed["works"][0]["directives"],
        json!(["41"]),
        "{listed:#}"
    );
    for args in [
        &[
            "works",
            "open",
            "design#login",
            "--directive",
            "directive:41",
        ][..],
        &[
            "works",
            "describe",
            "w1",
            "design#login",
            "--directive",
            "directive:41",
        ],
        &["works", "list", "--directive", "directive:41"],
        &["directives", "list", "40", "directive:41"],
        &["directives", "get", "directive:41"],
        &[
            "directives",
            "mark",
            "directive:41",
            "nothing",
            "--reason",
            "it is so",
        ],
    ] {
        let error = shop.refused("ada", args, "INPUT_INVALID");
        let hint =
            "write the number alone, such as `41`, or `41/2` for the second thing it asks for";
        assert_eq!(error["hint"]["text"], hint, "{args:?}: {error:#}");
    }
    let line = json!({"id": "w9", "title": "t", "openedAt": "2026-10-01T10:00:00Z", "forRepositories": [], "directives": ["directive:41"]});
    write(shop.repo(), ".home/works.ndjson", &format!("{line}\n"));
    let out = shop.run(
        "ada",
        &["works-import", "--file", ".home/works.ndjson", "--json"],
    );
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        answer["data"]["problems"][0]["field"], "directives.0",
        "{answer:#}"
    );
}

#[test]
fn directives_mark_01_a_settled_directive_is_done_once_its_item_is_built() {
    let shop = shop();
    let line = mark(&shop, "41/1", &["settled", "--into", "design#login"]);
    assert_eq!(
        (&line["event"], &line["into"]),
        (&json!("settled"), &json!(["design#login"]))
    );
    assert!(line.get("builtBefore").is_none(), "{line:#}");
    let record = &lines(&shop)[0];
    assert_eq!(
        (&record["event_id"], &record["directive"]),
        (&line["id"], &json!("41/1"))
    );
    assert_eq!(
        record["code_commit"],
        git(shop.repo(), &["rev-parse", "HEAD"])
    );
    let part = get(&shop, "41/1");
    assert_eq!(part["state"], "settled", "{part:#}");
    assert_eq!(part["into"][0]["counted"][0]["state"], "open");

    // the chapter counts the section below it
    build(&shop, "design#login");
    assert_eq!(state(&shop, "41/1"), "settled");
    build(&shop, "design#lockout");
    let part = get(&shop, "41/1");
    assert_eq!(part["state"], "done", "{part:#}");
    assert_eq!(part["into"][0]["builtSince"], true);
    assert_eq!(part["into"][0]["counted"].as_array().unwrap().len(), 2);
    assert_eq!(lines(&shop).len(), 1, "nobody wrote a line for it");
}

#[test]
fn directives_mark_02_an_item_of_another_repository_is_refused_with_the_repository_to_call_it_in() {
    let shop = shop();
    let into = [
        "settled",
        "--into",
        "design#login",
        "--into",
        "acme/api:design#login",
    ];
    let error = refused(&shop, "41/1", &into, "DIRECTIVE_CONFLICT");
    assert_eq!(
        (&error["reason"], &error["field"]),
        (&json!("NOT_SETTLED_HERE"), &json!("/into/1"))
    );
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(
        hint.starts_with(
            "in `acme/api` run `canon directives mark 41/1 settled --into design#login`"
        ),
        "{hint}"
    );
}

#[test]
fn directives_mark_03_each_word_asks_for_what_it_rests_on_and_for_nothing_else() {
    let shop = shop();
    for more in [
        &["answered"][..],
        &["answered", "--decision", ""],
        &["answered", "--decision", "decision:reference"],
        &["answered", "--decision", "we said so"],
        &["answered", "--decision", "#12", "--reason", "it is so"],
        &["nothing"],
        &["nothing", "--reason", " "],
        &["nothing", "--reason", "<TEXT>"],
        &["nothing", "--reason", "it is so", "--decision", "#12"],
        &["open"],
        &["open", "--reason", "why"],
        &["settled"],
        &["settled", "--into", "login"],
        &["settled", "--into", "design#login", "--reason", "it is so"],
        &["done"],
    ] {
        let args = [&["directives", "mark", "41"], more].concat();
        let out = shop.run("ada", &[&*args, &["--json"]].concat());
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", said(&out));
        assert_eq!(lines(&shop).len(), 0, "{args:?}");
    }
}

#[test]
fn directives_mark_04_an_item_that_was_built_before_is_named_with_the_call_that_ends_it() {
    let shop = shop();
    build(&shop, "design#payment");
    let into = [
        "settled",
        "--into",
        "design#payment",
        "--into",
        "design#login",
    ];
    let line = mark(&shop, "41/1", &into);
    assert_eq!(line["builtBefore"], json!(["design#payment"]), "{line:#}");
    assert_eq!(
        line["ifEnough"],
        "canon directives mark 41/1 answered --decision <REF>"
    );
    build(&shop, "design#login");
    build(&shop, "design#lockout");
    let part = get(&shop, "41/1");
    assert_eq!(
        part["state"], "settled",
        "one of the two was built before: {part:#}"
    );
    assert_eq!(
        (
            &part["into"][0]["builtSince"],
            &part["into"][1]["builtSince"]
        ),
        (&json!(false), &json!(true))
    );
    // settled again, the login keeps the time of the first line
    let again = mark(&shop, "41/1", &["settled", "--into", "design#login"]);
    assert!(again.get("builtBefore").is_none(), "{again:#}");
    assert_eq!(state(&shop, "41/1"), "done");
}

#[test]
fn directives_mark_06_a_line_git_would_ignore_is_refused_with_the_line_that_keeps_it() {
    let shop = shop();
    let ignored = format!("{}\n{}\n", paths::LEDGER_IGNORED, paths::WORK_EVENTS_KEPT);
    write(shop.repo(), ".gitignore", &ignored);
    let nothing = ["nothing", "--reason", "it is so"];
    let error = refused(&shop, "41", &nothing, "WORK_RECORD_CONFLICT");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("!.canon/ledger/kind=directive_event/"),
        "{hint}"
    );
    let dry = [&nothing[..], &["--dry-run"]].concat();
    refused(&shop, "41", &dry, "WORK_RECORD_CONFLICT");
    write(
        shop.repo(),
        ".gitignore",
        &format!("{ignored}{}\n", paths::DIRECTIVE_EVENTS_KEPT),
    );
    mark(&shop, "41", &nothing);
    assert_eq!(state(&shop, "41"), "nothing");
}

#[test]
fn directives_mark_07_a_repeat_records_nothing_new_and_a_dry_run_nothing_at_all() {
    let shop = shop();
    let nothing = ["nothing", "--reason", "it is so"];
    let dry = mark(&shop, "41", &[&nothing[..], &["--dry-run"]].concat());
    assert_eq!((&dry["dryRun"], dry.get("id")), (&json!(true), None));
    assert_eq!(lines(&shop).len(), 0);
    let keyed = [&nothing[..], &["--idempotency-key", "k1"]].concat();
    let first = mark(&shop, "41", &keyed);
    assert_eq!(mark(&shop, "41", &keyed)["id"], first["id"]);
    assert_eq!(lines(&shop).len(), 1);
}

#[test]
fn directives_mark_08_an_item_that_is_not_there_or_went_elsewhere_is_refused() {
    let shop = shop();
    let into = |item| ["settled", "--into", item];
    let error = refused(&shop, "41", &into("design#logout"), "ITEM_NOT_FOUND");
    assert_eq!(error["field"], "/into/0");
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#payment",
            "--dropped",
            "--decision",
            "#7",
        ],
    );
    refused(&shop, "41", &into("design#payment"), "ITEM_LINE_CONFLICT");
}

#[test]
fn directives_items_01_a_split_item_is_followed_to_its_parts_and_a_dropped_one_opens_the_directive()
{
    let shop = shop();
    mark(&shop, "41", &["settled", "--into", "design#payment"]);
    let design =
        "# Shop {#shop}\n\n## Login {#login}\n\n## Card {#card}\n\n## Invoice {#invoice}\n";
    write(shop.repo(), "docs/design.md", design);
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "two"]);
    let split = [
        "items",
        "replace",
        "design#payment",
        "--split",
        "design#card",
        "--split",
        "design#invoice",
        "--diff",
        "HEAD~1..HEAD",
    ];
    shop.ok("ada", &split);
    assert_eq!(state(&shop, "41"), "settled");
    build(&shop, "design#card");
    assert_eq!(state(&shop, "41"), "settled", "the invoice is not built");
    build(&shop, "design#invoice");
    assert_eq!(state(&shop, "41"), "done");

    mark(&shop, "42", &["settled", "--into", "design#login"]);
    let note = [
        "items",
        "mark",
        "design#login",
        "note",
        "--reason",
        "it only explains",
    ];
    shop.ok("ada", &note);
    assert_eq!(state(&shop, "42"), "nothing");
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--dropped",
            "--decision",
            "#7",
            "--instead",
            "design#card",
        ],
    );
    let line = get(&shop, "42");
    assert_eq!(line["state"], "open", "{line:#}");
    assert_eq!(line["into"][0]["instead"], json!(["design#card"]));
}

#[test]
fn directives_mark_05_the_empty_place_of_a_form_is_no_reason() {
    let shop = shop();
    for empty in [
        "<TEXT>",
        "text",
        "Reason",
        "why",
        "...",
        "<why there is nothing to do>",
    ] {
        for word in ["nothing", "open"] {
            let error = refused(&shop, "41", &[word, "--reason", empty], "INPUT_INVALID");
            assert_eq!(error["field"], "/reason", "{word} {empty}: {error:#}");
        }
    }
    for given in ["why it is so: the page has it", "<b> is there already"] {
        mark(&shop, "41", &["nothing", "--reason", given]);
        assert_eq!(get(&shop, "41")["line"]["reason"], given);
    }
}

#[test]
fn directives_items_02_an_item_whose_source_does_not_read_makes_it_unknown() {
    let shop = shop();
    mark(&shop, "41", &["settled", "--into", "design#login"]);
    mark(&shop, "42", &["answered", "--decision", "#12"]);
    write(shop.repo(), "docs/more.md", "## Login again {#login}\n");
    let answer = shop.ok("ada", &["directives", "get", "41"]);
    let line = &answer["directive"];
    assert_eq!(
        (&line["state"], &line["notReadCount"]),
        (&json!("unknown"), &json!(1)),
        "{line:#}"
    );
    let unread = &answer["notRead"][0];
    let name = unread["name"].as_str().unwrap();
    assert!(name.contains("design#login"), "{answer:#}");
    let reason = unread["reason"].as_str().unwrap();
    for place in ["docs/design.md:3", "docs/more.md:1"] {
        assert!(reason.contains(place), "no `{place}` in {reason}");
    }
    assert_eq!(state(&shop, "42"), "answered", "it rests on no item");
}

#[test]
fn directives_items_04_no_work_ends_a_directive_settled_into_an_entry_built_by_scenarios_alone() {
    let shop = shop();
    let source = |more: &str| {
        let settings = format!(
            "storage: {{ mode: local }}\nitems:\n  sources:\n    - {{id: research, json: research.json, list: /items, item: id, title: title{more}}}\n"
        );
        write(shop.repo(), "canon.yaml", &settings);
    };
    let entries = json!({"items": [{"id": 1, "title": "One", "scenarios": []}]});
    write(shop.repo(), "research.json", &entries.to_string());
    source(", built_by: scenarios, scenarios: scenarios");
    mark(&shop, "41", &["settled", "--into", "research#1"]);
    build(&shop, "research#1");
    let line = get(&shop, "41");
    assert_eq!(line["state"], "settled", "{line:#}");
    assert_eq!(line["into"][0]["counted"][0]["state"], "open", "{line:#}");
    source("");
    assert_eq!(state(&shop, "41"), "done", "a work builds any other entry");
}

#[test]
fn directives_items_05_a_state_that_comes_from_items_names_their_works_and_when_they_moved() {
    let shop = shop();
    let into = ["design#payment", "design#lockout"];
    let settle = ["settled", "--into", into[0], "--into", into[1]];
    mark(&shop, "41", &settle);
    let list = || shop.ok("ada", &["directives", "list", "41"])["directives"][0].clone();
    let first = shop.opened("ada", &[into[0]]);
    let line = list();
    assert_eq!(
        (&line["state"], ids(&line["works"])),
        (&json!("in_work"), vec![&*first])
    );
    let opened = shop.event(&first, "open");
    assert_eq!(line["movedAt"], opened["at"], "{line:#}");
    close(&shop, &first);
    // it names the number too, and is shown once
    let second = open(&shop, into[1], "41");
    close(&shop, &second);
    let line = list();
    assert_eq!(line["state"], "done", "{line:#}");
    let mut works = ids(&line["works"]);
    works.sort_unstable();
    let mut both = [&*first, &*second];
    both.sort_unstable();
    assert_eq!(works, both);
    assert!(line.get("beside").is_none(), "{line:#}");
    assert_eq!(line["movedAt"], shop.event(&second, "close")["at"]);
    assert!(line["works"][0]["endedAt"].is_string(), "{line:#}");
}

#[test]
fn directives_list_01_each_number_once_in_the_order_asked_and_a_long_list_in_a_document() {
    let shop = shop();
    mark(&shop, "41/2", &["answered", "--decision", "#12"]);
    let answer = shop.ok("ada", &["directives", "list", "42", "41/2", "42", "41/1"]);
    assert_eq!(
        states(&answer),
        [("42", "open"), ("41/2", "answered"), ("41/1", "open")]
    );
    let line = &answer["directives"][1];
    assert_eq!(line["line"]["decision"], "#12");
    assert_eq!(line["movedAt"], line["line"]["at"]);
    assert!(answer["directives"][0].get("movedAt").is_none());
    let id = line["id"].as_str().unwrap();
    assert_eq!(id, "41~2");
    let got = shop.ok("ada", &["directives", "get", id]);
    assert_eq!(got["directive"]["directive"], "41/2");
    let error = shop.refused("ada", &["directives", "get", "41/2"], "INPUT_INVALID");
    let hint = "an id holds no `/`: write it `~`, as in `canon directives get 41~2` for `41/2`";
    assert_eq!(
        (&error["field"], &error["hint"]["text"]),
        (&json!("/id"), &json!(hint))
    );

    let numbers: Vec<String> = (1..=130).map(|n| format!("{n}")).collect();
    write(
        shop.repo(),
        ".home/numbers.json",
        &json!({"directives": numbers}).to_string(),
    );
    let document = ["directives", "list", "--input", ".home/numbers.json"];
    let answer = shop.answer("ada", &document);
    assert_eq!(answer["data"]["directives"].as_array().unwrap().len(), 100);
    assert_eq!(answer["meta"]["page"]["total"], 130, "{}", answer["meta"]);
    let all = shop.ok("ada", &[&document[..], &["--all"]].concat());
    assert_eq!(all["directives"].as_array().unwrap().len(), 130);
}

#[test]
fn directives_list_02_without_numbers_lists_registered_and_known_directives_newest_first() {
    let shop = shop();
    let empty = shop.ok("ada", &["directives", "list", "--left"]);
    assert_eq!(
        empty["directives"].as_array().unwrap().len(),
        0,
        "{empty:#}"
    );

    shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "701",
            "--source-ref",
            "chat:msg-701",
            "--at",
            "2027-01-01T00:00:00Z",
        ],
    );
    shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "702",
            "--source-ref",
            "chat:msg-702",
            "--directive-kind",
            "standing",
            "--at",
            "2027-01-01T01:00:00Z",
        ],
    );
    let listed = shop.ok("ada", &["directives", "list"]);
    let rows = listed["directives"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{listed:#}");
    assert_eq!(rows[0]["directive"], "702");
    assert_eq!(rows[0]["directiveKind"], "standing");
    assert_eq!(rows[1]["directive"], "701");
    assert_eq!(rows[1]["directiveKind"], "actionable");

    // Standing directives are excluded from `--left` actionable backlog.
    let left = shop.ok("ada", &["directives", "list", "--left"]);
    let left_rows = left["directives"].as_array().unwrap();
    assert_eq!(left_rows.len(), 1, "{left:#}");
    assert_eq!(left_rows[0]["directive"], "701");
}

#[test]
fn directives_list_03_left_shows_open_settled_and_unknown_and_a_state_shows_itself() {
    let shop = shop();
    open(&shop, "design#login", "1");
    mark(&shop, "2", &["settled", "--into", "design#payment"]);
    mark(&shop, "3", &["answered", "--decision", "#12"]);
    mark(&shop, "4", &["nothing", "--reason", "it is so"]);
    let work = open(&shop, "design#lockout", "6");
    close(&shop, &work);
    let list = |more: &[&str]| {
        let numbers = ["directives", "list", "1", "2", "3", "4", "5", "6"];
        shop.ok("ada", &[&numbers[..], more].concat())
    };
    assert_eq!(
        states(&list(&["--left"])),
        [("2", "settled"), ("5", "open"), ("6", "needs_verification")]
    );
    for (state, number) in [
        ("in_work", "1"),
        ("settled", "2"),
        ("answered", "3"),
        ("nothing", "4"),
        ("open", "5"),
        ("needs_verification", "6"),
    ] {
        assert_eq!(
            states(&list(&["--directive-state", state])),
            [(number, state)]
        );
    }
    assert_eq!(states(&list(&["--directive-state", "unknown"])), []);
    // a work that does not read could be about any of them
    let folder = shop
        .repo()
        .join(paths::LEDGER_DIR)
        .join("kind=work_event/work=broken");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("1.json"), "{").unwrap();
    let left = list(&["--left"]);
    assert_eq!(
        states(&left),
        [
            ("2", "unknown"),
            ("3", "unknown"),
            ("4", "unknown"),
            ("5", "unknown"),
            ("6", "unknown")
        ]
    );
    assert_eq!(left["directives"][1]["notReadCount"], 1);
    assert_eq!(left["notRead"].as_array().unwrap().len(), 1, "{left:#}");
    assert_eq!(
        left["directives"][1]["line"]["decision"], "#12",
        "what was read is shown"
    );
}

#[test]
fn directives_list_04_a_line_that_does_not_read_makes_every_state_but_in_work_unknown() {
    let shop = shop();
    open(&shop, "design#login", "1");
    mark(&shop, "2", &["answered", "--decision", "#12"]);
    let folder = shop
        .repo()
        .join(paths::LEDGER_DIR)
        .join("kind=directive_event");
    std::fs::write(folder.join("2_answered_x_00000000.json"), "{").unwrap();
    let answer = shop.ok("ada", &["directives", "list", "1", "2", "3"]);
    assert_eq!(
        states(&answer),
        [("1", "in_work"), ("2", "unknown"), ("3", "unknown")]
    );
    let reason = answer["notRead"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("2_answered_x_00000000.json"), "{reason}");
}

#[test]
fn directives_list_05_without_a_server_the_answer_names_the_one_repository_that_was_read() {
    let shop = shop();
    let list = ["directives", "list", "41"];
    assert_eq!(shop.ok("ada", &list)["onlyRepository"], "this repository");
    git(
        shop.repo(),
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/acme/shop.git",
        ],
    );
    assert_eq!(shop.ok("ada", &list)["onlyRepository"], "acme/shop");
    let text = said(&shop.run("ada", &list));
    assert!(text.contains("only acme/shop was read"), "{text}");
    let server = Server::of(["acme/shop".to_string()]);
    let answer = server.run("acme/shop", "ada", &list);
    assert!(answer["data"].get("onlyRepository").is_none(), "{answer:#}");
}

#[test]
fn directives_list_06_what_was_not_read_is_named_once_however_many_lines_it_concerns() {
    let shop = shop();
    for number in ["1", "2", "3/1", "3/2"] {
        mark(&shop, number, &["settled", "--into", "design#login"]);
    }
    let works = shop
        .repo()
        .join(paths::LEDGER_DIR)
        .join("kind=work_event/work=broken");
    std::fs::create_dir_all(&works).unwrap();
    std::fs::write(works.join("1.json"), "{").unwrap();
    write(shop.repo(), "docs/more.md", "## Login again {#login}\n");
    let numbers = ["directives", "list", "1", "2", "3", "4"];
    let answer = shop.ok("ada", &numbers);
    let named = answer["notRead"].as_array().unwrap();
    assert_eq!(named.len(), 2, "{answer:#}");
    let lines = answer["directives"].as_array().unwrap();
    let counts: Vec<&Value> = lines.iter().map(|line| &line["notReadCount"]).collect();
    assert_eq!(counts, [2, 2, 2, 1], "the last is settled into nothing");
    let text = said(&shop.run("ada", &numbers));
    for unread in named {
        let reason = unread["reason"].as_str().unwrap();
        assert_eq!(text.matches(reason).count(), 1, "{text}");
    }
}

#[test]
fn directives_list_07_a_page_looks_only_at_its_own_lines() {
    let shop = shop();
    mark(&shop, "3", &["settled", "--into", "design#login"]);
    write(shop.repo(), "docs/more.md", "## Login again {#login}\n");
    let list = ["directives", "list", "1", "2", "3", "--limit", "2"];
    let first = shop.answer("ada", &list);
    assert_eq!(states(&first["data"]), [("1", "open"), ("2", "open")]);
    assert!(first["data"].get("notRead").is_none(), "{first:#}");
    assert_eq!(first["meta"]["page"]["total"], 3);
    let cursor = first["meta"]["page"]["nextCursor"].as_str().unwrap();
    let last = shop.ok("ada", &[&list[..], &["--cursor", cursor]].concat());
    assert_eq!(states(&last), [("3", "unknown")]);
    assert_eq!(last["notRead"].as_array().unwrap().len(), 1, "{last:#}");
    // to choose by the state all of them are looked at
    let chosen = [&list[..], &["--directive-state", "unknown"]].concat();
    assert_eq!(states(&shop.ok("ada", &chosen)), [("3", "unknown")]);
}

#[test]
fn directives_list_08_a_number_that_holds_a_tilde_is_found_by_its_own_letters() {
    let shop = shop();
    mark(&shop, "a~b", &["answered", "--decision", "#12"]);
    mark(&shop, "a/b", &["nothing", "--reason", "it is so"]);
    mark(&shop, "c/d", &["nothing", "--reason", "it is so"]);
    let answer = shop.ok("ada", &["directives", "list", "a~b", "a/b", "c/d"]);
    let lines = answer["directives"].as_array().unwrap();
    let ids: Vec<&Value> = lines.iter().map(|line| &line["id"]).collect();
    assert_eq!(ids, [&json!("a~b"), &Value::Null, &json!("c~d")]);
    for (id, number, state) in [("a~b", "a~b", "answered"), ("c~d", "c/d", "nothing")] {
        let got = shop.ok("ada", &["directives", "get", id])["directive"].clone();
        assert_eq!(
            (&got["directive"], &got["state"]),
            (&json!(number), &json!(state))
        );
    }
}

#[test]
fn directives_list_09_a_number_no_id_can_hold_is_shown_in_full_by_the_list() {
    let shop = shop();
    mark(&shop, "#41", &["settled", "--into", "design#login"]);
    mark(&shop, "41", &["settled", "--into", "design#login"]);
    let error = shop.refused("ada", &["directives", "get", "#41"], "INPUT_INVALID");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("run `canon directives list <number>`"),
        "{hint}"
    );
    let answer = shop.ok("ada", &["directives", "list", "#41", "41"]);
    let lines = &answer["directives"];
    assert!(lines[0].get("id").is_none(), "{answer:#}");
    let counted = lines[0]["into"][0]["counted"].as_array().unwrap();
    assert_eq!(counted.len(), 2, "the login and the lockout: {answer:#}");
    assert!(lines[1]["into"][0].get("counted").is_none(), "{answer:#}");
}

/// Two repositories of one server, `acme/shop` and `acme/api`, each with the same design.
fn two() -> Server {
    Server::of(["acme/shop".to_string(), "acme/api".to_string()])
}

fn on(server: &Server, repository: &str, args: &[&str]) -> Value {
    let answer = server.run(repository, "ada", args);
    assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
    answer["data"].clone()
}

fn state_in(server: &Server, repository: &str, number: &str) -> Value {
    let id = number.replace('/', "~");
    on(server, repository, &["directives", "get", &id])["directive"].clone()
}

/// Builds `item` of `repository` on the server.
fn build_in(server: &Server, repository: &str, item: &str) {
    let opened = on(server, repository, &["works", "open", item]);
    let work = opened["id"].as_str().unwrap();
    let commit = git(server.shop(repository).repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");
    on(
        server,
        repository,
        &[
            "works",
            "close",
            work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented item changes",
        ],
    );
}

#[test]
fn directives_server_01_items_of_two_repositories_count_together_wherever_it_is_asked() {
    let server = two();
    for repository in ["acme/shop", "acme/api"] {
        let into = [
            "directives",
            "mark",
            "41/1",
            "settled",
            "--into",
            "design#payment",
        ];
        on(&server, repository, &into);
    }
    build_in(&server, "acme/api", "design#payment");
    for (here, other) in [("acme/shop", "acme/api"), ("acme/api", "acme/shop")] {
        let line = state_in(&server, here, "41/1");
        assert_eq!(line["state"], "settled", "asked in {here}: {line:#}");
        let into = line["into"].as_array().unwrap();
        assert_eq!(into.len(), 2, "asked in {here}: {line:#}");
        // an item of the repository that is asked names none
        for (repository, name) in [(here, Value::Null), (other, json!(other))] {
            let item = into.iter().find(|item| item["repository"] == name).unwrap();
            assert_eq!(
                item["builtSince"],
                repository == "acme/api",
                "asked in {here}: {line:#}"
            );
        }
    }
    build_in(&server, "acme/shop", "design#payment");
    for repository in ["acme/shop", "acme/api"] {
        assert_eq!(state_in(&server, repository, "41/1")["state"], "done");
    }
    // the later word of either ends what both said
    on(
        &server,
        "acme/api",
        &[
            "directives",
            "mark",
            "41/1",
            "open",
            "--reason",
            "it falls short",
        ],
    );
    let line = state_in(&server, "acme/shop", "41/1");
    assert_eq!(
        (&line["state"], &line["line"]["repository"]),
        (&json!("open"), &json!("acme/api"))
    );
}

#[test]
fn directives_server_02_a_work_of_another_repository_builds_the_item_and_names_the_number() {
    let server = two();
    on(
        &server,
        "acme/shop",
        &[
            "directives",
            "mark",
            "41",
            "settled",
            "--into",
            "design#payment",
        ],
    );
    let opened = on(
        &server,
        "acme/api",
        &[
            "works",
            "open",
            "acme/shop:design#payment",
            "--directive",
            "42",
        ],
    );
    let work = opened["id"].as_str().unwrap();
    for number in ["41", "42"] {
        assert_eq!(
            state_in(&server, "acme/shop", number)["state"],
            "in_work",
            "{number}"
        );
    }
    assert_eq!(
        state_in(&server, "acme/shop", "42")["works"][0]["repository"],
        "acme/api"
    );
    let commit = git(server.shop("acme/api").repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");
    on(
        &server,
        "acme/api",
        &[
            "works",
            "close",
            work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented item changes",
        ],
    );
    // 41 was settled into design#payment (whose item is now built -> done);
    // 42 was named directly on the closed work (awaits verification -> needs_verification).
    assert_eq!(state_in(&server, "acme/api", "41")["state"], "done", "41");
    assert_eq!(
        state_in(&server, "acme/api", "42")["state"],
        "needs_verification",
        "42"
    );
}

#[test]
fn directives_server_03_a_repository_that_was_not_read_makes_it_unknown_and_left() {
    let mut server = two();
    on(
        &server,
        "acme/shop",
        &["works", "open", "design#login", "--directive", "1"],
    );
    on(
        &server,
        "acme/shop",
        &["directives", "mark", "2", "nothing", "--reason", "it is so"],
    );
    server.broken = Some("acme/api");
    let list = ["directives", "list", "1", "2", "3", "--left"];
    let answer = on(&server, "acme/shop", &list);
    assert_eq!(states(&answer), [("2", "unknown"), ("3", "unknown")]);
    assert_eq!(
        answer["notRead"],
        json!([{"name": "acme/api", "reason": "its host did not answer"}])
    );
    assert_eq!(state_in(&server, "acme/shop", "1")["state"], "in_work");
}

#[test]
fn directives_server_04_a_closed_repository_is_counted_only_where_it_names_the_number_or_its_whole()
{
    let mut server = two();
    on(
        &server,
        "acme/api",
        &["works", "open", "design#login", "--directive", "41/1"],
    );
    on(
        &server,
        "acme/api",
        &["directives", "mark", "42", "answered", "--decision", "#12"],
    );
    let gone = on(
        &server,
        "acme/api",
        &["works", "open", "design#payment", "--directive", "43"],
    );
    on(
        &server,
        "acme/api",
        &[
            "works",
            "withdraw",
            gone["id"].as_str().unwrap(),
            "--reason",
            "not now",
        ],
    );
    server.closed = Some("acme/api");
    let answer = on(
        &server,
        "acme/shop",
        &["directives", "list", "41/1", "41", "41/2", "42/7", "43"],
    );
    assert_eq!(
        states(&answer),
        [
            ("41/1", "unknown"),
            ("41", "unknown"),
            ("41/2", "open"),
            ("42/7", "unknown"),
            ("43", "open")
        ]
    );
    assert_eq!(answer["directives"][0]["closedRepositories"], 1);
    assert!(
        !answer.to_string().contains("acme/api"),
        "it is not named: {answer:#}"
    );
}

#[test]
fn directives_server_05_a_private_work_counts_for_whoever_may_write_there_and_is_counted_for_the_others()
 {
    let mut server = two();
    server.private = true;
    server.read_only = Some("acme/api");
    on(
        &server,
        "acme/api",
        &[
            "works",
            "open",
            "design#login",
            "--directive",
            "41",
            "--private",
        ],
    );
    assert_eq!(state_in(&server, "acme/shop", "41")["state"], "in_work");
    let answer = server.run("acme/shop", "bo", &["directives", "list", "41"]);
    let answer = &answer["data"];
    assert_eq!(states(answer), [("41", "open")], "{answer:#}");
    assert_eq!(answer["privateNotCounted"], 1);
}

#[test]
fn directive_guards_g3_1_refuses_bare_whole_when_parts_exist_and_malformed_numbers() {
    let shop = shop();
    // Malformed directive numbers are refused before opening.
    for bad in ["41/0", "41/01", "41/-1", "41/", "/1", "41//2"] {
        let err = shop.refused(
            "ada",
            &["works", "open", "design#login", "--directive", bad],
            "INPUT_INVALID",
        );
        assert_eq!(err["field"], "/directive", "{bad}: {err:#}");
    }
    for spaced in ["#1 #3", "41 42"] {
        let out = shop.run(
            "ada",
            &[
                "works",
                "open",
                "design#login",
                "--directive",
                spaced,
                "--json",
            ],
        );
        let ans: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(ans["ok"], false, "{spaced}: {ans:#}");
        assert_eq!(ans["error"]["code"], "INPUT_INVALID", "{spaced}: {ans:#}");
    }
    // Once a numbered part exists, opening a new work on the bare whole directive is refused.
    let part = open(&shop, "design#payment", "77/2");
    let err = shop.refused(
        "ada",
        &["works", "open", "design#login", "--directive", "77"],
        "INPUT_INVALID",
    );
    assert_eq!(err["reason"], "DIRECTIVE_PART_REQUIRED", "{err:#}");
    assert_eq!(err["field"], "/directive", "{err:#}");
    assert_eq!(err["expected"], json!(["77/2"]), "{err:#}");
    // Opening a specific sibling part is allowed.
    let part1 = open(&shop, "design#login", "77/1");
    close(&shop, &part);
    close(&shop, &part1);
    assert_eq!(state(&shop, "77/1"), "needs_verification");
    assert_eq!(state(&shop, "77/2"), "needs_verification");
}

#[test]
fn directive_guards_g1_4_whole_work_cannot_complete_directive_with_missing_lower_part() {
    let shop = shop();
    // Open whole work first, then split out part 2 (leaving part 1 unmentioned).
    let whole = open(&shop, "design#login", "88");
    let part2 = open(&shop, "design#payment", "88/2");
    close(&shop, &whole);
    close(&shop, &part2);
    assert_eq!(state(&shop, "88/2"), "needs_verification");
    // Part 88/1 was never opened or settled, so whole 88 must remain open.
    assert_eq!(state(&shop, "88"), "open");
    // Once part 88/1 is settled as well, 88 becomes needs_verification (since 88/2 and whole await verification).
    mark(&shop, "88/1", &["nothing", "--reason", "covered already"]);
    assert_eq!(state(&shop, "88"), "needs_verification");
    mark(&shop, "88/2", &["done", "--evidence", "acme/shop#88"]);
    assert_eq!(state(&shop, "88"), "needs_verification");
    mark(&shop, "88", &["done", "--evidence", "acme/shop#88"]);
    assert_eq!(state(&shop, "88"), "done");
}

#[test]
fn directive_guards_g1_3_close_validates_evidence_decision_and_without_code_refs() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    // Non-existent evidence id is refused.
    let err = shop.refused(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            "code=evidence:nonexistent-ev",
        ],
        "WORK_RESULT_INVALID",
    );
    assert_eq!(err["field"], "/delivered", "{err:#}");
    // Placeholder or unstructured decision refs are refused.
    for bad in [
        "decision:done",
        "decision:none",
        "decision:ok",
        "decision:free-text",
    ] {
        let err = shop.refused(
            "ada",
            &[
                "works",
                "close",
                &work,
                "--delivered",
                &format!("code={bad}"),
            ],
            "WORK_RESULT_INVALID",
        );
        assert_eq!(err["field"], "/delivered", "{bad}: {err:#}");
    }
    // Structured decision id succeeds.
    let closed = shop.ok(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            "code=decision:ADR-42",
            "--what-changed",
            "Recorded architecture decision for login",
        ],
    );
    assert_eq!(closed["results"], json!(["code: decision ADR-42"]));

    // Without-code repository rejects bare unverified hex and accepts qualified repo@sha.
    let mut server = Server::of(["acme/ops".to_string(), "acme/app".to_string()]);
    server.without_code = Some("acme/ops");
    let opened = server.run(
        "acme/ops",
        "ada",
        &[
            "works",
            "open",
            "directive:91",
            "--for-repository",
            "none",
            "--title",
            "Ops task",
        ],
    );
    assert_eq!(opened["ok"], true, "{opened:#}");
    let ops_work = opened["data"]["id"].as_str().unwrap();
    let bare_hex = server.run(
        "acme/ops",
        "ada",
        &[
            "works",
            "close",
            ops_work,
            "--delivered",
            "code=deadbeef1234",
        ],
    );
    assert_eq!(bare_hex["ok"], false, "{bare_hex:#}");
    assert_eq!(
        bare_hex["error"]["code"], "WORK_RESULT_INVALID",
        "{bare_hex:#}"
    );
    let qualified = server.run(
        "acme/ops",
        "ada",
        &[
            "works",
            "close",
            ops_work,
            "--delivered",
            "code=acme/app@deadbeef1234",
            "--what-changed",
            "Deployed qualified app commit for ops task",
        ],
    );
    assert_eq!(qualified["ok"], true, "{qualified:#}");
}

#[test]
fn directives_register_01_idempotent_not_found_and_merged_released_marks() {
    let shop = shop();

    // Register idempotently by id without storing directive text.
    let first = shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "801",
            "--source-ref",
            "chat:msg-801",
            "--at",
            "2027-01-01T00:00:00Z",
        ],
    );
    assert!(first["alreadyRegistered"].is_null(), "{first:#}");
    let repeat = shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "801",
            "--source-ref",
            "chat:msg-801",
            "--at",
            "2027-01-01T00:00:00Z",
        ],
    );
    assert_eq!(repeat["alreadyRegistered"], true, "{repeat:#}");
    assert_eq!(repeat["id"], first["id"]);

    // Once directives are registered, single-id `get` still refuses unregistered ids with
    // DIRECTIVE_NOT_FOUND, while batch `list` succeeds and reports unregistered ids in `notFound`.
    let missing_out = shop.run("ada", &["directives", "get", "99999", "--json"]);
    assert_eq!(missing_out.status.code(), Some(2), "{}", said(&missing_out));
    let missing: Value = serde_json::from_slice(&missing_out.stdout).unwrap();
    assert_eq!(
        missing["error"]["code"], "DIRECTIVE_NOT_FOUND",
        "{missing:#}"
    );

    let missing_only = shop.ok("ada", &["directives", "list", "99999"]);
    assert_eq!(
        missing_only["directives"],
        serde_json::json!([]),
        "{missing_only:#}"
    );
    assert_eq!(
        missing_only["notFound"],
        serde_json::json!(["99999"]),
        "{missing_only:#}"
    );

    // Mixed batch: registered directives return their state intact and unregistered ids are
    // reported in `notFound` without aborting the batch.
    let mixed = shop.ok("ada", &["directives", "list", "801", "99999", "99998"]);
    let items = mixed["directives"].as_array().expect("directives array");
    assert_eq!(items.len(), 1, "{mixed:#}");
    assert_eq!(items[0]["directive"], "801", "{mixed:#}");
    assert_eq!(items[0]["state"], "open", "{mixed:#}");
    assert_eq!(
        mixed["notFound"],
        serde_json::json!(["99999", "99998"]),
        "{mixed:#}"
    );

    // When all requested ids are registered, `notFound` is omitted.
    let all_found = shop.ok("ada", &["directives", "list", "801"]);
    assert!(all_found.get("notFound").is_none(), "{all_found:#}");

    // Human text mode prints `not found: ...` for unregistered ids in a batch.
    let mixed_human = shop.run("ada", &["directives", "list", "801", "99999"]);
    assert!(mixed_human.status.success(), "{}", said(&mixed_human));
    let human_stdout = String::from_utf8_lossy(&mixed_human.stdout);
    assert!(human_stdout.contains("801  open"), "{human_stdout}");
    assert!(human_stdout.contains("not found: 99999"), "{human_stdout}");

    // Mark merged -> state is merged; mark released -> state is released (never deployed).
    shop.ok(
        "ada",
        &[
            "directives",
            "mark",
            "801",
            "merged",
            "--pr",
            "42",
            "--rev",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--release-repo",
            "acme/shop",
        ],
    );
    let merged = shop.ok("ada", &["directives", "get", "801"]);
    assert_eq!(merged["directive"]["state"], "merged", "{merged:#}");

    shop.ok(
        "ada",
        &[
            "directives",
            "mark",
            "801",
            "released",
            "--tag",
            "v1.2.0",
            "--rev",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--release-repo",
            "acme/shop",
        ],
    );
    let released = shop.ok("ada", &["directives", "get", "801"]);
    assert_eq!(released["directive"]["state"], "released", "{released:#}");
}

#[test]
fn directives_083_needs_verification_done_standing_exclude_link_precedence_and_non_implementing() {
    let shop = shop();

    // Register directives 901..905.
    for id in ["901", "902", "903", "904", "905"] {
        shop.ok(
            "ada",
            &[
                "directives",
                "register",
                "--id",
                id,
                "--source-ref",
                &format!("chat:msg-{id}"),
            ],
        );
    }

    // 1. Closing a work on directive 901 transitions to `needs_verification` (never auto-`done`),
    //    and `--left` includes `needs_verification`.
    let w1 = open(&shop, "design#login", "901");
    close(&shop, &w1);
    assert_eq!(state(&shop, "901"), "needs_verification");
    let left = shop.ok("ada", &["directives", "list", "901", "--left"]);
    assert_eq!(states(&left), [("901", "needs_verification")]);

    // Marking `done --evidence` verifies completion and removes it from `--left`.
    // Also verify `--dry-run` reports `unchanged: false` (never `unchanged: true`) for a new write.
    let dry = mark(
        &shop,
        "901",
        &[
            "done",
            "--evidence",
            "acme/shop#42",
            "--work",
            &w1,
            "--dry-run",
        ],
    );
    assert_ne!(
        dry["unchanged"], true,
        "--dry-run on a new mark must never report unchanged: true: {dry:#}"
    );
    assert_eq!(state(&shop, "901"), "needs_verification");

    mark(
        &shop,
        "901",
        &["done", "--evidence", "acme/shop#42", "--work", &w1],
    );
    assert_eq!(state(&shop, "901"), "done");
    let left_after = shop.ok("ada", &["directives", "list", "901", "--left"]);
    assert_eq!(states(&left_after), []);

    // 2. Precedence fix: an open work on an already-`done` directive stays in `beside`
    //    and does NOT override `done` back to `in_work`.
    let w_extra = open(&shop, "design#payment", "901");
    let d901 = get(&shop, "901");
    assert_eq!(d901["state"], "done", "{d901:#}");
    assert!(
        ids(&d901["beside"]).contains(&w_extra.as_str()),
        "open work on terminal directive must appear in beside: {d901:#}"
    );

    // 3. `standing --enforced-by` marks a standing directive and removes it from `--left`.
    mark(
        &shop,
        "902",
        &["standing", "--enforced-by", "lint:no-unwrap"],
    );
    assert_eq!(state(&shop, "902"), "standing");
    assert_eq!(
        states(&shop.ok("ada", &["directives", "list", "902", "--left"])),
        []
    );

    // 4. `exclude-work` excludes an unrelated work and moves it to `beside`, returning 903 to `open`.
    let w3 = open(&shop, "design#lockout", "903");
    assert_eq!(state(&shop, "903"), "in_work");
    mark(
        &shop,
        "903",
        &[
            "exclude-work",
            "--work",
            &w3,
            "--reason",
            "unrelated triage work",
        ],
    );
    let d903 = get(&shop, "903");
    assert_eq!(d903["state"], "open", "{d903:#}");
    assert!(
        ids(&d903["beside"]).contains(&w3.as_str()),
        "excluded work must appear in beside: {d903:#}"
    );

    // 5. `link-work` links an already-closed work to 904 without mutating the work record.
    let reopen_w1 = format!("after:{w1}");
    let w4 = shop.opened("ada", &["design#login", "--because", &reopen_w1]);
    close(&shop, &w4);
    assert_eq!(state(&shop, "904"), "open");
    mark(&shop, "904", &["link-work", "--work", &w4]);
    let d904 = get(&shop, "904");
    assert_eq!(d904["state"], "needs_verification", "{d904:#}");
    assert!(
        ids(&d904["works"]).contains(&w4.as_str()),
        "linked work must be associated with directive 904: {d904:#}"
    );

    // 6. `directives.non_implementing.performers` in canon.yaml routes triage performer works to `beside`.
    write(
        shop.repo(),
        "canon.yaml",
        "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/design.md\"}\ndirectives:\n  non_implementing:\n    performers: [triage-bot]\n",
    );
    let reopen_w4 = format!("after:{w4}");
    let w5 = shop.opened(
        "triage-bot",
        &[
            "design#login",
            "--directive",
            "905",
            "--because",
            &reopen_w4,
        ],
    );
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    shop.ok(
        "triage-bot",
        &[
            "works",
            "close",
            &w5,
            "--delivered",
            &format!("code={commit}"),
            "--what-changed",
            "Triage review completed",
        ],
    );
    let d905 = get(&shop, "905");
    assert_eq!(
        d905["state"], "open",
        "non-implementing performer work must not close or move directive out of open: {d905:#}"
    );
    assert!(
        ids(&d905["beside"]).contains(&w5.as_str()),
        "non-implementing work must appear in beside: {d905:#}"
    );
}

#[test]
fn directives_083_migrate_links_imports_skips_duplicates_and_missing_works() {
    let shop = shop();
    shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "910",
            "--source-ref",
            "chat:msg-910",
        ],
    );
    let w_closed = shop.opened("ada", &["design#login"]);
    close(&shop, &w_closed);

    let links_json = json!({
        "links": [
            { "directive": "910", "work": w_closed, "reason": "backfill link" },
            { "directive": "910", "work": w_closed, "reason": "duplicate in batch" },
            { "directive": "910", "work": "no-such-work-id" }
        ]
    });
    let links_file = shop.repo().join("links.json");
    std::fs::write(&links_file, links_json.to_string()).unwrap();

    // Dry-run reports counts without writing lines.
    let dry = shop.ok(
        "ada",
        &[
            "directives",
            "migrate-links",
            "--file",
            links_file.to_str().unwrap(),
            "--dry-run",
        ],
    );
    assert_eq!(dry["dryRun"], true, "{dry:#}");
    assert_eq!(dry["migrated"], 1, "{dry:#}");
    assert_eq!(dry["skippedAlreadyLinked"], 1, "{dry:#}");
    assert_eq!(dry["skippedMissingWork"], 1, "{dry:#}");
    assert_eq!(state(&shop, "910"), "open");

    // Real run writes the link without mutating the closed work.
    let real = shop.ok(
        "ada",
        &[
            "directives",
            "migrate-links",
            "--file",
            links_file.to_str().unwrap(),
        ],
    );
    assert_eq!(real["migrated"], 1, "{real:#}");
    assert_eq!(real["skippedAlreadyLinked"], 1, "{real:#}");
    assert_eq!(real["skippedMissingWork"], 1, "{real:#}");
    assert_eq!(state(&shop, "910"), "needs_verification");

    // Re-running skips everything as already linked.
    let repeat = shop.ok(
        "ada",
        &[
            "directives",
            "migrate-links",
            "--file",
            links_file.to_str().unwrap(),
        ],
    );
    assert_eq!(repeat["migrated"], 0, "{repeat:#}");
    assert_eq!(repeat["skippedAlreadyLinked"], 2, "{repeat:#}");
}

#[test]
fn directives_register_02_tilde_part_id_canonicalizes_to_slash_and_rolls_up_into_parent() {
    let shop = shop();

    // Register parent directive and two sub-parts using ATIP-safe `~` separator.
    shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "920",
            "--source-ref",
            "chat:msg-920",
        ],
    );
    let p1 = shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "920~1",
            "--source-ref",
            "chat:msg-920#1",
        ],
    );
    assert_eq!(p1["directive"], "920/1", "{p1:#}");
    assert!(p1.get("alreadyRegistered").is_none(), "{p1:#}");

    let p2 = shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "920~2",
            "--source-ref",
            "chat:msg-920#2",
        ],
    );
    assert_eq!(p2["directive"], "920/2", "{p2:#}");

    // Re-registering `920~1` is idempotent and returns canonical `920/1`.
    let p1_again = shop.ok(
        "ada",
        &[
            "directives",
            "register",
            "--id",
            "920~1",
            "--source-ref",
            "chat:msg-920#1",
        ],
    );
    assert_eq!(p1_again["directive"], "920/1", "{p1_again:#}");
    assert_eq!(p1_again["alreadyRegistered"], true, "{p1_again:#}");

    // Parent `920` sees both registered parts in `parts`, and `directives get 920~1` resolves cleanly.
    let parent = get(&shop, "920");
    let parts: Vec<&str> = parent["parts"]
        .as_array()
        .expect("parent parts")
        .iter()
        .filter_map(|p| p["directive"].as_str())
        .collect();
    assert_eq!(parts, vec!["920/1", "920/2"], "{parent:#}");

    let part_one = get(&shop, "920~1");
    assert_eq!(part_one["directive"], "920/1", "{part_one:#}");
    assert_eq!(part_one["id"], "920~1", "{part_one:#}");

    // Opening a work against bare parent `920` is refused because registered parts `920/1` and `920/2` exist.
    let err = shop.refused(
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--title",
            "Bare parent work",
            "--directive",
            "920",
        ],
        "INPUT_INVALID",
    );
    assert_eq!(err["reason"], "DIRECTIVE_PART_REQUIRED", "{err:#}");
    assert_eq!(err["expected"], json!(["920/1", "920/2"]), "{err:#}");

    // Working on `920/1` and finishing `920/2` rolls up through `rule.rs` into parent `920`.
    let w1 = open(&shop, "design#login", "920/1");
    mark(&shop, "920/2", &["done", "--evidence", "acme/shop#922"]);
    assert_eq!(state(&shop, "920/1"), "in_work");
    assert_eq!(state(&shop, "920/2"), "done");
    assert_eq!(state(&shop, "920"), "in_work");

    close(&shop, &w1);
    assert_eq!(state(&shop, "920/1"), "needs_verification");
    assert_eq!(state(&shop, "920"), "needs_verification");

    mark(&shop, "920/1", &["done", "--evidence", "acme/shop#921"]);
    mark(&shop, "920", &["done", "--evidence", "acme/shop#920"]);
    assert_eq!(state(&shop, "920"), "done");
}
