//! `canon works` through the real binary, in a repository without a server. A test named `works_open_NN_…` proves the scenario
//! `works.open.NN` (`.canon/specs/kind=feature/area=works/`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Output, Stdio};

use canon_model::paths;
use serde_json::{Value, json};
use works_shop::*;

fn closing(commit: &str) -> Value {
    json!({"event": "close", "results": [{"row": "code", "commit": commit}]})
}

#[test]
fn works_open_01_a_small_fix_opens_with_its_target_alone() {
    let shop = shop();
    let report = shop.ok("ada", &["works", "open", "design#login"]);
    assert_eq!(
        (&report["title"], &report["kind"], &report["hold"]),
        (&json!("Login"), &json!("fix"), &json!(1))
    );
    let id = report["id"].as_str().unwrap();
    let work = shop.ok("bo", &["works", "get", id]);
    assert_eq!(work["state"], "open");
    assert_eq!(work["holder"]["actor"], "ada");
    assert_eq!(work["deliverables"], json!(["code=ada"]));
}

#[test]
fn works_open_02_an_open_work_on_the_same_item_asks_for_an_answer() {
    let shop = shop();
    let first = shop.opened("ada", &["design#login"]);
    let error = shop.refused(
        "bo",
        &["works", "open", "design#login"],
        "WORK_ANSWER_REQUIRED",
    );
    let detail = error["message"].as_str().unwrap();
    for part in [
        &first,
        "Login",
        "open",
        "ada holds it",
        "the item design#login",
        "canon works get",
    ] {
        assert!(detail.contains(part), "`{part}` in {detail}");
    }
    let answer = format!("split:{first}");
    let second = shop.opened("bo", &["design#login", "--answer", &answer]);
    let event = shop.event(&second, "answer");
    assert_eq!(
        (&event["other"], &event["reference"]),
        (&json!(first), &json!(first))
    );
}

#[test]
fn a_refusal_that_asks_is_whole_in_text_too() {
    let shop = shop();
    let first = shop.opened("ada", &["design#login"]);
    let out = shop.run("bo", &["works", "open", "design#login"]);
    let text = String::from_utf8(out.stderr).unwrap();
    for part in [
        "Login",
        "ada holds it",
        "the item design#login",
        "canon works get",
        "--answer join:",
    ] {
        assert!(text.contains(part), "`{part}` in {text}");
    }
    assert!(
        !text.contains(&first),
        "a text shows the short number: {text}"
    );
    // what the text says can be typed
    let short = text.split("join:").nth(1).unwrap().get(..8).unwrap();
    shop.opened("bo", &["design#login", "--answer", &format!("use:{short}")]);
}

fn numbered(from: usize, to: usize) -> impl Iterator<Item = String> {
    (from..to).map(|n| format!("row-{n}"))
}

#[test]
fn works_open_03_and_04_half_of_the_shorter_list_asks_and_one_row_less_is_shown() {
    let shop = shop();
    let old = shop.list("old", numbered(0, 150));
    let first = shop.opened(
        "ada",
        &[&["design#payment", "--rows", &old], &PAGE[..]].concat(),
    );

    let half = shop.list("half", numbered(75, 275));
    let half = [
        &["works", "open", "design#login", "--rows", &half],
        &PAGE[..],
    ]
    .concat();
    let error = shop.refused("bo", &half, "WORK_ANSWER_REQUIRED");
    let detail = error["message"].as_str().unwrap();
    assert!(
        detail.contains(&first) && detail.contains("75 rows of the 150"),
        "{detail}"
    );

    let less = shop.list("less", numbered(76, 276));
    let report = shop.ok(
        "bo",
        &[
            &["works", "open", "design#login", "--rows", &less],
            &PAGE[..],
        ]
        .concat(),
    );
    assert_eq!(report["shown"][0]["id"], json!(first));
    let shared = report["shown"][0]["shared"][0].as_str().unwrap();
    assert!(shared.contains("74 rows"), "{shared}");
}

#[test]
fn works_open_05_a_work_on_an_item_above_or_below_is_only_shown() {
    let shop = shop();
    let above = shop.opened("ada", &["design#login"]);
    let report = shop.ok("bo", &["works", "open", "design#lockout"]);
    assert_eq!(report["shown"][0]["id"], json!(above));
    let report = shop.ok("cy", &["works", "open", "design#shop"]);
    let shown: Vec<&str> = report["shown"]
        .as_array()
        .unwrap()
        .iter()
        .map(|held| held["shared"][0].as_str().unwrap())
        .collect();
    assert_eq!(shown.len(), 2, "{report}");
    assert!(
        shown.iter().all(|shared| shared.contains("lies below")),
        "{shown:?}"
    );
}

#[test]
fn works_open_06_to_10_and_23_each_refusal_comes_in_its_order_and_alone() {
    let shop = shop();
    let finished = "finished";
    shop.record(
        finished,
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "Lock", "targets": ["design#login"]}),
    );
    shop.record(finished, 2, &closing("3f2a91bc"));
    let running = shop.opened("cy", &["design#payment"]);
    let refused =
        |args: &[&str], code: &str| shop.refused("ada", &[&["works", "open"], args].concat(), code);

    // everything is wrong: each step mends the first thing that is refused
    let mut args = vec![
        "design#nothing",
        "design#payment",
        "--work-kind",
        "documentation",
    ];
    refused(&args, "ITEM_NOT_FOUND");
    args[0] = "design#login";
    let error = refused(&args, "WORK_DELIVERABLE_REQUIRED");
    assert_eq!(error["expected"], json!(["text", "review"]));
    args.extend(["--deliver", "text=ada"]);
    let error = refused(&args, "WORK_DELIVERABLE_REQUIRED");
    assert_eq!(error["expected"], json!(["review"]), "works.open.23");
    let nobody = [&*args, &["--deliver", "review="]].concat();
    let error = refused(&nobody, "WORK_PERFORMER_REQUIRED");
    assert!(error["message"].as_str().unwrap().contains("`review`"));
    let two = [
        &*args,
        &["--deliver", "review=bo", "--deliver", "review=cy"],
    ]
    .concat();
    let error = refused(&two, "WORK_PERFORMER_CONFLICT");
    assert!(error["message"].as_str().unwrap().contains("bo, cy"));
    args.extend(["--deliver", "review=none"]);
    let error = refused(&args, "WORK_SEARCH_REQUIRED");
    assert_eq!(
        error["expected"],
        json!(["text"]),
        "a row nobody delivers is not looked for"
    );
    let places = [&*args, &["--looked", "text=docs"]].concat();
    refused(&places, "WORK_SEARCH_REQUIRED");
    let able = [&*args, &["--able", "text=docs/design.md"]].concat();
    refused(&able, "WORK_TRIAL_REQUIRED");
    args.extend([
        "--able",
        "text=docs/design.md",
        "--tried",
        "text=a new user",
        "--gave",
        "text=no word of it",
    ]);
    let error = refused(&args, "WORK_REOPEN_REASON_REQUIRED");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("commit 3f2a91bc")
    );
    assert_eq!(error["expected"].as_array().unwrap().len(), 5);
    args.extend(["--because", "wrong:finished"]);
    refused(&args, "WORK_ANSWER_REQUIRED");
    let answer = format!("separately:{running}");
    args.extend(["--answer", &answer]);
    refused(&args, "WORK_ANSWER_INVALID");
    args.extend(["--reason", "another part"]);
    let private = [&*args, &["--private"]].concat();
    refused(&private, "WORK_PRIVATE_DENIED");

    let id = shop.opened("ada", &args);
    let opening = shop.event(&id, "open");
    assert_eq!(
        opening["reopens"],
        json!({"result": finished, "reason": "wrong"})
    );
    assert_eq!(opening["trial"][0]["outcome"], "no word of it");
    assert_eq!(
        opening["deliverables"],
        json!([{"row": "text", "performer": "ada"}, {"row": "review"}])
    );
}

#[test]
fn works_open_09_a_work_that_found_nothing_of_the_kind_is_not_asked_for_a_trial() {
    let shop = shop();
    let args = [
        &["design#login"],
        &BUILD[..],
        &["--looked=code=src", "--words=code=lockout"],
    ]
    .concat();
    let id = shop.opened("ada", &args);
    let opening = shop.event(&id, "open");
    assert_eq!(
        opening["search"],
        json!([{"row": "code", "places": ["src"], "words": ["lockout"]}])
    );
}

#[test]
fn works_open_11_a_reason_and_the_result_are_the_whole_answer() {
    let shop = shop();
    shop.record(
        "done",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "Lock", "targets": ["design#login"]}),
    );
    shop.record("done", 2, &closing("3f2a91bc"));
    for (n, reason) in ["after", "omitted", "wrong", "changed", "conflicts"]
        .iter()
        .enumerate()
    {
        let because = format!("{reason}:done");
        let id = shop.opened("ada", &["design#login", "--because", &because]);
        assert_eq!(
            shop.event(&id, "open")["reopens"],
            json!({"result": "done", "reason": reason})
        );
        // out of the way of the next one
        shop.record(&id, 2, &json!({"event": "close", "results": [{"row": "code", "commit": format!("{n}aaaaaaa")}]}));
    }

    // the reason is about a result that asks, and about no other
    shop.record(
        "other",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "Pay", "targets": ["design#payment"]}),
    );
    shop.record("other", 2, &closing("3f2a91bc"));
    let unrelated = ["works", "open", "design#login", "--because", "wrong:other"];
    let error = shop.refused("ada", &unrelated, "WORK_REOPEN_REASON_REQUIRED");
    assert_eq!(error["details"].as_array().unwrap().len(), 6, "{error}");
    let listed = error["details"].to_string();
    assert!(
        listed.contains("canon works get done") && !listed.contains("canon works get other"),
        "{listed}"
    );
    let nothing_asks = ["works", "open", "design#shop", "--because", "wrong:other"];
    shop.refused("ada", &nothing_asks, "WORK_ANSWER_INVALID");
}

#[test]
fn a_fix_that_two_deliver_is_none_and_names_its_kind() {
    let shop = shop();
    let two = ["works", "open", "design#login", "--deliver", "tests=bo"];
    let error = shop.refused("ada", &two, "INPUT_INVALID");
    assert_eq!(error["field"], "/deliver");
    let hint = error["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("--work-kind"), "{hint}");
    let one = [
        "design#login",
        "--deliver=tests=ada",
        "--deliver=review=none",
    ];
    shop.opened("ada", &one);
}

#[test]
fn works_open_13_an_answer_needs_a_reference_that_can_be_opened() {
    let shop = shop();
    shop.opened("ada", &["design#login"]);
    let error = shop.refused(
        "bo",
        &["works", "open", "design#login", "--answer", "join:nothing"],
        "WORK_ANSWER_REQUIRED",
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("nothing names no work"),
        "{error}"
    );
    shop.refused(
        "bo",
        &[
            "works",
            "open",
            "design#payment",
            "--answer",
            "join:nothing",
        ],
        "WORK_ANSWER_INVALID",
    );
}

#[test]
fn works_open_14_a_withdrawn_work_is_shown_with_its_reason() {
    let shop = shop();
    shop.record(
        "gone",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "Lock", "targets": ["design#login"]}),
    );
    shop.record(
        "gone",
        2,
        &json!({"event": "withdraw", "reason": "the vendor does it"}),
    );
    let error = shop.refused(
        "bo",
        &["works", "open", "design#login"],
        "WORK_ANSWER_REQUIRED",
    );
    let detail = error["message"].as_str().unwrap();
    assert!(detail.contains("withdrawn: the vendor does it"), "{detail}");
}

#[test]
fn works_open_15_a_directive_is_a_number_and_not_a_text() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--directive", "41"]);
    shop.opened("ada", &["design#payment"]);
    let list = shop.ok("bo", &["works", "list", "--directive=40", "--directive=41"]);
    let ids: Vec<&Value> = list["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|work| &work["id"])
        .collect();
    assert_eq!(ids, [&json!(id)]);
    let out = shop.run(
        "ada",
        &[
            "works",
            "open",
            "design#shop",
            "--directive",
            "lock the door",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
}

#[test]
fn works_open_19_a_repeat_after_a_lost_answer_opens_nothing_new() {
    let shop = shop();
    let place = served(&shop, true);
    let args = ["works", "open", "design#login", "--idempotency-key", "k1"];
    let first = shop.on_server(&place, "ada", &args);
    let same = |again: &Value| {
        assert_eq!(again["data"]["id"], first["data"]["id"]);
        assert_eq!(again["data"]["hold"], first["data"]["hold"]);
        assert_eq!(again["data"]["unchanged"], true);
    };
    same(&shop.on_server(&place, "ada", &args));
    assert_eq!(shop.records().len(), 1);
    // the records alone are enough to know it
    std::fs::remove_file(place["db"].as_str().unwrap()).unwrap();
    same(&shop.on_server(&place, "ada", &args));
    assert_eq!(shop.records().len(), 1);
    assert!(
        !shop.repo().join(".canon/migrate").exists(),
        "no copy of the answer is kept"
    );
    let other = ["works", "open", "design#payment", "--idempotency-key", "k1"];
    let refused = shop.on_server(&place, "ada", &other);
    assert_eq!(refused["error"]["code"], "IDEMPOTENCY_KEY_CONFLICT");
}

/// Without a server a repeat gets the first answer word for word, as every other command gives it.
#[test]
fn a_repeat_without_a_server_gets_the_first_answer() {
    let shop = shop();
    let args = ["works", "open", "design#login", "--idempotency-key", "k1"];
    let first = shop.answer("ada", &args);
    assert_eq!(shop.answer("ada", &args), first);
    std::fs::remove_file(shop.repo().join(paths::WORKS_DB_FILE)).unwrap();
    assert_eq!(shop.answer("ada", &args), first);
    assert_eq!(shop.records().len(), 1);
    shop.refused("bo", &args, "IDEMPOTENCY_KEY_CONFLICT");
    let other = ["works", "open", "design#payment", "--idempotency-key", "k1"];
    shop.refused("ada", &other, "IDEMPOTENCY_KEY_CONFLICT");
}

#[test]
fn works_hold_01_of_two_claims_at_once_one_holds() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--no-claim"]);
    for round in 1..=5 {
        let agents = ["bo", "cy", "di", "ed"];
        let running: Vec<_> = agents
            .iter()
            .map(|who| {
                shop.command(who, &["works", "claim", &id, "--json"])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        let answers: Vec<Value> = running
            .into_iter()
            .map(|child| serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap())
            .collect();
        let won: Vec<usize> = (0..agents.len())
            .filter(|at| answers[*at]["ok"] == true)
            .collect();
        assert_eq!(won.len(), 1, "{answers:#?}");
        let holder = agents[won[0]];
        assert_eq!(
            answers[won[0]]["data"]["hold"],
            json!(round),
            "each hold has a higher number"
        );
        for (at, answer) in answers.iter().enumerate().filter(|(at, _)| *at != won[0]) {
            assert_eq!(
                answer["error"]["code"], "WORK_HOLD_CONFLICT",
                "{}: {answer}",
                agents[at]
            );
            assert!(
                answer["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(holder),
                "{answer}"
            );
        }
        shop.ok(holder, &["works", "release", &id]);
    }
}

#[test]
fn works_hold_04_the_end_of_a_session_frees_what_it_holds() {
    let shop = shop();
    let one = shop.opened("ada", &["design#login"]);
    let two = shop.opened("ada", &["design#payment"]);
    let other = shop.opened("bo", &["design#shop"]);
    let released = shop.ok("ada", &["works", "release"]);
    assert_eq!(released["released"].as_array().unwrap().len(), 2);
    for id in [&one, &two] {
        let work = shop.ok("cy", &["works", "get", id]);
        assert_eq!(work["holdEnded"], "hold 1 ended with its session");
        shop.ok("cy", &["works", "claim", id]);
    }
    assert_eq!(
        shop.ok("cy", &["works", "get", &other])["holder"]["actor"],
        "bo"
    );
    let again = shop.answer("ada", &["works", "release"]);
    assert_eq!(again["data"]["released"], json!([]));
}

#[test]
fn works_hold_05_a_silent_hold_is_free_for_another_and_its_holder_goes_on_when_back_first() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let draft = shop.list("draft", ["half done".to_string()]);
    let save = ["works", "save", &id, "--file", &draft];
    shop.refused("bo", &["works", "claim", &id], "WORK_HOLD_CONFLICT");

    shop.silence(25);
    assert_eq!(
        shop.ok("bo", &["works", "get", &id])["holder"]["silent"],
        true
    );
    // back first: it goes on with its number, and is not silent any more
    assert_eq!(shop.ok("ada", &save)["hold"], 1);
    shop.refused("bo", &["works", "claim", &id], "WORK_HOLD_CONFLICT");

    shop.silence(25);
    let claimed = shop.ok("bo", &["works", "claim", &id]);
    assert_eq!(
        (&claimed["hold"], &claimed["draft"]["text"]),
        (&json!(2), &json!("half done"))
    );
    let error = shop.refused("ada", &save, "WORK_HOLD_STALE");
    assert!(
        error["message"].as_str().unwrap().contains("bo holds it"),
        "{error}"
    );
}

#[test]
fn whoever_lost_a_silent_hold_is_told_once() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    shop.silence(25);
    shop.ok("bo", &["works", "claim", &id]);
    let told = |who: &str| shop.answer(who, &["works", "list"])["meta"]["warnings"].to_string();
    assert!(!told("bo").contains("holds the work"));
    let first = told("ada");
    assert!(
        first.contains(&format!("bo holds the work {id} now")) && first.contains("24 hours"),
        "{first}"
    );
    assert!(!told("ada").contains("holds the work"));
    // a hold that was let go of is nobody's loss
    shop.ok("bo", &["works", "release", &id]);
    shop.ok("cy", &["works", "claim", &id]);
    assert!(!told("bo").contains("holds the work"));
}

/// Every file below `.canon`, with what is in it.
fn everything(shop: &Shop) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    let mut open = vec![shop.repo().join(".canon")];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.insert(path.clone(), std::fs::read(path).unwrap());
            }
        }
    }
    found
}

/// A refused call and a read leave no trace, with a database there and without one.
#[test]
fn a_refused_call_and_a_read_change_no_file() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let draft = shop.list("draft", ["half done".to_string()]);
    let refused: &[(&str, &[&str], &str)] = &[
        ("ada", &["works", "get", "00000000"], "WORK_NOT_FOUND"),
        ("ada", &["works", "claim", "00000000"], "WORK_NOT_FOUND"),
        ("ada", &["works", "release", "00000000"], "WORK_NOT_FOUND"),
        ("bo", &["works", "claim", &id], "WORK_HOLD_CONFLICT"),
        ("bo", &["works", "release", &id], "WORK_HOLD_REQUIRED"),
        (
            "bo",
            &["works", "save", &id, "--file", &draft],
            "WORK_HOLD_REQUIRED",
        ),
        (
            "bo",
            &["works", "close", &id, "--delivered", "code=docs/design.md"],
            "WORK_HOLD_REQUIRED",
        ),
        (
            "ada",
            &["works", "close", &id, "--idempotency-key", "k"],
            "WORK_RESULT_REQUIRED",
        ),
        ("bo", &["works", "open", "design#nothing"], "ITEM_NOT_FOUND"),
        (
            "bo",
            &["works", "open", "design#login", "--idempotency-key", "k"],
            "WORK_ANSWER_REQUIRED",
        ),
        (
            "bo",
            &["works", "withdraw", &id, "--reason", "why"],
            "WORK_STATE_CONFLICT",
        ),
        (
            "bo",
            &["works", "settle", &id, "--note", "yes"],
            "WORK_EVENT_NOT_FOUND",
        ),
    ];
    let reads: &[&[&str]] = &[
        &["works", "get", &id],
        &["works", "list"],
        &["works", "search", "login"],
        &["items", "list"],
    ];
    for has_file in [false, true] {
        if has_file {
            shop.ok("nobody", &["works-index"]);
        } else {
            std::fs::remove_file(shop.repo().join(paths::WORKS_DB_FILE)).unwrap();
        }
        let before = everything(&shop);
        for (who, args, code) in refused {
            shop.refused(who, args, code);
            assert!(everything(&shop) == before, "{args:?} left something");
        }
        for args in reads {
            shop.ok("bo", args);
            assert!(everything(&shop) == before, "{args:?} left something");
        }
    }
}

/// Reading is a sign of life too: whoever reads and holds a work is not silent.
#[test]
fn a_holder_that_only_reads_is_not_silent() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    shop.silence(25);
    shop.ok("ada", &["works", "list"]);
    shop.refused("bo", &["works", "claim", &id], "WORK_HOLD_CONFLICT");
}

#[test]
fn a_hold_is_silent_after_the_time_the_settings_name() {
    let shop = shop();
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{SETTINGS}works: {{ silent_after_hours: 2 }}\n"),
    );
    let id = shop.opened("ada", &["design#login"]);
    shop.silence(3);
    assert_eq!(shop.ok("bo", &["works", "claim", &id])["hold"], 2);
}

#[test]
fn works_hold_08_without_a_server_a_hold_is_known_in_this_folder_alone() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--no-claim"]);
    let claimed = shop.ok("bo", &["works", "claim", &id]);
    assert_eq!(claimed["thisFolderAlone"], true);
    let again = String::from_utf8(shop.run("bo", &["works", "claim", &id]).stdout).unwrap();
    assert!(again.contains("known in this folder alone"), "{again}");
    shop.refused(
        "bo",
        &["works", "open", "design#payment", "--private"],
        "WORK_PRIVATE_DENIED",
    );
}

#[test]
fn works_hold_11_claims_and_drafts_make_no_record() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--no-claim"]);
    git(shop.repo(), &["add", "-A", ".canon"]);
    git(shop.repo(), &["commit", "-qm", "the opening"]);
    let before = git(shop.repo(), &["status", "--porcelain", "--", ".canon"]);
    shop.ok("bo", &["works", "claim", &id]);
    for n in 0..10 {
        let draft = shop.list("draft", [format!("draft {n}")]);
        shop.ok("bo", &["works", "save", &id, "--file", &draft]);
    }
    shop.ok("bo", &["works", "release", &id]);
    assert_eq!(
        git(shop.repo(), &["status", "--porcelain", "--", ".canon"]),
        before
    );
    assert_eq!(shop.records().len(), 1);
    assert_eq!(
        shop.ok("cy", &["works", "get", &id])["draft"]["text"],
        "draft 9"
    );
}

#[test]
fn an_opening_git_would_ignore_is_refused_with_the_rule_to_change() {
    let shop = shop();
    write(
        shop.repo(),
        ".gitignore",
        ".canon/ledger/*\n!.canon/ledger/kind=review/\n",
    );
    let error = shop.refused(
        "ada",
        &["works", "open", "design#login"],
        "WORK_RECORD_CONFLICT",
    );
    assert!(
        error["hint"]["text"]
            .as_str()
            .unwrap()
            .contains(paths::WORK_EVENTS_KEPT),
        "{error}"
    );
    // the opening that was refused is in nobody's way
    write(
        shop.repo(),
        ".gitignore",
        ".canon/ledger/*\n!.canon/ledger/kind=work_event/\n",
    );
    shop.opened("bo", &["design#login"]);
}

#[test]
fn only_what_a_session_holds_is_its_own() {
    let shop = shop();
    let mine = shop.opened("ada", &["design#login"]);
    let theirs = shop.opened("bo", &["design#payment"]);
    let list = shop.ok("ada", &["works", "list", "--mine"]);
    assert_eq!(list["works"].as_array().unwrap().len(), 1);
    assert_eq!(list["works"][0]["id"], json!(mine));
    let draft = shop.list("draft", ["mine".to_string()]);
    shop.refused(
        "ada",
        &["works", "save", &theirs, "--file", &draft],
        "WORK_HOLD_REQUIRED",
    );
    shop.refused("ada", &["works", "get", "nothing"], "WORK_NOT_FOUND");
}

#[test]
fn the_database_is_copied_whole_and_without_one_nothing_is_made() {
    let shop = shop();
    let copy = shop.repo().join(".home/copy.db");
    let out = copy.to_str().unwrap();
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let none = shop.ok("ada", &["works-backup", "--output", out]);
    assert_eq!(none["bytes"], 0);
    assert!(!copy.exists());
    let id = shop.opened("ada", &["design#login"]);
    assert_eq!(shop.ok("ada", &["works-index"])["folders"], 1);
    for _ in 0..2 {
        let bytes = shop.ok("ada", &["works-backup", "--output", out])["bytes"]
            .as_u64()
            .unwrap();
        assert_eq!(bytes, std::fs::metadata(&copy).unwrap().len());
    }
    let held: String = rusqlite::Connection::open(&copy)
        .unwrap()
        .query_row("SELECT work FROM hold WHERE actor = 'ada'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(held, id);
    let left: Vec<_> = std::fs::read_dir(copy.parent().unwrap())
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains("part"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_refusal_over_two_works_names_both() {
    let shop = shop();
    let one = shop.opened("ada", &["design#login"]);
    let two = shop.opened("cy", &["design#login", "--answer", &format!("split:{one}")]);
    let error = shop.refused(
        "bo",
        &["works", "open", "design#login"],
        "WORK_ANSWER_REQUIRED",
    );
    let details = error["details"].as_array().unwrap();
    assert_eq!(details.len(), 2);
    let all = error["details"].to_string();
    assert!(
        all.contains(&one) && all.contains(&two) && all.contains("cy holds it"),
        "{all}"
    );
    let answered = [format!("split:{one}"), format!("join:{two}")];
    shop.opened(
        "bo",
        &[
            "design#login",
            "--answer",
            &answered[0],
            "--answer",
            &answered[1],
        ],
    );
}

/// What a server tells canon of `shop` alone, with a folder for private works beside the repository.
#[test]
fn the_records_hold_only_the_id_and_the_state_of_a_private_work() {
    let shop = shop();
    let place = served(&shop, true);
    let opened = shop.on_server(
        &place,
        "lou",
        &[
            "works",
            "open",
            "design#login",
            "--private",
            "--title",
            "Hidden",
        ],
    );
    let id = opened["data"]["id"].as_str().unwrap();
    let brief = shop.list("brief", ["the hidden brief".to_string()]);
    let handed = shop.on_server(
        &place,
        "lou",
        &["works", "hand", id, "--receiver", "bo", "--file", &brief],
    );
    assert_eq!(handed["ok"], true, "{handed}");
    let records = shop.records();
    assert_eq!(records.len(), 2);
    for (path, record) in &records {
        assert_eq!(
            (&record["event"], &record["state"]),
            (&json!("private"), &json!("open"))
        );
        assert_eq!(record["actor"], json!({"agent_id": "private"}));
        let said = format!("{path}{record}").to_lowercase();
        // no id and no digest has `lou` in it by chance: neither is written with these letters
        for word in ["hidden", "design", "lou", "code", "bo\""] {
            assert!(!said.contains(word), "`{word}` in {said}");
        }
    }

    // whoever may write reads it, also when the database was lost
    std::fs::remove_file(place["db"].as_str().unwrap()).unwrap();
    let work = shop.on_server(&place, "cy", &["works", "get", id]);
    assert_eq!(
        (&work["data"]["title"], &work["data"]["brief"]["text"]),
        (&json!("Hidden"), &json!("the hidden brief"))
    );
    // whoever only reads sees the id and the state
    let reader = served(&shop, false);
    for args in [&["works", "get", id, "--events"][..], &["works", "list"]] {
        let seen = shop.on_server(&reader, "cy", args);
        assert_eq!(seen["ok"], true, "{seen}");
        let said = seen["data"].to_string().to_lowercase();
        assert!(
            said.contains(&id.to_lowercase()) && said.contains("open"),
            "{said}"
        );
        for word in ["hidden", "design", "lou", "session-of"] {
            assert!(!said.contains(word), "`{word}` in {said}");
        }
    }

    // an event that is not in its folder is not passed over
    let private = Path::new(place["private"].as_str().unwrap());
    for file in std::fs::read_dir(private).unwrap() {
        std::fs::remove_file(file.unwrap().path()).unwrap();
    }
    std::fs::remove_file(place["db"].as_str().unwrap()).unwrap();
    let other = shop.on_server(&place, "cy", &["works", "open", "design#login"]);
    assert_eq!(
        other["data"]["notCompared"][0]["repository"], "acme/shop",
        "{other}"
    );
}

#[test]
fn a_server_without_a_folder_for_private_works_refuses_one() {
    let shop = shop();
    let mut place = served(&shop, true);
    place.as_object_mut().unwrap().remove("private");
    let refused = shop.on_server(
        &place,
        "ada",
        &["works", "open", "design#login", "--private"],
    );
    assert_eq!(refused["error"]["code"], "WORK_PRIVATE_DENIED");
    assert!(shop.records().is_empty());
    let works = shop.on_server(&place, "ada", &["works", "list"]);
    assert_eq!(works["data"]["works"], json!([]));
}

#[test]
fn an_opening_that_was_not_kept_opens_with_the_same_key() {
    let shop = shop();
    let mut place = served(&shop, true);
    let open = ["works", "open", "design#login", "--idempotency-key", "k1"];
    let first = shop.on_server(&place, "ada", &open);
    // the server could not commit it
    std::fs::remove_dir_all(shop.repo().join(paths::LEDGER_DIR)).unwrap();
    let again = shop.on_server(&place, "ada", &open);
    assert_eq!(again["data"]["id"], first["data"]["id"], "{first} {again}");
    assert_eq!(shop.records().len(), 1, "{first} {again}");
    place["repeat"] = json!(true);
    let repeat = shop.on_server(&place, "ada", &open);
    assert_eq!(repeat["data"]["id"], first["data"]["id"]);
    assert_eq!(shop.records().len(), 1, "a repeat records nothing");
}

#[test]
fn a_session_the_server_saw_is_not_silent() {
    let shop = shop();
    let mut place = served(&shop, true);
    let opened = shop.on_server(&place, "ada", &["works", "open", "design#login"]);
    let id = opened["data"]["id"].as_str().unwrap();
    shop.on_server(&place, "bo", &["works-index"]);
    rusqlite::Connection::open(place["db"].as_str().unwrap())
        .unwrap()
        .execute("UPDATE hold SET seen = seen - 90000", [])
        .unwrap();
    let work = shop.on_server(&place, "bo", &["works", "get", id]);
    assert_eq!(work["data"]["holder"]["silent"], true, "{work}");
    place["seen"] =
        json!([{"actor": "ada", "session": "session-of-ada", "at": chrono::Utc::now()}]);
    let refused = shop.on_server(&place, "bo", &["works", "claim", id]);
    assert_eq!(refused["error"]["code"], "WORK_HOLD_CONFLICT", "{refused}");
}

#[test]
fn works_hold_02_and_03_the_receiver_goes_on_and_the_former_holder_cannot_save() {
    let shop = shop();
    let rows = shop.list("rows", (1..=4).map(|n| format!("row-{n}")));
    let id = shop.opened(
        "ada",
        &[&["design#login", "--rows", &rows], &PAGE[..]].concat(),
    );
    let draft = shop.list("draft", ["two are done".to_string()]);
    let states = shop.list(
        "states",
        [
            "row-1\tdone\tseen".to_string(),
            "row-2\tnot_applicable".to_string(),
        ],
    );
    let hand = [
        "works",
        "hand",
        &id,
        "--receiver",
        "bo",
        "--idempotency-key",
        "h1",
    ];
    shop.refused("ada", &hand, "WORK_BRIEF_REQUIRED");
    shop.ok(
        "ada",
        &["works", "save", &id, "--file", &draft, "--rows", &states],
    );
    let brief = shop.list("brief", ["go on with row-3".to_string()]);
    let hand = [&hand[..], &["--file", &brief]].concat();
    let handed = shop.answer("ada", &hand);
    assert_eq!(
        shop.answer("ada", &hand)["data"]["event"],
        handed["data"]["event"]
    );
    assert_eq!(
        shop.event(&id, "hand_over")["rows"],
        json!(["row-3", "row-4"])
    );
    let work = shop.ok("cy", &["works", "get", &id]);
    assert!(
        work["holder"].is_null() && work["holdEnded"].as_str().unwrap().contains("handed to bo")
    );

    let claimed = shop.ok("bo", &["works", "claim", &id]);
    assert_eq!(claimed["hold"], handed["data"]["hold"]);
    assert!(claimed["hold"].as_u64().unwrap() > 1);
    assert_eq!(claimed["brief"]["text"], "go on with row-3");
    assert_eq!(claimed["draft"]["text"], "two are done");
    assert_eq!(claimed["rows"], json!(["row-3", "row-4"]));

    let mine = shop.list("mine", ["the receiver's".to_string()]);
    shop.ok("bo", &["works", "save", &id, "--file", &mine]);
    shop.refused(
        "ada",
        &["works", "save", &id, "--file", &draft, "--number", "1"],
        "WORK_HOLD_STALE",
    );
    assert_eq!(
        shop.ok("cy", &["works", "get", &id])["draft"]["text"],
        "the receiver's"
    );
}

/// The rows of the last hand-over count, and not those of a draft before it, for whoever goes on, saves and closes.
#[test]
fn the_rows_of_a_hand_over_win_over_an_older_draft() {
    let shop = shop();
    let rows = shop.list("rows", numbered(1, 4));
    let args = ["design#login", "--rows", &rows];
    let id = shop.opened("ada", &[&args[..], &LISTED[..]].concat());
    shop.ok("ada", &["works", "claim", &id]);
    let draft = shop.list("draft", ["one is done".to_string()]);
    let saved = shop.list("saved", ["row-1\tdone\tseen".to_string()]);
    let save = ["works", "save", &id, "--file", &draft];
    shop.ok("ada", &[&save[..], &["--rows", &saved]].concat());
    // since then row 2 is done, and row 1 is open again
    let later = shop.list("later", ["row-2\tdone\tseen".to_string()]);
    let hand = ["works", "hand", &id, "--receiver", "bo", "--rows", &later];
    shop.ok("ada", &hand);
    let left = json!(["row-1", "row-3"]);
    assert_eq!(shop.ok("bo", &["works", "claim", &id])["rows"], left);
    shop.ok("bo", &save);
    let work = shop.ok("cy", &["works", "get", &id]);
    assert_eq!(
        work["rows"],
        json!({"all": 3, "done": 1, "notApplicable": 0, "open": 2})
    );
    shop.ok("bo", &["works", "hand", &id, "--receiver", "cy"]);
    assert_eq!(shop.ok("cy", &["works", "claim", &id])["rows"], left);
    // of the row the hand-over calls done nobody recorded what shows it
    let close = ["works", "close", "--delivered", "rows=docs/design.md"];
    let error = shop.refused("cy", &close, "WORK_ROWS_REQUIRED");
    assert_eq!(error["message"], "done without a proof: row-2");

    // a draft of a database put back from a copy has a higher number than the hand-over after it
    shop.database()
        .execute(
            "UPDATE draft SET number = 40, at = '2020-01-01T10:05:00Z' WHERE number = 1",
            [],
        )
        .unwrap();
    assert_eq!(shop.ok("cy", &["works", "claim", &id])["rows"], left);
}

#[test]
fn a_repository_that_gets_an_origin_keeps_its_holds_and_drafts() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--no-claim"]);
    shop.ok("bo", &["works", "claim", &id]);
    let draft = shop.list("draft", ["half done".to_string()]);
    shop.ok("bo", &["works", "save", &id, "--file", &draft]);
    git(
        shop.repo(),
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/acme/shop.git",
        ],
    );
    let work = shop.ok("cy", &["works", "get", &id]);
    assert_eq!(
        (&work["holder"]["actor"], &work["draft"]["text"]),
        (&json!("bo"), &json!("half done"))
    );
}

#[test]
fn works_open_12_a_separate_work_goes_on_and_is_read_later_by_another() {
    let shop = shop();
    let first = shop.opened("ada", &["design#login"]);
    let answer = format!("separately:{first}");
    let second = shop.opened(
        "bo",
        &[
            "design#login",
            "--answer",
            &answer,
            "--reason",
            "another screen",
        ],
    );
    let unread = ["works", "list", "--unread-separate"];
    assert_eq!(shop.ok("cy", &unread)["works"][0]["id"], json!(second));
    let look = [
        "works",
        "look",
        &second,
        "--verdict",
        "separate",
        "--note",
        "I read both",
    ];
    shop.refused("bo", &look, "WORK_SELF_LOOK_DENIED");
    shop.ok("cy", &look);
    assert_eq!(shop.ok("cy", &unread)["works"], json!([]));
    let work = shop.ok("bo", &["works", "get", &second]);
    assert_eq!(
        (&work["state"], &work["answers"][0]["looked"]),
        (&json!("open"), &json!("separate by cy: I read both"))
    );
    shop.refused("cy", &look, "WORK_EVENT_NOT_FOUND");
}

fn settling<'a>(id: &'a str, more: &[&'a str]) -> Vec<&'a str> {
    [&["works", "settle", id, "--note", "the first"], more].concat()
}

#[test]
fn works_hold_10_a_question_a_wait_and_a_block_end_with_what_ended_them() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let other = shop.opened("bo", &["design#payment"]);
    let ask = [
        "works",
        "ask",
        &id,
        "--whom",
        "the owner",
        "--note",
        "which one?",
    ];
    let asked = shop.ok("ada", &ask)["event"].as_str().unwrap().to_string();
    let work = shop.ok("cy", &["works", "get", &id]);
    assert_eq!(work["waits"][0]["on"], "the owner");
    assert!(work["waits"][0]["settled"].is_null());

    shop.ok("ada", &["works", "wait", &id, "--on", "the release"]);
    shop.ok("ada", &["works", "block", &id, "--on", &other]);
    let error = shop.refused("cy", &settling(&id, &[]), "WORK_EVENT_NOT_FOUND");
    assert_eq!(error["expected"].as_array().unwrap().len(), 3, "{error}");
    shop.ok("cy", &settling(&id, &["--event", &asked]));
    shop.refused(
        "cy",
        &settling(&id, &["--event", &asked]),
        "WORK_EVENT_NOT_FOUND",
    );
    for left in shop.ok("cy", &["works", "get", &id])["waits"]
        .as_array()
        .unwrap()
    {
        if left["settled"].is_null() {
            shop.ok(
                "cy",
                &settling(&id, &["--event", left["event"].as_str().unwrap()]),
            );
        }
    }
    let work = shop.ok("cy", &["works", "get", &id]);
    let waits = work["waits"].as_array().unwrap();
    assert_eq!(waits.len(), 3);
    for wait in waits {
        assert_eq!(
            (&wait["settled"]["note"], &wait["settled"]["by"]),
            (&json!("the first"), &json!("cy"))
        );
    }
    assert!(
        waits.iter().any(|wait| wait["on"] == json!(other)),
        "{work}"
    );
    shop.refused("cy", &settling(&id, &[]), "WORK_EVENT_NOT_FOUND");
}

#[test]
fn works_hold_09_a_lost_database_is_read_again_from_the_records() {
    let shop = shop();
    let first = shop.opened("ada", &["design#login"]);
    let answer = format!("split:{first}");
    let id = shop.opened("ada", &["design#login", "--answer", &answer]);
    shop.ok(
        "ada",
        &[
            "works",
            "ask",
            &id,
            "--whom",
            "the owner",
            "--note",
            "which?",
        ],
    );
    let brief = shop.list("brief", ["go on".to_string()]);
    shop.ok(
        "ada",
        &["works", "hand", &id, "--receiver", "bo", "--file", &brief],
    );
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &first,
            "--delivered",
            &format!("code={commit}"),
            "--what-changed",
            "Delivered initial login work before database rebuild",
        ],
    );
    let all = |id: &str| shop.ok("cy", &["works", "get", id, "--events"]);
    let before = (all(&first), all(&id));
    std::fs::remove_file(shop.repo().join(paths::WORKS_DB_FILE)).unwrap();
    assert_eq!((all(&first), all(&id)), before);
    let hold = shop.ok("bo", &["works", "claim", &id])["hold"]
        .as_u64()
        .unwrap();
    let highest = shop
        .records()
        .iter()
        .filter_map(|(_, record)| record["hold"].as_u64())
        .max();
    assert!(Some(hold) > highest);
}

#[test]
fn works_hold_12_and_13_a_live_hold_is_taken_over_with_a_reason_alone() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let records = shop.records();
    let without = shop.run("bo", &["works", "take-over", &id, "--json"]);
    assert_eq!(without.status.code(), Some(2), "{}", said(&without));
    assert_eq!(shop.records(), records);
    let holder = shop.ok("bo", &["works", "get", &id])["holder"].clone();
    assert_eq!(
        (&holder["actor"], &holder["number"]),
        (&json!("ada"), &json!(1))
    );

    let take = ["works", "take-over", &id, "--reason", "ada is away"];
    let taken = shop.ok("bo", &take);
    assert_eq!(
        (&taken["hold"], &taken["takenFrom"]["actor"]),
        (&json!(2), &json!("ada"))
    );
    assert_eq!(shop.event(&id, "hand_over")["reason"], "ada is away");
    // again: it holds the work already
    assert_eq!(shop.ok("bo", &take)["unchanged"], true);
    assert_eq!(shop.records().len(), 2);

    let told = |answer: &Value| answer["meta"]["warnings"].to_string();
    let first = told(&shop.answer("ada", &["works", "list"]));
    assert!(
        first.contains("bo took over") && first.contains("ada is away"),
        "{first}"
    );
    assert!(!told(&shop.answer("ada", &["works", "list"])).contains("took over"));
    let draft = shop.list("draft", ["late".to_string()]);
    shop.refused(
        "ada",
        &["works", "save", &id, "--file", &draft],
        "WORK_HOLD_STALE",
    );

    shop.ok("bo", &["works", "release", &id]);
    shop.refused(
        "cy",
        &["works", "take-over", &id, "--reason", "free"],
        "WORK_STATE_CONFLICT",
    );
}

#[test]
fn a_work_somebody_is_at_is_not_withdrawn_by_another_and_one_withdrawn_stays_so() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let withdraw = ["works", "withdraw", &id, "--reason", "the screen is gone"];
    shop.refused("bo", &withdraw, "WORK_STATE_CONFLICT");
    assert_eq!(shop.ok("ada", &withdraw)["state"], "withdrawn");
    shop.refused("ada", &withdraw, "WORK_STATE_CONFLICT");
    shop.refused("ada", &["works", "claim", &id], "WORK_STATE_CONFLICT");
}

#[test]
fn works_close_01_a_deliverable_without_a_result_refuses_the_closing() {
    let shop = shop();
    let page = shop.opened("ada", &[&["design#login"], &PAGE[..]].concat());
    let error = shop.refused("ada", &["works", "close"], "WORK_RESULT_REQUIRED");
    assert_eq!(error["expected"], json!(["text", "review"]));
    let text = ["works", "close", "--delivered", "text=docs/design.md"];
    let error = shop.refused("ada", &text, "WORK_RESULT_REQUIRED");
    assert_eq!(error["expected"], json!(["review"]));
    let nothing = [&text[..], &["--passed", "review=nothing"]].concat();
    shop.refused("ada", &nothing, "WORK_RESULT_INVALID");
    for wrong in [
        "code=docs/design.md",
        "text=docs/none.md",
        "text=../design.md",
        "text=0123456789",
    ] {
        shop.refused(
            "ada",
            &["works", "close", "--delivered", wrong],
            "WORK_RESULT_INVALID",
        );
    }
    let review = shop.opened("bo", &["design#payment"]);
    let ended = shop.opened("cy", &["design#shop"]);
    shop.ok("cy", &["works", "withdraw", &ended, "--reason", "not now"]);
    let ended = format!("review={ended}");
    let to_ended = [&text[..], &["--passed", &ended]].concat();
    let error = shop.refused("ada", &to_ended, "WORK_RESULT_INVALID");
    assert!(
        error["message"].as_str().unwrap().contains("withdrawn"),
        "{error}"
    );
    let passed = format!("review={review}");
    let closed = shop.ok(
        "ada",
        &[
            &text[..],
            &[
                "--passed",
                &passed,
                "--what-changed",
                "Updated login design documentation",
            ],
        ]
        .concat(),
    );
    assert_eq!(
        closed["results"],
        json!([
            "text: file docs/design.md",
            format!("review: passed to {review}")
        ])
    );
    assert_eq!(closed["about"], json!(["design#login"]));
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &page,
            "--delivered",
            "text=docs/design.md",
        ],
        "WORK_STATE_CONFLICT",
    );
}

#[test]
fn a_closing_needs_the_hold_and_with_two_works_the_id() {
    let shop = shop();
    let commit = format!(
        "code={}",
        git(shop.repo(), &["rev-parse", "--short", "HEAD"])
    );
    let close = [
        "works",
        "close",
        "--delivered",
        &commit,
        "--what-changed",
        "Completed login implementation",
    ];
    shop.refused("ada", &close, "WORK_HOLD_REQUIRED");
    let one = shop.opened("ada", &["design#login"]);
    let two = shop.opened("ada", &["design#payment"]);
    let error = shop.refused("ada", &close, "WORK_HOLD_REQUIRED");
    assert_eq!(error["expected"].as_array().unwrap().len(), 2, "{error}");
    shop.refused("bo", &[&close[..], &[&one]].concat(), "WORK_HOLD_REQUIRED");
    let keyed = [&close[..], &[&one, "--idempotency-key", "c1"]].concat();
    let first = shop.ok("ada", &keyed);
    // one is left, and it needs no id
    let last = [&close[..], &["--idempotency-key", "c2"]].concat();
    assert_eq!(shop.ok("ada", &last)["id"], json!(two));
    let records = shop.records().len();
    assert_eq!(shop.ok("ada", &keyed)["event"], first["event"]);
    assert_eq!(shop.ok("ada", &last)["id"], json!(two));
    assert_eq!(shop.records().len(), records);
}

#[test]
fn works_close_02_the_result_is_shown_to_the_next_who_opens() {
    let shop = shop();
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let id = shop.opened("ada", &["design#login"]);
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            "--delivered",
            &format!("code={commit}"),
            "--what-changed",
            "Completed login implementation",
        ],
    );
    let error = shop.refused(
        "bo",
        &["works", "open", "design#login"],
        "WORK_REOPEN_REASON_REQUIRED",
    );
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains(&commit) && message.contains(&format!("canon works get {id}")),
        "{message}"
    );
}

const LISTED: [&str; 7] = [
    "--work-kind",
    "survey",
    "--deliver=rows=ada",
    "--deliver=table=none",
    "--looked=rows=docs",
    "--words=rows=branches",
    "--no-claim",
];

/// Opens a survey of `rows`, closes it with `open` rows left open, and gives its id.
fn surveyed(shop: &Shop, rows: &[String], open: usize) -> String {
    let list = shop.list("rows", rows.iter().cloned());
    let id = shop.opened(
        "ada",
        &[&["design#login", "--rows", &list], &LISTED[..]].concat(),
    );
    shop.ok("ada", &["works", "claim", &id]);
    let states = shop.list(
        "states",
        rows.iter().enumerate().map(|(at, row)| {
            let name = row.split('\t').next().unwrap();
            if at < open {
                format!("{name}\topen")
            } else {
                format!("{name}\tdone\tseen in {at}")
            }
        }),
    );
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &id,
            "--delivered",
            "rows=docs/design.md",
            "--rows",
            &states,
            "--what-changed",
            "Surveyed rows and recorded states",
        ],
    );
    id
}

#[test]
fn works_close_03_the_next_work_gets_the_open_and_the_changed_rows() {
    let shop = shop();
    let rows: Vec<String> = (0..151).map(|n| format!("branch-{n}\tv1")).collect();
    let id = surveyed(&shop, &rows, 3);
    let mut now = rows;
    for at in [70, 150] {
        now[at] = format!("branch-{at}\tv2");
    }
    let list = shop.list("now", now);
    let because = format!("after:{id}");
    let args = [
        &[
            "works",
            "open",
            "design#login",
            "--rows",
            &list,
            "--because",
            &because,
        ],
        &LISTED[..],
    ]
    .concat();
    let next = shop.ok("ada", &args);
    assert_eq!(
        next["rows"],
        json!({"of": id, "open": 3, "changed": 2, "cannotBeTold": 0})
    );
    let kept: Vec<String> = shop.event(next["id"].as_str().unwrap(), "open")["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        kept,
        [
            "branch-0",
            "branch-1",
            "branch-2",
            "branch-70",
            "branch-150"
        ]
    );
}

/// The rows done are those of every finished work on the list, and of a row in two the later one counts.
#[test]
fn the_rows_two_works_did_are_done_for_the_third() {
    let shop = shop();
    let rows: Vec<String> = (0..151).map(|n| format!("branch-{n}\tv1")).collect();
    let first = surveyed(&shop, &rows, 3);
    let open = |rows: &[String], because: &str| {
        let list = shop.list("now", rows.iter().cloned());
        let because = format!("after:{because}");
        let args = ["works", "open", "design#login", "--rows", &list];
        shop.run(
            "ada",
            &[&args[..], &["--because", &because, "--json"], &LISTED[..]].concat(),
        )
    };
    let answer = |out: Output| serde_json::from_slice::<Value>(&out.stdout).unwrap();
    let second = answer(open(&rows, &first));
    let second = second["data"]["id"].as_str().unwrap().to_string();
    shop.ok("ada", &["works", "claim", &second]);
    let states = shop.list("rest", (0..3).map(|n| format!("branch-{n}\tdone\tseen")));
    let close = [
        "works",
        "close",
        &second,
        "--rows",
        &states,
        "--what-changed",
        "Processed all remaining branch rows",
    ];
    shop.ok(
        "ada",
        &[&close[..], &["--delivered", "rows=docs/design.md"]].concat(),
    );

    for because in [&first, &second] {
        let nothing = answer(open(&rows, because));
        assert_eq!(nothing["error"]["code"], "WORK_ANSWER_INVALID", "{nothing}");
        assert_eq!(nothing["error"]["field"], "/rows");
    }
    let mut now = rows;
    now[1] = "branch-1\tv2".to_string();
    let third = answer(open(&now, &first))["data"].clone();
    assert_eq!(
        third["rows"],
        json!({"of": first, "also": [second], "open": 0, "changed": 1, "cannotBeTold": 0})
    );
    let id = third["id"].as_str().unwrap();
    assert_eq!(
        shop.event(id, "open")["list"],
        json!([{"id": "branch-1", "version": "v2"}])
    );
}

/// What an open work has on its list it does itself, and the finished ones beside it count too.
#[test]
fn the_rest_of_an_open_work_leaves_out_its_rows() {
    let shop = shop();
    let list = shop.list("some", numbered(0, 4));
    let args = ["design#login", "--rows", &list];
    let running = shop.opened("ada", &[&args[..], &LISTED[..]].concat());
    let list = shop.list("all", numbered(0, 6));
    let rest = format!("rest:{running}");
    let args = [
        "works",
        "open",
        "design#login",
        "--rows",
        &list,
        "--answer",
        &rest,
    ];
    let report = shop.ok("bo", &[&args[..], &LISTED[..]].concat());
    assert_eq!(
        report["rows"],
        json!({"of": running, "open": 2, "changed": 0, "cannotBeTold": 0})
    );
}

#[test]
fn works_close_07_without_versions_only_the_open_rows_come_back() {
    let shop = shop();
    let rows: Vec<String> = numbered(0, 9).collect();
    let id = surveyed(&shop, &rows, 2);
    let list = shop.list("now", rows);
    let because = format!("omitted:{id}");
    let args = [
        &[
            "works",
            "open",
            "design#login",
            "--rows",
            &list,
            "--because",
            &because,
        ],
        &LISTED[..],
    ]
    .concat();
    let next = shop.ok("ada", &args);
    assert_eq!(
        next["rows"],
        json!({"of": id, "open": 2, "changed": 0, "cannotBeTold": 7})
    );
    assert_eq!(
        shop.event(next["id"].as_str().unwrap(), "open")["list"],
        json!([{"id": "row-0"}, {"id": "row-1"}])
    );
}

#[test]
fn works_close_04_and_09_every_row_has_a_state_and_the_list_says_when_it_was_true() {
    let shop = shop();
    let list = shop.list("rows", numbered(1, 4));
    let id = shop.opened(
        "ada",
        &[&["design#login", "--rows", &list], &LISTED[..]].concat(),
    );
    shop.ok("ada", &["works", "claim", &id]);
    let states = |rows: &[&str]| shop.list("states", rows.iter().map(ToString::to_string));
    let file = states(&["row-1\tdone", "row-3\tnot_applicable\tno branch"]);
    let close = [
        "works",
        "close",
        "--delivered",
        "rows=docs/design.md",
        "--rows",
        &file,
        "--what-changed",
        "Recorded final row states for login list",
    ];
    let error = shop.refused("ada", &close, "WORK_ROWS_REQUIRED");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("row-1") && message.contains("row-2") && !message.contains("row-3"),
        "{message}"
    );
    states(&["row-1\tdone\tseen", "row-2\topen", "row-3\tnot_applicable"]);
    let error = shop.refused("ada", &close, "WORK_ROWS_REQUIRED");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("not applicable without a ground: row-3") && !message.contains("row-1"),
        "{message}"
    );
    states(&[
        "row-1\tdone\tseen",
        "row-2\topen",
        "row-3\tnot_applicable\tno branch",
    ]);
    shop.ok("ada", &close);
    let work = shop.ok("bo", &["works", "get", &id, "--events"]);
    assert_eq!(
        work["rows"],
        json!({"all": 3, "done": 1, "notApplicable": 1, "open": 1})
    );
    assert_eq!(
        work["asOf"]["commit"],
        json!(git(shop.repo(), &["rev-parse", "HEAD"]))
    );
    assert!(work["asOf"]["at"].is_string());
    let closing = shop.event(&id, "close");
    assert_eq!(
        closing["rows"][0],
        json!({"id": "row-1", "state": "done", "proof": "seen"})
    );
}

#[test]
fn works_close_05_and_08_a_merged_branch_offers_its_commit_and_another_says_it_has_none() {
    let shop = shop();
    let repo = shop.repo();
    let id = shop.opened(
        "ada",
        &[
            "design#login",
            "--branch",
            "login-code",
            "--branch",
            "never-merged",
        ],
    );
    git(repo, &["checkout", "-q", "-b", "login-code"]);
    write(repo, "src/lock.rs", "fn lock() {}\n");
    git(repo, &["add", "src/lock.rs"]);
    git(repo, &["commit", "-qm", "lock"]);
    git(repo, &["checkout", "-q", "main"]);
    git(repo, &["merge", "-q", "--no-ff", "--no-edit", "login-code"]);
    let merge = git(repo, &["rev-parse", "HEAD"]);
    let work = shop.ok("ada", &["works", "get", &id]);
    assert_eq!(
        work["branches"],
        json!([{"name": "login-code", "mergedAs": merge}, {"name": "never-merged"}])
    );
    let text = String::from_utf8(shop.run("ada", &["works", "get", &id]).stdout).unwrap();
    assert!(text.contains("never-merged: no commit was found"), "{text}");
    let error = shop.refused("ada", &["works", "close"], "WORK_RESULT_REQUIRED");
    assert!(
        error["hint"]["text"].as_str().unwrap().contains(&merge),
        "{error}"
    );
}

/// Commits `text` as `path` on the branch that is checked out.
fn commit(repo: &Path, path: &str, text: &str) {
    write(repo, path, text);
    git(repo, &["add", path]);
    git(repo, &["commit", "-qm", path]);
}

#[test]
fn a_squashed_branch_offers_the_commit_that_has_its_whole_change() {
    let shop = shop();
    let repo = shop.repo();
    let work = ["design#login", "--branch", "login-code", "--branch", "bare"];
    let id = shop.opened("ada", &work);
    let branches = || shop.ok("ada", &["works", "get", &id])["branches"].clone();
    git(repo, &["checkout", "-q", "-b", "login-code"]);
    let old = "fn session() {}\n";
    commit(repo, "src/lock.rs", "fn lock() {}\n");
    commit(repo, "src/session.rs", &format!("{old}fn end() {{}}\n"));
    git(repo, &["mv", "docs/design.md", "docs/shop.md"]);
    git(repo, &["commit", "-qm", "moved"]);
    git(repo, &["checkout", "-q", "main"]);
    // a commit of the default branch that has a part of it, and one that has the same files and another change
    commit(repo, "src/other.rs", "fn other() {}\n");
    git(repo, &["branch", "bare"]);
    git(repo, &["merge", "-q", "--squash", "login-code"]);
    write(repo, "src/lock.rs", "fn lock() { todo() }\n");
    git(repo, &["add", "src/lock.rs"]);
    git(repo, &["commit", "-qm", "another change of the same files"]);
    let none = json!([{"name": "login-code"}, {"name": "bare"}]);
    assert_eq!(branches(), none, "no commit has the whole change");

    git(repo, &["reset", "-q", "--hard", "HEAD^"]);
    git(repo, &["merge", "-q", "--squash", "login-code"]);
    git(repo, &["commit", "-qm", "Login (#7)"]);
    let squash = git(repo, &["rev-parse", "HEAD"]);
    let found = json!([{"name": "login-code", "mergedAs": squash}, {"name": "bare"}]);
    assert_eq!(branches(), found);
    // main goes on, in one of the files too
    commit(repo, "src/lock.rs", "fn lock() { wait() }\n");
    commit(repo, "src/more.rs", "fn more() {}\n");
    assert_eq!(branches(), found);
    let error = shop.refused("ada", &["works", "close"], "WORK_RESULT_REQUIRED");
    assert!(error["hint"]["text"].as_str().unwrap().contains(&squash));
}

#[test]
fn works_close_06_two_clones_that_close_one_work_keep_both_results() {
    let shop = shop();
    let repo = shop.repo();
    let id = shop.opened("ada", &["design#login", "--no-claim"]);
    let commit = |repo: &Path, message: &str| {
        git(repo, &["add", "-A", ".canon"]);
        git(repo, &["commit", "-qm", message]);
    };
    commit(repo, "the opening");
    let other = tempfile::tempdir().unwrap();
    git(other.path(), &["clone", "-q", repo.to_str().unwrap(), "."]);
    let other = Shop(other);
    for (clone, who, result) in [
        (&shop, "bo", "docs/design.md"),
        (&other, "cy", "src/session.rs"),
    ] {
        clone.ok(who, &["works", "claim", &id]);
        clone.ok(
            who,
            &[
                "works",
                "close",
                "--delivered",
                &format!("code={result}"),
                "--what-changed",
                "Delivered concurrent branch update",
            ],
        );
        commit(clone.repo(), who);
    }
    git(
        repo,
        &[
            "pull",
            "-q",
            "--no-rebase",
            "--no-edit",
            other.repo().to_str().unwrap(),
            "main",
        ],
    );
    let work = shop.ok("ada", &["works", "get", &id]);
    assert_eq!(work["state"], "closed");
    assert_eq!(work["results"].as_array().unwrap().len(), 2, "{work}");
    assert_eq!(work["saidTwice"].as_array().unwrap().len(), 1, "{work}");
}

#[test]
fn works_search_01_and_02_every_repository_answers_each_word_with_a_line() {
    let mut server = Server::of((0..20).map(|n| format!("acme/shop-{n}")));
    for name in ["acme/shop-3", "acme/shop-7", "acme/shop-12"] {
        let opened = server.shop(name).on_server(
            &server.place(name, "ada"),
            "ada",
            &["works", "open", "design#login"],
        );
        assert_eq!(opened["ok"], true, "{opened}");
    }
    let found = server.run(
        "acme/shop-0",
        "bo",
        &["works", "search", "login", "payment"],
    );
    let words = found["data"]["words"].as_array().unwrap();
    assert_eq!(words.len(), 2);
    for (word, with) in words.iter().zip([3, 0]) {
        let lines = word["repositories"].as_array().unwrap();
        assert_eq!(lines.len(), 20);
        assert_eq!(lines.iter().filter(|line| line["works"] == 1).count(), with);
        assert_eq!(
            lines.iter().filter(|line| line["works"] == 0).count(),
            20 - with
        );
    }
    assert_eq!(found["data"]["works"].as_array().unwrap().len(), 3);

    server.broken = Some("acme/shop-19");
    let broken = server.run("acme/shop-0", "bo", &["works", "search", "login"]);
    let lines = broken["data"]["words"][0]["repositories"]
        .as_array()
        .unwrap();
    assert_eq!(lines.len(), 20);
    assert_eq!(
        lines[19],
        json!({"repository": "acme/shop-19", "notRead": "its host did not answer"})
    );
    assert_eq!(
        lines[..19],
        words[0]["repositories"].as_array().unwrap()[..19]
    );
}

#[test]
fn works_search_03_the_result_named_as_current_is_shown_first() {
    let shop = shop();
    let commit = git(shop.repo(), &["rev-parse", "HEAD"]);
    let result = format!("code={commit}");
    let older = shop.opened("ada", &["design#login"]);
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            "--delivered",
            &result,
            "--what-changed",
            "Initial login implementation",
            "--current",
        ],
    );
    let because = format!("wrong:{older}");
    let newer = shop.opened("ada", &["design#login", "--because", &because]);
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            "--delivered",
            &result,
            "--what-changed",
            "Follow-up login fix",
        ],
    );
    let found = shop.ok("bo", &["works", "search", "--item", "design#login"]);
    let ids: Vec<&Value> = found["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|work| &work["id"])
        .collect();
    assert_eq!(ids, [&json!(older), &json!(newer)]);
    assert_eq!(found["works"][0]["current"], true);
    let text = shop
        .run("bo", &["works", "search", "--item", "design#login"])
        .stdout;
    let text = String::from_utf8(text).unwrap();
    assert!(
        text.lines().next().unwrap().contains("canon works get"),
        "{text}"
    );
}

#[test]
fn works_search_04_a_repository_the_caller_may_not_read_is_counted_and_not_shown() {
    let mut server = Server::of(["acme/one", "acme/two", "acme/secret"].map(str::to_string));
    let secret = server.run(
        "acme/secret",
        "ada",
        &["works", "open", "design#login", "--title", "Hidden login"],
    );
    let id = secret["data"]["id"].as_str().unwrap().to_string();
    server.run("acme/one", "ada", &["works", "list"]);
    server.closed = Some("acme/secret");
    let found = server.run("acme/one", "bo", &["works", "search", "login"]);
    assert_eq!(
        found["data"]["words"][0]["repositories"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(found["data"]["closedRepositories"], 1);
    let get = server.run("acme/one", "bo", &["works", "get", &id]);
    assert_eq!(get["error"]["code"], "WORK_NOT_FOUND");
    for said in [found["data"].to_string(), get["error"]["hint"].to_string()] {
        assert!(
            !said.contains("secret") && !said.contains("Hidden") && !said.contains(&id),
            "{said}"
        );
    }
}

#[test]
fn works_search_05_a_word_of_two_characters_is_found() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--title", "잠금 화면"]);
    for word in ["잠금", "화면", "금"] {
        let found = shop.ok("bo", &["works", "search", word]);
        assert_eq!(found["works"][0]["id"], json!(id), "{word}");
    }
    assert_eq!(
        shop.ok("bo", &["works", "search", "결제"])["works"],
        json!([])
    );
}

#[test]
fn works_open_17_and_22_a_work_over_two_repositories_is_compared_in_both() {
    let mut server = Server::of(["acme/one", "acme/two", "acme/three"].map(str::to_string));
    server.run("acme/one", "ada", &["works", "list"]);
    let args = [
        &[
            "works",
            "open",
            "design#login",
            "acme/two:design#payment",
            "--title",
            "Both",
        ],
        &PAGE[..],
    ]
    .concat();
    let opened = server.run("acme/one", "ada", &args);
    let id = opened["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{opened}"));
    for (here, item) in [("acme/one", "design#login"), ("acme/two", "design#payment")] {
        let refused = server.run(here, "bo", &["works", "open", item]);
        assert_eq!(
            refused["error"]["code"], "WORK_ANSWER_REQUIRED",
            "{refused}"
        );
        assert!(refused["error"]["message"].as_str().unwrap().contains(id));
        let found = server.run(here, "bo", &["works", "search", "--item", item]);
        assert_eq!(found["data"]["works"][0]["id"], json!(id));
    }
    server.broken = Some("acme/three");
    let opened = server.run("acme/two", "bo", &["works", "open", "design#login"]);
    let out = json!([{"repository": "acme/three", "reason": "its host did not answer"}]);
    assert_eq!(opened["data"]["notCompared"], out, "{opened}");
    let id = opened["data"]["id"].as_str().unwrap();
    assert_eq!(
        server.shop("acme/two").event(id, "open")["not_compared"],
        out
    );
}

/// Works in other repositories with the same words are shown, three at most, and ask for nothing.
#[test]
fn the_same_words_in_another_repository_are_only_shown() {
    let mut server = Server::of(["acme/one", "acme/two", "acme/secret"].map(str::to_string));
    let mut opened = Vec::new();
    for (name, item, title) in [
        ("acme/two", "design#login", "Lock the door at night"),
        ("acme/two", "design#payment", "A door that has a lock"),
        ("acme/two", "design#shop", "The lock of a door"),
        ("acme/two", "standing#tests", "Tests of the door lock"),
        ("acme/two", "standing#issues", "A door"),
        ("acme/secret", "design#login", "Hidden door lock"),
        ("acme/one", "design#payment", "Door lock at home"),
    ] {
        let work = server.run(name, "ada", &["works", "open", item, "--title", title]);
        opened.push(work["data"]["id"].as_str().unwrap().to_string());
    }
    server.closed = Some("acme/secret");
    let args = ["works", "open", "design#login", "--title", "Door: lock"];
    let answer = server.run("acme/one", "bo", &args);
    let same = &answer["data"]["sameWords"];
    let ids: Vec<&str> = same["works"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"))
        .iter()
        .map(|work| work["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [&opened[3], &opened[2], &opened[1]]);
    assert_eq!(
        (&same["words"], &same["more"]),
        (&json!(["Door", "lock"]), &json!(1))
    );
    assert!(!answer.to_string().contains("Hidden"));

    // the words of the search take the place of those of the title
    let args = [&["works", "open", "standing#records"], &PAGE[..6]].concat();
    let args = [&*args, &["--words=review=night door"]].concat();
    let answer = server.run("acme/one", "bo", &args);
    let same = &answer["data"]["sameWords"];
    assert_eq!(same["works"].as_array().unwrap().len(), 1, "{answer}");
    assert_eq!(same["works"][0]["id"], json!(opened[0]));
}

fn states(items: &Value) -> Vec<(&str, &str)> {
    items["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["state"] != "open")
        .map(|item| {
            (
                item["id"].as_str().unwrap(),
                item["state"].as_str().unwrap(),
            )
        })
        .collect()
}

#[test]
fn the_state_of_an_item_is_what_the_works_about_it_say() {
    let shop = shop();
    let list = |args: &[&str]| shop.ok("bo", &[&["items", "list"], args].concat());
    let nothing = list(&[]);
    assert_eq!(states(&nothing), []);
    assert!(nothing["note"].as_str().unwrap().contains("reads as open"));
    assert!(
        !shop.repo().join(paths::WORKS_DB_FILE).exists(),
        "a repository without works gets no database"
    );

    let finished = |id: &str, kind: &str, item: &str, result: Value| {
        let open = json!({"event": "open", "work_kind": kind, "title": "t", "targets": [item]});
        shop.record(id, 1, &open);
        shop.record(id, 2, &json!({"event": "close", "results": [result]}));
    };
    finished(
        "w1",
        "fix",
        "design#login",
        json!({"row": "code", "commit": "3f2a91bc"}),
    );
    finished(
        "w2",
        "research",
        "design#payment",
        json!({"row": "table", "file": "t.md"}),
    );
    finished(
        "w3",
        "build",
        "design#lockout",
        json!({"row": "code", "passed_to": "w9"}),
    );
    let gone = shop.opened("ada", &["design#shop"]);
    assert_eq!(
        states(&list(&[])),
        [("design#shop", "in_work"), ("design#login", "built")]
    );
    shop.ok("ada", &["works", "withdraw", &gone, "--reason", "not now"]);
    assert_eq!(states(&list(&[])), [("design#login", "built")]);
    // a finished item that is worked on again
    shop.opened("ada", &["design#login", "--because", "after:w1"]);
    assert_eq!(states(&list(&[])), [("design#login", "in_work")]);
    let wanted = list(&["--item-state", "in_work"]);
    assert_eq!(wanted["items"].as_array().unwrap().len(), 1);
    let open = list(&["--item-state", "open", "--source", "design"]);
    assert_eq!(open["items"].as_array().unwrap().len(), 3);
    let text = String::from_utf8(shop.run("bo", &["items", "list"]).stdout).unwrap();
    assert!(text.contains("design#login  Login  in_work"), "{text}");
    assert_eq!(text.matches("reads as open").count(), 1, "{text}");
}

#[test]
fn a_work_in_another_repository_and_a_private_one_count_for_the_state_of_an_item() {
    let mut server = Server::of(["acme/one", "acme/two"].map(str::to_string));
    server.run("acme/one", "ada", &["works", "list"]);
    let open = [
        "works",
        "open",
        "acme/one:design#login",
        "--title",
        "Hidden",
    ];
    let opened = server.run("acme/two", "ada", &open);
    assert_eq!(opened["ok"], true, "{opened}");
    let list = server.run("acme/one", "bo", &["items", "list"]);
    assert_eq!(states(&list["data"]), [("design#login", "in_work")]);
    assert!(list["data"].get("notCompared").is_none(), "{list}");
    server.broken = Some("acme/two");
    let list = server.run("acme/one", "bo", &["items", "list"]);
    let out = json!([{"repository": "acme/two", "reason": "its host did not answer"}]);
    assert_eq!(list["data"]["notCompared"], out);
    server.closed = Some("acme/two");
    let list = server.run("acme/one", "bo", &["items", "list"]);
    assert_eq!(states(&list["data"]), []);

    let shop = shop();
    let place = served(&shop, true);
    let open = [
        "works",
        "open",
        "design#login",
        "--private",
        "--title",
        "Hidden",
    ];
    let opened = shop.on_server(&place, "ada", &open);
    assert_eq!(opened["ok"], true, "{opened}");
    let list = shop.on_server(&place, "bo", &["items", "list"]);
    assert_eq!(states(&list["data"]), [("design#login", "in_work")]);
    assert!(list["data"].get("privateNotCounted").is_none(), "{list}");
    // whoever may not write there learns how many there are, whatever he asks for, and not where they lie
    for filter in [
        &[][..],
        &["--below", "design#shop"],
        &["--below", "design#payment"],
        &["--source", "standing"],
        &["--item-state", "in_work"],
    ] {
        let args = [&["items", "list"], filter].concat();
        let list = shop.on_server(&served(&shop, false), "bo", &args);
        assert_eq!(states(&list["data"]), [], "{filter:?}");
        assert_eq!(list["data"]["privateNotCounted"], 1, "{filter:?}: {list}");
    }
}

/// Whoever may read a repository and not write in it learns that a private work there overlaps, and not which one or on what.
#[test]
fn an_overlap_with_a_private_work_of_another_repository_names_the_repository_alone() {
    let mut server = Server::of(["acme/one", "acme/two"].map(str::to_string));
    server.read_only = Some("acme/two");
    server.private = true;
    let open = [
        "works",
        "open",
        "design#login",
        "--private",
        "--title",
        "Hidden",
    ];
    let opened = server.run("acme/two", "ada", &open);
    let id = opened["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{opened}"));
    let targets = ["acme/two:design#login", "acme/two:design#payment"];
    let args = [&["works", "open"], &targets[..], &PAGE[..]].concat();
    let answer = server.run("acme/one", "bo", &args);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["data"]["privateOverlapIn"], json!(["acme/two"]));
    let said = answer["data"].to_string();
    for word in [id, "Hidden", "ada"] {
        assert!(!said.contains(word), "`{word}` in {said}");
    }
    assert!(answer["data"].get("shown").is_none(), "{answer}");

    let item = ["works", "search", "--item", "acme/two:design#login"];
    let found = server.run("acme/one", "cy", &item);
    assert!(!found.to_string().contains(id), "{found}");
    // one above or below is no overlap that asks, so nothing is said of it
    let above = ["works", "open", "acme/two:design#lockout"];
    let answer = server.run("acme/one", "bo", &above);
    assert!(answer["data"].get("privateOverlapIn").is_none(), "{answer}");
    assert!(!answer.to_string().contains(id), "{answer}");

    server.read_only = None;
    let refused = server.run(
        "acme/one",
        "cy",
        &["works", "open", targets[0], "--title", "x"],
    );
    assert_eq!(refused["error"]["code"], "WORK_ANSWER_REQUIRED");
    assert!(refused.to_string().contains(id), "{refused}");
}

/// A public result stays the current one for a reader who may not read the private one that took its place.
#[test]
fn a_private_result_does_not_show_by_the_mark_a_public_one_loses() {
    let shop = shop();
    let place = served(&shop, true);
    let close = [
        "works",
        "close",
        "--delivered",
        "code=docs/design.md",
        "--what-changed",
        "Published login design update",
        "--current",
    ];
    let public = shop.on_server(&place, "ada", &["works", "open", "design#login"]);
    let public = public["data"]["id"].as_str().unwrap();
    assert_eq!(shop.on_server(&place, "ada", &close)["ok"], true);
    let because = format!("after:{public}");
    let open = [
        "works",
        "open",
        "design#login",
        "--private",
        "--because",
        &because,
    ];
    assert_eq!(shop.on_server(&place, "ada", &open)["ok"], true);
    // the times of the two closings have to differ
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert_eq!(shop.on_server(&place, "ada", &close)["ok"], true);
    let current = |place: &Value| {
        shop.on_server(place, "cy", &["works", "get", public])["data"]["current"].clone()
    };
    assert_eq!(current(&served(&shop, false)), true);
    assert_eq!(current(&place), Value::Null);
}

/// Every element of a batch sees what the ones before it recorded.
#[test]
fn a_work_goes_through_its_life_in_batches() {
    let shop = shop();
    let opened = shop.batch(
        "ada",
        "works open",
        &json!([{"items": ["design#login"]}, {"items": ["design#payment"]}, {"items": ["design#shop"]}]),
    );
    let ids: Vec<&Value> = opened.iter().map(|work| &work["id"]).collect();
    let (one, two, three) = (ids[0], ids[1], ids[2]);
    let draft = shop.list("draft", ["go on".to_string()]);
    shop.batch("ada", "works ask", &json!([
        {"id": one, "whom": "the owner", "note": "which?"}, {"id": one, "whom": "the owner", "note": "when?"}
    ]));
    let work = shop.ok("ada", &["works", "get", one.as_str().unwrap()]);
    let asked: Vec<&Value> = work["waits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|wait| &wait["event"])
        .collect();
    assert_eq!(asked.len(), 2);
    shop.batch(
        "ada",
        "works settle",
        &json!([
            {"id": one, "event": asked[0], "note": "the first"}, {"id": one, "note": "now"}
        ]),
    );
    shop.batch(
        "ada",
        "works wait",
        &json!([{"id": one, "on": "the release"}]),
    );
    shop.batch("ada", "works block", &json!([{"id": one, "on": two}]));
    shop.batch(
        "ada",
        "works save",
        &json!([{"id": one, "file": draft}, {"id": two, "file": draft}]),
    );
    shop.batch(
        "ada",
        "works hand",
        &json!([{"id": one, "receiver": "bo"}, {"id": two, "receiver": "bo"}]),
    );
    let claimed = shop.batch("bo", "works claim", &json!([{"id": one}, {"id": two}]));
    assert!(
        claimed
            .iter()
            .all(|held| held["hold"] == 3 && held["brief"]["text"] == "go on"),
        "{claimed:?}"
    );
    shop.batch("bo", "works release", &json!([{"work": two}]));
    shop.batch(
        "bo",
        "works take-over",
        &json!([{"id": three, "reason": "ada is away"}]),
    );
    let closed = shop.batch(
        "bo",
        "works close",
        &json!([
            {"work": one, "delivered": ["code=docs/design.md"], "whatChanged": ["Updated login design"]},
            {"delivered": ["code=src/session.rs"], "whatChanged": ["Updated session implementation"]}
        ]),
    );
    assert_eq!(
        closed[1]["id"], *three,
        "the first is closed, so one is left to be meant"
    );
    shop.batch(
        "bo",
        "works withdraw",
        &json!([{"id": two, "reason": "not needed"}]),
    );

    let separate = shop.opened(
        "ada",
        &[
            "design#payment",
            "--answer",
            &format!("separately:{}", two.as_str().unwrap()),
            "--reason",
            "needed",
        ],
    );
    shop.batch(
        "cy",
        "works look",
        &json!([{"id": separate, "verdict": "separate"}]),
    );
    shop.batch(
        "cy",
        "works searched",
        &json!([{"id": separate, "closest": ["code=src/session.rs"]}]),
    );
    shop.batch("cy", "works-index", &json!([{}]));
    shop.batch("cy", "works-backup", &json!([{"output": ".home/copy.db"}]));
}

#[test]
fn a_database_another_run_holds_is_unavailable_and_one_that_is_damaged_is_named() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login", "--no-claim"]);
    let other = shop.database();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let error = shop.refused("bo", &["works", "claim", &id], "WORKS_DB_UNAVAILABLE");
    assert_eq!(error["retryable"], true);
    other.execute_batch("ROLLBACK").unwrap();
    drop(other);
    shop.ok("bo", &["works", "claim", &id]);

    let file = shop.repo().join(paths::WORKS_DB_FILE);
    std::fs::write(&file, "no database, whatever its name says\n".repeat(200)).unwrap();
    shop.refused("bo", &["works", "claim", &id], "WORKS_DB_CORRUPT");
    std::fs::remove_file(&file).unwrap();
    shop.ok("bo", &["works", "claim", &id]);
}

#[test]
fn an_id_with_the_path_of_its_file_is_taken_like_any_other() {
    let shop = shop();
    write(
        shop.repo(),
        "canon.yaml",
        &SETTINGS.replace("\"docs/*.md\"", "\"docs/*.md\", ids: file"),
    );
    let item = "design#docs/design.md/login";
    let rows = shop.list("rows", [item.to_string()]);
    let with_rows: &[&str] = &["--rows", &rows];
    let first = shop.opened("ada", &[&[item], with_rows, &PAGE[..]].concat());
    // the same item as a target, and as a row of the list of another target
    let same_target: &[&str] = &["works", "open", item];
    let same_row = [
        &["works", "open", "design#docs/design.md/payment"],
        with_rows,
        &PAGE[..],
    ]
    .concat();
    for args in [same_target, &same_row] {
        let asked = shop.refused("bo", args, "WORK_ANSWER_REQUIRED");
        assert!(
            asked["message"].as_str().unwrap().contains(&first),
            "{asked}"
        );
    }
    let listed = shop.ok(
        "ada",
        &["items", "list", "--below", "design#docs/design.md/shop"],
    );
    let login = &listed["items"][0];
    assert_eq!(
        (&login["id"], &login["state"]),
        (&json!(item), &json!("in_work"))
    );
    let found = shop.ok("ada", &["works", "list", "--item", item]);
    assert!(found.to_string().contains(&first), "{found}");
    // a line about it has a record of its own
    shop.ok(
        "ada",
        &[
            "items",
            "defer",
            "design#docs/design.md/payment",
            "--until",
            "2099-01-31",
            "--reason",
            "later",
        ],
    );
    let deferred = shop.ok("ada", &["items", "list", "--item-state", "deferred"]);
    assert_eq!(
        deferred["items"][0]["id"], "design#docs/design.md/payment",
        "{deferred}"
    );
}

#[test]
fn works_list_01_a_row_says_when_the_work_moved_and_what_stands() {
    let shop = shop();
    let line = json!({
        "id": "w1", "title": "Refunds", "openedAt": "2026-10-01T10:00:00Z", "forRepositories": [], "lastNumber": 1,
        "asks": [{"whom": "the owner", "at": "2026-10-03T10:00:00Z"}], "waits": [{"what": "the release"}]
    });
    write(shop.repo(), ".home/works.ndjson", &format!("{line}\n"));
    shop.ok(
        "importer",
        &["works-import", "--file", ".home/works.ndjson"],
    );
    let row = |work: &str| {
        let list = shop.ok("ada", &["works", "list"]);
        let mut rows = list["works"].as_array().unwrap().iter();
        rows.find(|row| row["id"] == work).unwrap().clone()
    };
    let stands = |row: &Value| -> Vec<(Value, Value)> {
        let waits = row["waits"].as_array().into_iter().flatten();
        waits
            .map(|wait| (wait["on"].clone(), wait["at"].clone()))
            .collect()
    };
    // of a work of another tool: the time its file gives the question, and none for a wait, whose time no file says
    let brought = row("w1");
    assert_eq!(brought["movedAt"], "2026-10-03T10:00:00Z", "{brought:#}");
    assert_eq!(
        stands(&brought),
        [
            (json!("the owner"), json!("2026-10-03T10:00:00Z")),
            (json!("the release"), Value::Null)
        ]
    );

    let id = shop.opened("ada", &["design#login"]);
    let asked = shop.ok(
        "ada",
        &["works", "ask", &id, "--whom", "sam", "--note", "which one?"],
    );
    let asked = asked["event"].as_str().unwrap();
    shop.ok("ada", &["works", "wait", &id, "--on", "the build"]);
    shop.ok(
        "ada",
        &["works", "settle", &id, "--event", asked, "--note", "yes"],
    );
    // to the second, as answers say a time
    let second = |at: &Value| format!("{}Z", &at.as_str().unwrap()[..19]);
    let moved = json!(second(&shop.event(&id, "settle")["at"]));
    let waiting = row(&id);
    assert_eq!(waiting["movedAt"], moved, "{waiting:#}");
    // the settled question is left out
    let began = json!(second(&shop.event(&id, "wait")["at"]));
    assert_eq!(stands(&waiting), [(json!("the build"), began.clone())]);
    let shown = shop.ok("ada", &["works", "get", &id]);
    assert_eq!(shown["waits"][0]["at"], began, "{shown:#}");

    // a saved draft is no event
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(shop.repo(), ".home/draft.md", "## Next\n\nGo on.\n");
    shop.ok("ada", &["works", "save", &id, "--file", ".home/draft.md"]);
    assert_eq!(row(&id)["movedAt"], moved);
}

/// The warning of `works open` that the work has no search record, when the answer has it.
fn unsearched_warning(answer: &Value) -> Option<String> {
    let warnings = answer["meta"]["warnings"].as_array()?;
    let found = warnings
        .iter()
        .find(|held| held["code"] == "WORK_SEARCH_NOT_GIVEN")?;
    Some(found["message"].as_str().unwrap().to_string())
}

#[test]
fn works_open_24_a_fix_opened_without_a_search_record_says_so() {
    let server = Server::of(["acme/records", "acme/shop", "acme/web"].map(String::from));
    let open = |repository: &str, args: &[&str]| {
        let call = [&["works", "open"], args, &["--title", "Lantern repair"]].concat();
        let answer = server.run(repository, "ada", &call);
        assert_eq!(answer["ok"], true, "{answer:#}");
        answer
    };
    let recorded = ["design#payment", "--closest", "code=src/session.rs"];
    let there = open("acme/records", &recorded);
    assert_eq!(unsearched_warning(&there), None, "{there:#}");
    let other = there["data"]["id"].as_str().unwrap();

    let silent = open("acme/shop", &["design#login"]);
    let warning = unsearched_warning(&silent).unwrap_or_else(|| panic!("{silent:#}"));
    for expected in [
        "`code`",
        "--closest code=<place>",
        "--looked code=<place>",
        "--words code='<words>'",
        &format!("acme/records:{other}"),
    ] {
        assert!(warning.contains(expected), "{expected}: {warning}");
    }

    // where nothing was found, the places alone say nothing: the words go with them
    let places = open("acme/shop", &["design#payment", "--looked", "code=src"]);
    assert!(unsearched_warning(&places).is_some(), "{places:#}");
    let looked = [
        "design#login",
        "--looked",
        "code=src",
        "--words",
        "code=login",
    ];
    let nothing = open("acme/web", &looked);
    assert_eq!(unsearched_warning(&nothing), None, "{nothing:#}");

    // a row with its record beside one without: the warning names the second alone
    let partly = [
        "design#shop",
        "--work-kind",
        "documentation",
        "--deliver",
        "text=ada",
        "--deliver",
        "review=none",
        "--closest",
        "text=docs/design.md",
    ];
    let fix = [
        "design#lockout",
        "--deliver",
        "code=ada",
        "--deliver",
        "tests=ada",
        "--closest",
        "code=src/session.rs",
    ];
    let alone = shop();
    let answer = alone.answer("ada", &[&["works", "open"], &fix[..]].concat());
    let warning = unsearched_warning(&answer).unwrap_or_else(|| panic!("{answer:#}"));
    assert!(
        warning.contains("`tests`") && !warning.contains("`code`"),
        "{warning}"
    );
    let answer = alone.answer("ada", &[&["works", "open"], &partly[..]].concat());
    assert_eq!(unsearched_warning(&answer), None, "{answer:#}");

    // a work of another kind is refused as before, and nothing is recorded
    let larger = [
        "works",
        "open",
        "design#login",
        "--work-kind",
        "documentation",
        "--deliver",
        "text=ada",
        "--deliver",
        "review=none",
    ];
    shop().refused("ada", &larger, "WORK_SEARCH_REQUIRED");
}

#[test]
fn works_list_02_a_list_picks_the_works_opened_without_a_search_record() {
    let shop = shop();
    let silent = shop.opened("ada", &["design#login"]);
    let recorded = shop.opened(
        "bo",
        &["design#payment", "--closest", "code=src/session.rs"],
    );
    // a record of an earlier canon, which kept what it was given: here nothing
    shop.record(
        "earlier",
        1,
        &json!({"event": "open", "work_kind": "fix", "title": "Shop", "targets": ["design#shop"],
            "deliverables": [{"row": "code", "performer": "cy"}, {"row": "review"}]}),
    );

    let picked = shop.ok("ada", &["works", "list", "--search-not-given"]);
    let mut rows: Vec<(&str, Value)> = picked["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap(), row["searchNotGiven"].clone()))
        .collect();
    rows.sort_unstable_by_key(|(id, _)| *id != "earlier");
    assert_eq!(
        rows,
        [
            ("earlier", json!(["code=cy"])),
            (silent.as_str(), json!(["code=ada"]))
        ],
        "{picked:#}"
    );
    let text = shop.run("ada", &["works", "list", "--search-not-given"]);
    assert!(
        works_shop::said(&text).contains("no search given for: code=ada"),
        "{}",
        works_shop::said(&text)
    );

    let shown = shop.ok("ada", &["works", "get", &silent]);
    assert_eq!(shown["searchNotGiven"], json!(["code=ada"]), "{shown:#}");
    let shown = shop.ok("ada", &["works", "get", &recorded]);
    assert_eq!(shown["searchNotGiven"], Value::Null, "{shown:#}");

    // a private work is counted for whoever may read it, and for nobody else
    let mut server = Server::of(["acme/shop"].map(String::from));
    server.private = true;
    let open = ["works", "open", "design#login", "--private"];
    let opened = server.run("acme/shop", "ada", &open);
    assert_eq!(opened["ok"], true, "{opened:#}");
    let picked = ["works", "list", "--search-not-given"];
    let seen = server.run("acme/shop", "ada", &picked);
    assert_eq!(seen["data"]["works"][0]["id"], opened["data"]["id"]);
    server.read_only = Some("acme/shop");
    let unseen = server.run("acme/shop", "bo", &picked);
    assert_eq!(unseen["data"]["works"], json!([]), "{unseen:#}");
}

/// The works `--already-done` picks, each with what did it.
fn leftovers(shop: &Shop) -> Vec<(String, Value)> {
    let picked = shop.ok("nobody", &["works", "list", "--already-done"]);
    let works = picked["works"].as_array().unwrap();
    works
        .iter()
        .map(|row| {
            (
                row["id"].as_str().unwrap().to_string(),
                row["alreadyDone"].clone(),
            )
        })
        .collect()
}

#[test]
fn works_list_03_and_05_a_work_done_by_another_since_it_was_opened_is_named_and_picked() {
    let shop = shop();
    let waiting = shop.opened("ada", &["design#login"]);
    write(shop.repo(), ".home/brief.md", "## Next\n\nGo on.\n");
    shop.ok(
        "ada",
        &[
            "works",
            "hand",
            &waiting,
            "--receiver",
            "bo",
            "--file",
            ".home/brief.md",
        ],
    );
    let answer = format!("separately:{waiting}");
    let other = shop.opened(
        "cy",
        &["design#login", "--answer", &answer, "--reason", "urgent"],
    );
    assert_eq!(leftovers(&shop), [], "the other one has delivered nothing");
    shop.ok(
        "cy",
        &[
            "works",
            "close",
            &other,
            "--delivered",
            "code=docs/design.md",
            "--what-changed",
            "Completed urgent separate login update",
        ],
    );

    // beside one that somebody holds, and one that nobody has done
    shop.opened("ada", &["design#payment"]);
    shop.opened("ada", &["design#shop", "--no-claim"]);

    let done = json!({"answer": "yes", "by": [other]});
    assert_eq!(leftovers(&shop), [(waiting.clone(), done.clone())]);
    let shown = shop.ok("bo", &["works", "get", &waiting]);
    assert_eq!(
        (&shown["alreadyDone"], &shown["state"]),
        (&done, &json!("open")),
        "canon closes nothing: {shown:#}"
    );
    let text = works_shop::said(&shop.run("bo", &["works", "list"]));
    assert_eq!(text.matches("already done by").count(), 1, "{text}");

    // whoever is at it is at work, until it is silent
    shop.ok("bo", &["works", "claim", &waiting]);
    assert_eq!(leftovers(&shop), []);
    let shown = shop.ok("bo", &["works", "get", &waiting]);
    assert_eq!(shown["alreadyDone"], Value::Null, "{shown:#}");
    shop.silence(25);
    assert_eq!(leftovers(&shop), [(waiting, done)]);
}

#[test]
fn works_list_04_and_06_a_work_that_is_not_done_is_not_named() {
    let shop = shop();
    let close = |who: &str, id: &str| {
        shop.ok(
            who,
            &[
                "works",
                "close",
                id,
                "--delivered",
                "code=docs/design.md",
                "--what-changed",
                "Updated design specification",
            ],
        );
    };
    // a fix of what was built before it was opened
    let built = shop.opened("ada", &["design#login"]);
    close("ada", &built);
    let reason = format!("wrong:{built}");
    shop.opened("bo", &["design#login", "--because", &reason, "--no-claim"]);
    // nothing built the item of this one
    shop.opened("bo", &["design#payment", "--no-claim"]);
    // this one does another part than the one that is finished
    let first = shop.opened("ada", &["design#lockout"]);
    let part = format!("split:{first}");
    shop.opened("bo", &["design#lockout", "--answer", &part, "--no-claim"]);
    close("ada", &first);
    assert_eq!(leftovers(&shop), []);
    // that the item was built says nothing of a release: that takes the release
    let release = [
        "design#shop",
        "--work-kind=build",
        "--deliver=text=none",
        "--deliver=code=none",
        "--deliver=tests=none",
        "--deliver=measurement=none",
        "--deliver=review=none",
        "--deliver=release=bo",
        "--closest=release=docs/design.md",
        "--no-claim",
    ];
    let owes = shop.opened("bo", &release);
    let answer = format!("separately:{owes}");
    let code = shop.opened(
        "cy",
        &["design#shop", "--answer", &answer, "--reason", "urgent"],
    );
    close("cy", &code);
    assert_eq!(leftovers(&shop), []);

    // what a private work delivered counts for whoever may read it, and is named to nobody else; an item of another repository
    // cannot be looked at
    let mut server = Server::of(["acme/records", "acme/shop"].map(String::from));
    server.private = true;
    let ok = |repository: &str, who: &str, args: &[&str]| {
        let answer = server.run(repository, who, args);
        assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
        answer["data"].clone()
    };
    let far = [
        "works",
        "open",
        "acme/shop:design#login",
        "--title",
        "Far",
        "--no-claim",
    ];
    let far = ok("acme/records", "ada", &far)["id"].clone();
    let far = far.as_str().unwrap();
    let unknown = json!({"answer": "unknown", "items": ["acme/shop:design#login"]});
    let get = ["works", "get", far];
    assert_eq!(ok("acme/records", "ada", &get)["alreadyDone"], unknown);
    let answer = format!("separately:{far}");
    let open = [
        "works",
        "open",
        "design#login",
        "--private",
        "--answer",
        &answer,
        "--reason",
        "urgent",
    ];
    let hidden = ok("acme/shop", "ada", &open)["id"].clone();
    let hidden = hidden.as_str().unwrap();
    let delivered = [
        "works",
        "close",
        hidden,
        "--delivered",
        "code=docs/design.md",
        "--what-changed",
        "Delivered private design update",
    ];
    ok("acme/shop", "ada", &delivered);
    let seen = ok("acme/records", "ada", &get);
    assert_eq!(
        seen["alreadyDone"],
        json!({"answer": "yes", "by": [format!("acme/shop:{hidden}")]}),
        "{seen:#}"
    );
    let mut server = server;
    server.read_only = Some("acme/shop");
    let unseen = server.run("acme/records", "bo", &["works", "list"]);
    assert_eq!(
        unseen["data"]["works"][0]["alreadyDone"], unknown,
        "{unseen:#}"
    );
    assert!(!unseen.to_string().contains(hidden), "{unseen:#}");
    let picked = server.run("acme/records", "bo", &["works", "list", "--already-done"]);
    assert_eq!(picked["data"]["works"], json!([]), "{picked:#}");
}

#[test]
fn works_list_06_another_part_of_a_work_of_another_repository_is_not_done_by_it() {
    let mut server = Server::of(["acme/records", "acme/shop"].map(String::from));
    server.without_code = Some("acme/records");
    // a scenario below the section, so that it can show that the section is built
    let shop = server.shop("acme/shop").repo();
    write(
        shop,
        ".canon/changes/add-login/brief.md",
        "# Login\n\nSource: [Login](docs/design.md#login)\n\n## Intent\n\nLogin.\n",
    );
    write(
        shop,
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\n  @flow:add-login.F1\n  @auth.login.01\n  Scenario: A sign-in\n    Given a visitor\n",
    );
    let ok = |repository: &str, args: &[&str]| {
        let answer = server.run(repository, "ada", args);
        assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
        answer["data"].clone()
    };
    let far = ["works", "open", "acme/shop:design#login", "--title", "One"];
    let whose = ["--for-repository", "acme/shop"];
    let far = ok("acme/records", &[&far[..], &whose].concat())["id"].clone();
    let far = far.as_str().unwrap();
    let part = format!("split:{far}");
    // it owes a text, which any work that built the section would answer
    let open = [
        "works",
        "open",
        "design#login",
        "--work-kind=documentation",
        "--deliver=text=ada",
        "--deliver=review=none",
        "--closest=text=docs/design.md",
        "--answer",
        &part,
        "--no-claim",
    ];
    ok("acme/shop", &open);
    let close = [
        "works",
        "close",
        far,
        "--delivered",
        "code=acme/shop#7",
        "--what-changed",
        "Delivered login code in shop repository",
    ];
    ok("acme/records", &close);
    let picked = ok("acme/shop", &["works", "list", "--already-done"]);
    assert_eq!(picked["works"], json!([]), "{picked:#}");
}

#[test]
fn works_list_06_what_was_done_before_a_brought_in_work_was_described_does_not_count() {
    let server = Server::of(["acme/shop".to_string()]);
    let shop = server.shop("acme/shop");
    let line = json!({
        "id": "w1", "title": "Login again", "openedAt": "2020-01-01T10:00:00Z",
        "forRepositories": ["acme/shop"], "lastNumber": 1
    });
    write(shop.repo(), ".home/works.ndjson", &format!("{line}\n"));
    let ok = |who: &str, args: &[&str]| {
        let answer = server.run("acme/shop", who, args);
        assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
        answer["data"].clone()
    };
    ok(
        "importer",
        &["works-import", "--file", ".home/works.ndjson"],
    );
    let done = |who: &str, more: &[&str]| {
        let open = [&["works", "open", "design#login"][..], more].concat();
        let id = ok(who, &open)["id"].as_str().unwrap().to_string();
        let close = [
            "works",
            "close",
            &id,
            "--delivered",
            "code=docs/design.md",
            "--what-changed",
            "Delivered login update",
        ];
        ok(who, &close);
        id
    };
    let earlier = done("ada", &[]);
    let because = format!("wrong:{earlier}");
    let wrong = done("bo", &["--because", &because]);
    let because = format!("wrong:{wrong}");
    let describe = ["works", "describe", "w1", "design#login", "--because"];
    ok("cy", &[&describe[..], &[&because]].concat());
    let picked = || ok("cy", &["works", "list", "--already-done"])["works"].clone();
    assert_eq!(picked(), json!([]), "both ended before w1 was described");
    // a clone whose clock is ahead records its end after the description: it is still the work w1 reopens
    let db = rusqlite::Connection::open(server.db.path().join("works.db")).unwrap();
    let ahead = "UPDATE work SET ended_at = '2099-01-01T00:00:00Z' WHERE id = ?1";
    assert_eq!(db.execute(ahead, [&wrong]).unwrap(), 1);
    assert_eq!(picked(), json!([]), "the work it reopens never counts");
}

#[test]
fn works_list_06_a_row_done_at_another_version_is_not_done() {
    let shop = shop();
    let open = |who: &str, item: &str, version: &str, more: &[&str]| {
        let list = shop.list(version, [format!("r1\t{version}")]);
        let args = [&[item, "--rows", &list][..], more, &LISTED[..]].concat();
        shop.opened(who, &args)
    };
    let done = |who: &str, id: &str| {
        shop.ok(who, &["works", "claim", id]);
        let states = shop.list("states", ["r1\tdone\tseen".to_string()]);
        let close = [
            "works",
            "close",
            id,
            "--rows",
            &states,
            "--what-changed",
            "Completed versioned row",
        ];
        shop.ok(
            who,
            &[&close[..], &["--delivered", "rows=docs/design.md"]].concat(),
        );
    };
    let waiting = open("ada", "design#login", "v2", &[]);
    let answer = format!("separately:{waiting}");
    let more = ["--answer", &answer, "--reason", "urgent"];
    let older = open("bo", "design#login", "v1", &more);
    done("bo", &older);
    assert_eq!(leftovers(&shop), [], "r1 was never done at v2");
    // the row done at its version, by a work about another item: both works are named
    let after = format!("after:{older}");
    let newer = open(
        "cy",
        "design#payment",
        "v2",
        &[&["--because", &after][..], &more].concat(),
    );
    done("cy", &newer);
    let mut by = [older, newer.clone()];
    by.sort();
    let expected = [(waiting, json!({"answer": "yes", "by": by}))];
    assert_eq!(leftovers(&shop), expected);
    // a later work that did the row at another version takes nothing back
    let after = format!("after:{newer}");
    let last = open(
        "dee",
        "design#payment",
        "v1",
        &[&["--because", &after][..], &more].concat(),
    );
    done("dee", &last);
    assert_eq!(leftovers(&shop), expected);
}

#[test]
fn works_list_06_a_text_alone_does_not_do_the_code_that_is_owed() {
    let shop = shop();
    let waiting = shop.opened("ada", &["design#login", "--no-claim"]);
    let answer = format!("separately:{waiting}");
    let urgent = ["--answer", &answer, "--reason", "urgent"];
    let page = [
        "design#login",
        "--work-kind=documentation",
        "--deliver=text=bo",
        "--deliver=review=none",
        "--closest=text=docs/design.md",
    ];
    let text = shop.opened("bo", &[&page[..], &urgent].concat());
    let close = [
        "works",
        "close",
        &text,
        "--what-changed",
        "Wrote login documentation",
        "--delivered",
    ];
    shop.ok("bo", &[&close[..], &["text=docs/design.md"]].concat());
    assert_eq!(leftovers(&shop), [], "the code is still owed");
    let because = format!("after:{text}");
    let more = [
        "design#login",
        "--because",
        &because,
        "--closest=code=src/session.rs",
    ];
    let build = shop.opened("cy", &[&more[..], &urgent, &BUILD].concat());
    let close = [
        "works",
        "close",
        &build,
        "--what-changed",
        "Implemented session code",
        "--delivered",
    ];
    shop.ok("cy", &[&close[..], &["code=src/session.rs"]].concat());
    let done = json!({"answer": "yes", "by": [build]});
    assert_eq!(leftovers(&shop), [(waiting, done)]);
}

#[test]
fn works_open_30_what_was_looked_for_is_said_after_the_opening() {
    let shop = shop();
    let opened = shop.answer(
        "ada",
        &[
            "works",
            "open",
            "design#login",
            "--deliver",
            "code=ada",
            "--deliver",
            "tests=ada",
        ],
    );
    let id = opened["data"]["id"].as_str().unwrap();
    let warning = unsearched_warning(&opened).unwrap();
    assert!(
        warning.contains(&format!("canon works searched {id}")),
        "{warning}"
    );

    // by another than the holder
    let first = [
        "works",
        "searched",
        id,
        "--looked",
        "tests=tests",
        "--words",
        "tests=lockout",
        "--idempotency-key",
        "k1",
    ];
    let answer = shop.answer("bo", &first);
    let left = unsearched_warning(&answer).unwrap_or_else(|| panic!("{answer:#}"));
    assert!(
        left.contains("`code`") && !left.contains("`tests`"),
        "{left}"
    );
    let again = shop.ok("bo", &first);
    assert_eq!(again["event"], answer["data"]["event"], "a repeat");

    let code = ["works", "searched", id, "--closest", "code=src/session.rs"];
    let answer = shop.answer("bo", &code);
    assert_eq!(unsearched_warning(&answer), None, "{answer:#}");

    let shown = shop.ok("ada", &["works", "get", id]);
    assert_eq!(shown["searchNotGiven"], Value::Null, "{shown:#}");
    assert_eq!(
        shown["search"],
        json!([
            {"row": "tests", "places": ["tests"], "words": ["lockout"]},
            {"row": "code", "closest": "src/session.rs"}
        ]),
        "{shown:#}"
    );
    let picked = shop.ok("ada", &["works", "list", "--search-not-given"]);
    assert_eq!(picked["works"], json!([]), "{picked:#}");
}

#[test]
fn works_open_31_a_search_record_that_is_not_whole_or_late_for_the_work_is_refused() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let searched = ["works", "searched", &id];
    for given in [
        &[][..],
        &["--looked", "code=src"],
        &["--words", "code=login"],
        // one row is whole and another is not: neither is recorded
        &[
            "--closest",
            "code=src/session.rs",
            "--looked",
            "tests=tests",
        ],
        &["--closest", "tests=tests"],
    ] {
        let call = [&searched[..], given].concat();
        shop.refused("ada", &call, "INPUT_INVALID");
    }
    shop.ok("ada", &["works", "withdraw", &id, "--reason", "not needed"]);
    let call = [&searched[..], &["--closest", "code=src/session.rs"]].concat();
    shop.refused("ada", &call, "WORK_STATE_CONFLICT");
}

#[test]
fn the_pages_of_a_list_are_the_whole_list_whatever_it_asks_for() {
    let shop = shop();
    let first = shop.opened("ada", &["design#login"]);
    shop.opened("bo", &["design#payment"]);
    let answer = format!("split:{first}");
    shop.opened("ada", &["design#login", "--answer", &answer]);
    for (asked, count) in [
        (&[][..], 3),
        (&["--work-state", "open"], 3),
        (&["--mine"], 2),
        (&["--item", "design#login"], 2),
    ] {
        let list = [&["works", "list"], asked].concat();
        let whole = shop.ok("ada", &[&list[..], &["--all"]].concat());
        let whole = whole["works"].as_array().unwrap();
        assert_eq!(whole.len(), count, "{asked:?}");
        let (mut paged, mut cursor) = (Vec::new(), None::<String>);
        loop {
            let mut call = [&list[..], &["--limit", "1"]].concat();
            if let Some(cursor) = &cursor {
                call.extend(["--cursor", cursor]);
            }
            let answer = shop.answer("ada", &call);
            let page = &answer["meta"]["page"];
            assert_eq!(
                (&page["returned"], &page["total"]),
                (&json!(1), &json!(count))
            );
            paged.extend(answer["data"]["works"].as_array().unwrap().clone());
            assert!(paged.len() <= count, "{asked:?}: a cursor goes round");
            match page["nextCursor"].as_str() {
                Some(next) => cursor = Some(next.to_string()),
                None => break,
            }
        }
        let ids = |works: &[Value]| {
            works
                .iter()
                .map(|work| work["id"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&paged), ids(whole), "{asked:?}");
    }
}

/// The `version` of each work in the list, by its id.
fn versions(shop: &Shop) -> BTreeMap<String, String> {
    let list = shop.ok("reader", &["works", "list", "--all"]);
    let text = |value: &Value| value.as_str().unwrap().to_string();
    let works = list["works"].as_array().unwrap().iter();
    works
        .map(|work| (text(&work["id"]), text(&work["version"])))
        .collect()
}

#[test]
fn works_list_07_a_version_moves_with_everything_works_get_shows() {
    let shop = shop();
    let other = shop.opened("bo", &["design#payment"]);
    let id = shop.opened("ada", &["design#login"]);
    let draft = |text: &str| shop.list("draft", [text.to_string()]);
    let mut had = versions(&shop);
    assert_eq!(versions(&shop), had, "a list moves nothing");
    let mut moves = |who: &str, args: &[&str]| {
        shop.ok(who, args);
        let now = versions(&shop);
        assert_ne!(now[&id], had[&id], "{args:?}");
        assert_eq!(now[&other], had[&other], "{args:?}");
        had = now;
    };
    let ask = ["works", "ask", &id, "--whom", "sam", "--note", "which?"];
    moves("ada", &ask);
    let save = ["works", "save", &id, "--file", &draft("half done")];
    moves("ada", &save);
    // in the same second, of the same length
    let save = ["works", "save", &id, "--file", &draft("done half")];
    moves("ada", &save);
    moves("ada", &["works", "release", &id, "--note", "for today"]);
    moves("bo", &["works", "claim", &id]);
    let take = ["works", "take-over", &id, "--reason", "bo is away"];
    moves("ada", &take);
}

#[test]
fn works_list_10_a_saved_draft_moves_the_time_of_the_draft_and_the_version_of_its_work_alone() {
    let shop = shop();
    // of a work of another tool: the draft its file brought
    let brought = json!({
        "id": "w1", "title": "Refunds", "openedAt": "2026-10-01T10:00:00Z", "forRepositories": [], "lastNumber": 1,
        "draft": {"by": "bo", "at": "2026-10-02T10:00:00Z", "text": "so far\n"}
    });
    write(shop.repo(), ".home/works.ndjson", &format!("{brought}\n"));
    let import = ["works-import", "--file", ".home/works.ndjson"];
    shop.ok("importer", &import);
    let id = shop.opened("ada", &["design#login"]);
    let rows = || -> BTreeMap<String, Value> {
        let list = shop.ok("reader", &["works", "list"]);
        let rows = list["works"].as_array().unwrap().clone().into_iter();
        rows.map(|row| (row["id"].as_str().unwrap().to_string(), row))
            .collect()
    };
    let before = rows();
    assert_eq!(before["w1"]["draftAt"], "2026-10-02T10:00:00Z");
    assert!(before[&id].get("draftAt").is_none(), "{:#}", before[&id]);
    let draft = shop.list("draft", ["half done".to_string()]);
    let saved = shop.ok("ada", &["works", "save", &id, "--file", &draft]);
    let after = rows();
    assert_eq!(after[&id]["draftAt"], saved["at"], "{:#}", after[&id]);
    let shown = shop.ok("reader", &["works", "get", &id]);
    assert_eq!(after[&id]["draftAt"], shown["draft"]["at"]);
    assert_ne!(after[&id]["version"], before[&id]["version"]);
    assert_eq!(after[&id]["movedAt"], before[&id]["movedAt"]);
    assert_eq!(after["w1"], before["w1"]);
}

#[test]
fn works_list_08_a_later_call_of_the_holder_moves_no_version_and_his_silence_does() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let seen = || {
        let list = shop.ok("reader", &["works", "list"]);
        list["works"][0]["holder"]["seen"].clone()
    };
    let (before, version) = (seen(), versions(&shop));
    shop.silence(2);
    assert_ne!(seen(), before);
    assert_eq!(versions(&shop), version);
    shop.silence(25);
    assert_ne!(versions(&shop)[&id], version[&id]);
}

#[test]
fn works_list_09_a_version_moves_when_something_beside_the_work_changes_its_answer() {
    let shop = shop();
    let repo = shop.repo();
    let id = shop.opened("ada", &["design#login"]);
    let branched = shop.opened("bo", &["design#payment", "--branch", "pay"]);
    let first = versions(&shop);
    // another clone opened a work on the same item
    let open =
        json!({"event": "open", "work_kind": "fix", "title": "Lock", "targets": ["design#login"]});
    shop.record("theirs", 1, &open);
    let second = versions(&shop);
    assert_ne!(second[&id], first[&id]);
    assert_eq!(second[&branched], first[&branched]);

    let changed = ["items", "mark", "design#login", "changed"];
    let decision = ["--decision", "decision:issue-8"];
    shop.ok("cy", &[&changed[..], &decision].concat());
    let third = versions(&shop);
    assert_ne!(third[&id], second[&id]);
    assert_eq!(third[&branched], second[&branched]);

    git(repo, &["checkout", "-q", "-b", "pay"]);
    write(repo, "src/pay.rs", "fn pay() {}\n");
    git(repo, &["add", "src/pay.rs"]);
    git(repo, &["commit", "-qm", "pay"]);
    git(repo, &["checkout", "-q", "main"]);
    git(repo, &["merge", "-q", "--no-ff", "--no-edit", "pay"]);
    let last = versions(&shop);
    assert_eq!(last[&id], third[&id]);
    assert_ne!(last[&branched], third[&branched]);
}

#[test]
fn works_list_09_standing_same_line_moves_version_and_shows_in_works_get() {
    let shop = shop();
    let id = shop.opened("ada", &["design#login"]);
    let before = versions(&shop);
    shop.ok(
        "cy",
        &[
            "items",
            "mark",
            "design#payment",
            "changed",
            "--decision",
            "decision:issue-9",
        ],
    );
    let mid = versions(&shop);
    shop.ok(
        "cy",
        &[
            "items",
            "replace",
            "design#payment",
            "--same",
            "design#login",
        ],
    );
    let after = versions(&shop);
    assert_ne!(after[&id], before[&id]);
    assert_ne!(after[&id], mid[&id]);
    let shown = shop.ok("reader", &["works", "get", &id]);
    assert_eq!(shown["notLookedAtSince"], json!(["design#login"]));
}
