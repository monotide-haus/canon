//! `canon milestones list` and `get`, and what `canon roadmap check` says of `links.items` and `links.works`, through the real
//! binary. A test named `milestones_<area>_NN_…` proves the scenario `milestones.<area>.NN`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::{
    Actor, Envelope, ItemEvent, RecordKind, RoleId, Subject, SubjectId, SubjectStatus,
};
use canon_store::store::Store;
use serde_json::{json, Value};
use works_shop::{git, said, shop, write, Server, Shop, SETTINGS};

const ROADMAP: &str = "spec/roadmap.json";

/// A roadmap of one milestone for each `(id, links)`, in that order.
fn roadmap(shop: &Shop, milestones: &[(&str, Value)]) {
    let milestones: Vec<Value> = milestones
        .iter()
        .enumerate()
        .map(|(n, (id, links))| {
            json!({"id": id, "title": format!("Milestone {id}"), "order": n + 1, "links": links})
        })
        .collect();
    let document = json!({"schemaVersion": 2, "milestones": milestones});
    write(shop.repo(), ROADMAP, &document.to_string());
}

fn get(shop: &Shop, id: &str) -> Value {
    shop.ok("ada", &["milestones", "get", id])
}

fn state(shop: &Shop, id: &str) -> Value {
    get(shop, id)["milestone"]["state"].clone()
}

/// The sum of an items milestone; the six states add up to what is named.
fn sum(answer: &Value) -> Value {
    let counted = &answer["milestone"]["counted"];
    assert_eq!(counted["what"], "items", "{answer:#}");
    let number = |name: &str| counted[name].as_u64().unwrap();
    let states = ["built", "inWork", "open", "deferred", "dropped", "note"];
    assert_eq!(
        states.iter().map(|name| number(name)).sum::<u64>(),
        number("named"),
        "{answer:#}"
    );
    counted.clone()
}

fn defer(item: &str) -> [&str; 7] {
    [
        "items",
        "defer",
        item,
        "--until",
        "2099-01-31",
        "--reason",
        "after the release",
    ]
}

/// Opens a fix on `item` and closes it with the commit that is checked out.
fn build(shop: &Shop, item: &str) -> String {
    let work = shop.opened("ada", &[item]);
    close(shop, &work);
    work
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
            "Implemented milestone item",
        ],
    );
}

/// Writes a line about an item as another clone would have.
fn written(shop: &Shop, said: Value) {
    let mut event = json!({
        "schema": 1, "kind": "item_event", "at": "2026-01-01T10:00:00Z", "actor": {"agent_id": "ada"},
        "authority": "unapproved-policy", "event_id": ulid::Ulid::new().to_string(), "seq": 1
    });
    let members = event.as_object_mut().unwrap();
    members.extend(said.as_object().unwrap().clone());
    let line: ItemEvent = serde_json::from_value(event).unwrap();
    Store::new(shop.repo(), false).persist(&line).unwrap();
}

fn opened(server: &Server, repository: &str, args: &[&str]) -> String {
    let answer = server.run(repository, "ada", &[&["works", "open"], args].concat());
    let id = answer["data"]["id"].as_str();
    id.unwrap_or_else(|| panic!("{answer:#}")).to_string()
}

#[test]
fn milestones_state_10_items_that_are_built_put_off_and_dropped_move_the_milestone_to_done() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#shop"]}))]);
    // the section counts the three below it
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "planned");
    assert_eq!(
        (&sum(&answer)["named"], &sum(&answer)["open"]),
        (&json!(4), &json!(4))
    );

    let work = shop.opened("ada", &["design#login"]);
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "in_progress");
    assert_eq!(sum(&answer)["inWork"], 1);
    let mut left = answer["left"].as_array().unwrap().iter();
    let login = left.find(|held| held["id"] == "design#login").unwrap();
    assert_eq!(login["grounds"], json!([{"kind": "work", "id": work}]));
    shop.ok("ada", &["works", "wait", &work, "--on", "the licence"]);
    assert_eq!(get(&shop, "first")["milestone"]["blocked"], json!([work]));
    close(&shop, &work);
    assert_eq!(sum(&get(&shop, "first"))["built"], 1);

    build(&shop, "design#shop");
    let put_off = shop.ok("ada", &defer("design#lockout"));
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
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "in_progress", "{answer:#}");
    assert_eq!(
        (&sum(&answer)["deferred"], &sum(&answer)["dropped"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(answer["left"][0]["grounds"][0]["id"], put_off["id"]);

    build(&shop, "design#lockout");
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "done", "{answer:#}");
    assert_eq!(answer["left"], json!([]));

    // a work on a built item makes it in work again
    shop.opened(
        "ada",
        &["design#login", "--because", &format!("wrong:{work}")],
    );
    assert_eq!(state(&shop, "first"), "in_progress");
}

#[test]
fn milestones_state_11_a_deferral_whose_day_has_passed_leaves_the_item_open() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#payment"]}))]);
    let deferred = json!({"item": "design#payment", "event": "deferred", "until": "2026-01-31", "reason": "later"});
    written(&shop, deferred);
    let answer = get(&shop, "first");
    assert_eq!(
        (&sum(&answer)["open"], &sum(&answer)["deferred"]),
        (&json!(1), &json!(0))
    );
}

#[test]
fn milestones_state_12_a_renamed_or_split_item_is_counted_without_a_change_of_the_roadmap() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    git(shop.repo(), &["switch", "-qc", "design"]);
    write(
        shop.repo(),
        "docs/design.md",
        "# Shop {#shop}\n\n## Code {#code}\n\n## Link {#link}\n\n## Payment {#payment}\n",
    );
    git(shop.repo(), &["commit", "-qam", "rewrite"]);
    // gone without a word: canon cannot say what it was
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "unknown");
    assert_eq!(answer["milestone"]["notRead"][0]["name"], "design#login");

    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--split",
            "design#code",
            "--split",
            "design#link",
        ],
    );
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "planned");
    assert_eq!(sum(&answer)["named"], 2);
    let left: Vec<&Value> = answer["left"]
        .as_array()
        .unwrap()
        .iter()
        .map(|held| &held["id"])
        .collect();
    assert_eq!(left, [&json!("design#code"), &json!("design#link")]);
}

#[test]
fn milestones_state_15_an_open_work_of_a_repository_that_is_not_read_makes_an_items_milestone_unknown(
) {
    let mut server = Server::of(["acme/shop".to_string(), "acme/other".to_string()]);
    roadmap(
        server.shop("acme/shop"),
        &[("first", json!({"items": ["design#payment"]}))],
    );
    let work = opened(&server, "acme/shop", &["design#payment"]);
    let commit = git(server.shop("acme/shop").repo(), &["rev-parse", "HEAD"]);
    let delivered = format!("code={commit}");
    let close = [
        "works",
        "close",
        &work,
        "--delivered",
        &delivered,
        "--what-changed",
        "Implemented payment milestone item",
    ];
    let closed = server.run("acme/shop", "ada", &close);
    assert_eq!(closed["ok"], true, "{closed:#}");
    let first = |server: &Server| {
        let answer = server.run("acme/shop", "ada", &["milestones", "get", "first"]);
        answer["data"]["milestone"].clone()
    };

    // a repository that cannot be read and holds no open work on a counted item changes nothing
    server.closed = Some("acme/other");
    assert_eq!(first(&server)["state"], "done");

    server.closed = None;
    // one more item, open here, that a work of the other repository is about
    let both = json!({"items": ["design#payment", "design#login"]});
    roadmap(server.shop("acme/shop"), &[("first", both)]);
    opened(&server, "acme/other", &["acme/shop:design#login"]);
    let because = format!("wrong:{work}");
    let again = ["acme/shop:design#payment", "--because", &because];
    opened(&server, "acme/other", &again);
    assert_eq!(first(&server)["state"], "in_progress");
    server.closed = Some("acme/other");
    let get = server.run("acme/shop", "ada", &["milestones", "get", "first"]);
    assert_eq!(get["data"]["left"][0]["id"], "design#login", "{get:#}");
    let list = server.run("acme/shop", "ada", &["milestones", "list"]);
    for (answer, milestone) in [
        (&get, &get["data"]["milestone"]),
        (&list, &list["data"]["milestones"][0]),
    ] {
        assert_eq!(
            (&milestone["state"], &milestone["closedRepositories"]),
            (&json!("unknown"), &json!(1)),
            "{answer:#}"
        );
        assert!(!answer.to_string().contains("acme/other"), "{answer:#}");
    }
}

#[test]
fn milestones_state_05_a_source_that_does_not_read_makes_the_state_unknown() {
    let shop = shop();
    let screens = "    - {id: screens, json: screens.json, list: /screens, item: id}\n";
    write(shop.repo(), "canon.yaml", &format!("{SETTINGS}{screens}"));
    write(shop.repo(), "screens.json", "{\"screens\": [");
    let links = json!({"items": ["design#payment", "screens#home"]});
    roadmap(&shop, &[("first", links)]);
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "unknown", "{answer:#}");
    let not_read = answer["milestone"]["notRead"].as_array().unwrap();
    let is_named = not_read.iter().any(|held| held["name"] == "screens");
    assert!(is_named, "{answer:#}");
    let counted = sum(&answer);
    assert_eq!(
        (&counted["named"], &counted["open"]),
        (&json!(1), &json!(1))
    );
}

#[test]
fn milestones_state_16_a_works_milestone_names_its_work_after_the_item_it_is_about_was_split() {
    let shop = shop();
    let work = build(&shop, "design#login");
    roadmap(&shop, &[("first", json!({"works": [work]}))]);
    write(
        shop.repo(),
        "docs/design.md",
        "# Shop {#shop}\n\n## Code {#code}\n\n## Link {#link}\n\n## Payment {#payment}\n",
    );
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--split",
            "design#code",
            "--split",
            "design#link",
        ],
    );
    assert_eq!(
        get(&shop, "first")["milestone"]["notLookedAtSince"],
        json!([{"kind": "work", "id": work}])
    );
}

#[test]
fn milestones_works_04_a_work_that_one_of_another_repository_blocks_is_named() {
    let server = Server::of(["acme/shop".to_string(), "acme/other".to_string()]);
    let held = opened(&server, "acme/shop", &["design#login"]);
    let other = opened(&server, "acme/other", &["design#payment"]);
    roadmap(
        server.shop("acme/shop"),
        &[("first", json!({"works": [held]}))],
    );
    let block = ["works", "block", &other, "--on", &held];
    let blocked = server.run("acme/other", "ada", &block);
    assert_eq!(blocked["ok"], true, "{blocked:#}");
    let answer = server.run("acme/shop", "ada", &["milestones", "get", "first"]);
    assert_eq!(answer["data"]["milestone"]["blocked"], json!([held]));
}

#[test]
fn milestones_state_14_a_work_nobody_looked_at_since_the_item_changed_is_named_until_somebody_does()
{
    let shop = shop();
    let work = build(&shop, "design#login");
    roadmap(
        &shop,
        &[
            ("items", json!({"items": ["design#login"]})),
            ("works", json!({"works": [work]})),
        ],
    );
    let waiting = |id: &str| get(&shop, id)["milestone"].get("notLookedAtSince").cloned();
    assert_eq!((waiting("items"), waiting("works")), (None, None));

    let mark = ["items", "mark", "design#login"];
    let changed = [&mark[..], &["changed", "--decision", "#7"]].concat();
    shop.ok("ada", &changed);
    let named = Some(json!([{"kind": "work", "id": work}]));
    assert_eq!((waiting("items"), waiting("works")), (named.clone(), named));

    let looked = [&mark[..], &["looked", "--for", &work]].concat();
    shop.ok("ada", &looked);
    assert_eq!((waiting("items"), waiting("works")), (None, None));
}

#[test]
fn milestones_works_01_a_work_of_a_repository_that_is_not_read_makes_the_state_unknown() {
    let mut server = Server::of(["acme/shop".to_string(), "acme/other".to_string()]);
    let opened = server.run("acme/other", "ada", &["works", "open", "design#login"]);
    let work = opened["data"]["id"].as_str().unwrap().to_string();
    roadmap(
        server.shop("acme/shop"),
        &[("first", json!({"works": [work]}))],
    );

    let answer = server.run("acme/shop", "ada", &["milestones", "get", "first"]);
    let milestone = &answer["data"]["milestone"];
    assert_eq!(milestone["state"], "in_progress", "{answer:#}");
    assert_eq!(
        milestone["counted"],
        json!({"what": "works", "named": 1, "finished": 0})
    );
    assert_eq!(answer["data"]["left"][0]["repository"], "acme/other");

    server.closed = Some("acme/other");
    let answer = server.run("acme/shop", "ada", &["milestones", "get", "first"]);
    let milestone = &answer["data"]["milestone"];
    assert_eq!(milestone["state"], "unknown", "{answer:#}");
    assert_eq!(milestone["notRead"][0]["name"], work.as_str());
    // canon cannot look there, so it does not call the id none
    let checked = server.run("acme/shop", "ada", &["roadmap", "check"]);
    assert_eq!(checked["data"]["violations"], json!([]), "{checked:#}");
}

#[test]
fn milestones_works_02_a_chain_is_the_brought_in_work_that_had_its_number() {
    let shop = shop();
    let line = json!({
        "id": "w1", "formerIds": ["hof_1"], "title": "Lantern repair", "openedAt": "2026-10-01T10:00:00Z",
        "forRepositories": [], "lastNumber": 2,
        "ended": {"at": "2026-10-04T10:00:00Z", "how": "closed", "results": ["acme/shop#12"]}
    });
    write(shop.repo(), ".home/works.ndjson", &format!("{line}\n"));
    shop.ok(
        "importer",
        &["works-import", "--file", ".home/works.ndjson"],
    );
    roadmap(
        &shop,
        &[("first", json!({"chains": ["hof_1", "hof_never"]}))],
    );
    let answer = get(&shop, "first");
    assert_eq!(answer["milestone"]["state"], "done", "{answer:#}");
    assert_eq!(
        answer["milestone"]["counted"],
        json!({"what": "works", "named": 1, "finished": 1})
    );
}

#[test]
fn milestones_works_03_a_work_another_one_blocks_is_named_until_that_is_settled() {
    let shop = shop();
    let held = shop.opened("ada", &["design#login"]);
    let other = shop.opened("ada", &["design#payment"]);
    roadmap(&shop, &[("first", json!({"works": [held]}))]);
    assert_eq!(get(&shop, "first")["milestone"].get("blocked"), None);
    shop.ok("ada", &["works", "block", &other, "--on", &held]);
    assert_eq!(get(&shop, "first")["milestone"]["blocked"], json!([held]));
    shop.ok("ada", &["works", "settle", &other, "--note", "it goes on"]);
    assert_eq!(get(&shop, "first")["milestone"].get("blocked"), None);
}

#[test]
fn milestones_commands_01_list_says_each_state_in_order_and_what_it_was_counted_from() {
    let shop = shop();
    let store = Store::new(shop.repo(), false);
    let actor = Actor::new("canon", RoleId::parse("implementer").unwrap());
    let subject = Subject::new(
        Envelope::current(
            RecordKind::Subject,
            "2026-12-01T00:00:00Z".parse().unwrap(),
            actor,
        ),
        SubjectId::parse("login").unwrap(),
        "Login",
        "s",
        "dev",
        SubjectStatus::Shipped,
        RoleId::parse("implementer").unwrap(),
    );
    store.persist(&subject).unwrap();
    git(shop.repo(), &["tag", "v1.0.0"]);
    let release = |version: &str| json!({"release": {"tagPrefix": "v", "version": version}});
    let mut dependent = release("2.0.0");
    dependent["directives"] = json!(["41"]);
    roadmap(
        &shop,
        &[
            ("subjects", json!({"canon": ["login"]})),
            ("tagged", release("1.0.0")),
            ("untagged", dependent),
            ("unnamed", json!({"directives": ["41"]})),
        ],
    );
    let mut document: Value =
        serde_json::from_slice(&std::fs::read(shop.repo().join(ROADMAP)).unwrap()).unwrap();
    document["milestones"][3]["dependsOn"] = json!(["tagged", "untagged"]);
    write(shop.repo(), ROADMAP, &document.to_string());

    let answer = shop.answer("ada", &["milestones", "list"]);
    let listed: Vec<(&str, &str, &str)> = answer["data"]["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|held| {
            (
                held["id"].as_str().unwrap(),
                held["state"].as_str().unwrap(),
                held["counted"]["what"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("subjects", "done", "subjects"),
            ("tagged", "done", "release"),
            ("untagged", "planned", "release"),
            ("unnamed", "planned", "nothing"),
        ],
        "{answer:#}"
    );
    assert_eq!(
        answer["data"]["milestones"][3]["unfinishedDependsOn"],
        json!(["untagged"])
    );
    assert_eq!(
        get(&shop, "unnamed")["milestone"]["unfinishedDependsOn"],
        json!(["untagged"])
    );

    let first = shop.answer("ada", &["milestones", "list", "--limit", "3"]);
    let cursor = first["meta"]["page"]["nextCursor"].as_str().unwrap();
    let rest = shop.ok(
        "ada",
        &["milestones", "list", "--limit", "3", "--cursor", cursor],
    );
    assert_eq!(rest["milestones"][0]["id"], "unnamed");
    assert_eq!(rest["milestones"].as_array().unwrap().len(), 1);

    let out = shop.run("ada", &["milestones", "get", "tagged"]);
    assert!(
        said(&out).contains("counted by its release alone"),
        "{}",
        said(&out)
    );
}

#[test]
fn milestones_commands_02_a_milestone_that_is_not_there_and_a_roadmap_that_does_not_read_are_refused(
) {
    let shop = shop();
    assert_eq!(
        shop.ok("ada", &["milestones", "list"])["milestones"],
        json!([])
    );
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let error = shop.refused(
        "ada",
        &["milestones", "get", "second"],
        "MILESTONE_NOT_FOUND",
    );
    assert_eq!(error["field"], "/id");
    write(shop.repo(), ROADMAP, "{\"schemaVersion\": 2}");
    shop.refused("ada", &["milestones", "list"], "ROADMAP_INVALID");
}

#[test]
fn milestones_check_01_an_id_that_no_item_and_no_work_has_is_reported() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--same",
            "design#payment",
        ],
    );
    write(
        shop.repo(),
        "docs/design.md",
        "# Shop {#shop}\n\n## Payment {#payment}\n\n### Lockout {#lockout}\n",
    );
    // `login` is gone, and a line says where it went
    roadmap(
        &shop,
        &[(
            "first",
            json!({"items": ["design#login", "design#shop"], "works": [work]}),
        )],
    );
    let out = shop.run("ada", &["roadmap", "check", "--json"]);
    assert!(out.status.success(), "{}", said(&out));

    roadmap(
        &shop,
        &[("first", json!({"items": ["design#nowhere", "login"]}))],
    );
    let out = shop.run("ada", &["roadmap", "check", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut found: Vec<&str> = answer["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|held| held["code"].as_str().unwrap())
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        ["ROADMAP_INVALID_SCHEMA", "ROADMAP_UNKNOWN_ITEM"],
        "{answer:#}"
    );
}

#[test]
fn milestones_check_02_an_id_whose_line_leads_to_nothing_or_in_a_circle_is_reported() {
    let shop = shop();
    let replace = ["items", "replace"];
    let same = ["design#login", "--same", "design#payment"];
    shop.ok("ada", &[&replace[..], &same].concat());
    let dropped = ["design#lockout", "--dropped", "--decision", "#7"];
    shop.ok("ada", &[&replace[..], &dropped].concat());
    // two clones that were merged can hold a circle
    for (item, to) in [("design#a", "design#b"), ("design#b", "design#a")] {
        written(&shop, json!({"item": item, "event": "same", "to": to}));
    }
    // `payment` goes without a word
    write(shop.repo(), "docs/design.md", "# Shop {#shop}\n");
    roadmap(
        &shop,
        &[(
            "first",
            json!({"items": ["design#login", "design#lockout", "design#a"]}),
        )],
    );
    let out = shop.run("ada", &["roadmap", "check", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let found: Vec<&str> = answer["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|held| held["message"].as_str().unwrap())
        .collect();
    assert_eq!(found.len(), 2, "{answer:#}");
    assert!(found[0].contains("`design#login`"), "{answer:#}");
    assert!(found[1].contains("`design#a`"), "{answer:#}");
}

#[test]
fn milestones_check_03_a_work_id_is_called_none_only_where_every_repository_is_read() {
    let shop = shop();
    let named = [("first", json!({"works": ["w9"]}))];
    roadmap(&shop, &named);
    let checked = shop.ok("ada", &["roadmap", "check"]);
    assert_eq!(checked["violations"], json!([]));
    let not_checked = checked["notChecked"][0]["message"].as_str().unwrap();
    assert!(not_checked.contains("`w9`"), "{checked:#}");

    let server = Server::of(["acme/shop".to_string()]);
    roadmap(server.shop("acme/shop"), &named);
    let checked = server.run("acme/shop", "ada", &["roadmap", "check"]);
    assert_eq!(
        checked["data"]["violations"][0]["code"], "ROADMAP_UNKNOWN_WORK",
        "{checked:#}"
    );
}

#[test]
fn milestones_commands_03_list_and_get_expose_target_owner_and_transitive_root_blockers() {
    let shop = shop();
    let held = shop.opened("ada", &["design#login"]);
    shop.ok("ada", &["works", "wait", &held, "--on", "upstream review"]);
    let document = json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m1",
                "title": "Foundation",
                "order": 1,
                "target": "2027-02-01",
                "owner": "platform-owner",
                "links": {"works": [held]}
            },
            {
                "id": "m2",
                "title": "Mid-tier",
                "order": 2,
                "dependsOn": ["m1"],
                "target": "2027-03-01",
                "owner": "api-owner",
                "links": {"items": ["design#payment"]}
            },
            {
                "id": "m3",
                "title": "Launch",
                "order": 3,
                "dependsOn": ["m2"],
                "links": {"items": ["design#lockout"]}
            }
        ]
    });
    write(shop.repo(), ROADMAP, &document.to_string());
    // Reschedule m1 via ledger event; list/get must prefer the latest ledger target over roadmap.json.
    shop.ok(
        "ada",
        &[
            "milestones",
            "reschedule",
            "m1",
            "--target",
            "2027-02-15",
            "--reason",
            "vendor delay",
        ],
    );

    let listed = shop.ok("ada", &["milestones", "list"]);
    let rows = listed["milestones"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{listed:#}");

    assert_eq!(rows[0]["id"], "m1");
    assert_eq!(rows[0]["target"], "2027-02-15");
    assert_eq!(rows[0]["owner"], "platform-owner");
    assert_eq!(rows[0]["blocked"], json!([held]));
    assert_eq!(rows[0]["rootBlockers"], json!([held]));

    assert_eq!(rows[1]["id"], "m2");
    assert_eq!(rows[1]["target"], "2027-03-01");
    assert_eq!(rows[1]["owner"], "api-owner");
    assert_eq!(rows[1]["unfinishedDependsOn"], json!(["m1"]));
    assert_eq!(rows[1]["rootBlockers"], json!([held]));

    // m3 has no target/owner and depends transitively on m1 via m2.
    assert_eq!(rows[2]["id"], "m3");
    assert!(rows[2].get("target").is_none(), "{listed:#}");
    assert!(rows[2].get("owner").is_none(), "{listed:#}");
    assert_eq!(rows[2]["unfinishedDependsOn"], json!(["m2"]));
    assert_eq!(rows[2]["rootBlockers"], json!([held]));

    // `milestones get m3` must resolve transitive rootBlockers identically to `milestones list`.
    let got_m3 = get(&shop, "m3");
    assert_eq!(got_m3["milestone"]["unfinishedDependsOn"], json!(["m2"]));
    assert_eq!(got_m3["milestone"]["rootBlockers"], json!([held]));
    assert!(got_m3["milestone"].get("target").is_none());
    assert!(got_m3["milestone"].get("owner").is_none());

    // Human output includes target, owner, and root blockers (with ATIP-0056 shortened ULIDs) when present.
    let held_short = &canon_cli::short::of_id(&held)[..8];
    let human_list = said(&shop.run("ada", &["milestones", "list"]));
    assert!(
        human_list.contains("target: 2027-02-15  owner: platform-owner"),
        "{human_list}"
    );
    assert!(
        human_list.contains(&format!("root blockers: {held_short}")),
        "{human_list}"
    );
    let human_get_m3 = said(&shop.run("ada", &["milestones", "get", "m3"]));
    assert!(
        human_get_m3.contains(&format!("root blockers: {held_short}")),
        "{human_get_m3}"
    );
}

#[test]
fn milestones_commands_04_get_matches_list_for_sibling_negative_float_and_done_milestones() {
    let shop = shop();
    build(&shop, "design#lockout");
    // Sibling branch m_tight has an earlier target than m1, giving m1 negative float (OffTrack),
    // which propagates `"m1"` into m3's rootBlockers in both `list` and `get`.
    let document = json!({
        "schemaVersion": 2,
        "milestones": [
            {
                "id": "m_done",
                "title": "Already shipped",
                "order": 1,
                "target": "2027-01-15",
                "owner": "   ",
                "links": {"items": ["design#lockout"]}
            },
            {
                "id": "m1",
                "title": "Shared dependency",
                "order": 2,
                "target": "2099-06-10",
                "links": {"items": ["design#payment"]}
            },
            {
                "id": "m_tight",
                "title": "Earlier sibling deadline",
                "order": 3,
                "dependsOn": ["m1"],
                "target": "2099-06-05",
                "links": {"items": ["design#payment"]}
            },
            {
                "id": "m3",
                "title": "Downstream consumer",
                "order": 4,
                "dependsOn": ["m1"],
                "target": "2099-06-30",
                "links": {"items": ["design#payment"]}
            }
        ]
    });
    write(shop.repo(), ROADMAP, &document.to_string());

    let listed = shop.ok("ada", &["milestones", "list"]);
    let rows = listed["milestones"].as_array().unwrap();
    let m_done = rows.iter().find(|r| r["id"] == "m_done").unwrap();
    assert_eq!(m_done["state"], "done");
    assert_eq!(m_done["target"], "2027-01-15");
    assert!(
        m_done.get("owner").is_none(),
        "whitespace owner omitted: {m_done:#}"
    );
    assert!(
        m_done.get("rootBlockers").is_none(),
        "done milestone has no rootBlockers: {m_done:#}"
    );

    let list_m3 = rows.iter().find(|r| r["id"] == "m3").unwrap();
    let got_m3 = get(&shop, "m3");
    assert_eq!(list_m3["rootBlockers"], json!(["m1"]), "{listed:#}");
    assert_eq!(
        got_m3["milestone"]["rootBlockers"], list_m3["rootBlockers"],
        "milestones get must match milestones list even when sibling branch causes negative float"
    );
}
