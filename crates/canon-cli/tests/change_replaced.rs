//! `canon changes link --replaced-by` through the built binary: an agent records which change replaced another one, every
//! reader of a change shows it from both sides, and no verdict moves. With it, the name of the warning that says an approval
//! holds after an edit, apart from the refusal that says it is void.
//!
//! Each test is named by the scenario it proves (`.canon/specs/kind=feature/area=change/replaced.feature`):
//! `change_replaced_01_…` proves `change.replaced.01`. `change.replaced.04`, on a server's folder, is in `code_commit.rs`.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};
use tempfile::TempDir;

const AGENT: [&str; 4] = ["--actor", "impl", "--session", "s1"];
const SCENARIO: &str = "shop.cart.01";

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .output()
        .expect("spawn canon binary")
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

/// The exit code and the envelope of `args --json`.
fn answer(repo: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = run(repo, &[args, &["--json"]].concat());
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {}", text(&out)));
    (out.status.code(), body)
}

fn body(repo: &Path, args: &[&str]) -> Value {
    let (exit, body) = answer(repo, args);
    assert_eq!(exit, Some(0), "{args:?}: {body}");
    body
}

fn brief() -> &'static str {
    "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
}

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn links_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/links.json"))
}

/// A repository whose subject `s` answers for the approved changes `a`, `b` and `c`, with evidence of one scenario of `a`.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(r)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
    }
    ok(
        r,
        &["init", "--no-harness", "--no-agents-md", "--no-policy"],
    );
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "s",
        ],
    );
    ok(
        r,
        &[
            "features",
            "create",
            "--id",
            "shop.cart",
            "--title",
            "Cart",
            "--actor",
            "u",
        ],
    );
    for step in ["specced", "building", "verifying"] {
        ok(r, &["subjects", "move", "s", "--to", step]);
    }
    for change in ["a", "b", "c"] {
        ok(
            r,
            &[
                "changes",
                "create",
                "--actor",
                "author",
                "--session",
                "author-session",
                "--id",
                change,
                "--subject",
                "s",
                "--title",
                change,
            ],
        );
        std::fs::write(brief_path(r, change), brief()).unwrap();
    }
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "b",
            "c",
            "--approver",
            "Ana",
            "--note",
            "Go",
        ],
    );
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            SCENARIO,
            "--title",
            "adds",
            "--subject",
            "s",
            "--case",
            "happy",
            "--flow",
            "F1",
            "--change",
            "a",
        ],
    );
    ok(r, &attest());
    dir
}

fn attest() -> [&'static str; 17] {
    [
        "evidence",
        "add",
        "--project",
        "root",
        "--scenario",
        SCENARIO,
        "--class",
        "test-run",
        "--ref",
        "run",
        "--role",
        "implementer",
        "--actor",
        "impl",
        "--promote",
        "--summary",
        "run",
    ]
}

fn replaced<'a>(change: &'a str, by: &'a str, reason: &'a str) -> Vec<&'a str> {
    let mut args = vec![
        "changes",
        "link",
        change,
        "--replaced-by",
        by,
        "--reason",
        reason,
    ];
    args.extend(AGENT);
    args
}

fn unlink<'a>(change: &'a str, by: &'a str) -> Vec<&'a str> {
    let mut args = vec!["changes", "unlink", change, "--replaced-by", by];
    args.extend(AGENT);
    args
}

fn get(repo: &Path, change: &str) -> Value {
    body(repo, &["changes", "get", change])["data"].clone()
}

/// `change` and `reason` of each record of `list`.
fn named(list: &Value) -> Vec<(&str, &str)> {
    list.as_array()
        .into_iter()
        .flatten()
        .map(|one| {
            (
                one["change"].as_str().unwrap(),
                one["reason"].as_str().unwrap(),
            )
        })
        .collect()
}

/// `replacedChanges` of the one subject, and the next steps of `canon status`.
fn status(repo: &Path) -> (Value, Value) {
    let status = body(repo, &["status"]);
    (
        status["data"]["subjects"][0]["replacedChanges"].clone(),
        status["meta"]["next"].clone(),
    )
}

/// change.replaced.01
#[test]
fn change_replaced_01_one_command_shows_it_on_both_changes_and_moves_no_verdict() {
    let dir = repo();
    let r = dir.path();
    let gate = answer(r, &["gate", "check"]);
    let brief = std::fs::read(brief_path(r, "a")).unwrap();
    let approval = get(r, "a")["approval"].clone();

    let linked = body(r, &replaced("a", "b", "b's sign-in replaces it"));
    assert_eq!(linked["data"]["replacedBy"]["change"], "b", "{linked}");
    assert_eq!(linked["data"]["replacedBy"]["actor"], "impl", "{linked}");

    let a = get(r, "a");
    assert_eq!(
        named(&a["replacedBy"]),
        [("b", "b's sign-in replaces it")],
        "{a}"
    );
    assert_eq!(a["approval"], approval);
    assert_eq!(a["approval"]["current"], true, "{a}");
    assert_eq!(a["links"]["items"], json!([]), "no URL was added: {a}");
    let b = get(r, "b");
    assert_eq!(
        named(&b["replaces"]),
        [("a", "b's sign-in replaces it")],
        "{b}"
    );
    assert!(b.get("replacedBy").is_none(), "{b}");

    let list = body(r, &["changes", "list"])["data"]["changes"].clone();
    let sides: Vec<(&str, usize, usize)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|view| {
            (
                view["change"].as_str().unwrap(),
                named(&view["replacedBy"]).len(),
                named(&view["replaces"]).len(),
            )
        })
        .collect();
    assert_eq!(sides, [("a", 1, 0), ("b", 0, 1), ("c", 0, 0)]);
    let printed = text(&ok(r, &["changes", "get", "a"]));
    assert!(
        printed.contains("replaced by b, recorded by impl: b's sign-in replaces it"),
        "{printed}"
    );

    assert_eq!(std::fs::read(brief_path(r, "a")).unwrap(), brief);
    let after = answer(r, &["gate", "check"]);
    assert_eq!((after.0, &after.1["data"]), (gate.0, &gate.1["data"]));

    // The same words again write nothing; new grounds update the one record.
    let again = body(r, &replaced("a", "b", "b's sign-in replaces it"));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
    body(r, &replaced("a", "b", "b replaces all of it"));
    assert_eq!(
        named(&get(r, "a")["replacedBy"]),
        [("b", "b replaces all of it")]
    );
}

/// change.replaced.02
#[test]
fn change_replaced_02_status_shows_both_sides_and_names_the_persons_command() {
    let dir = repo();
    let r = dir.path();
    let (before, next) = status(r);
    assert!(before.is_null(), "{before}");

    ok(r, &replaced("a", "b", "b replaces it"));
    let (shown, after) = status(r);
    assert_eq!(after, next, "no step is added for it");
    assert_eq!(shown[0]["change"], "a", "{shown}");
    assert_eq!(named(&shown[0]["replacedBy"]), [("b", "b replaces it")]);
    let command = shown[0]["dropCommand"].as_str().unwrap_or_default();
    assert!(command.starts_with("canon changes drop a "), "{shown}");
    assert_eq!(shown[1]["change"], "b", "{shown}");
    assert_eq!(named(&shown[1]["replaces"]), [("a", "b replaces it")]);
    assert!(shown[1].get("dropCommand").is_none(), "{shown}");
    let printed = text(&ok(r, &["status"]));
    for line in [
        "`a` is replaced by `b`, recorded by impl: b replaces it",
        "`b` replaces `a`",
        "person's decision: `canon changes drop a ",
    ] {
        assert!(printed.contains(line), "{line}: {printed}");
    }

    // Once a person dropped it, the fact stays and no command is named.
    ok(
        r,
        &[
            "changes",
            "drop",
            "a",
            "--reason",
            "replaced",
            "--ref",
            "chat",
            "--approver",
            "Ana",
        ],
    );
    let (shown, _) = status(r);
    assert_eq!(named(&shown[0]["replacedBy"]), [("b", "b replaces it")]);
    assert!(shown[0].get("dropCommand").is_none(), "{shown}");
}

/// change.replaced.03
#[test]
fn change_replaced_03_an_unknown_change_itself_and_a_circle_are_refused_and_nothing_is_written() {
    let dir = repo();
    let r = dir.path();
    ok(r, &replaced("a", "b", "b replaces it"));
    ok(r, &replaced("b", "c", "c replaces it"));
    let written = || {
        [
            std::fs::read(links_path(r, "a")).ok(),
            std::fs::read(links_path(r, "b")).ok(),
            std::fs::read(links_path(r, "c")).ok(),
            std::fs::read(r.join(".canon/writes.jsonl")).ok(),
        ]
    };
    let before = written();
    for (change, by, exit_code, reason) in [
        ("a", "nope", "CHANGE_NOT_FOUND", None),
        ("a", "a", "CHANGE_CONFLICT", Some("SELF_REPLACE")),
        ("b", "a", "CHANGE_CONFLICT", Some("CYCLE")),
        // through `b`
        ("c", "a", "CHANGE_CONFLICT", Some("CYCLE")),
    ] {
        let (exit, body) = answer(r, &replaced(change, by, "why"));
        assert_eq!(exit, Some(2), "{change} by {by}: {body}");
        assert_eq!(body["error"]["code"], exit_code, "{change} by {by}: {body}");
        assert_eq!(body["error"]["reason"].as_str(), reason, "{body}");
        assert_eq!(body["error"]["field"], "/replacedBy", "{body}");
    }
    assert_eq!(written(), before);
}

/// change.replaced.05
#[test]
fn change_replaced_05_taking_it_off_removes_it_from_both_sides() {
    let dir = repo();
    let r = dir.path();
    ok(r, &replaced("a", "b", "b replaces it"));
    ok(r, &replaced("a", "c", "c replaces the rest"));

    let gone = body(r, &unlink("a", "b"));
    assert_eq!(gone["data"]["replacedBy"], "b", "{gone}");
    assert_eq!(
        named(&get(r, "a")["replacedBy"]),
        [("c", "c replaces the rest")]
    );
    assert!(get(r, "b").get("replaces").is_none());
    ok(r, &unlink("a", "c"));
    assert!(get(r, "a").get("replacedBy").is_none());
    assert!(status(r).0.is_null());

    let again = body(r, &unlink("a", "c"));
    assert_eq!(again["data"]["unchanged"], true, "{again}");
}

/// change.replaced.06
#[test]
fn change_replaced_06_a_link_names_one_target_and_a_replacement_its_grounds() {
    let dir = repo();
    let r = dir.path();
    let url = "https://github.com/acme/widget/pull/57";
    for args in [
        &["changes", "link", "a"][..],
        &[
            "changes",
            "link",
            "a",
            "--url",
            url,
            "--replaced-by",
            "b",
            "--reason",
            "why",
        ],
        &["changes", "link", "a", "--replaced-by", "b"],
        &["changes", "link", "a", "--url", url, "--reason", "why"],
        &["changes", "unlink", "a"],
        &["changes", "unlink", "a", "--url", url, "--replaced-by", "b"],
    ] {
        let (exit, body) = answer(r, &[args, &AGENT].concat());
        assert_eq!(exit, Some(2), "{args:?}: {body}");
        assert_eq!(body["error"]["code"], "INPUT_INVALID", "{args:?}: {body}");
        assert_eq!(body["error"]["reason"], "CONSTRAINT", "{args:?}: {body}");
    }
    assert!(!links_path(r, "a").exists());
}

fn edit(repo: &Path, change: &str, from: &str, to: &str) {
    let path = brief_path(repo, change);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{from}");
    std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
}

fn warned(body: &Value) -> Vec<&str> {
    body["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|warning| warning["code"].as_str())
        .filter(|code| code.starts_with("BRIEF_APPROVAL_"))
        .collect()
}

/// change.replaced.07
#[test]
fn change_replaced_07_a_wording_edit_warns_that_the_approval_holds_under_its_own_code() {
    let dir = repo();
    let r = dir.path();
    edit(r, "a", "issues the session", "opens the session");
    let added = body(r, &attest());
    assert_eq!(warned(&added), ["BRIEF_APPROVAL_CARRIED"], "{added}");
}

/// change.replaced.08
#[test]
fn change_replaced_08_an_edited_user_flow_is_still_refused_as_stale() {
    let dir = repo();
    let r = dir.path();
    edit(r, "a", "issues the session", "opens the session");
    edit(r, "a", "lands on the catalog", "lands on the cart");
    let (exit, refused) = answer(r, &attest());
    assert_eq!(exit, Some(2), "{refused}");
    assert_eq!(
        refused["error"]["code"], "BRIEF_APPROVAL_STALE",
        "{refused}"
    );
    assert!(warned(&refused).is_empty(), "{refused}");

    // With the flow put back the wording edit alone stands, and is warned of.
    edit(r, "a", "lands on the cart", "lands on the catalog");
    let added = body(r, &attest());
    assert_eq!(warned(&added), ["BRIEF_APPROVAL_CARRIED"], "{added}");
}
