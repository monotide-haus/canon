//! A repository without code, from its making to its first call, with both real binaries: `canon-server create`, `import-works`
//! and `open`, and canon as the client of the server that serves it meanwhile.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use fixture::{canon_binary, git};
use git_host::{Host, Push};
use serde_json::{json, Value};
use tempfile::TempDir;

const WORK: &str = "acme/work";
const OTHER: &str = "acme/other";
/// A repository the server does not have.
const ELSEWHERE: &str = "acme/elsewhere";
const ADA: (&str, &str) = ("ada", "session-of-ada");
const BO: (&str, &str) = ("bo", "session-of-bo");
const TAKE: [&str; 5] = ["works", "take-over", "w1", "--reason", "bo is away"];

/// The operator's side: settings with two repositories without code, and a folder for each thing.
struct Place {
    dir: TempDir,
    canon: PathBuf,
    /// The git host that keeps the records of [`WORK`].
    host: Option<Host>,
}

impl Place {
    fn new() -> Place {
        let place = Place {
            dir: tempfile::tempdir().unwrap(),
            canon: canon_binary(),
            host: None,
        };
        // once: a server that runs reads them whenever it calls a host
        place.write("user", "canon");
        place.write("secret", "secret");
        place
    }

    fn hosted() -> Place {
        let mut place = Place::new();
        let bare = place.folder("records/acme-work.git");
        let init = ["init", "-q", "--bare", "--initial-branch=main", "."];
        git(&bare, &init);
        let records = place.folder("records");
        place.host = Some(Host::start(records, |user, secret| {
            (user, secret) == ("canon", "secret")
        }));
        place
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.dir.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn write(&self, name: &str, text: &str) -> String {
        let path = self.dir.path().join(name);
        fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    /// The settings of a server with its data in `data`.
    fn settings(&self, data: &str) -> String {
        let [user, secret] =
            ["user", "secret"].map(|name| self.dir.path().join(name).display().to_string());
        let mut text = format!(
            "url: http://127.0.0.1:1\ndata: {}\ncanon: {}\nowners: [{{name: acme, code: mirror}}]\n\
             repositories:\n  - {{name: {WORK}, code: none}}\n  - {{name: {OTHER}, code: none}}\n\
             mirror: {{url: \"http://127.0.0.1:9\", usernameFile: {user}, tokenFile: {secret}}}\n",
            self.folder(data).display(),
            self.canon.display(),
        );
        if let Some(host) = &self.host {
            text.push_str(&format!(
                "records: {{url: \"{}/{{owner}}-{{name}}.git\", usernameFile: {user}, tokenFile: {secret}, repositories: [{WORK}]}}\n",
                host.url
            ));
        }
        self.write(&format!("{data}.yaml"), &text)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_canon-server"));
        command
            .args(args)
            .args(["--config", &self.settings("data")]);
        command
    }

    /// `canon-server <args>`: whether it did its work, and its line.
    fn operator(&self, args: &[&str]) -> (bool, Value) {
        answer(&self.command(args).output().unwrap())
    }

    fn done(&self, args: &[&str]) -> Value {
        let (ok, answer) = self.operator(args);
        assert!(ok, "{args:?}: {answer:#}");
        answer["data"].clone()
    }

    fn refused(&self, args: &[&str]) -> Value {
        let (ok, answer) = self.operator(args);
        assert!(!ok, "{args:?}: {answer:#}");
        answer
    }

    fn create_closed(&self, repository: &str) {
        self.done(&["create", "--repository", repository, "--closed"]);
    }

    fn file(&self, lines: &[Value]) -> String {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        self.write("works.ndjson", &text)
    }

    fn import(&self, lines: &[Value], more: &[&str]) -> (bool, Value) {
        let file = self.file(lines);
        let import = ["import-works", "--repository", WORK, "--input", &file];
        self.operator(&[&import[..], more].concat())
    }

    /// Moves the folder of `repository` aside, as an operator does.
    fn aside(&self, repository: &str, to: &str) {
        let from = self.folder("data").join("repos").join(repository);
        fs::rename(from, self.folder("aside").join(to)).unwrap();
    }

    fn records(&self, repository: &str) -> String {
        let folder = self.folder("data").join("repos").join(repository);
        git(&folder, &["rev-parse", "refs/canon/records"])
    }

    fn serve(&self) -> Served<'_> {
        let served = self.start();
        self.log_in(&served);
        served
    }

    /// The server, once it listens; nobody is logged in to it yet.
    fn start(&self) -> Served<'_> {
        let mut child = self
            .command(&["serve", "--listen", "127.0.0.1:0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut log = BufReader::new(child.stderr.take().unwrap()).lines();
        let address = loop {
            let line = log.next().expect("the server starts").unwrap();
            let line: Value = serde_json::from_str(&line).unwrap_or_default();
            if line["event"] == "serve" {
                break line["listen"].as_str().unwrap().to_string();
            }
        };
        // the server writes a line for each request: somebody has to read them, and a failed test shows them
        std::thread::spawn(move || {
            for line in log.map_while(Result::ok) {
                eprintln!("{line}");
            }
        });
        Served {
            place: self,
            child,
            url: format!("http://{address}"),
        }
    }

    fn log_in(&self, served: &Served<'_>) {
        let name = format!("host-{}", served.url.rsplit(':').next().unwrap());
        let token = self.done(&["tokens", "create", "--name", &name, "--repositories", "*"]);
        let mut login = served
            .command(WORK, ADA)
            .args(["login", "--token-stdin"])
            .current_dir(self.folder("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut pipe = login.stdin.take().unwrap();
        pipe.write_all(token["token"].as_str().unwrap().as_bytes())
            .unwrap();
        drop(pipe);
        assert!(login.wait().unwrap().success());
    }

    /// Runs `canon-server <args>`, which makes [`WORK`], up to the point where the git host has its records and the folder is
    /// not in place yet. The host keeps its answer until the test releases it, and answers nobody else meanwhile, so from
    /// here on the settings name a second host over the same records: the call, and the first host.
    fn making_held(&mut self, args: &[&str]) -> (Child, Host) {
        let first = self.host.as_ref().unwrap();
        first
            .manner
            .next
            .lock()
            .unwrap()
            .push_back(Push::AnswerHeld);
        let mut making = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let sent = self.folder("records/acme-work.git").join("refs/heads/main");
        let since = Instant::now();
        while !sent.exists() {
            if making.try_wait().unwrap().is_some() || since.elapsed() > Duration::from_secs(60) {
                drop(making.kill());
                let out = making.wait_with_output().unwrap();
                panic!(
                    "{args:?}: the host never had the records: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let beside = Host::start(self.folder("records"), |user, secret| {
            (user, secret) == ("canon", "secret")
        });
        (making, self.host.replace(beside).unwrap())
    }
}

/// The server, killed when this is dropped.
struct Served<'p> {
    place: &'p Place,
    child: Child,
    url: String,
}

impl Drop for Served<'_> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Served<'_> {
    fn command(&self, repository: &str, (actor, session): (&str, &str)) -> Command {
        let home = self.place.folder("home");
        let mut command = Command::new(canon_binary());
        command
            .current_dir(&home)
            .env_clear()
            .env("PATH", home.join("no-programs"))
            .env("HOME", &home)
            .env("CANON_SERVER", &self.url)
            .env("CANON_REPOSITORY", repository)
            .env("CANON_ROLE", "implementer")
            .env("CANON_ACTOR", actor)
            .env("CANON_SESSION", session);
        command
    }

    fn say(&self, repository: &str, who: (&str, &str), args: &[&str]) -> Value {
        let out = self
            .command(repository, who)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        answer(&out).1
    }

    fn ok(&self, repository: &str, who: (&str, &str), args: &[&str]) -> Value {
        let answer = self.say(repository, who, args);
        assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
        answer["data"].clone()
    }

    /// Starts a call, and comes back once it said that it waits, with what it said.
    fn waiting(&self, repository: &str, who: (&str, &str), args: &[&str]) -> (Child, String) {
        let mut waiting = self
            .command(repository, who)
            .args(args)
            .arg("--json")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut notice = String::new();
        BufReader::new(waiting.stderr.take().unwrap())
            .read_line(&mut notice)
            .unwrap();
        assert!(notice.contains("canon tries again for"), "{notice}");
        (waiting, notice)
    }

    /// The error of a call that is refused with `code`.
    fn no(&self, repository: &str, who: (&str, &str), args: &[&str], code: &str) -> Value {
        let answer = self.say(repository, who, args);
        assert_eq!(answer["error"]["code"], code, "{args:?}: {answer:#}");
        answer["error"].clone()
    }
}

fn answer(out: &Output) -> (bool, Value) {
    let said = String::from_utf8_lossy(&out.stdout);
    let value = serde_json::from_str(&said)
        .unwrap_or_else(|_| panic!("{said}{}", String::from_utf8_lossy(&out.stderr)));
    (out.status.success(), value)
}

/// An open work that Bo holds under `number`.
fn held(id: &str, number: u32) -> Value {
    json!({
        "id": id, "formerIds": [format!("{id}-old")], "title": format!("The work {id}"),
        "openedAt": "2026-11-01T10:00:00Z", "forRepositories": [ELSEWHERE],
        "holder": {"actor": BO.0, "session": BO.1, "number": number, "seenAt": "2026-11-05T10:00:00Z"},
        "draft": {"by": BO.0, "at": "2026-11-05T09:00:00Z", "text": format!("the draft of {id}\n")}
    })
}

fn ids(list: &Value) -> Vec<&str> {
    let works = list["works"].as_array().unwrap();
    let mut ids: Vec<&str> = works
        .iter()
        .map(|work| work["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids
}

fn problems(answer: &Value) -> Vec<(u64, &str)> {
    let problems = answer["data"]["problems"].as_array().unwrap();
    problems
        .iter()
        .map(|one| {
            (
                one["line"].as_u64().unwrap(),
                one["field"].as_str().unwrap(),
            )
        })
        .collect()
}

/// The serving process looks at the git host at its start and every minute, and fetches a repository it does not have. A
/// closed one whose records are on the host and whose folder is not in place yet must stay the business of who makes it.
#[test]
fn an_approval_that_does_not_say_how_it_was_relayed_is_refused_before_anything_moves() {
    let place = Place::new();
    let migrate = ["migrate", "--repository", WORK];
    for (given, missing) in [
        (
            &["--approver", "Ada", "--note", "yes"][..],
            "lacks --relayed-via, --relay-ref:",
        ),
        (
            &[
                "--approver",
                "Ada",
                "--relayed-via",
                "chat",
                "--relay-ref",
                "chat:9",
            ],
            "lacks --note:",
        ),
        (
            &["--note", "yes", "--relayed-via", "chat", "--relay-ref", " "],
            "lacks --approver, --relay-ref:",
        ),
    ] {
        let refused = place.refused(&[&migrate[..], given].concat());
        let said = refused["error"].as_str().unwrap();
        assert!(said.contains(missing), "{said}");
    }
    let mut data = fs::read_dir(place.folder("data")).unwrap();
    assert!(data.next().is_none(), "the store was opened");
}

#[test]
fn server_moving_a_closed_repository_is_not_opened_by_the_server_that_runs_while_it_is_made() {
    for restores in [false, true] {
        let mut place = Place::hosted();
        let out = place.folder("backup").display().to_string();
        let mut args = vec!["create", "--repository", WORK, "--closed"];
        if restores {
            place.done(&args);
            place.done(&["backup", "--out", &out]);
            place.aside(WORK, "work");
            // a backup is brought back when the host lost the records
            let bare = place.folder("records/acme-work.git");
            fs::remove_dir_all(&bare).unwrap();
            let init = ["init", "-q", "--bare", "--initial-branch=main", "."];
            git(&place.folder("records/acme-work.git"), &init);
            args = vec!["restore", "--repository", WORK, "--from", &out];
        }
        let (making, first) = place.making_held(&args);
        // git gives a push up after 20 s without an answer, so nothing slow happens while this one is held
        let served = place.start();
        let folder = place.folder("data").join("repos").join(WORK);
        // the server's first look at the host, which takes well under a second here, comes while the push is held
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(5) {
            assert!(!folder.exists(), "{args:?}: the server made it, open");
            std::thread::sleep(Duration::from_millis(100));
        }
        first.manner.release();
        let (ok, made) = answer(&making.wait_with_output().unwrap());
        assert!(ok, "{args:?}: {made:#}");
        assert_eq!(made["data"]["closed"], true, "{args:?}: {made:#}");
        place.log_in(&served);
        let refused = served.no(WORK, ADA, &["works", "list"], "UPSTREAM_UNAVAILABLE");
        assert_eq!(refused["reason"], "MOVING_IN", "{args:?}: {refused:#}");
    }
}

#[test]
fn server_moving_a_making_that_is_killed_after_the_host_has_the_records_leaves_it_closed() {
    let mut place = Place::hosted();
    let create = ["create", "--repository", WORK, "--closed"];
    let (mut making, first) = place.making_held(&create);
    making.kill().unwrap();
    making.wait().unwrap();
    first.manner.release();
    // the one that is gone holds up nobody
    let refusal = place.refused(&create);
    assert!(refusal.to_string().contains("git host"), "{refusal}");
    let served = place.serve();
    let since = Instant::now();
    loop {
        let answer = served.say(WORK, ADA, &["works", "list"]);
        assert!(answer["ok"] != true, "open: {answer:#}");
        if answer["error"]["reason"] == "MOVING_IN" {
            break;
        }
        assert!(since.elapsed() < Duration::from_secs(60), "{answer:#}");
        std::thread::sleep(Duration::from_millis(100));
    }
    place.done(&["open", "--repository", WORK]);
    served.ok(WORK, ADA, &["works", "list"]);
}

#[test]
fn works_movein_09_a_repository_without_code_is_made_and_comes_back_from_a_backup() {
    let place = Place::new();
    let made = place.done(&["create", "--repository", WORK]);
    assert_eq!(made["closed"], false);
    place.refused(&["create", "--repository", WORK]);
    let unnamed = place.refused(&["create", "--repository", "acme/widget"]);
    assert!(unnamed.to_string().contains("code: none"), "{unnamed}");
    place.refused(&["import", "--repository", OTHER]);

    let served = place.serve();
    let first = [
        "works",
        "open",
        "design#login",
        "--for-repository",
        ELSEWHERE,
    ];
    let opened = served.ok(WORK, ADA, &first);
    let id = opened["id"].as_str().unwrap();
    served.no(WORK, BO, &first, "WORK_ANSWER_REQUIRED");
    // the same name in another repository is another item
    let other = [
        "works",
        "open",
        "design#login",
        "--for-repository",
        "acme/another",
    ];
    served.ok(WORK, BO, &other);
    // what needs the code says that there is none
    let commit = "a".repeat(40);
    for rev in [&["--rev", commit.as_str()][..], &[]] {
        let review = [
            "reviews",
            "scenario",
            "auth.login.01",
            "--review-outcome",
            "signed",
            "--original-spec-ref",
            "x",
        ];
        let review = [&review[..], rev].concat();
        let evidence = [
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--class",
            "test-run",
            "--ref",
            "ci:1",
        ];
        for call in [review, [&evidence[..], rev].concat()] {
            let error = served.no(WORK, ADA, &call, "COMMIT_NOT_FOUND");
            assert!(error.to_string().contains("has no code"), "{error}");
        }
    }
    served.ok(WORK, ADA, &["status"]);

    let out = place.folder("backup").display().to_string();
    place.done(&["backup", "--out", &out]);
    let there = place.settings("there");
    let restored = Command::new(env!("CARGO_BIN_EXE_canon-server"))
        .args([
            "restore",
            "--repository",
            WORK,
            "--from",
            &out,
            "--config",
            &there,
        ])
        .output()
        .unwrap();
    assert!(answer(&restored).0, "{restored:?}");
    // when Ada was last here is the time of her last call, so the two readings differ in it
    let read = |served: &Served<'_>| {
        let mut work = served.ok(WORK, ADA, &["works", "get", id]);
        let seen = work["holder"].as_object_mut().unwrap().remove("seen");
        assert!(seen.is_some(), "{work:#}");
        work
    };
    let before = read(&served);
    drop(served);
    fs::remove_dir_all(place.folder("data")).unwrap();
    fs::rename(place.folder("there"), place.dir.path().join("data")).unwrap();
    let served = place.serve();
    assert_eq!(read(&served), before);
}

#[test]
fn works_movein_10_a_closed_repository_answers_nobody_until_it_is_opened_and_its_holders_go_on() {
    let place = Place::new();
    place.create_closed(WORK);
    place.done(&["create", "--repository", OTHER]);
    let served = place.serve();
    let lines = [held("w1", 7), held("w2", 3)];

    let draft = place.write("draft", "further");
    let all_are_refused = || {
        for args in [
            &["works", "list"][..],
            &["works", "get", "w1"],
            &["works", "claim", "w1", "--no-wait"],
            &["works", "open", "design#x", "--for-repository", ELSEWHERE],
            &["works", "save", "w1", "--file", &draft],
            &["status"],
        ] {
            let error = served.no(WORK, BO, args, "UPSTREAM_UNAVAILABLE");
            assert_eq!(error["reason"], "MOVING_IN", "{args:?}: {error:#}");
        }
    };
    let records = place.records(WORK);
    all_are_refused();
    assert_eq!(place.records(WORK), records);
    let (ok, preview) = place.import(&lines, &["--dry-run"]);
    assert!(ok && preview["data"]["added"] == 2, "{preview:#}");
    let (ok, report) = place.import(&lines, &[]);
    assert!(ok, "{report:#}");
    for (member, count) in [
        ("works", 2),
        ("held", 2),
        ("drafts", 2),
        ("added", 2),
        ("same", 0),
    ] {
        assert_eq!(report["data"][member], count, "{member}: {report:#}");
    }
    let records = place.records(WORK);

    // everything is there, and nobody is told so or that something is missing
    all_are_refused();
    let elsewhere = ["works", "open", "directive:9", "--for-repository", "none"];
    let opened = served.ok(OTHER, ADA, &elsewhere);
    assert!(
        opened["notCompared"].to_string().contains(WORK),
        "{opened:#}"
    );
    assert_eq!(place.records(WORK), records);

    // the comparison before the opening
    let (ok, again) = place.import(&lines, &["--dry-run"]);
    assert!(ok, "{again:#}");
    assert_eq!(
        (&again["data"]["added"], &again["data"]["same"]),
        (&json!(0), &json!(2))
    );
    let (ok, differs) = place.import(&[held("w1", 8), held("w2", 3)], &["--dry-run"]);
    assert!(!ok);
    assert_eq!(problems(&differs), [(1, "holder.number")], "{differs:#}");

    let opened = place.done(&["open", "--repository", WORK]);
    assert_eq!(opened["changed"], true);
    assert_eq!(
        place.done(&["open", "--repository", WORK])["changed"],
        false
    );
    let (ok, late) = place.import(&[held("w3", 1)], &[]);
    assert!(
        !ok && late["error"].to_string().contains("is open"),
        "{late:#}"
    );

    let work = served.ok(WORK, ADA, &["works", "get", "w2-old"]);
    assert_eq!(work["id"], "w2");
    assert_eq!(work["draft"]["text"], "the draft of w2\n");
    // what Bo saved and opened while it was closed was kept on his machine, and came with the first call after that
    let work = served.ok(WORK, ADA, &["works", "get", "w1"]);
    assert_eq!(work["draft"]["text"], "further");
    let list = served.ok(WORK, ADA, &["works", "list"]);
    assert_eq!(ids(&list).len(), 3, "{list:#}");
    let save = |number| ["works", "save", "w1", "--file", &draft, "--number", number];
    served.no(WORK, BO, &save("6"), "WORK_HOLD_STALE");
    assert_eq!(served.ok(WORK, BO, &save("7"))["hold"], 7);
}

/// The works that ended come first and the open ones later: each file is counted and compared by its own lines.
#[test]
fn works_movein_11_a_second_file_comes_in_beside_the_first_and_each_is_compared_alone() {
    let place = Place::new();
    place.create_closed(WORK);
    let ended = |id: &str| {
        json!({
            "id": id, "title": format!("The work {id}"), "openedAt": "2026-10-01T10:00:00Z",
            "forRepositories": [ELSEWHERE], "lastNumber": 2,
            "ended": {"at": "2026-10-09T10:00:00Z", "how": "closed", "results": [format!("{ELSEWHERE}#4")]}
        })
    };
    let finished = [ended("e1"), ended("e2"), ended("e3")];
    let open = [held("w1", 7), held("w2", 3)];
    let counts = |lines: &[Value], more: &[&str]| {
        let (ok, report) = place.import(lines, more);
        assert!(ok, "{report:#}");
        ["works", "open", "added", "same"].map(|name| report["data"][name].as_u64().unwrap())
    };
    let preview = &["--dry-run"][..];

    assert_eq!(counts(&finished, &[]), [3, 0, 3, 0]);
    assert_eq!(counts(&finished, preview), [3, 0, 0, 3]);
    assert_eq!(counts(&open, preview), [2, 2, 2, 0]);
    assert_eq!(counts(&open, &[]), [2, 2, 2, 0]);
    assert_eq!(counts(&open, preview), [2, 2, 0, 2]);
    assert_eq!(counts(&finished, preview), [3, 0, 0, 3]);

    // a work of the first file that the second gives as open is named, and nothing comes in
    let records = place.records(WORK);
    let (ok, report) = place.import(&[held("w3", 1), held("e1", 3)], &[]);
    assert!(!ok);
    let named = problems(&report);
    assert!(
        !named.is_empty() && named.iter().all(|(line, _)| *line == 2),
        "{report:#}"
    );
    assert_eq!(place.records(WORK), records);

    place.done(&["open", "--repository", WORK]);
    let served = place.serve();
    for id in ["e1", "e2", "e3"] {
        let work = served.ok(WORK, ADA, &["works", "get", id]);
        assert_eq!(work["state"], "closed", "{work:#}");
    }
    for (id, number) in [("w1", 7), ("w2", 3)] {
        let work = served.ok(WORK, ADA, &["works", "get", id]);
        assert_eq!(work["holder"]["number"], number, "{work:#}");
    }
}

#[test]
fn works_movein_21_a_call_that_waits_while_the_repository_is_moved_in_is_recorded_once_after_it_is_opened(
) {
    let place = Place::new();
    place.create_closed(WORK);
    let served = place.serve();
    let (mut waiting, notice) = served.waiting(WORK, ADA, &TAKE);
    assert!(notice.contains("is being moved in"), "{notice}");
    let (ok, report) = place.import(&[held("w1", 7)], &[]);
    assert!(ok, "{report:#}");
    let ended = waiting.try_wait().unwrap();
    assert!(
        ended.is_none(),
        "it waits until the repository is opened: {ended:?}"
    );
    place.done(&["open", "--repository", WORK]);
    let (ok, taken) = answer(&waiting.wait_with_output().unwrap());
    assert!(ok, "{taken:#}");
    assert_eq!(taken["data"]["hold"], 8, "{taken:#}");
    let work = served.ok(WORK, ADA, &["works", "get", "w1"]);
    assert_eq!(work["holder"]["number"], 8, "{work:#}");
    assert_eq!(work["events"], 2, "{work:#}");
}

/// The server answers, and cannot write while the git host of the records is away.
#[test]
fn works_movein_22_a_call_that_waits_for_the_git_host_is_recorded_once() {
    let place = Place::hosted();
    let bare = place.folder("records/acme-work.git");
    place.create_closed(WORK);
    let (ok, report) = place.import(&[held("w1", 7)], &[]);
    assert!(ok, "{report:#}");
    place.done(&["open", "--repository", WORK]);
    let served = place.serve();
    served.ok(WORK, ADA, &["works", "get", "w1"]);
    let commits = || {
        git(&bare, &["rev-list", "--count", "main"])
            .trim()
            .parse::<u32>()
            .unwrap()
    };
    let before = commits();
    let down = &place.host.as_ref().unwrap().manner.down;
    down.store(true, Ordering::SeqCst);
    let ask = [
        "works",
        "ask",
        "w1",
        "--whom",
        "sam",
        "--note",
        "which one?",
    ];
    let (waiting, _) = served.waiting(WORK, BO, &ask);
    down.store(false, Ordering::SeqCst);
    let (ok, asked) = answer(&waiting.wait_with_output().unwrap());
    assert!(ok, "{asked:#}");
    assert_eq!(commits(), before + 1);
    let work = served.ok(WORK, ADA, &["works", "get", "w1"]);
    assert_eq!(work["events"], 2, "{work:#}");
}

#[test]
fn works_movein_12_a_file_with_one_wrong_line_brings_in_nothing_and_a_backup_keeps_the_repository_closed(
) {
    let place = Place::new();
    place.create_closed(WORK);
    let records = place.records(WORK);
    let mut spoken = held("w2", 3);
    spoken["originQuote"] = json!("do it");
    let (ok, report) = place.import(&[held("w1", 7), spoken], &[]);
    assert!(!ok);
    assert_eq!(problems(&report), [(2, "originQuote")], "{report:#}");
    assert_eq!(place.records(WORK), records);
    let (ok, missing) = place.operator(&[
        "import-works",
        "--repository",
        WORK,
        "--input",
        "/nowhere/works.ndjson",
    ]);
    assert!(
        !ok && missing.to_string().contains("WORK_FILE_INVALID"),
        "{missing:#}"
    );

    let out = place.folder("backup").display().to_string();
    place.done(&["backup", "--out", &out]);
    place.aside(WORK, "work");
    let restored = place.done(&["restore", "--repository", WORK, "--from", &out]);
    assert_eq!(restored["closed"], true);
    let (ok, preview) = place.import(&[held("w1", 7), held("w2", 3)], &["--dry-run"]);
    assert!(ok, "{preview:#}");
    let counts = (&preview["data"]["added"], &preview["data"]["same"]);
    assert_eq!(
        counts,
        (&json!(2), &json!(0)),
        "nothing of the file is there"
    );
    let served = place.serve();
    served.no(WORK, ADA, &["works", "list"], "UPSTREAM_UNAVAILABLE");
}

#[test]
fn works_movein_13_a_repository_set_aside_and_made_anew_has_nothing_of_the_one_before() {
    let place = Place::new();
    place.create_closed(WORK);
    place.done(&["create", "--repository", OTHER]);
    let (ok, first) = place.import(&[held("w1", 7), held("w2", 3)], &[]);
    assert!(ok, "{first:#}");
    place.done(&["open", "--repository", WORK]);
    let served = place.serve();
    let elsewhere = ["works", "open", "directive:9", "--for-repository", "none"];
    let other = served.ok(OTHER, ADA, &elsewhere);
    let other = other["id"].as_str().unwrap();
    let later = place.write("draft", "saved after the first import");
    served.ok(WORK, BO, &["works", "save", "w1", "--file", &later]);
    served.ok(
        WORK,
        ADA,
        &["works", "take-over", "w2", "--reason", "bo is away"],
    );

    let before = place.records(WORK);
    place.aside(WORK, "work");
    place.create_closed(WORK);
    // the other tool went on: the second work has another holder, a third one came
    let mut second = held("w2", 5);
    second["holder"]["session"] = json!("another-session");
    let (ok, report) = place.import(&[held("w1", 7), second, held("w3", 1)], &[]);
    assert!(ok && report["data"]["added"] == 3, "{report:#}");
    // meanwhile the others are written to
    let draft = place.write("other", "of another repository");
    served.ok(OTHER, ADA, &["works", "save", other, "--file", &draft]);
    place.done(&["open", "--repository", WORK]);

    assert_eq!(
        ids(&served.ok(WORK, ADA, &["works", "list"])),
        ["w1", "w2", "w3"]
    );
    let get = |id| served.ok(WORK, ADA, &["works", "get", id]);
    assert_eq!(get("w1")["draft"]["text"], "the draft of w1\n");
    let holder = &get("w2")["holder"];
    assert_eq!(
        (&holder["actor"], &holder["session"], &holder["number"]),
        (&json!("bo"), &json!("another-session"), &json!(5))
    );
    let kept = served.ok(OTHER, ADA, &["works", "get", other]);
    assert_eq!(kept["draft"]["text"], "of another repository");
    assert_eq!(kept["holder"]["actor"], ADA.0);
    let aside = place.folder("aside").join("work");
    let kept = git(&aside, &["rev-parse", "refs/canon/records"]);
    assert_eq!(kept, before, "the folder that was set aside is as it was");
}

/// canon behind a script that stops an import after canon wrote its records and before the server hears of it.
fn held_after_the_records(place: &mut Place) -> PathBuf {
    let tools = place.folder("tools");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = works-import ] && [ -e '{0}/hold' ]; then\n  '{1}' \"$@\"\n  touch '{0}/reached'\n  while [ -e '{0}/hold' ]; do sleep 0.05; done\n  exit 0\nfi\nexec '{1}' \"$@\"\n",
        tools.display(),
        canon_binary().display()
    );
    let canon = tools.join("canon");
    fs::write(&canon, script).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(&canon, runs).unwrap();
    place.canon = canon;
    tools
}

#[test]
fn works_movein_14_an_import_that_is_killed_leaves_nothing_and_the_next_one_brings_all() {
    let mut place = Place::new();
    let tools = held_after_the_records(&mut place);
    place.create_closed(WORK);
    let records = place.records(WORK);
    let lines = [held("w1", 7), held("w2", 3)];
    fs::write(tools.join("hold"), "").unwrap();
    let file = place.file(&lines);
    let mut import = place
        .command(&["import-works", "--repository", WORK, "--input", &file])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let since = Instant::now();
    while !tools.join("reached").exists() {
        assert!(since.elapsed() < Duration::from_secs(60), "canon never ran");
        std::thread::sleep(Duration::from_millis(20));
    }
    import.kill().unwrap();
    import.wait().unwrap();
    fs::remove_file(tools.join("hold")).unwrap();
    assert_eq!(place.records(WORK), records);
    let (ok, preview) = place.import(&lines, &["--dry-run"]);
    assert!(ok, "{preview:#}");
    let counted = |answer: &Value| {
        let data = &answer["data"];
        (data["added"].clone(), data["same"].clone())
    };
    assert_eq!(counted(&preview), (json!(2), json!(0)));
    let (_, report) = place.import(&lines, &[]);
    assert_eq!(counted(&report), (json!(2), json!(0)), "{report:#}");
    let (_, again) = place.import(&lines, &[]);
    assert_eq!(counted(&again), (json!(0), json!(2)), "{again:#}");
}

/// With the records on a git host the repository goes there when it is made, and a file of works is one commit there.
#[test]
fn works_movein_15_a_repository_without_code_lives_on_a_git_host_and_comes_back_from_it() {
    let place = Place::hosted();
    let bare = place.folder("records/acme-work.git");
    let commits = |bare: &Path| git(bare, &["rev-list", "--count", "main"]);
    place.create_closed(WORK);
    let made: u32 = commits(&bare).trim().parse().unwrap();
    let (ok, report) = place.import(&[held("w1", 7), held("w2", 3)], &[]);
    assert!(ok, "{report:#}");
    assert_eq!(commits(&bare).trim(), (made + 1).to_string());
    place.done(&["open", "--repository", WORK]);
    // while the host has it, no second one is made beside it
    place.aside(WORK, "work");
    let refusal = place.refused(&["create", "--repository", WORK, "--closed"]);
    assert!(refusal.to_string().contains("git host"), "{refusal}");

    // the whole volume, with the database that knows who holds what
    fs::remove_dir_all(place.folder("data")).unwrap();
    let served = place.serve();
    let since = Instant::now();
    let work = loop {
        let answer = served.say(WORK, ADA, &["works", "get", "w1"]);
        if answer["ok"] == true {
            break answer["data"].clone();
        }
        // like every repository on a git host, it is not read until the server has fetched it
        assert_eq!(
            answer["error"]["code"], "UPSTREAM_UNAVAILABLE",
            "{answer:#}"
        );
        assert!(since.elapsed() < Duration::from_secs(60), "{answer:#}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let second = served.ok(WORK, ADA, &["works", "get", "w2"]);
    for (work, number) in [(work, 7), (second, 3)] {
        let holder = &work["holder"];
        assert_eq!(
            (&holder["actor"], &holder["session"], &holder["number"]),
            (&json!(BO.0), &json!(BO.1), &json!(number)),
            "{work:#}"
        );
    }
    let open = [
        "works",
        "open",
        "design#login",
        "--for-repository",
        ELSEWHERE,
    ];
    served.ok(WORK, ADA, &open);
}

/// A server on an empty volume whose git host has the records of [`WORK`], a repository it made and opened before.
fn lost_volume() -> Place {
    let place = Place::hosted();
    place.create_closed(WORK);
    let (ok, report) = place.import(&[held("w1", 7)], &[]);
    assert!(ok, "{report:#}");
    place.done(&["open", "--repository", WORK]);
    fs::remove_dir_all(place.folder("data")).unwrap();
    place
}

#[test]
fn server_host_37_an_empty_volume_answers_that_the_records_are_being_fetched_until_they_are_there()
{
    let place = lost_volume();
    let stalled = &place.host.as_ref().unwrap().manner.stalled;
    stalled.store(true, Ordering::SeqCst);
    let served = place.serve();
    for args in [
        &["status"][..],
        &["texts", "get", "canon.yaml"],
        &["works", "list"],
    ] {
        let answer = served.say(WORK, ADA, args);
        let error = &answer["error"];
        assert_eq!(
            error["code"], "UPSTREAM_UNAVAILABLE",
            "{args:?}: {answer:#}"
        );
        assert_eq!(error["reason"], "RECORDS_FETCHING", "{args:?}: {answer:#}");
        assert_eq!(error["retryable"], true, "{args:?}: {answer:#}");
        assert!(!error.to_string().contains("import"), "{answer:#}");
    }
    // as while a repository moves in: a call about a hold waits, and an opening is kept on its machine
    let (claim, said) = served.waiting(WORK, ADA, &TAKE);
    assert!(said.contains("fetching the records"), "{said}");
    let open = [
        "works",
        "open",
        "design#login",
        "--for-repository",
        ELSEWHERE,
    ];
    let kept = served.say(WORK, BO, &open);
    assert!(kept.to_string().contains("not open yet"), "{kept:#}");
    stalled.store(false, Ordering::SeqCst);
    let (ok, taken) = answer(&claim.wait_with_output().unwrap());
    assert!(ok, "{taken:#}");
    let works = served.ok(WORK, BO, &["works", "list"]);
    assert!(works.to_string().contains("design#login"), "{works:#}");
}

#[test]
fn server_host_38_a_fetch_that_fails_says_so_and_a_name_the_settings_lack_stays_unknown() {
    let place = lost_volume();
    let down = &place.host.as_ref().unwrap().manner.down;
    down.store(true, Ordering::SeqCst);
    let served = place.serve();
    let since = Instant::now();
    loop {
        let answer = served.say(WORK, ADA, &["status"]);
        let error = &answer["error"];
        assert_eq!(error["code"], "UPSTREAM_UNAVAILABLE", "{answer:#}");
        assert_eq!(error["retryable"], true, "{answer:#}");
        assert!(!error.to_string().contains("import"), "{answer:#}");
        if error["reason"] == "RECORDS_FETCH_FAILED" {
            break;
        }
        assert!(since.elapsed() < Duration::from_secs(60), "{answer:#}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let (mut claim, said) = served.waiting(WORK, ADA, &TAKE);
    assert!(said.contains("could not fetch the records"), "{said}");
    claim.kill().unwrap();
    claim.wait().unwrap();
    let open = [
        "works",
        "open",
        "design#login",
        "--for-repository",
        ELSEWHERE,
    ];
    let kept = served.say(WORK, BO, &open);
    assert!(kept.to_string().contains("not open yet"), "{kept:#}");
    // the settings have it, but not under `records.repositories`: nothing is fetched for it
    let refusal = served.no(OTHER, ADA, &["status"], "REPOSITORY_NOT_FOUND");
    assert!(
        refusal["hint"].to_string().contains("canon-server restore"),
        "{refusal:#}"
    );
}
