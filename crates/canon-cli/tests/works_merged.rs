//! Merged pull requests a server was told of, and the hint on the open works they belong to.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use works_shop::*;

/// Times are kept to the second: what comes after this is later than what came before.
fn tick() {
    std::thread::sleep(Duration::from_millis(1100));
}

fn ok(shop: &Shop, place: &Value, who: &str, args: &[&str]) -> Value {
    let answer = shop.on_server(place, who, args);
    assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
    answer["data"].clone()
}

/// Has the server note that pull request `number` of the repository `place` is in was merged, now: what it says of it.
fn merge(shop: &Shop, place: &Value, number: u64, branch: Option<&str>) -> Value {
    tick();
    let mut told = place.clone();
    told["merged"] = json!({"number": number, "rev": format!("{number:040}"), "heardAt": chrono::Utc::now()});
    if let Some(branch) = branch {
        told["merged"]["branch"] = json!(branch);
    }
    let noted = ok(shop, &told, "canon-server", &["works-index"]);
    tick();
    noted["merged"].clone()
}

fn open(shop: &Shop, place: &Value, who: &str, args: &[&str]) -> String {
    let opened = ok(shop, place, who, &[&["works", "open"], args].concat());
    opened["id"].as_str().unwrap().to_string()
}

fn save(shop: &Shop, place: &Value, who: &str, id: &str, text: &str) {
    let draft = shop.list("draft", [text.to_string()]);
    ok(shop, place, who, &["works", "save", id, "--file", &draft]);
}

/// Each hint of a work as its pull request and how it belongs; null where there is none.
fn told(work: &Value) -> Value {
    let hints = work["reconcileHint"].as_array();
    hints.map_or(Value::Null, |hints| {
        hints
            .iter()
            .map(|hint| json!([hint["pullRequest"], hint["via"]]))
            .collect()
    })
}

fn get(shop: &Shop, place: &Value, who: &str, id: &str) -> Value {
    ok(shop, place, who, &["works", "get", id])
}

/// The row of `id` in the list of `who`; null where the list has none.
fn row(shop: &Shop, place: &Value, who: &str, id: &str) -> Value {
    let list = ok(shop, place, who, &["works", "list"]);
    let rows = list["works"].as_array().unwrap();
    let row = rows.iter().find(|row| row["id"] == id);
    row.cloned().unwrap_or(Value::Null)
}

fn text(shop: &Shop, place: &Value, args: &[&str]) -> String {
    let mut command = shop.command("bo", args);
    command.env("CANON_WORKS", place.to_string());
    said(&command.output().unwrap())
}

/// A shop whose changes are items, with the change `add-login`.
fn shop_of_changes() -> Shop {
    let shop = shop();
    let repo = shop.repo();
    let source = "    - {id: changes, headings: \"changes/*.md\"}\n";
    write(repo, "canon.yaml", &format!("{SETTINGS}{source}"));
    write(repo, "changes/list.md", "# Changes\n\n## Add login {#add-login}\n");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "changes"]);
    shop.ok(
        "ada",
        &["subjects", "create", "--id", "s", "--domain", "dev", "--title", "s"],
    );
    shop.ok(
        "ada",
        &["changes", "create", "--id", "add-login", "--subject", "s", "--title", "Login"],
    );
    shop
}

fn link(shop: &Shop, operation: &str, number: u64) {
    let url = format!("https://github.com/acme/shop/pull/{number}");
    shop.ok(
        "ada",
        &["changes", operation, "add-login", "--url", &url, "--role", "implementer"],
    );
}

/// works.merged.05
#[test]
fn works_merged_05_a_work_says_by_which_way_a_merge_belongs_to_it() {
    let shop = shop_of_changes();
    let place = served(&shop, true);
    let branch = open(&shop, &place, "ada", &["design#login", "--branch", "feat/login"]);
    // nobody holds it
    ok(&shop, &place, "ada", &["works", "hand", &branch]);
    let target = open(&shop, &place, "ada", &["issues#2", "--title", "Review it"]);
    let change = open(&shop, &place, "ada", &["changes#add-login"]);
    link(&shop, "link", 3);
    let named = open(&shop, &place, "ada", &["design#payment"]);
    save(&shop, &place, "ada", &named, "waits for https://github.com/acme/shop/pull/4/files");
    assert_eq!(told(&row(&shop, &place, "bo", &branch)), Value::Null);

    for (number, branch) in [(1, Some("feat/login")), (2, None), (3, None), (4, None)] {
        let noted = merge(&shop, &place, number, branch);
        assert_eq!(noted["count"], 1, "#{number}: {noted}");
    }
    for (id, number, via) in [
        (&branch, 1, "branch"),
        (&target, 2, "target"),
        (&change, 3, "change"),
        (&named, 4, "text"),
    ] {
        let hint = json!([[format!("acme/shop#{number}"), [via]]]);
        assert_eq!(told(&get(&shop, &place, "bo", id)), hint, "{via}");
        assert_eq!(told(&row(&shop, &place, "bo", id)), hint, "{via}");
        let line = format!("merged since it was last saved: acme/shop#{number} as ");
        let said = text(&shop, &place, &["works", "get", id]);
        assert!(said.contains(&line), "{via}: {said}");
    }
    let said = text(&shop, &place, &["works", "list"]);
    assert_eq!(said.matches("merged since it was last saved: ").count(), 4, "{said}");
}

/// works.merged.06
#[test]
fn works_merged_06_what_a_work_does_not_name_as_its_own_gives_no_hint() {
    let shop = shop();
    let place = served(&shop, true);
    let quiet = open(&shop, &place, "ada", &["design#login"]);
    save(
        &shop,
        &place,
        "ada",
        &quiet,
        "bare #1 and another number acme/shop#12\n\n## References\n\n- acme/shop#2\n",
    );
    let earlier = open(&shop, &place, "ada", &["design#payment"]);
    let brief = shop.list("brief", ["after acme/shop#3".to_string()]);
    ok(&shop, &place, "ada", &["works", "hand", &earlier, "--receiver", "bo", "--file", &brief]);
    ok(&shop, &place, "bo", &["works", "claim", &earlier]);
    tick();
    save(&shop, &place, "bo", &earlier, "that is done with");
    let two = open(&shop, &place, "ada", &["issues#9", "--title", "Two"]);
    save(&shop, &place, "ada", &two, "acme/shop#7 and then acme/shop#8");

    for number in [1, 2, 3, 7] {
        merge(&shop, &place, number, None);
    }
    assert_eq!(told(&get(&shop, &place, "bo", &quiet)), Value::Null);
    assert_eq!(told(&get(&shop, &place, "bo", &earlier)), Value::Null);
    let work = get(&shop, &place, "bo", &two);
    assert_eq!(told(&work), json!([["acme/shop#7", ["text"]]]));
    assert_eq!(work["state"], "open");
}

/// works.merged.02, works.merged.07
#[test]
fn works_merged_07_a_later_save_or_an_end_removes_the_hint() {
    let shop = shop();
    let place = served(&shop, true);
    let [saved, handed, closed, withdrawn, kept] = [1, 2, 3, 4, 5].map(|n| {
        let target = format!("issues#{n}");
        open(&shop, &place, "ada", &[&target, "--title", &target, "--branch", "feat/x"])
    });
    save(&shop, &place, "ada", &kept, "as it was");
    merge(&shop, &place, 1, Some("feat/x"));
    let hint = json!([["acme/shop#1", ["branch"]]]);
    for id in [&saved, &handed, &closed, &withdrawn, &kept] {
        assert_eq!(told(&row(&shop, &place, "bo", id)), hint);
    }

    save(&shop, &place, "ada", &saved, "seen and going on");
    ok(&shop, &place, "ada", &["works", "hand", &handed, "--receiver", "bo"]);
    let delivered = ["works", "close", &closed, "--delivered", "code=src/session.rs"];
    ok(&shop, &place, "ada", &delivered);
    let reason = ["works", "withdraw", &withdrawn, "--reason", "not now"];
    ok(&shop, &place, "ada", &reason);
    save(&shop, &place, "ada", &kept, "as it was");
    for id in [&saved, &handed, &closed, &withdrawn] {
        assert_eq!(told(&get(&shop, &place, "bo", id)), Value::Null);
    }
    assert_eq!(told(&get(&shop, &place, "bo", &kept)), hint);

    // the same delivery again: nothing is noted, and what a save removed stays away
    assert_eq!(merge(&shop, &place, 1, Some("feat/x")), Value::Null);
    assert_eq!(told(&row(&shop, &place, "bo", &saved)), Value::Null);
    assert_eq!(told(&row(&shop, &place, "bo", &kept)), hint);
}

/// works.merged.04
#[test]
fn works_merged_04_the_merges_are_those_the_database_holds() {
    let shop = shop();
    let place = served(&shop, true);
    let id = open(&shop, &place, "ada", &["design#login", "--branch", "feat/x"]);
    merge(&shop, &place, 1, Some("feat/x"));
    let db = Path::new(place["db"].as_str().unwrap());
    let copy = db.with_file_name("copy.db");
    let database = rusqlite::Connection::open(db).unwrap();
    database
        .execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
        .unwrap();
    drop(database);
    let remove = || {
        for file in ["works.db", "works.db-wal", "works.db-shm"] {
            let file = db.with_file_name(file);
            if file.exists() {
                std::fs::remove_file(file).unwrap();
            }
        }
    };

    remove();
    ok(&shop, &place, "canon-server", &["works-index"]);
    assert_eq!(told(&get(&shop, &place, "bo", &id)), Value::Null);
    merge(&shop, &place, 2, Some("feat/x"));
    let after = json!([["acme/shop#2", ["branch"]]]);
    assert_eq!(told(&get(&shop, &place, "bo", &id)), after);

    remove();
    std::fs::copy(&copy, db).unwrap();
    ok(&shop, &place, "canon-server", &["works-index"]);
    let held = json!([["acme/shop#1", ["branch"]]]);
    assert_eq!(told(&get(&shop, &place, "bo", &id)), held);
}

/// works.merged.09
#[test]
fn works_merged_09_a_link_counts_as_it_stood_when_the_merge_was_heard() {
    let shop = shop_of_changes();
    let place = served(&shop, true);
    let id = open(&shop, &place, "ada", &["changes#add-login"]);
    link(&shop, "link", 3);
    merge(&shop, &place, 3, None);
    merge(&shop, &place, 4, None);
    link(&shop, "link", 4);
    link(&shop, "unlink", 3);
    let hint = json!([["acme/shop#3", ["change"]]]);
    assert_eq!(told(&row(&shop, &place, "bo", &id)), hint);
    assert_eq!(told(&get(&shop, &place, "bo", &id)), hint);
}

/// works.merged.08
#[test]
fn works_merged_08_a_private_work_tells_nothing_to_who_may_not_read_it() {
    let shop = shop();
    let place = served(&shop, true);
    let private = ["design#login", "--private", "--title", "Hidden", "--branch", "feat/x"];
    let id = open(&shop, &place, "lou", &private);
    let reader = served(&shop, false);
    let before = row(&shop, &reader, "bo", &id);

    let noted = merge(&shop, &place, 1, Some("feat/x"));
    assert_eq!((&noted["count"], &noted["works"]), (&json!(1), &json!([])));
    assert_eq!(row(&shop, &reader, "bo", &id), before);
    let hint = json!([["acme/shop#1", ["branch"]]]);
    assert_eq!(told(&get(&shop, &place, "lou", &id)), hint);
}

/// works.merged.08
#[test]
fn works_merged_08_a_repository_the_caller_may_not_read_leaves_no_trace() {
    let mut server = Server::of(["acme/secret", "acme/shop"].map(String::from));
    let opened = server.run("acme/shop", "ada", &["works", "open", "design#login"]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    let draft = server
        .shop("acme/shop")
        .list("draft", ["waits for acme/secret#3".to_string()]);
    let saved = server.run("acme/shop", "ada", &["works", "save", &id, "--file", &draft]);
    assert_eq!(saved["ok"], true, "{saved}");
    let row = |server: &Server| {
        let list = server.run("acme/shop", "bo", &["works", "list"]);
        let rows = list["data"]["works"].as_array().unwrap();
        rows.iter().find(|row| row["id"] == id.as_str()).unwrap().clone()
    };
    server.closed = Some("acme/secret");
    let before = row(&server);

    server.closed = None;
    let place = server.place("acme/secret", "ada");
    let noted = merge(server.shop("acme/secret"), &place, 3, None);
    assert_eq!(noted["count"], 1, "{noted}");
    assert_eq!(told(&row(&server)), json!([["acme/secret#3", ["text"]]]));
    assert_ne!(row(&server)["version"], before["version"]);

    server.closed = Some("acme/secret");
    let after = row(&server);
    assert_eq!(told(&after), Value::Null);
    assert_eq!(after["version"], before["version"]);
}
