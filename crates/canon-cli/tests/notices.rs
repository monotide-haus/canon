//! What canon tells and does not refuse, through the real binary: the replaced decisions a brief does not record, what the
//! brief of a hand-over lacks, and an item of a held work that means something else now or is dropped.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use std::path::Path;

use canon_model::paths;
use serde_json::{Value, json};
use works_shop::{Server, Shop, git, said, served, shop, write};

/// The messages of the warnings of `answer` with the code `code`.
fn warned(answer: &Value, code: &str) -> Vec<String> {
    let warnings = answer["meta"]["warnings"].as_array().into_iter().flatten();
    warnings
        .filter(|warning| warning["code"] == code)
        .map(|warning| warning["message"].as_str().unwrap().to_string())
        .collect()
}

const BRIEF: &str = "# Add login\n\n## Intent\n\nAdd login\n\nVisitors lose their cart when they switch devices.\n\n\
REPLACED\
## Desired outcome\n\nA visitor who signs in sees the saved cart.\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog, and a wrong password sets no cookie.\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

/// A repository with the change `add-login`, whose brief replaces `replaced`.
fn briefed(replaced: &str) -> Shop {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["commit", "-q", "--allow-empty", "-m", "one"]);
    let shop = Shop(dir);
    for args in [
        &["init", "--no-harness"][..],
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
        &[
            "changes",
            "create",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    ] {
        let out = shop.run("planner", args);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
    }
    let section = format!("### Decisions this replaces\n\n{replaced}\n\n");
    write(
        shop.repo(),
        ".canon/changes/add-login/brief.md",
        &BRIEF.replace("REPLACED", &section),
    );
    shop
}

/// Every approval on record.
fn approvals(repo: &Path) -> Vec<Value> {
    let folder = repo.join(paths::LEDGER_DIR).join("kind=change_state");
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|file| serde_json::from_slice(&std::fs::read(file.unwrap().path()).unwrap()).unwrap())
        .collect()
}

fn approve(shop: &Shop) -> Value {
    let args = [
        "briefs",
        "approve",
        "add-login",
        "--approver",
        "Ana",
        "--note",
        "Go.",
    ];
    let out = shop
        .command("Ana", &[&args[..], &["--json"]].concat())
        .env_remove("CANON_ACTOR")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", said(&out));
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn milestones_notices_01_a_replaced_decision_without_a_record_is_shown_and_the_record_keeps_it() {
    let shop = briefed(
        "- #412: we kept the separate host\n- the copy in each checkout, from the earlier changes\n- acme/shop#9:",
    );
    let shown = [
        "the copy in each checkout, from the earlier changes",
        "acme/shop#9:",
    ];

    let check = shop.answer("bo", &["briefs", "check", "add-login"]);
    let findings: Vec<(&str, &str)> = check["data"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == "brief.replaced-decision")
        .map(|finding| {
            (
                finding["level"].as_str().unwrap(),
                finding["excerpt"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(findings, shown.map(|line| ("warn", line)));
    assert_eq!(check["data"]["counts"]["blockers"], 0, "{check}");

    for args in [
        &["briefs", "get", "add-login"][..],
        &["briefs", "get", "add-login", "--body"],
    ] {
        let answer = shop.answer("bo", args);
        let lines = warned(&answer, "BRIEF_REPLACED_UNRECORDED");
        assert_eq!(lines.len(), 2, "{args:?}: {answer}");
        assert!(lines[0].ends_with(shown[0]), "{lines:?}");
    }

    let approved = approve(&shop);
    assert_eq!(warned(&approved, "BRIEF_REPLACED_UNRECORDED").len(), 2);
    let [record] = approvals(shop.repo()).try_into().unwrap();
    assert_eq!(record["replaced_unrecorded"], json!(shown));
}

#[test]
fn milestones_notices_02_recorded_replacements_are_approved_with_nothing_said() {
    let shop = briefed("- decision:77: we kept the separate host\n- 3f2a91bc: it stays");
    let answer = shop.answer("bo", &["briefs", "get", "add-login"]);
    assert_eq!(warned(&answer, "BRIEF_REPLACED_UNRECORDED"), [""; 0]);
    let approved = approve(&shop);
    assert_eq!(warned(&approved, "BRIEF_REPLACED_UNRECORDED"), [""; 0]);
    let [record] = approvals(shop.repo()).try_into().unwrap();
    assert!(record.get("replaced_unrecorded").is_none(), "{record}");
}

#[test]
fn milestones_notices_03_a_hand_over_names_what_its_brief_lacks_and_is_made() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    let hand = |who: &str, to: &str, brief: &str| {
        let file = shop.list("brief.md", [brief.to_string()]);
        shop.answer(
            who,
            &["works", "hand", &work, "--receiver", to, "--file", &file],
        )
    };
    let answer = hand("ada", "bo", "## Next\n\nthe lockout\n\n## Facts\n");
    assert_eq!(
        warned(&answer, "WORK_BRIEF_INCOMPLETE"),
        [
            "the brief of the hand-over says nothing under `Facts`, `Changes`, `References`; the work is handed over as it is"
        ]
    );
    assert_eq!(shop.event(&work, "hand_over")["to"], "bo");

    shop.ok("bo", &["works", "claim", &work]);
    let whole =
        "---\nfacts: [none yet]\n---\n## Next\n\na\n\n## Changes\n\nb\n\n## References\n\nc\n";
    let answer = hand("bo", "cy", whole);
    assert_eq!(
        warned(&answer, "WORK_BRIEF_INCOMPLETE"),
        [""; 0],
        "{answer}"
    );
}

fn mark(item: &str, decision: &str) -> [String; 6] {
    ["items", "mark", item, "changed", "--decision", decision].map(String::from)
}

fn run(shop: &Shop, who: &str, args: &[String]) -> Value {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    shop.answer(who, &args)
}

#[test]
fn milestones_notices_04_the_holder_of_a_changed_item_hears_once_until_it_looked() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    run(&shop, "cy", &mark("design#login", "acme/shop#12"));

    let get = |who: &str| shop.answer(who, &["works", "get", &work]);
    // somebody who holds nothing is told nothing, and sees what nobody looked at
    let seen = get("cy");
    assert_eq!(warned(&seen, "WORK_ITEM_CHANGED"), [""; 0]);
    assert_eq!(seen["data"]["notLookedAtSince"], json!(["design#login"]));

    let told = warned(&get("ada"), "WORK_ITEM_CHANGED");
    assert_eq!(
        told,
        [format!(
            "the item `design#login`, which your work {work} is about, means something else now (acme/shop#12). When you have looked at it: `canon items mark design#login looked --for {work}`"
        )]
    );
    assert_eq!(warned(&get("ada"), "WORK_ITEM_CHANGED"), [""; 0]);

    // a draft is not a look
    let draft = shop.list("draft.md", ["half done".to_string()]);
    shop.ok("ada", &["works", "save", &work, "--file", &draft]);
    assert_eq!(
        get("ada")["data"]["notLookedAtSince"],
        json!(["design#login"])
    );

    shop.ok(
        "ada",
        &["items", "mark", "design#login", "looked", "--for", &work],
    );
    let after = get("ada");
    assert!(after["data"].get("notLookedAtSince").is_none(), "{after}");

    // the next change is told again, and a split item is told by its parts
    write(
        shop.repo(),
        "docs/design.md",
        "# Shop {#shop}\n\n## Code {#code}\n\n## Link {#link}\n\n### Lockout {#lockout}\n\n## Payment {#payment}\n",
    );
    shop.ok(
        "cy",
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
    let told = warned(&get("ada"), "WORK_ITEM_CHANGED");
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].contains("`design#code`") && told[0].contains("it was `design#login`"));
    assert_eq!(
        get("ada")["data"]["notLookedAtSince"],
        json!(["design#code", "design#link"])
    );
}

#[test]
fn milestones_notices_05_the_holder_of_a_dropped_item_hears_once() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    shop.ok(
        "cy",
        &[
            "items",
            "replace",
            "design#login",
            "--dropped",
            "--decision",
            "#412",
            "--instead",
            "design#payment",
        ],
    );
    let out = shop.run("ada", &["works", "get", &work]);
    assert!(out.status.success(), "{}", said(&out));
    // a person reads the work's short number, so only what is said of the item is compared
    let told = String::from_utf8_lossy(&out.stderr);
    assert!(
        told.starts_with("the item `design#login`, which your work ")
            && told.ends_with(" is about, is dropped for design#payment (#412)\n"),
        "{told}"
    );
    let again = shop.answer("ada", &["works", "get", &work]);
    assert_eq!(warned(&again, "WORK_ITEM_CHANGED"), [""; 0]);
    assert!(again["data"].get("notLookedAtSince").is_none(), "{again}");
}

#[test]
fn milestones_notices_06_two_holders_of_two_works_each_hear_once() {
    let shop = shop();
    let one = shop.opened("ada", &["design#login"]);
    let answered = format!("separately:{one}");
    let two = shop.opened(
        "bo",
        &[
            "design#login",
            "--answer",
            &answered,
            "--reason",
            "another part",
        ],
    );
    let other = shop.opened("cy", &["design#payment"]);
    run(&shop, "dee", &mark("design#login", "#1"));
    for (who, work) in [("ada", &one), ("bo", &two)] {
        // a list says nothing of items
        let list = shop.answer(who, &["works", "list", "--mine"]);
        assert_eq!(warned(&list, "WORK_ITEM_CHANGED"), [""; 0]);
        let first = shop.answer(who, &["works", "get", work]);
        let told = warned(&first, "WORK_ITEM_CHANGED");
        assert_eq!(told.len(), 1, "{who}: {first}");
        assert!(told[0].contains(work.as_str()), "{told:?}");
        let second = shop.answer(who, &["works", "get", work]);
        assert_eq!(warned(&second, "WORK_ITEM_CHANGED"), [""; 0]);
    }
    let unrelated = shop.answer("cy", &["works", "get", &other]);
    assert_eq!(warned(&unrelated, "WORK_ITEM_CHANGED"), [""; 0]);
}

#[test]
fn milestones_notices_07_a_server_tells_once_also_who_works_in_another_repository() {
    let one = shop();
    let place = served(&one, true);
    let opened = one.on_server(&place, "ada", &["works", "open", "design#login"]);
    let work = opened["data"]["id"].as_str().unwrap();
    let args = mark("design#login", "#1");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_eq!(one.on_server(&place, "cy", &args)["ok"], true);
    let get = ["works", "get", work];
    assert_eq!(
        warned(&one.on_server(&place, "ada", &get), "WORK_ITEM_CHANGED").len(),
        1
    );
    assert_eq!(
        warned(&one.on_server(&place, "ada", &get), "WORK_ITEM_CHANGED"),
        [""; 0]
    );

    let mut server = Server::of(["acme/web".to_string(), "acme/records".to_string()]);
    server.without_code = Some("acme/records");
    let opened = server.run(
        "acme/records",
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--for-repository",
            "acme/web",
        ],
    );
    let work = opened["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{opened}"));
    let marked = server.run("acme/web", "cy", &args);
    assert_eq!(marked["ok"], true, "{marked}");
    let get = ["works", "get", work];
    let told = warned(
        &server.run("acme/records", "ada", &get),
        "WORK_ITEM_CHANGED",
    );
    assert_eq!(
        told,
        [format!(
            "the item `design#login` of acme/web, which your work {work} is about, means something else now (#1). When you have looked at it: `canon items mark design#login looked --for {work}` in acme/web"
        )]
    );
    let again = server.run("acme/records", "ada", &get);
    assert_eq!(warned(&again, "WORK_ITEM_CHANGED"), [""; 0]);
    // the repository of the item says that nobody looked at it for that work
    let there = server.run("acme/web", "cy", &get);
    assert_eq!(
        there["data"]["notLookedAtSince"],
        json!(["design#login"]),
        "{there}"
    );
}

/// Repositories of records alone and of code, on one server.
fn two_repositories() -> Server {
    let mut server = Server::of(["acme/web".to_string(), "acme/records".to_string()]);
    server.without_code = Some("acme/records");
    server
}

/// A work of `acme/records` about `design#login` of `acme/web`, which `ada` opened and holds.
fn opened_for_web(server: &Server) -> String {
    let opened = server.run(
        "acme/records",
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--for-repository",
            "acme/web",
        ],
    );
    let work = opened["data"]["id"].as_str();
    work.unwrap_or_else(|| panic!("{opened}")).to_string()
}

#[test]
fn a_work_of_another_repository_is_told_to_whoever_holds_it_later() {
    let server = two_repositories();
    let work = opened_for_web(&server);
    let records = |who: &str, verb: &str| server.run("acme/records", who, &["works", verb, &work]);
    records("ada", "release");
    run_there(&server, &mark("design#login", "#1"));
    records("bo", "claim");
    let told = warned(&records("bo", "get"), "WORK_ITEM_CHANGED");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(warned(&records("bo", "get"), "WORK_ITEM_CHANGED"), [""; 0]);

    // what was looked at before anybody takes the work is said to nobody
    records("bo", "release");
    let look = ["items", "mark", "design#login", "looked", "--for", &work];
    run_there(&server, &look.map(String::from));
    records("ada", "claim");
    assert_eq!(warned(&records("ada", "get"), "WORK_ITEM_CHANGED"), [""; 0]);
}

/// `cy` in `acme/web`.
fn run_there(server: &Server, args: &[String]) {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let answer = server.run("acme/web", "cy", &args);
    assert_eq!(answer["ok"], true, "{answer}");
}

#[test]
fn a_holder_who_may_not_read_the_repository_of_the_item_is_told_nothing_of_it() {
    let mut server = two_repositories();
    let work = opened_for_web(&server);
    run_there(&server, &mark("design#login", "#1"));
    let get = ["works", "get", &work];
    let asked = |server: &Server| {
        let place = server.place("acme/records", "ada");
        let answer = server.shop("acme/records").on_server(&place, "ada", &get);
        warned(&answer, "WORK_ITEM_CHANGED")
    };
    server.closed = Some("acme/web");
    assert_eq!(asked(&server), [""; 0]);
    server.closed = None;
    assert_eq!(asked(&server).len(), 1);
}

#[test]
fn a_language_that_cannot_be_used_fails_neither_a_hand_over_nor_a_reading_of_the_brief() {
    let shop = briefed("- the copy in each checkout");
    let settings = std::fs::read_to_string(shop.repo().join("canon.yaml")).unwrap();
    write(
        shop.repo(),
        "canon.yaml",
        &format!("language: korean language\n{settings}"),
    );
    let answer = shop.answer("bo", &["briefs", "get", "add-login", "--body"]);
    assert_eq!(
        warned(&answer, "BRIEF_REPLACED_UNRECORDED").len(),
        1,
        "{answer}"
    );

    let holding = works_shop::shop();
    let work = holding.opened("ada", &["design#login"]);
    let settings = std::fs::read_to_string(holding.repo().join("canon.yaml")).unwrap();
    write(
        holding.repo(),
        "canon.yaml",
        &format!("language: korean language\n{settings}"),
    );
    let file = holding.list("brief.md", ["go on".to_string()]);
    let answer = holding.answer(
        "ada",
        &["works", "hand", &work, "--receiver", "bo", "--file", &file],
    );
    assert_eq!(
        warned(&answer, "WORK_BRIEF_INCOMPLETE").len(),
        1,
        "{answer}"
    );
}

#[test]
fn a_run_reads_each_line_about_an_item_once() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    run(&shop, "cy", &mark("design#login", "#1"));
    let folder = shop.repo().join(paths::LEDGER_DIR).join("kind=item_event");
    let counts = shop.repo().join(".home/reads");
    std::fs::create_dir_all(counts.parent().unwrap()).unwrap();
    // the run that tells: the line is looked at for the notice, again for the file and for `notLookedAtSince`
    let out = shop
        .command("ada", &["works", "get", &work, "--json"])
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
    assert_eq!(read, 1);
}

#[test]
fn milestones_notices_09_a_database_of_an_earlier_build_gets_what_it_lacks_and_the_holder_hears() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    // as an earlier build of this version left it, which noted nothing of what a holder heard
    let earlier = format!(
        "DROP TABLE heard; UPDATE schema SET made_by = 'canon {}';",
        env!("CARGO_PKG_VERSION")
    );
    shop.database().execute_batch(&earlier).unwrap();
    run(&shop, "cy", &mark("design#login", "#1"));
    let answer = shop.answer("ada", &["works", "get", &work]);
    assert_eq!(warned(&answer, "WORK_ITEM_CHANGED").len(), 1, "{answer}");
}

#[test]
fn milestones_notices_08_a_repository_that_says_nothing_of_items_hears_nothing() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);
    let answer = shop.answer("ada", &["works", "get", &work]);
    assert!(answer["meta"].get("warnings").is_none(), "{answer}");
    assert!(answer["data"].get("notLookedAtSince").is_none(), "{answer}");
}
