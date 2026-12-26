//! Which milestones a work belongs to, and `roadmap.works: require`, through the real binary. A test named
//! `works_milestone_NN_…` proves the scenario `works.milestone.NN`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use serde_json::{json, Value};
use works_shop::{git, said, shop, write, Server, Shop, DESIGN, SETTINGS};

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

/// Turns on `roadmap.works: require`.
fn require(shop: &Shop) {
    let settings = format!("{SETTINGS}roadmap: {{ works: require }}\n");
    write(shop.repo(), "canon.yaml", &settings);
}

fn get(shop: &Shop, work: &str) -> Value {
    shop.ok("ada", &["works", "get", work])
}

/// The ids of the milestones of an answer about one work.
fn ids(work: &Value) -> Vec<&str> {
    let milestones = work["milestones"].as_array().into_iter().flatten();
    milestones
        .map(|held| held["id"].as_str().unwrap())
        .collect()
}

/// The ids of the works `works list --milestone <wanted>` names, sorted.
fn listed(shop: &Shop, wanted: &str) -> Vec<String> {
    let report = shop.ok("ada", &["works", "list", "--milestone", wanted]);
    let works = report["works"].as_array().unwrap().iter();
    let mut ids: Vec<String> = works
        .map(|work| work["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort_unstable();
    ids
}

fn sorted<const N: usize>(mut ids: [&String; N]) -> Vec<String> {
    ids.sort_unstable();
    ids.map(String::clone).to_vec()
}

fn close(shop: &Shop, work: &str) {
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let code = format!("code={commit}");
    shop.ok("ada", &["works", "close", work, "--delivered", &code]);
}

/// What a server answers in `repository` after it read every repository.
fn served(server: &Server, repository: &str, args: &[&str]) -> Value {
    let answer = server.run(repository, "ada", args);
    assert_eq!(answer["ok"], true, "{answer:#}");
    answer["data"].clone()
}

fn served_open(server: &Server, repository: &str, args: &[&str]) -> String {
    let data = served(server, repository, &[&["works", "open"], args].concat());
    data["id"].as_str().unwrap().to_string()
}

#[test]
fn works_milestone_01_a_work_on_an_item_a_milestone_counts_is_of_that_milestone() {
    let shop = shop();
    // a scenario of the change `add-login`, whose brief links the section `login`
    write(
        shop.repo(),
        ".canon/changes/add-login/brief.md",
        "# Login\n\nSource: [Login](docs/design.md#login)\n\n## Intent\n\nLogin.\n",
    );
    write(
        shop.repo(),
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\n  @flow:add-login.F1\n  @auth.login.01\n  Scenario: A valid sign-in opens a session\n    Given a visitor\n",
    );
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "scenario"]);
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let below = shop.opened("ada", &["design#lockout"]);
    let scenario = shop.opened("ada", &["scenario#root/auth.login.01"]);
    let beside = shop.opened("ada", &["design#payment"]);

    assert_eq!(
        get(&shop, &below)["milestones"],
        json!([{"repository": "this repository", "id": "first", "title": "Milestone first"}])
    );
    assert_eq!(ids(&get(&shop, &scenario)), ["first"]);
    // everything was read and nothing applies: neither a milestone nor `unknown` is said
    let answer = get(&shop, &beside);
    assert_eq!(
        (&answer["milestones"], &answer["milestonesUnknown"]),
        (&Value::Null, &Value::Null),
        "{answer:#}"
    );
    let list = shop.ok("ada", &["works", "list"]);
    let mut lines = list["works"].as_array().unwrap().iter();
    let line = lines.find(|line| line["id"] == below.as_str()).unwrap();
    assert_eq!(ids(line), ["first"]);
    let text = shop.run("ada", &["works", "get", &below]);
    assert!(
        said(&text).contains("milestones: first (Milestone first)"),
        "{}",
        said(&text)
    );

    // the section gets another name; neither the work nor the roadmap changes
    write(
        shop.repo(),
        "docs/design.md",
        &DESIGN.replace("## Login {#login}", "## Sign in {#sign-in}"),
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
    assert_eq!(ids(&get(&shop, &below)), ["first"]);

    roadmap(&shop, &[("first", json!({"items": ["design#payment"]}))]);
    assert_eq!(ids(&get(&shop, &below)), Vec::<&str>::new());
    assert_eq!(ids(&get(&shop, &beside)), ["first"]);
}

#[test]
fn works_milestone_02_a_milestone_that_names_a_work_has_it_beside_those_that_count_its_item() {
    let shop = shop();
    let named = shop.opened("ada", &["design#payment"]);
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
        &[
            ("by-name", json!({"works": [named]})),
            ("by-chain", json!({"chains": ["hof_1", "hof_never"]})),
            ("by-item", json!({"items": ["design#payment"]})),
        ],
    );

    assert_eq!(ids(&get(&shop, &named)), ["by-name", "by-item"]);
    assert_eq!(ids(&get(&shop, "w1")), ["by-chain"]);
}

#[test]
fn works_milestone_03_the_list_picks_the_works_of_a_milestone_of_none_and_those_nobody_can_say() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let counted = shop.opened("ada", &["design#login"]);
    let apart = shop.opened("ada", &["design#payment"]);

    assert_eq!(listed(&shop, "first"), [counted.clone()]);
    assert_eq!(listed(&shop, "none"), [apart.clone()]);
    assert!(listed(&shop, "unknown").is_empty());
    assert!(listed(&shop, "another").is_empty());

    write(shop.repo(), ROADMAP, "not a roadmap");
    assert!(listed(&shop, "none").is_empty());
    assert!(listed(&shop, "first").is_empty());
    assert_eq!(listed(&shop, "unknown"), sorted([&counted, &apart]));
}

#[test]
fn works_milestone_04_an_opening_on_no_milestone_is_refused_until_it_says_why() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    require(&shop);
    let error = shop.refused(
        "ada",
        &["works", "open", "design#payment"],
        "WORK_MILESTONE_REQUIRED",
    );
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(
        hint.contains("milestones list") && hint.contains("--off-roadmap"),
        "{hint}"
    );
    shop.refused(
        "ada",
        &["works", "open", "design#payment", "--off-roadmap", " "],
        "INPUT_INVALID",
    );

    // what a milestone counts opens without a word
    shop.opened("ada", &["design#lockout"]);
    let off = shop.opened(
        "ada",
        &["design#payment", "--off-roadmap", "a customer waits"],
    );
    assert_eq!(shop.event(&off, "open")["off_roadmap"], "a customer waits");
    let answer = get(&shop, &off);
    assert_eq!(answer["offRoadmap"], "a customer waits");
    assert_eq!(listed(&shop, "none"), [off.clone()]);

    // a milestone that counts the item later has the work, and the reason stays
    roadmap(
        &shop,
        &[(
            "first",
            json!({"items": ["design#login", "design#payment"]}),
        )],
    );
    let answer = get(&shop, &off);
    assert_eq!(ids(&answer), ["first"]);
    assert_eq!(answer["offRoadmap"], "a customer waits");
}

#[test]
fn works_milestone_05_only_an_opening_asks_and_only_where_the_setting_is() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    // nothing is asked without the setting
    let open = shop.opened("ada", &["design#payment"]);
    let other = shop.opened("ada", &["design#shop"]);

    require(&shop);
    // a work that is open already goes on, is closed and is withdrawn
    shop.ok("ada", &["works", "release", &open]);
    shop.ok("bo", &["works", "claim", &open]);
    write(shop.repo(), ".home/draft.md", "## Next\n\nGo on.\n");
    shop.ok("bo", &["works", "save", &open, "--file", ".home/draft.md"]);
    shop.ok(
        "bo",
        &[
            "works",
            "hand",
            &open,
            "--receiver",
            "ada",
            "--file",
            ".home/draft.md",
        ],
    );
    shop.ok("ada", &["works", "claim", &open]);
    close(&shop, &open);
    shop.ok(
        "ada",
        &["works", "withdraw", &other, "--reason", "not wanted"],
    );
}

#[test]
fn works_milestone_06_describing_a_brought_in_work_asks_as_an_opening_does() {
    let mut server = Server::of(["acme/records".to_string(), "acme/shop".to_string()]);
    server.without_code = Some("acme/records");
    let shop = server.shop("acme/shop");
    roadmap(shop, &[("first", json!({"items": ["design#login"]}))]);
    require(shop);
    let records = server.shop("acme/records");
    let line = json!({
        "id": "w1", "title": "Refunds", "openedAt": "2026-10-01T10:00:00Z", "forRepositories": ["acme/shop"],
        "lastNumber": 1
    });
    write(records.repo(), ".home/works.ndjson", &format!("{line}\n"));
    let bring = ["works-import", "--file", ".home/works.ndjson"];
    let place = server.place("acme/records", "importer");
    let brought = records.on_server(&place, "importer", &bring);
    assert_eq!(brought["ok"], true, "{brought:#}");

    let describe = ["works", "describe", "w1", "design#payment"];
    let refused = server.run("acme/records", "ada", &describe);
    assert_eq!(
        refused["error"]["code"], "WORK_MILESTONE_REQUIRED",
        "{refused:#}"
    );
    let why = ["--off-roadmap", "it was under way"];
    served(&server, "acme/records", &[&describe[..], &why].concat());
    let answer = served(&server, "acme/records", &["works", "get", "w1"]);
    assert_eq!(answer["offRoadmap"], "it was under way");
}

#[test]
fn works_milestone_07_what_cannot_be_read_is_unknown_never_none_and_asks_nothing() {
    let shop = shop();
    require(&shop);
    // the setting is there and the roadmap is not
    let missing = shop.opened("ada", &["design#payment"]);
    let unknown = |work: &str| {
        let answer = get(&shop, work);
        let out = answer["milestonesUnknown"]["notRead"].clone();
        assert!(
            out.as_array().is_some_and(|out| !out.is_empty()),
            "{answer:#}"
        );
        answer
    };
    unknown(&missing);
    write(shop.repo(), ROADMAP, "not a roadmap");
    let broken = shop.opened("ada", &["design#shop"]);
    unknown(&broken);

    // a source of items that does not read: what was found is still told
    let settings = format!(
        "{SETTINGS}    - {{id: screens, json: docs/screens.json, list: /screens, item: id, title: name}}\nroadmap: {{ works: require }}\n"
    );
    write(shop.repo(), "canon.yaml", &settings);
    write(shop.repo(), "docs/screens.json", "not json");
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let counted = shop.opened("ada", &["design#login"]);
    assert_eq!(ids(&unknown(&counted)), ["first"]);
    let apart = shop.opened("ada", &["design#lockout", "--work-kind", "fix"]);
    unknown(&apart);
    assert!(listed(&shop, "none").is_empty());
}

#[test]
fn works_milestone_08_a_work_recorded_elsewhere_is_judged_by_the_roadmap_of_its_items() {
    let mut server = Server::of(["acme/records".to_string(), "acme/shop".to_string()]);
    server.without_code = Some("acme/records");
    let shop = server.shop("acme/shop");
    roadmap(shop, &[("first", json!({"items": ["design#login"]}))]);
    require(shop);

    let off = [
        "works",
        "open",
        "design#payment",
        "--for-repository",
        "acme/shop",
    ];
    let refused = server.run("acme/records", "ada", &off);
    assert_eq!(
        refused["error"]["code"], "WORK_MILESTONE_REQUIRED",
        "{refused:#}"
    );
    let work = served_open(
        &server,
        "acme/records",
        &["design#login", "--for-repository", "acme/shop"],
    );
    let answer = served(&server, "acme/records", &["works", "get", &work]);
    assert_eq!(
        answer["milestones"],
        json!([{"repository": "acme/shop", "id": "first", "title": "Milestone first"}]),
        "{answer:#}"
    );
}

#[test]
fn works_milestone_09_a_repository_that_is_not_read_is_unknown_and_one_that_may_not_be_is_a_count()
{
    let mut server = Server::of(["acme/records".to_string(), "acme/shop".to_string()]);
    server.without_code = Some("acme/records");
    let shop = server.shop("acme/shop");
    roadmap(shop, &[("first", json!({"items": ["design#login"]}))]);
    require(shop);
    let for_shop = |item: &'static str| [item, "--for-repository", "acme/shop"];
    let work = served_open(&server, "acme/records", &for_shop("design#login"));

    server.broken = Some("acme/shop");
    // nothing is asked of what was not read
    served_open(&server, "acme/records", &for_shop("design#payment"));
    let answer = served(&server, "acme/records", &["works", "get", &work]);
    assert_eq!(
        answer["milestonesUnknown"]["notRead"][0]["name"], "acme/shop",
        "{answer:#}"
    );

    server.broken = None;
    server.closed = Some("acme/shop");
    let answer = served(&server, "acme/records", &["works", "get", &work]);
    assert_eq!(
        answer["milestonesUnknown"],
        json!({"closedRepositories": 1}),
        "{answer:#}"
    );
    assert_eq!(answer["milestones"], Value::Null);
    // the work names the item it was opened on; nothing canon adds names the repository
    let list = served(
        &server,
        "acme/records",
        &["works", "list", "--milestone", "unknown"],
    );
    for line in list["works"].as_array().unwrap() {
        assert_eq!(line["milestonesUnknown"], json!({"closedRepositories": 1}));
    }
}
