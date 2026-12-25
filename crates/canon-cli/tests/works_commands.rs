//! `canon works` through the real binary, in a repository without a server. A test named `works_open_NN_…` proves the scenario
//! `works.open.NN` (`.canon/specs/kind=feature/area=works/`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::{Command, Output, Stdio};

use canon_model::{paths, WorkEvent};
use serde_json::{json, Value};
use tempfile::TempDir;

const DESIGN: &str =
    "# Shop {#shop}\n\n## Login {#login}\n\n### Lockout {#lockout}\n\n## Payment {#payment}\n";
const SETTINGS: &str =
    "storage: { mode: local }\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\n";

/// A repository with a design, and the agents that work in it.
struct Shop(TempDir);

fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn shop() -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "canon.yaml", SETTINGS);
    write(repo, "docs/design.md", DESIGN);
    write(repo, "src/session.rs", "fn session() {}\n");
    write(repo, ".canon/format", paths::FORMAT_VERSION);
    write(
        repo,
        ".gitignore",
        &format!("{}\n.canon/repo-write.lock\n", paths::WORKS_DB_GITIGNORE),
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "one"]);
    Shop(dir)
}

impl Shop {
    fn repo(&self) -> &Path {
        self.0.path()
    }

    fn command(&self, who: &str, args: &[&str]) -> Command {
        let mut command = hermetic::canon();
        command
            .args(args)
            .current_dir(self.repo())
            .env("HOME", self.repo().join(".home"))
            .env("CANON_ACTOR", who)
            .env("CANON_SESSION", format!("session-of-{who}"))
            .stdin(Stdio::null());
        command
    }

    fn run(&self, who: &str, args: &[&str]) -> Output {
        self.command(who, args).output().unwrap()
    }

    /// What a call that succeeds answers with `--json`.
    fn ok(&self, who: &str, args: &[&str]) -> Value {
        self.answer(who, args)["data"].clone()
    }

    /// The whole answer of a call that succeeds.
    fn answer(&self, who: &str, args: &[&str]) -> Value {
        let out = self.run(who, &[args, &["--json"]].concat());
        assert!(out.status.success(), "canon {args:?}: {}", said(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// The error of a call that is refused, which records nothing.
    fn refused(&self, who: &str, args: &[&str], code: &str) -> Value {
        let before = self.records();
        let out = self.run(who, &[args, &["--json"]].concat());
        assert_eq!(out.status.code(), Some(2), "canon {args:?}: {}", said(&out));
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["error"]["code"], code, "canon {args:?}: {answer:#}");
        assert_eq!(self.records(), before, "a refusal records nothing");
        assert!(
            answer["error"]["hint"]["text"]
                .as_str()
                .is_some_and(|hint| !hint.is_empty()),
            "a refusal says what to type next: {answer:#}"
        );
        answer["error"].clone()
    }

    /// Every record of a work, by its path.
    fn records(&self) -> Vec<(String, Value)> {
        let root = self.repo().join(paths::LEDGER_DIR).join("kind=work_event");
        let mut found = Vec::new();
        for folder in std::fs::read_dir(root).into_iter().flatten() {
            for file in std::fs::read_dir(folder.unwrap().path()).unwrap() {
                let file = file.unwrap().path();
                let record = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                found.push((file.display().to_string(), record));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    /// The one event of `work` that is a `name`.
    fn event(&self, work: &str, name: &str) -> Value {
        let mut found: Vec<Value> = self
            .records()
            .into_iter()
            .map(|(_, record)| record)
            .filter(|record| record["work_id"] == work && record["event"] == name)
            .collect();
        assert_eq!(found.len(), 1, "{found:#?}");
        found.remove(0)
    }

    fn opened(&self, who: &str, args: &[&str]) -> String {
        let report = self.ok(who, &[&["works", "open"], args].concat());
        report["id"].as_str().unwrap().to_string()
    }

    /// Records an event another canon wrote.
    fn record(&self, work: &str, seq: u32, said: &Value) {
        let mut event = json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"},
            "authority": "unapproved-policy", "event_id": ulid::Ulid::new().to_string(), "work_id": work, "seq": seq
        });
        event
            .as_object_mut()
            .unwrap()
            .extend(said.as_object().unwrap().clone());
        let event: WorkEvent = serde_json::from_value(event).unwrap();
        canon_store::store::Store::new(self.repo(), false)
            .persist(&event)
            .unwrap();
    }

    /// Writes a list of rows and gives its path.
    fn list(&self, name: &str, rows: impl IntoIterator<Item = String>) -> String {
        let path = format!(".home/{name}");
        let text: Vec<String> = rows.into_iter().collect();
        write(self.repo(), &path, &text.join("\n"));
        path
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.repo().join(paths::WORKS_DB_FILE)).unwrap()
    }

    /// Lets the last call of every session be `hours` ago.
    fn silence(&self, hours: i64) {
        // the hold of an opening is read from its record by the next call
        self.ok("nobody", &["works-index"]);
        self.database()
            .execute("UPDATE hold SET seen = seen - ?1 * 3600", [hours])
            .unwrap();
    }
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A documentation work that names all it has to.
const PAGE: [&str; 7] = [
    "--work-kind",
    "documentation",
    "--deliver=text=ada",
    "--deliver=review=bo",
    "--closest=text=docs/design.md",
    "--looked=review=works",
    "--words=review=login",
];

const BUILD: [&str; 8] = [
    "--work-kind",
    "build",
    "--deliver=text=none",
    "--deliver=code=ada",
    "--deliver=measurement=none",
    "--deliver=review=none",
    "--deliver=release=none",
    "--deliver=tests=none",
];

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
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("commit 3f2a91bc"));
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
    let list = shop.ok("bo", &["works", "list", "--directive", "41"]);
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
    let args = ["works", "open", "design#login", "--idempotency-key", "k1"];
    let first = shop.answer("ada", &args);
    let again = shop.answer("ada", &args);
    let same = |again: &Value| {
        assert_eq!(again["data"]["id"], first["data"]["id"]);
        assert_eq!(again["data"]["hold"], first["data"]["hold"]);
        assert_eq!(again["data"]["unchanged"], true);
    };
    same(&again);
    assert_eq!(shop.records().len(), 1);
    // the records alone are enough to know it
    std::fs::remove_file(shop.repo().join(paths::WORKS_DB_FILE)).unwrap();
    same(&shop.answer("ada", &args));
    assert_eq!(shop.records().len(), 1);
    shop.answer("ada", &args);
    assert!(
        !shop.repo().join(".canon/migrate").exists(),
        "no copy of the answer is kept"
    );
    shop.refused(
        "ada",
        &["works", "open", "design#payment", "--idempotency-key", "k1"],
        "IDEMPOTENCY_KEY_CONFLICT",
    );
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
fn served(shop: &Shop, writable: bool) -> Value {
    let root = shop.repo().join(".home/server");
    json!({
        "db": root.join("works.db"), "here": "acme/shop", "private": root.join("private"),
        "repositories": [{"name": "acme/shop", "readable": true, "writable": writable}]
    })
}

impl Shop {
    fn on_server(&self, place: &Value, who: &str, args: &[&str]) -> Value {
        let out = self
            .command(who, &[args, &["--json"]].concat())
            .env("CANON_WORKS", place.to_string())
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", said(&out)))
    }
}

#[test]
fn the_records_hold_only_the_id_and_the_state_of_a_private_work() {
    let shop = shop();
    let place = served(&shop, true);
    let opened = shop.on_server(
        &place,
        "ada",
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
        "ada",
        &["works", "hand", id, "--to", "bo", "--file", &brief],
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
        for word in ["hidden", "design", "ada", "code", "bo\""] {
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
        for word in ["hidden", "design", "ada", "session-of"] {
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
        "--to",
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
