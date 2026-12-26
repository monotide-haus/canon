//! `canon gate check --diff` over the items of a design and `canon items replace --moved`, through the real binary. A test
//! named `milestones_gone_NN_…` proves the scenario `milestones.gone.NN`
//! (`.canon/specs/kind=feature/area=milestones/gone.feature`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use canon_model::paths;
use serde_json::{json, Value};
use works_shop::{git, said, shop, write, Shop};

/// The design of the shop without `lockout`, with a sign-in beside the login.
const CUT: &str =
    "# Shop {#shop}\n\n## Login {#login}\n\n## Sign in {#sign-in}\n\n## Payment {#payment}\n";

/// Commits the design and the settings, not the records.
fn commit(shop: &Shop) {
    git(shop.repo(), &["add", "-A", "--", "canon.yaml", "docs"]);
    git(shop.repo(), &["commit", "-qm", "change"]);
}

/// A shop on a branch whose `files` are changed and committed.
fn changed(shop: &Shop, files: &[(&str, &str)]) {
    git(shop.repo(), &["switch", "-qC", "design"]);
    for (path, text) in files {
        write(shop.repo(), path, text);
    }
    commit(shop);
}

/// Takes the branch, its lines with it, into the default one.
fn merged(shop: &Shop) {
    git(shop.repo(), &["add", "-A", "--", ".canon"]);
    git(shop.repo(), &["commit", "-qm", "lines", "--allow-empty"]);
    git(shop.repo(), &["switch", "-q", "main"]);
    git(shop.repo(), &["merge", "-q", "--ff-only", "design"]);
}

fn check(shop: &Shop, range: &str, code: i32) -> Value {
    let out = shop.run("ada", &["gate", "check", "--diff", range, "--json"]);
    assert_eq!(out.status.code(), Some(code), "{}", said(&out));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    answer["data"].clone()
}

fn passes(shop: &Shop) -> Value {
    check(shop, "main..HEAD", 0)
}

/// Each violation of a check that fails, as its subject, its reason and its message.
fn fails(shop: &Shop) -> Vec<(String, String, String)> {
    let data = check(shop, "main..HEAD", 1);
    let text = |value: &Value| value.as_str().unwrap().to_string();
    data["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (text(&v["subject"]), text(&v["reason"]), text(&v["message"])))
        .collect()
}

/// The subjects that fail for `reason`, and nothing fails for another.
fn refused_for(shop: &Shop, reason: &str) -> Vec<String> {
    let violations = fails(shop);
    for (_, of, message) in &violations {
        assert_eq!(of, reason, "{message}");
    }
    violations
        .into_iter()
        .map(|(subject, ..)| subject)
        .collect()
}

/// The items of the advisory `kind`; none when there is none.
fn told(data: &Value, kind: &str) -> Vec<String> {
    let mut advisories = data["advisories"].as_array().unwrap().iter();
    let Some(advisory) = advisories.find(|advisory| advisory["kind"] == kind) else {
        return Vec::new();
    };
    let items = advisory["items"].as_array().unwrap().iter();
    items
        .map(|item| item.as_str().unwrap().to_string())
        .collect()
}

fn replace(shop: &Shop, args: &[&str]) -> Value {
    shop.ok("ada", &[&["items", "replace"], args].concat())
}

fn lines(shop: &Shop) -> usize {
    let folder = shop.repo().join(paths::LEDGER_DIR).join("kind=item_event");
    std::fs::read_dir(folder).into_iter().flatten().count()
}

#[test]
fn milestones_gone_01_a_deleted_section_is_refused_until_one_of_the_four_says_where_it_went() {
    let forms: [&[&str]; 4] = [
        &["--same", "design#sign-in"],
        &["--changed", "design#sign-in"],
        &["--split", "design#sign-in", "--split", "design#payment"],
        &["--dropped", "--decision", "#1"],
    ];
    for form in forms {
        let shop = shop();
        changed(&shop, &[("docs/design.md", CUT)]);
        let [(subject, reason, message)] = fails(&shop).try_into().unwrap();
        assert_eq!(
            (subject.as_str(), reason.as_str()),
            ("design#lockout", "ITEM_GONE_UNSAID")
        );
        for empty in [
            "--same <item>",
            "--changed <item>",
            "--split <item> --split <item>",
            "--dropped --decision <reference>",
        ] {
            assert!(message.contains(empty), "{message}");
        }
        // a check without a range compares nothing
        let out = shop.run("ada", &["gate", "check", "--json"]);
        assert!(!said(&out).contains("ITEM_GONE_UNSAID"), "{}", said(&out));
        // a form that is not filled in is refused
        let lockout = ["items", "replace", "design#lockout"];
        for empty in [
            &["--same", "<item>"][..],
            &["--dropped", "--decision", "<reference>"],
        ] {
            let out = shop.run("ada", &[&lockout[..], empty].concat());
            assert_eq!(out.status.code(), Some(2), "{}", said(&out));
        }
        replace(&shop, &[&["design#lockout"], form].concat());
        let data = passes(&shop);
        let mut advisories = data["advisories"].as_array().unwrap().iter();
        let compared = advisories
            .find(|advisory| advisory["kind"] == "items_compared")
            .unwrap();
        assert_eq!(
            compared["message"],
            "3 item(s) of the base kept their id and count as the same; 1 gone, 1 of them with a word about where"
        );
    }
}

#[test]
fn milestones_gone_02_a_gone_id_is_refused_on_another_item_and_is_said_to_be_back_for_once() {
    let shop = shop();
    changed(&shop, &[("docs/design.md", CUT)]);
    replace(&shop, &["design#lockout", "--dropped", "--decision", "#1"]);
    merged(&shop);
    let back = format!("{CUT}\n## Lockout {{#lockout}}\n");
    changed(&shop, &[("docs/design.md", &back)]);
    let [(subject, reason, message)] = fails(&shop).try_into().unwrap();
    assert_eq!(
        (subject.as_str(), reason.as_str()),
        ("design#lockout", "ITEM_ID_REUSED")
    );
    assert!(
        message.contains("`canon items replace 'design#lockout' --same 'design#lockout'`"),
        "{message}"
    );
    replace(&shop, &["design#lockout", "--same", "design#lockout"]);
    passes(&shop);
    merged(&shop);
    // gone again: neither the old drop nor the word that it came back says where it went now
    changed(&shop, &[("docs/design.md", CUT)]);
    assert_eq!(refused_for(&shop, "ITEM_GONE_UNSAID"), ["design#lockout"]);
    replace(&shop, &["design#lockout", "--dropped", "--decision", "#2"]);
    passes(&shop);
}

#[test]
fn milestones_gone_03_a_source_that_leaves_the_settings_needs_one_line_which_does_not_speak_for_a_later_loss(
) {
    let shop = shop();
    let without = "storage: { mode: local }\n";
    changed(&shop, &[("canon.yaml", without)]);
    let [(subject, reason, message)] = fails(&shop).try_into().unwrap();
    assert_eq!(
        (subject.as_str(), reason.as_str()),
        ("design", "ITEM_GONE_UNSAID")
    );
    for part in [
        "design#shop, design#login, design#lockout, design#payment",
        "canon items replace --source design --dropped --decision <reference>",
    ] {
        assert!(message.contains(part), "{message}");
    }
    replace(
        &shop,
        &["--source", "design", "--dropped", "--decision", "#1"],
    );
    passes(&shop);
    merged(&shop);
    // the source is configured again, and later an item leaves it
    changed(&shop, &[("canon.yaml", works_shop::SETTINGS)]);
    passes(&shop);
    merged(&shop);
    changed(&shop, &[("docs/design.md", CUT)]);
    assert_eq!(refused_for(&shop, "ITEM_GONE_UNSAID"), ["design#lockout"]);
}

#[test]
fn milestones_gone_04_moved_sections_pass_with_one_call_and_a_section_in_two_places_is_left() {
    let shop = shop();
    let per_file = works_shop::SETTINGS.replace("docs/*.md\"", "docs/*.md\", ids: file");
    // `ids: file` written for the first time changes every id
    changed(&shop, &[("canon.yaml", &per_file)]);
    let violations = fails(&shop);
    assert_eq!(violations.len(), 4);
    // the call a violation gives is run as it stands
    let (subject, _, message) = violations
        .iter()
        .find(|(subject, ..)| subject == "design#shop")
        .unwrap();
    let call = message.split('`').nth(5).unwrap();
    assert!(
        call.starts_with(
            "canon items replace 'design#shop' --same 'design#docs/design.md/shop' --diff "
        ),
        "{subject}: {message}"
    );
    let words = canon_cli::shell::split_argv(call);
    let words: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
    shop.ok("ada", &words);

    let moved = ["--moved", "--diff", "main..HEAD"];
    let shown = replace(&shop, &[&moved[..], &["--dry-run"]].concat());
    assert_eq!(shown["moved"].as_array().unwrap().len(), 3, "{shown}");
    assert_eq!((lines(&shop), shown["left"].clone()), (1, json!([])));
    let wrote = replace(&shop, &moved);
    assert_eq!(
        (lines(&shop), wrote["moved"].as_array().unwrap().len()),
        (4, 3)
    );
    passes(&shop);
    // a second run finds nothing to write
    assert_eq!(replace(&shop, &moved)["moved"], json!([]));
    merged(&shop);

    // the chapter moves to another file, and one of its sections stands twice after it
    git(shop.repo(), &["switch", "-qC", "design"]);
    git(shop.repo(), &["mv", "docs/design.md", "docs/book.md"]);
    write(shop.repo(), "docs/copy.md", "## Payment {#payment}\n");
    commit(&shop);
    let wrote = replace(&shop, &moved);
    assert_eq!(wrote["moved"].as_array().unwrap().len(), 3, "{wrote}");
    assert_eq!(wrote["left"], json!(["design#docs/design.md/payment"]));
    assert_eq!(
        refused_for(&shop, "ITEM_GONE_UNSAID"),
        ["design#docs/design.md/payment"]
    );
    // the flag takes a range, and no item beside it
    let item = ["items", "replace", "design#docs/design.md/payment"];
    for wrong in [
        &["items", "replace", "--moved"][..],
        &[&item[..], &moved].concat(),
        &[
            &item[..],
            &["--dry-run", "--same", "design#docs/book.md/payment"],
        ]
        .concat(),
    ] {
        let out = shop.run("ada", wrong);
        assert_eq!(out.status.code(), Some(2), "{wrong:?}: {}", said(&out));
    }
}

#[test]
fn milestones_gone_05_lost_sentences_and_unnamed_milestone_items_are_told_and_refuse_nothing() {
    let shop = shop();
    let before = "# Shop {#shop}\n\n## Login {#login}\n\nA code is sent by mail. It lasts ten minutes. It is used once.\n\n| case | answer |\n|---|---|\n| late | refused |\n\n## Payment {#payment}\n\nCards are taken.\n";
    let roadmap = |items: &[&str]| {
        json!({"milestones": [{"id": "m1", "links": {"items": items}}]}).to_string()
    };
    write(shop.repo(), "docs/design.md", before);
    write(
        shop.repo(),
        "spec/roadmap.json",
        &roadmap(&["design#login", "design#payment"]),
    );
    git(shop.repo(), &["add", "-A", "--", "docs", "spec"]);
    git(shop.repo(), &["commit", "-qm", "words"]);
    // one sentence moves to another section, one sentence and a table are cut, and the login is renamed
    let after = "# Shop {#shop}\n\n## Sign in {#sign-in}\n\nA code is sent\nby mail.\n\n## Payment {#payment}\n\nCards are taken. It is used once.\n";
    git(shop.repo(), &["switch", "-qC", "design"]);
    write(shop.repo(), "docs/design.md", after);
    write(
        shop.repo(),
        "spec/roadmap.json",
        &roadmap(&["design#sign-in"]),
    );
    git(shop.repo(), &["add", "-A", "--", "docs", "spec"]);
    git(shop.repo(), &["commit", "-qm", "less"]);
    replace(&shop, &["design#login", "--same", "design#sign-in"]);
    let data = passes(&shop);
    assert_eq!(
        told(&data, "item_text_lost"),
        [
            "design#login: It lasts ten minutes.",
            "design#login: | case | answer |",
            "design#login: | late | refused |"
        ]
    );
    assert_eq!(told(&data, "milestone_items"), ["m1: design#payment"]);
    let out = shop.run("ada", &["gate", "check", "--diff", "main..HEAD"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("design#login: 3 gone\n    It lasts ten minutes.\n"),
        "{text}"
    );
    // the same words rewrapped are not lost
    write(
        shop.repo(),
        "docs/design.md",
        &before.replace(". It", ".\nIt"),
    );
    write(
        shop.repo(),
        "spec/roadmap.json",
        &roadmap(&["design#login", "design#payment"]),
    );
    git(shop.repo(), &["add", "-A", "--", "docs", "spec"]);
    git(shop.repo(), &["commit", "-qm", "wrapped"]);
    let data = passes(&shop);
    assert!(told(&data, "item_text_lost").is_empty(), "{data}");
    assert!(told(&data, "milestone_items").is_empty(), "{data}");
}

#[test]
fn milestones_gone_06_a_missing_base_fails_and_a_source_that_does_not_read_there_is_named() {
    let shop = shop();
    let settings = format!(
        "{}    - {{id: screens, json: docs/screens.json, list: /screens, retired: retired}}\n",
        works_shop::SETTINGS
    );
    write(shop.repo(), "canon.yaml", &settings);
    write(shop.repo(), "docs/screens.json", "not JSON");
    commit(&shop);
    changed(
        &shop,
        &[(
            "docs/screens.json",
            r#"{"screens": [{"id": "home"}, {"id": "old"}]}"#,
        )],
    );
    let data = passes(&shop);
    let [unread] = told(&data, "items_not_compared").try_into().unwrap();
    assert!(unread.starts_with("screens: "), "{unread}");
    let out = shop.run(
        "ada",
        &["gate", "check", "--diff", "no-such..HEAD", "--json"],
    );
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(said(&out).contains("GATE_DIFF_INVALID"), "{}", said(&out));
    merged(&shop);
    // unreadable at the head, nothing says whether its items are there
    changed(&shop, &[("docs/screens.json", "not JSON either")]);
    assert_eq!(refused_for(&shop, "ITEM_SOURCE_INVALID"), ["screens"]);
    // a retired mark says it, and an id that is retired is no other item's
    changed(
        &shop,
        &[(
            "docs/screens.json",
            r#"{"screens": [{"id": "home"}], "retired": ["old"]}"#,
        )],
    );
    passes(&shop);
    merged(&shop);
    changed(
        &shop,
        &[(
            "docs/screens.json",
            r#"{"screens": [{"id": "home"}, {"id": "old"}]}"#,
        )],
    );
    assert_eq!(refused_for(&shop, "ITEM_ID_REUSED"), ["screens#old"]);
}

#[test]
fn milestones_gone_07_the_change_that_first_names_a_source_has_nothing_gone() {
    let shop = shop();
    write(shop.repo(), "canon.yaml", "storage: { mode: local }\n");
    commit(&shop);
    changed(&shop, &[("canon.yaml", works_shop::SETTINGS)]);
    let data = passes(&shop);
    assert!(
        data["advisories"]
            .as_array()
            .unwrap()
            .iter()
            .all(|advisory| !advisory["kind"].as_str().unwrap().starts_with("item")),
        "{data}"
    );
}
