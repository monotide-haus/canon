//! Which milestones a work belongs to, and `roadmap.works: require`, through the real binary. A test named
//! `works_milestone_NN_…` proves the scenario `works.milestone.NN`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use serde_json::{Value, json};
use works_shop::{DESIGN, SETTINGS, Server, Shop, git, said, shop, write};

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
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            work,
            "--delivered",
            &code,
            "--what-changed",
            "Implemented milestone work",
        ],
    );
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
    assert_eq!(ids(&get(&shop, &scenario)), ["first"]);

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

    assert_eq!(listed(&shop, "first"), std::slice::from_ref(&counted));
    assert_eq!(listed(&shop, "none"), std::slice::from_ref(&apart));
    assert!(listed(&shop, "unknown").is_empty());

    write(shop.repo(), ROADMAP, "not a roadmap");
    assert!(listed(&shop, "none").is_empty());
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
    assert_eq!(listed(&shop, "none"), std::slice::from_ref(&off));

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
    // a section that no milestone counts
    write(
        shop.repo(),
        "docs/design.md",
        &format!("{DESIGN}\n## Search {{#search}}\n"),
    );
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let counted = shop.opened("ada", &["design#login"]);
    assert_eq!(ids(&unknown(&counted)), ["first"]);
    let apart = shop.opened("ada", &["design#search"]);
    assert_eq!(ids(&unknown(&apart)), Vec::<&str>::new());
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
    // nor is a milestone of it called absent: whatever the id, its roadmap was not read
    for wanted in ["acme/shop:first", "acme/shop:never"] {
        let refused = server.run("acme/records", "ada", &of_milestone(wanted));
        assert_eq!(
            refused["error"]["code"], "ROADMAP_UNAVAILABLE",
            "{refused:#}"
        );
    }
}

fn of_milestone(wanted: &str) -> [&str; 4] {
    ["works", "list", "--milestone", wanted]
}

/// The code of the error a call answers with `--json`.
fn code_of(shop: &Shop, args: &[&str]) -> Value {
    let out = shop.run("ada", &[args, &["--json"]].concat());
    let answer: Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", said(&out)));
    answer["error"]["code"].clone()
}

#[test]
fn works_milestone_10_a_split_item_stays_of_its_milestone_and_its_parts_join_it() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let whole = shop.opened("ada", &["design#login"]);
    // nothing asks for an answer about a withdrawn work
    shop.ok(
        "ada",
        &["works", "withdraw", &whole, "--reason", "taken apart"],
    );
    write(
        shop.repo(),
        "docs/design.md",
        &DESIGN.replace(
            "## Login {#login}",
            "## Sign in {#sign-in}\n\n## Sign up {#sign-up}",
        ),
    );
    shop.ok(
        "ada",
        &[
            "items",
            "replace",
            "design#login",
            "--split",
            "design#sign-in",
            "--split",
            "design#sign-up",
        ],
    );
    let part = shop.opened("ada", &["design#sign-up"]);
    assert_eq!(ids(&get(&shop, &whole)), ["first"]);
    assert_eq!(ids(&get(&shop, &part)), ["first"]);

    // the milestone names one part: what was about the whole is of it too, and what is about the other part is not
    roadmap(&shop, &[("first", json!({"items": ["design#sign-in"]}))]);
    assert_eq!(ids(&get(&shop, &whole)), ["first"]);
    assert_eq!(ids(&get(&shop, &part)), Vec::<&str>::new());

    // one run reads each line about an item once, however many ask for them
    let folder = shop.repo().join(".canon/ledger/kind=item_event");
    let counts = shop.repo().join(".home/reads");
    std::fs::create_dir_all(shop.repo().join(".home")).unwrap();
    let out = shop
        .command("ada", &["works", "get", &part, "--json"])
        .env("CANON_TEST_READS_UNDER", folder.canonicalize().unwrap())
        .env("CANON_TEST_READS_TO", &counts)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", said(&out));
    let read: usize = std::fs::read_to_string(&counts)
        .unwrap()
        .lines()
        .map(|line| line.rsplit(' ').next().unwrap().parse::<usize>().unwrap())
        .sum();
    assert_eq!(read, std::fs::read_dir(&folder).unwrap().count());
}

#[test]
fn works_milestone_11_a_milestone_has_the_works_and_items_it_names_of_another_repository() {
    let mut server = Server::of(["acme/shop".to_string(), "acme/web".to_string()]);
    let shop = server.shop("acme/shop");
    let web = server.shop("acme/web");
    let across = served_open(&server, "acme/web", &["acme/shop:design#payment"]);
    roadmap(
        shop,
        &[
            ("by-name", json!({"works": [across]})),
            ("theirs", json!({"items": ["acme/web:design#login"]})),
        ],
    );
    roadmap(
        web,
        &[("from-web", json!({"items": ["acme/shop:design#payment"]}))],
    );

    let answer = served(&server, "acme/web", &["works", "get", &across]);
    assert_eq!(
        answer["milestones"],
        json!([
            {"repository": "acme/shop", "id": "by-name", "title": "Milestone by-name"},
            {"repository": "acme/web", "id": "from-web", "title": "Milestone from-web"}
        ]),
        "{answer:#}"
    );
    // an item of another repository counts as it is named, and nothing below it
    let named = served_open(&server, "acme/shop", &["acme/web:design#login"]);
    let below = served_open(&server, "acme/shop", &["acme/web:design#lockout"]);
    let answer = served(&server, "acme/shop", &["works", "get", &named]);
    assert_eq!(ids(&answer), ["theirs"], "{answer:#}");
    let answer = served(&server, "acme/shop", &["works", "get", &below]);
    assert_eq!(ids(&answer), Vec::<&str>::new(), "{answer:#}");

    // the milestone of another repository is named with it
    let of =
        |wanted: &str| server.run("acme/web", "ada", &["works", "list", "--milestone", wanted]);
    for wanted in ["from-web", "acme/shop:by-name"] {
        let list = of(wanted);
        assert_eq!(list["data"]["works"][0]["id"], json!(across), "{list:#}");
    }
    assert_eq!(of("by-name")["error"]["code"], "MILESTONE_NOT_FOUND");

    server.broken = Some("acme/shop");
    let refused = server.run(
        "acme/web",
        "ada",
        &["works", "list", "--milestone", "acme/shop:by-name"],
    );
    assert_eq!(
        refused["error"]["code"], "ROADMAP_UNAVAILABLE",
        "{refused:#}"
    );
}

#[test]
fn works_milestone_12_a_line_about_an_item_that_does_not_read_leaves_the_milestones_unknown() {
    let shop = shop();
    require(&shop);
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    let counted = shop.opened("ada", &["design#login"]);
    write(
        shop.repo(),
        ".canon/ledger/kind=item_event/design_login_01m9zzn98kg7c8rr2wp9j5vpk9_0123abcd.json",
        "not a line",
    );
    // nothing is asked where something was not read
    let apart = shop.opened("ada", &["design#payment"]);
    for work in [&counted, &apart] {
        let answer = get(&shop, work);
        let out = answer["milestonesUnknown"]["notRead"].to_string();
        assert!(out.contains("about an item does not read"), "{answer:#}");
    }
    assert_eq!(ids(&get(&shop, &counted)), ["first"]);
    assert!(listed(&shop, "none").is_empty());
}

#[test]
fn works_milestone_13_a_repository_the_server_does_not_keep_is_a_count_and_a_work_of_none_is_of_none()
 {
    let mut server = Server::of(["acme/records".to_string(), "acme/shop".to_string()]);
    server.without_code = Some("acme/records");
    let shop = server.shop("acme/shop");
    roadmap(shop, &[("first", json!({"items": ["design#login"]}))]);
    require(shop);
    let gone = served_open(
        &server,
        "acme/records",
        &["design#payment", "--for-repository", "acme/gone"],
    );
    let asked = served_open(
        &server,
        "acme/records",
        &["directive:41", "--for-repository", "none"],
    );
    let answer = served(&server, "acme/records", &["works", "get", &gone]);
    assert_eq!(
        (&answer["milestones"], &answer["milestonesUnknown"]),
        (&Value::Null, &json!({"closedRepositories": 1})),
        "{answer:#}"
    );
    let answer = served(&server, "acme/records", &["works", "get", &asked]);
    assert_eq!(
        (&answer["milestones"], &answer["milestonesUnknown"]),
        (&Value::Null, &Value::Null),
        "{answer:#}"
    );
    for (wanted, work) in [("none", &asked), ("unknown", &gone)] {
        let list = served(
            &server,
            "acme/records",
            &["works", "list", "--milestone", wanted],
        );
        let works = list["works"].as_array().unwrap();
        assert_eq!(
            (works.len(), &works[0]["id"]),
            (1, &json!(work)),
            "{list:#}"
        );
    }
}

#[test]
fn works_milestone_14_a_reason_is_not_kept_for_a_work_a_milestone_has() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    require(&shop);
    let why = ["--off-roadmap", "a customer waits"];
    let answer = shop.answer(
        "ada",
        &[&["works", "open", "design#login"], &why[..]].concat(),
    );
    let warnings = answer["meta"]["warnings"].to_string();
    assert!(
        warnings.contains("WORK_OFF_ROADMAP_UNUSED") && warnings.contains("first"),
        "{answer:#}"
    );
    let work = answer["data"]["id"].as_str().unwrap();
    assert_eq!(shop.event(work, "open")["off_roadmap"], Value::Null);
    assert_eq!(get(&shop, work)["offRoadmap"], Value::Null);

    // where nobody can say, the reason is kept
    write(shop.repo(), ROADMAP, "not a roadmap");
    let off = shop.opened("ada", &[&["design#payment"], &why[..]].concat());
    assert_eq!(shop.event(&off, "open")["off_roadmap"], "a customer waits");
}

#[test]
fn works_milestone_15_a_milestone_nobody_has_is_refused_and_so_is_one_of_a_roadmap_not_read() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    shop.opened("ada", &["design#login"]);
    shop.refused("ada", &of_milestone("another"), "MILESTONE_NOT_FOUND");
    // a repository this run cannot see
    assert_eq!(
        code_of(&shop, &of_milestone("acme/web:first")),
        "ROADMAP_UNAVAILABLE"
    );
    write(shop.repo(), ROADMAP, "not a roadmap");
    assert_eq!(
        code_of(&shop, &of_milestone("first")),
        "ROADMAP_UNAVAILABLE"
    );
}

#[test]
fn works_milestone_20_a_repeat_says_a_reason_is_unused_only_where_the_record_holds_none() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);
    require(&shop);
    // on a server a repeat runs the command again, where without one the first answer is kept and said
    let place = works_shop::served(&shop, true);
    let open = |item: &str, key: &str| {
        let why = ["--off-roadmap", "a customer waits"];
        let call = ["works", "open", item, "--idempotency-key", key];
        shop.on_server(&place, "ada", &[&call[..], &why[..]].concat())
    };
    let is_unused = |answer: &Value| {
        let warnings = answer["meta"]["warnings"].to_string();
        warnings.contains("WORK_OFF_ROADMAP_UNUSED")
    };
    // recorded without the reason: the repeat says so again
    assert!(is_unused(&open("design#login", "k1")));
    assert!(is_unused(&open("design#login", "k1")));

    // recorded with it, and a milestone names the item since: the record holds the reason
    let first = open("design#payment", "k2");
    assert!(!is_unused(&first), "{first:#}");
    let both = ["design#login", "design#payment"];
    roadmap(&shop, &[("first", json!({"items": both}))]);
    let again = open("design#payment", "k2");
    assert_eq!(again["data"]["id"], first["data"]["id"]);
    assert!(!is_unused(&again), "{again:#}");
}

#[test]
fn works_milestone_22_a_work_about_a_retired_or_superseded_scenario_of_an_entry_is_of_its_milestone()
 {
    let shop = shop();
    let screens = "    - {id: screens, json: screens.json, list: /items, item: id, title: title, scenarios: scenarios}\n";
    write(shop.repo(), "canon.yaml", &format!("{SETTINGS}{screens}"));
    let listed = json!({"id": "sign-in", "title": "Sign in", "scenarios": ["auth.login.01", "auth.login.02"]});
    write(
        shop.repo(),
        "screens.json",
        &json!({"items": [listed]}).to_string(),
    );
    let scenarios: String = (1..=4)
        .map(|n| format!("  @auth.login.0{n}\n  Scenario: Sign-in {n}\n    Given a visitor\n\n"))
        .collect();
    write(
        shop.repo(),
        ".canon/specs/kind=feature/area=auth/login.feature",
        &format!("Feature: auth login\n\n{scenarios}"),
    );
    git(shop.repo(), &["add", "-A"]);
    git(shop.repo(), &["commit", "-qm", "a screen"]);
    let scenario = |n: u32| format!("scenario#root/auth.login.0{n}");
    let [retired, superseded, successor, unlisted] =
        [1, 2, 3, 4].map(|n| shop.opened("ada", &[&scenario(n)]));

    let why = [
        "--reason",
        "one case",
        "--approver",
        "sam",
        "--ref",
        "chat:2",
    ];
    let relayed = [
        "--relayed-via",
        "chat",
        "--relay-ref",
        "chat:2",
        "--as",
        "planner",
    ];
    let decide = |what: &[&str]| {
        shop.ok("ada", &[what, &why[..], &relayed[..]].concat());
    };
    decide(&["scenarios", "retire", "auth.login.01"]);
    decide(&[
        "scenarios",
        "supersede",
        "auth.login.02",
        "--by",
        "auth.login.03",
    ]);
    // the second milestone names the superseded scenario itself beside the entry that lists it
    let named = scenario(2);
    roadmap(
        &shop,
        &[
            ("first", json!({"items": ["screens#sign-in"]})),
            ("both", json!({"items": [named, "screens#sign-in"]})),
        ],
    );

    for work in [&retired, &superseded, &successor] {
        assert_eq!(ids(&get(&shop, work)), ["first", "both"], "{work}");
    }
    assert_eq!(ids(&get(&shop, &unlisted)), Vec::<&str>::new());
    // what the milestone itself counts is the entry: no scenario adds to it
    let milestone = shop.ok("ada", &["milestones", "get", "first"]);
    assert_eq!(
        milestone["milestone"]["counted"]["named"], 1,
        "{milestone:#}"
    );
}

#[test]
fn works_milestone_23_hub_roadmap_guards_open_and_counts_works_milestone() {
    let mut server = Server::of(["acme/hub".to_string(), "acme/shop".to_string()]);
    server.without_code = Some("acme/hub");
    let hub = server.shop("acme/hub");

    // Hub requires milestones on work open, even when `--for-repository` points at a repo without a roadmap.
    roadmap(
        hub,
        &[
            ("m1", json!({"items": ["acme/shop:design#login"]})),
            ("m2", json!({"works": ["w-extra"]})),
        ],
    );
    require(hub);

    // Opening an unrelated work in the hub for `acme/shop` (whose own repo has no milestone guard)
    // is refused by the hub's own roadmap guard.
    let refused = server.run(
        "acme/hub",
        "ada",
        &[
            "works",
            "open",
            "acme/shop:design#payment",
            "--for-repository",
            "acme/shop",
            "--title",
            "Unplanned task",
        ],
    );
    assert_eq!(refused["ok"], false, "{refused:#}");
    assert_eq!(
        refused["error"]["code"], "WORK_MILESTONE_REQUIRED",
        "{refused:#}"
    );

    // Providing `--off-roadmap` succeeds.
    let allowed = server.run(
        "acme/hub",
        "ada",
        &[
            "works",
            "open",
            "acme/shop:design#payment",
            "--for-repository",
            "acme/shop",
            "--title",
            "Unplanned task",
            "--off-roadmap",
            "urgent hotfix",
        ],
    );
    assert_eq!(allowed["ok"], true, "{allowed:#}");

    // Opening a work named by hub milestone `m2` moves `m2` to `in_progress` (not `done`).
    let extra_open = server.run(
        "acme/hub",
        "ada",
        &[
            "works",
            "open",
            "directive:902",
            "--work",
            "w-extra",
            "--for-repository",
            "none",
            "--title",
            "Cross-repo follow-up",
        ],
    );
    assert_eq!(extra_open["ok"], true, "{extra_open:#}");
    let status = server.run("acme/hub", "ada", &["milestones", "get", "m2"]);
    assert_eq!(status["ok"], true, "{status:#}");
    assert_eq!(
        status["data"]["milestone"]["state"], "in_progress",
        "open linked work should keep works milestone in_progress: {status:#}"
    );
}

#[test]
fn works_milestone_25_records_only_hub_with_works_require_enforces_without_local_roadmap_file() {
    let mut server = Server::of(["acme/hub".to_string(), "acme/shop".to_string()]);
    server.without_code = Some("acme/hub");
    let shop = server.shop("acme/shop");
    roadmap(shop, &[("first", json!({"items": ["design#login"]}))]);
    // Hub has `roadmap: { works: require }` (default `require_present: false`) and NO local roadmap file.
    let hub = server.shop("acme/hub");
    require(hub);

    // 1. Opening a `--for-repository none` work without `--milestone` or `--off-roadmap` is refused.
    let refused = server.run(
        "acme/hub",
        "ada",
        &[
            "works",
            "open",
            "directive:910",
            "--for-repository",
            "none",
            "--title",
            "Hub-only work without milestone",
        ],
    );
    assert_eq!(refused["ok"], false, "{refused:#}");
    assert_eq!(
        refused["error"]["code"], "WORK_MILESTONE_REQUIRED",
        "{refused:#}"
    );

    // 2. Providing `--off-roadmap` succeeds with no `milestonesUnknown`.
    let off = server.run(
        "acme/hub",
        "ada",
        &[
            "works",
            "open",
            "directive:910",
            "--for-repository",
            "none",
            "--title",
            "Hub-only work off roadmap",
            "--off-roadmap",
            "routine ops",
        ],
    );
    assert_eq!(off["ok"], true, "{off:#}");
    let off_id = off["data"]["id"].as_str().expect("id");
    let got_off = server.run("acme/hub", "ada", &["works", "get", off_id]);
    assert_eq!(got_off["ok"], true, "{got_off:#}");
    assert_eq!(
        got_off["data"]["milestonesUnknown"],
        Value::Null,
        "{got_off:#}"
    );
    assert_eq!(got_off["data"]["offRoadmap"], "routine ops", "{got_off:#}");

    // 3. Opening a work for `acme/shop` on an item counted by `acme/shop`'s milestone succeeds
    //    without `milestonesUnknown` and links to `acme/shop:first`.
    let linked = server.run(
        "acme/hub",
        "ada",
        &[
            "works",
            "open",
            "acme/shop:design#login",
            "--for-repository",
            "acme/shop",
            "--title",
            "Shop login work",
        ],
    );
    assert_eq!(linked["ok"], true, "{linked:#}");
    let linked_id = linked["data"]["id"].as_str().expect("id");
    let got_linked = server.run("acme/hub", "ada", &["works", "get", linked_id]);
    assert_eq!(got_linked["ok"], true, "{got_linked:#}");
    assert_eq!(
        got_linked["data"]["milestonesUnknown"],
        Value::Null,
        "{got_linked:#}"
    );
    assert_eq!(
        got_linked["data"]["milestones"][0]["id"], "first",
        "{got_linked:#}"
    );
}

#[test]
fn works_align_remove_directive_detaches_on_open_and_closed_works_preserving_milestones() {
    let shop = shop();
    roadmap(&shop, &[("first", json!({"items": ["design#login"]}))]);

    let opened = shop.ok(
        "ada",
        &[
            "works",
            "open",
            "design#payment",
            "--directive",
            "dir_alpha",
            "--directive",
            "dir_beta",
            "--off-roadmap",
            "maintenance",
        ],
    );
    let id = opened["id"].as_str().expect("work id").to_string();

    // Missing `--reason` is refused by ATIP constraint.
    let missing_reason = shop.run(
        "ada",
        &[
            "works",
            "align",
            &id,
            "--remove-directive",
            "dir_alpha",
            "--json",
        ],
    );
    assert!(!missing_reason.status.success());
    let missing_body: Value = serde_json::from_slice(&missing_reason.stdout).unwrap();
    assert_eq!(
        missing_body["error"]["code"], "INPUT_INVALID",
        "{missing_body:#}"
    );
    assert_eq!(
        missing_body["error"]["field"], "/reason",
        "{missing_body:#}"
    );
    // Detaching an unattached directive is refused.
    shop.refused(
        "ada",
        &[
            "works",
            "align",
            &id,
            "--remove-directive",
            "dir_missing",
            "--reason",
            "not linked",
        ],
        "INPUT_INVALID",
    );

    // Detach `dir_alpha` on the open work; `dir_beta` and `offRoadmap` stay intact.
    shop.ok(
        "ada",
        &[
            "works",
            "align",
            &id,
            "--remove-directive",
            "dir_alpha",
            "--reason",
            "derived link cleanup",
        ],
    );
    let got = get(&shop, &id);
    assert_eq!(got["directives"], json!(["dir_beta"]), "{got:#}");
    assert_eq!(got["offRoadmap"], "maintenance", "{got:#}");

    let by_alpha = shop.ok("ada", &["works", "list", "--directive", "dir_alpha"]);
    assert_eq!(
        by_alpha["works"].as_array().unwrap().len(),
        0,
        "removed directive must disappear from works list --directive: {by_alpha:#}"
    );
    let by_beta = shop.ok("ada", &["works", "list", "--directive", "dir_beta"]);
    assert_eq!(
        by_beta["works"].as_array().unwrap().len(),
        1,
        "remaining directive must stay indexed: {by_beta:#}"
    );

    // Close the work, then detach `dir_beta` on the CLOSED work.
    close(&shop, &id);
    shop.ok(
        "ada",
        &[
            "works",
            "align",
            &id,
            "--remove-directive",
            "dir_beta",
            "--reason",
            "post-close directive detach",
        ],
    );
    let got_closed = get(&shop, &id);
    assert_eq!(got_closed["directives"], Value::Null, "{got_closed:#}");
    assert_eq!(got_closed["offRoadmap"], "maintenance", "{got_closed:#}");

    let by_beta_after = shop.ok(
        "ada",
        &[
            "works",
            "list",
            "--work-state",
            "closed",
            "--directive",
            "dir_beta",
        ],
    );
    assert_eq!(
        by_beta_after["works"].as_array().unwrap().len(),
        0,
        "closed-work removed directive must disappear from works list --directive: {by_beta_after:#}"
    );

    // Detaching an already-removed directive is refused.
    shop.refused(
        "ada",
        &[
            "works",
            "align",
            &id,
            "--remove-directive",
            "dir_beta",
            "--reason",
            "duplicate detach",
        ],
        "INPUT_INVALID",
    );
}

#[test]
fn a_profile_for_one_repository_asks_nothing_of_the_works_of_another() {
    let shops = ["acme/records", "acme/app", "acme/shop"].map(str::to_string);
    let mut server = Server::of(shops);
    server.without_code = Some("acme/records");
    let records = server.shop("acme/records").repo();
    let profile = "  work_stages:\n    aligned-build:\n      work_kinds: [build]\n      for_repositories: [Acme/App]\n      require_prior_art_receipt_schema: schemas/aligned.json\n";
    let settings = format!("{SETTINGS}workflows:\n  required: false\n{profile}");
    write(records, "canon.yaml", &settings);
    let schema = json!({"type": "object", "required": ["chapter"], "properties": {"chapter": {"type": "string", "minLength": 1}}});
    write(records, "schemas/aligned.json", &schema.to_string());
    write(records, "aligned.json", r#"{"chapter": "260"}"#);
    write(records, "other.json", r#"{"note": "no chapter"}"#);
    let open = |item: &str, kind: &str, repositories: &[&str], receipt: Option<&str>| {
        let mut call = vec!["works", "open", item, "--work-kind", kind];
        for name in repositories {
            call.extend(["--for-repository", name]);
        }
        call.extend(
            receipt
                .into_iter()
                .flat_map(|path| ["--prior-art-receipt", path]),
        );
        call.extend(["--surface", "none"]);
        if kind == "build" {
            for row in [
                "text=ada",
                "code=ada",
                "tests=ada",
                "measurement=none",
                "review=bob",
                "release=none",
            ] {
                call.extend(["--deliver", row]);
            }
            for closest in [
                "text=docs/design.md",
                "code=src/login.rs",
                "tests=tests/login.rs",
                "review=docs/design.md",
            ] {
                call.extend(["--closest", closest]);
            }
        }
        server.run("acme/records", "ada", &call)
    };
    let code = |answer: &Value| answer["error"]["code"].clone();

    let missing = open("acme/app:design#login", "build", &["acme/app"], None);
    assert_eq!(code(&missing), "WORK_STAGE_INPUT_REQUIRED", "{missing:#}");
    let both = open(
        "acme/app:design#login",
        "build",
        &["acme/shop", "acme/app"],
        None,
    );
    assert_eq!(code(&both), "WORK_STAGE_INPUT_REQUIRED", "{both:#}");
    let wrong = open(
        "acme/app:design#login",
        "build",
        &["acme/app"],
        Some("other.json"),
    );
    assert_eq!(code(&wrong), "WORK_STAGE_RECEIPT_INVALID", "{wrong:#}");

    // another repository, and another kind of work for this one
    let other = open("acme/shop:design#login", "build", &["acme/shop"], None);
    assert_ne!(code(&other), "WORK_STAGE_INPUT_REQUIRED", "{other:#}");
    let fix = open("acme/app:design#payment", "fix", &["acme/app"], None);
    assert_ne!(code(&fix), "WORK_STAGE_INPUT_REQUIRED", "{fix:#}");
    let aligned = open(
        "acme/app:design#login",
        "build",
        &["acme/app"],
        Some("aligned.json"),
    );
    assert_ne!(code(&aligned), "WORK_STAGE_INPUT_REQUIRED", "{aligned:#}");
    for answer in [&other, &fix, &aligned] {
        assert_eq!(answer["ok"], true, "{answer:#}");
    }
}
