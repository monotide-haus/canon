//! `canon directives` 0.83 verification, migrate-links, and tilde sub-part tests (split from `directives.rs` for ARCH-2).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use serde_json::{Value, json};
use works_shop::{Shop, git, shop, write};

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
