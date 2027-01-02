//! The canon client against the server itself: both binaries of this build, a repository moved in, and empty folders that hold
//! nothing before and after.

#[path = "../../canon-cli/tests/support/before_0631.rs"]
mod before_0631;
#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/issuer.rs"]
mod issuer;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use canon_model::paths;
use canon_server::code::{Code, Source, Sources};
use canon_server::import::{Request, import};
use canon_server::run::{Records as _, Repository, Writer};
use canon_server::store::Store;
use fixture::{CHANGE, FINDINGS, Fixture, REPOSITORY, canon, canon_binary, files, git};
use serde_json::{Value, json};

/// `canon-server serve` over the fixture's repository, stopped when it is dropped.
struct Server {
    child: Child,
    url: String,
    token: String,
    fixture: Fixture,
    settings: PathBuf,
    /// What the server wrote to its log.
    log: Arc<Mutex<String>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        // it may have ended already
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> Server {
    serve(Fixture::new())
}

/// The server over the repository of `fixture`, moved in as its `main` is now.
fn serve(fixture: Fixture) -> Server {
    serve_as(fixture, "http://127.0.0.1:1", "", &own_address())
}

/// [`serve`], at `listen`, with `url` as its own address and `more` settings.
fn serve_as(fixture: Fixture, url: &str, more: &str, listen: &str) -> Server {
    let data = fixture.scratch("data");
    let store = Arc::new(Store::open(&data).unwrap());
    let source = Source {
        base: format!("file://{}", fixture.hosts().display()),
        credentials: None,
        proves_absence: false,
    };
    let sources: Sources = BTreeMap::from([("acme".to_string(), source)]);
    let code = Code::new(Arc::clone(&store), sources);
    let widget = Repository::parse(REPOSITORY).unwrap();
    let request = Request {
        canon: &canon_binary(),
        ..Request::default()
    };
    import(&store, &code, &widget, &request).unwrap();

    let scratch = fixture.scratch("settings");
    fs::write(scratch.join("name"), "reader").unwrap();
    fs::write(scratch.join("secret"), "mirror-secret").unwrap();
    let settings = scratch.join("server.yaml");
    fs::write(
        &settings,
        format!(
            "url: {url}\ndata: {}\ncanon: {}\nowners: [{{name: acme, code: mirror}}]\n\
             mirror: {{url: \"http://127.0.0.1:9\", usernameFile: {}, tokenFile: {}}}\n{more}",
            data.display(),
            canon_binary().display(),
            scratch.join("name").display(),
            scratch.join("secret").display(),
        ),
    )
    .unwrap();
    let binary = Path::new(env!("CARGO_BIN_EXE_canon-server"));
    let made = Command::new(binary)
        .args(["tokens", "create", "--name", "host-a"])
        .args(["--repositories", REPOSITORY, "--config"])
        .arg(&settings)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&made.stdout).unwrap();
    let token = report["data"]["token"].as_str().unwrap().to_string();
    let (child, listen, log) = listening(&settings, listen);
    Server {
        child,
        url: format!("http://{listen}"),
        token,
        fixture,
        settings,
        log,
    }
}

/// A free port on an address of this server alone, so that nobody takes the port while the server is away.
fn own_address() -> String {
    static STARTED: AtomicU8 = AtomicU8::new(0);
    // only Linux answers on all of 127.0.0.0/8 without being told
    if !cfg!(target_os = "linux") {
        return "127.0.0.1:0".to_string();
    }
    let [.., high, low] = std::process::id().to_be_bytes();
    let nth = STARTED.fetch_add(1, Ordering::Relaxed);
    format!("127.{}.{high}.{low}:0", 1 + nth)
}

/// Starts the server at `listen`: its process, its address and what it writes to its log.
fn listening(settings: &Path, listen: &str) -> (Child, String, Arc<Mutex<String>>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_canon-server"))
        .args(["serve", "--listen", listen, "--config"])
        .arg(settings)
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let mut log = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    log.read_line(&mut line).unwrap();
    let started: Value = serde_json::from_str(&line).unwrap();
    // the server writes a line for each request: somebody has to read them
    let kept = Arc::new(Mutex::new(String::new()));
    let lines = Arc::clone(&kept);
    std::thread::spawn(move || {
        for line in log.lines().map_while(Result::ok) {
            let mut kept = lines.lock().unwrap();
            kept.push_str(&line);
            kept.push('\n');
        }
    });
    let listen = started["listen"].as_str().unwrap().to_string();
    (child, listen, kept)
}

impl Server {
    /// `canon <args>` in the empty folder `dir` as `actor` in `role`, with nothing on `PATH`.
    fn canon(&self, dir: &Path, (role, actor): (&str, &str), args: &[&str]) -> Output {
        self.command(dir)
            .args(args)
            .env("CANON_ROLE", role)
            .env("CANON_ACTOR", actor)
            .env("CANON_SESSION", format!("{actor}-2"))
            .output()
            .unwrap()
    }

    fn command(&self, dir: &Path) -> Command {
        let home = self.fixture.scratch("home");
        let mut command = Command::new(canon_binary());
        command
            .current_dir(dir)
            .env_clear()
            .env("PATH", home.join("no-programs"))
            .env("HOME", &home)
            .env("CANON_SERVER", &self.url)
            .env("CANON_REPOSITORY", REPOSITORY);
        command
    }

    /// Kills the server with the children it has, so that its address is free. A child that is just being started holds the
    /// server's socket until it becomes the program it is to run, and outlives the server.
    fn stop(&mut self) {
        let group = self.child.id().to_string();
        let killed = Command::new("kill")
            .args(["-KILL", "--", &format!("-{group}")])
            .status()
            .unwrap();
        assert!(killed.success());
        self.child.wait().unwrap();
        let is_alive = || {
            let all = Command::new("ps")
                .args(["-A", "-o", "pgid=,stat="])
                .output()
                .unwrap();
            assert!(all.status.success(), "{}", said(&all));
            said(&all).lines().any(|line| {
                let (of, state) = line.trim().split_once(' ').unwrap();
                of == group && !state.trim_start().starts_with('Z')
            })
        };
        while is_alive() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Starts the server again where it was.
    fn start_again(&mut self) {
        let listen = self.url.strip_prefix("http://").unwrap();
        (self.child, _, self.log) = listening(&self.settings, listen);
    }

    fn login(&self, dir: &Path) {
        let mut child = self
            .command(dir)
            .args(["login", "--token-stdin"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(self.token.as_bytes()).unwrap();
        drop(pipe);
        assert!(child.wait().unwrap().success());
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.fixture.scratch(name)
    }
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

const REVIEWER: (&str, &str) = ("reviewer", "rev");
const LEAD: (&str, &str) = ("orchestrator", "lead");

#[test]
fn server_client_01_a_review_written_in_one_empty_folder_is_read_in_another_by_the_real_server() {
    let mut server = start();
    let (here, there) = (server.folder("here"), server.folder("there"));
    server.login(&here);
    let review = [
        "reviews",
        "scenario",
        "auth.sign-in.01",
        "--actor",
        "rev",
        "--review-outcome",
        "signed",
        "--original-spec-ref",
        "read-in-another-folder",
        "--rev",
        &server.fixture.reviewed,
        "--json",
    ];
    let wrote = server.canon(&here, REVIEWER, &review);
    assert!(wrote.status.success(), "{}", said(&wrote));
    let query = ["query", "--kind", "review", "--json"];
    let read = server.canon(&there, LEAD, &query);
    assert!(read.status.success(), "{}", said(&read));
    assert!(
        said(&read).contains("read-in-another-folder"),
        "{}",
        said(&read)
    );

    // a file of this machine goes with the command
    let log = server.folder("elsewhere").join("run.log");
    fs::write(&log, "passed").unwrap();
    let evidence = [
        "evidence",
        "add",
        "--scenario",
        "auth.sign-in.02",
        "--class",
        "test-run",
        "--ref",
        "ci:2",
        "--rev",
        &server.fixture.reviewed,
        "--artifact",
        log.to_str().unwrap(),
        "--json",
    ];
    let added = server.canon(&here, ("implementer", "impl"), &evidence);
    assert!(added.status.success(), "{}", said(&added));

    let text = server.canon(&there, LEAD, &["briefs", "get", CHANGE]);
    assert!(text.status.success(), "{}", said(&text));
    assert!(said(&text).contains(CHANGE), "{}", said(&text));
    for dir in [&here, &there] {
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0, "{}", dir.display());
    }

    // a stopped server is one clear refusal, and nothing here stands in for it
    server.stop();
    let gone = server.canon(&there, LEAD, &query);
    assert_eq!(gone.status.code(), Some(2), "{}", said(&gone));
    assert!(
        said(&gone).contains("REMOTE_UNAVAILABLE"),
        "{}",
        said(&gone)
    );
}

/// What canon takes as an option only travels in the request's query: a list's `--limit`, `--cursor` and `--all`, and a
/// destructive command's `--commit --plan-digest`.
#[test]
fn server_front_23_the_client_pages_a_list_and_commits_a_previewed_command() {
    let server = start();
    let dir = server.folder("pages");
    server.login(&dir);
    let answered = |args: &[&str]| -> Value {
        let out = server.canon(&dir, LEAD, args);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let list = ["findings", "list", "--change", CHANGE, "--json"];
    let first = answered(&[&list[..], &["--limit=1"]].concat());
    let cursor = first["meta"]["page"]["nextCursor"].as_str().unwrap();
    let cursor = format!("--cursor={cursor}");
    let second = answered(&[&list[..], &["--limit=1", &cursor]].concat());
    assert_ne!(second["data"]["items"], first["data"]["items"]);
    let all = answered(&[&list[..], &["--all"]].concat());
    assert_eq!(
        all["data"]["items"].as_array().map(Vec::len),
        Some(FINDINGS)
    );

    let preview = answered(&["ledger", "compact", "--json"]);
    assert_eq!(preview["data"]["committed"], false, "{preview}");
    let digest = preview["data"]["planDigest"].as_str().unwrap();
    let commit = ["ledger", "compact", "--commit", "--plan-digest", digest];
    let committed = answered(&[&commit[..], &["--json"]].concat());
    assert_eq!(committed["data"]["committed"], true, "{committed}");
}

/// The feature file of the surface `many-<n>`, about 6 KiB: 420 of them are more than 2 MB.
fn many(n: usize) -> String {
    let by = r#"# canon: {"schema":1,"at":"2026-10-12T00:00:00Z","actor":{"agent_id":"canon"}}"#;
    format!(
        "Feature: many {n}\n  {by}\n\n  {by}\n  @auth.many-{n:03}.01\n  Scenario: One\n    When it is read\n    Then it is whole\n{}",
        "  # a line of a feature\n".repeat(230)
    )
}

#[test]
fn server_front_31_the_client_reads_420_texts_in_one_request() {
    let server = serve(Fixture::with(|work, reviewed| {
        fixture::records(work, reviewed);
        let area = work.join(".canon/specs/kind=feature/area=auth");
        for n in 0..420 {
            fs::write(area.join(format!("many-{n:03}.feature")), many(n)).unwrap();
        }
    }));
    let dir = server.folder("many");
    server.login(&dir);
    let answered = |args: &[&str]| -> Value {
        let out = server.canon(&dir, LEAD, args);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let listed = answered(&["texts", "list", "--all", "--json"]);
    let ids: Vec<&str> = listed["data"]["texts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|text| text["id"].as_str())
        .filter(|id| id.contains("many-"))
        .rev()
        .collect();
    assert_eq!(ids.len(), 420);
    let asked: Vec<Value> = ids.iter().map(|id| json!({"id": id})).collect();
    fs::write(dir.join("ids.json"), json!(asked).to_string()).unwrap();

    let read = answered(&["texts", "get", "--input", "ids.json", "--json"]);
    let texts = read["data"]["texts"].as_array().unwrap();
    assert_eq!(texts.len(), ids.len());
    // asked from the last file to the first
    for ((text, id), n) in texts.iter().zip(&ids).zip((0..420).rev()) {
        assert_eq!((&text["id"], &text["body"]), (&json!(id), &json!(many(n))));
    }
    let requests = |log: &str| log.matches("\"operation\":\"texts.get\"").count();
    let since = std::time::Instant::now();
    while requests(&server.log.lock().unwrap()) == 0 {
        assert!(since.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(requests(&server.log.lock().unwrap()), 1);
}

/// The change whose delegated approval is tried in every way, and one more for the reviewer's own session.
const DELEGATED: &str = "sign-out-page";
const BY_REVIEWER: &str = "sign-out-link";

/// Who calls: the role, the actor and the session.
type Who = (&'static str, &'static str, &'static str);

const APPROVER: Who = ("orchestrator", "lead", "lead-2");

/// The fixture whose approved policy lets the orchestrator approve a brief after a clean plan review, and two more changes
/// with a brief by `plan` in the session `plan-1` that nobody reviewed.
fn delegating() -> Fixture {
    let fixture = Fixture::new();
    let work = fixture.work();
    let run = |operation: &str, role: &str, actor: &str, input: Value| {
        let (code, answer) = canon(&work, &[], operation, role, actor, &input);
        assert_eq!(code, 0, "canon {operation} {input}: {answer}");
    };
    let brief = |change: &str| work.join(format!(".canon/changes/{change}/brief.md"));
    let text: String = fs::read_to_string(brief(CHANGE))
        .unwrap()
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("Approved:"))
        .collect();
    let subject = json!({"id": "sign-out", "domain": "auth", "title": "Sign out"});
    run("subjects.create", "planner", "plan", subject);
    for change in [DELEGATED, BY_REVIEWER] {
        let made = json!({"id": change, "subject": "sign-out", "title": change, "actor": "plan"});
        run("changes.create", "planner", "plan", made);
        fs::write(brief(change), &text).unwrap();
        run("briefs.attribute", "planner", "plan", json!({"id": change}));
    }
    let policy = work.join(".canon/policy.yaml");
    let entry = "\ndelegation:\n  - approver: sam\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";
    let text = fs::read_to_string(&policy).unwrap() + entry;
    fs::write(&policy, text).unwrap();
    let approval =
        json!({"approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:9"});
    run("policy.approve", "orchestrator", "lead", approval);
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "canon: a delegation"]);
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
    fixture
}

/// A delegated approval is taken from an agent's token when and only when the same call is taken in local mode: after a plan
/// review by somebody who neither wrote the brief nor approves it, in another session than the approving one, and for the
/// delegated role alone. Each step runs on the
/// server from an empty folder, and in a checkout of the same commit.
#[test]
fn a_delegated_approval_is_judged_on_the_server_as_in_local_mode() {
    let server = serve(delegating());
    let dir = server.folder("nothing");
    server.login(&dir);
    let twin = server.folder("twins").join("widget");
    let copied = Command::new("cp")
        .arg("-a")
        .args([&server.fixture.work(), &twin])
        .status()
        .unwrap();
    assert!(copied.success());

    let mut wrong = Vec::new();
    let mut both = |step: &str, (role, actor, session): Who, args: &[&str], expected: &str| {
        let caller = |command: &mut Command| {
            let out = command
                .args(args)
                .arg("--json")
                .env("CANON_ROLE", role)
                .env("CANON_ACTOR", actor)
                .env("CANON_SESSION", session)
                .output()
                .unwrap();
            let answer: Value =
                serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", said(&out)));
            (out.status.code(), answer)
        };
        let theirs = caller(&mut server.command(&dir));
        let mut command = server.command(&twin);
        command
            .env_remove("CANON_SERVER")
            .env_remove("CANON_REPOSITORY")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default());
        let ours = caller(&mut command);
        let told = |(exit, answer): &(Option<i32>, Value)| {
            let part = |name: &str| answer["error"][name].as_str().unwrap_or("-").to_string();
            format!(
                "exit {} {} {} {}",
                exit.unwrap_or(-1),
                part("code"),
                part("reason"),
                part("field")
            )
        };
        println!(
            "## {step}: canon {} (as {role} {actor}, session {session})\n   server: {}\n   local:  {}\n   says:   {}",
            args.join(" "),
            told(&theirs),
            told(&ours),
            theirs.1["error"]["message"].as_str().unwrap_or("done")
        );
        if told(&theirs) != told(&ours) {
            wrong.push(format!("{step}: the server and local mode differ"));
        }
        if !told(&theirs).contains(expected) {
            wrong.push(format!("{step}: not {expected}"));
        }
        theirs.1
    };
    let approve = |change: &'static str, role: &'static str| {
        ["briefs", "approve", change, "--delegated", "--as", role]
    };
    // a review takes `--actor` in local mode; the client of a server would fill it from `CANON_ACTOR`
    let review = |change: &'static str, round: &'static str| {
        let verdict = ["--actor", "rev", "--round", round, "--verdict", "approve"];
        [&["reviews", "brief", change][..], &verdict].concat()
    };
    // a review that names no digest takes the text its session was shown
    let show = |change: &'static str| ["briefs", "get", change, "--body"];
    let call = approve(DELEGATED, "orchestrator");

    both("no review", APPROVER, &call, "NO_REVIEW");
    let author_distinct = ("orchestrator", "plan", "plan-9");
    both(
        "the author's actor in another session is independent",
        author_distinct,
        &call,
        "NO_REVIEW",
    );
    let author_same = ("orchestrator", "plan", "plan-1");
    both(
        "the author's actor in the author's session approves",
        author_same,
        &call,
        "SELF_APPROVAL",
    );
    let author = ("orchestrator", "lead", "plan-1");
    both(
        "the author's session approves",
        author,
        &call,
        "SELF_APPROVAL",
    );
    let own = ("reviewer", "rev", "plan-1");
    both(
        "the author's session reads the brief",
        own,
        &show(DELEGATED),
        "exit 0",
    );
    both(
        "a review in the author's session",
        own,
        &review(DELEGATED, "1"),
        "exit 0",
    );
    both("only that review", APPROVER, &call, "SELF_REVIEW");
    let other = ("reviewer", "rev", "rev-2");
    both(
        "another session reads the brief",
        other,
        &show(DELEGATED),
        "exit 0",
    );
    both(
        "an independent review",
        other,
        &review(DELEGATED, "2"),
        "exit 0",
    );
    for role in ["planner", "implementer", "reviewer"] {
        let who = (role, "lead", "lead-2");
        both("another role", who, &approve(DELEGATED, role), "NO_GRANT");
    }
    let reviewer = ("orchestrator", "rev", "rev-2");
    both("the reviewer approves", reviewer, &call, "SAME_ACTOR");
    let stale = format!("{DELEGATED}=sha256:{}", "0".repeat(64));
    let with_digest = |digest| [&call[..], &["--digest", digest]].concat();
    both(
        "the digest of another text",
        APPROVER,
        &with_digest(&stale),
        "exit 2",
    );
    let show = show(DELEGATED);
    let shown = both("the brief", APPROVER, &show, "exit 0");
    assert!(
        !shown["data"]["body"]
            .as_str()
            .unwrap()
            .contains("Approved:")
    );
    let digest = shown["data"]["digest"].as_str().unwrap();
    let digest = format!("{DELEGATED}={digest}");
    both(
        "the delegated approval",
        APPROVER,
        &with_digest(&digest),
        "exit 0",
    );

    let shown = both("the approved brief", APPROVER, &show, "exit 0");
    let body = shown["data"]["body"].as_str().unwrap().to_string();
    let line = body.lines().find(|line| line.starts_with("Approved:"));
    println!("## the brief's line\n{}", line.unwrap_or("none"));
    let folder = server.folder("data").join("repos").join(REPOSITORY);
    let history = ["log", "-1", "--format=%an%n%B", "refs/canon/records"];
    let commit = git(&folder, &history);
    println!("## the commit of the records\n{commit}");
    let query = ["query", "--kind", "change_state", "--all"];
    let states = both("the records", APPROVER, &query, "exit 0");
    println!("## change_state\n{}", states["data"]["records"]);

    // the reviewer's session under another actor's name is the reviewer still
    both(
        "the other brief is read",
        other,
        &["briefs", "get", BY_REVIEWER, "--body"],
        "exit 0",
    );
    both(
        "a review of the other brief",
        other,
        &review(BY_REVIEWER, "1"),
        "exit 0",
    );
    let renamed = ("orchestrator", "lead", "rev-2");
    let call = approve(BY_REVIEWER, "orchestrator");
    both(
        "the reviewer's session, another actor",
        renamed,
        &call,
        "DELEGATION_REQUIRED SAME_SESSION /session",
    );

    let mut nobody = server.command(&dir);
    nobody.args(["briefs", "approve", BY_REVIEWER, "--delegated", "--json"]);
    let nobody = nobody.env("CANON_ACTOR", "lead").output().unwrap();
    println!("## no role\n{}", said(&nobody));

    let logged = || -> Vec<String> {
        let log = server.log.lock().unwrap();
        let of = |line: &&str| line.contains("\"briefs.approve\"");
        log.lines().filter(of).map(str::to_string).collect()
    };
    // the log is read by a thread of its own
    for _ in 0..100 {
        if logged().len() >= 12 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    println!(
        "## the server's log of briefs.approve\n{}",
        logged().join("\n")
    );

    assert_eq!(wrong, Vec::<String>::new());
    let line = line.expect("the brief says who approved it");
    assert!(
        line.starts_with("Approved: sam ")
            && line.contains("(delegated to orchestrator lead under"),
        "{line}"
    );
    for trailer in [
        "Canon-Token: host-a",
        "Canon-Actor: lead",
        "Canon-Session: lead-2",
    ] {
        assert!(commit.contains(trailer), "{commit}");
    }
    // no role: the client refuses the arguments as local mode does, and sends nothing
    assert!(
        said(&nobody).contains("\"field\":\"/delegated\""),
        "{}",
        said(&nobody)
    );
    assert!(
        logged()
            .iter()
            .all(|line| line.contains("\"caller\":\"host-a\""))
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

// ---------------------------------------------------------------- works while the server is away

/// An agent on a machine: the actor, the session, and the home folder that stands for the machine.
#[derive(Clone, Copy)]
struct Agent {
    actor: &'static str,
    session: &'static str,
    machine: &'static str,
}

const ADA: Agent = Agent {
    actor: "ada",
    session: "ada-1",
    machine: "one",
};
/// Beside Ada on her machine.
const CY: Agent = Agent {
    actor: "cy",
    session: "cy-1",
    machine: "one",
};
const BO: Agent = Agent {
    actor: "bo",
    session: "bo-1",
    machine: "two",
};
const ITEM: &str = "standing#tests";

impl Server {
    /// The server, with its token on both machines.
    fn with_machines() -> Server {
        let server = start();
        for agent in [ADA, BO] {
            let mut child = server
                .works(agent, &["login", "--token-stdin"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let mut pipe = child.stdin.take().unwrap();
            pipe.write_all(server.token.as_bytes()).unwrap();
            drop(pipe);
            assert!(child.wait().unwrap().success());
        }
        server
    }

    fn home(&self, agent: Agent) -> PathBuf {
        self.fixture.scratch("machines").join(agent.machine)
    }

    fn works(&self, agent: Agent, args: &[&str]) -> Command {
        let home = self.home(agent);
        fs::create_dir_all(&home).unwrap();
        let mut command = self.command(&home);
        command
            .args(args)
            .env("HOME", &home)
            .env("CANON_ROLE", "implementer")
            .env("CANON_ACTOR", agent.actor)
            .env("CANON_SESSION", agent.session);
        command
    }

    /// The exit status and the envelope of `canon works <args> --json`.
    fn say(&self, agent: Agent, args: &[&str]) -> (Option<i32>, Value) {
        let args = [&["works"], args, &["--json"]].concat();
        let out = self.works(agent, &args).output().unwrap();
        let envelope = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("{args:?}: {}", said(&out)));
        (out.status.code(), envelope)
    }

    fn done(&self, agent: Agent, args: &[&str]) -> Value {
        let (code, envelope) = self.say(agent, args);
        assert_eq!(code, Some(0), "{args:?}: {envelope:#}");
        envelope
    }

    fn refused(&self, agent: Agent, args: &[&str], code: &str) -> Value {
        let (exit, envelope) = self.say(agent, args);
        assert_eq!(envelope["error"]["code"], code, "{args:?}: {envelope:#}");
        assert_eq!(exit, Some(2), "{envelope:#}");
        envelope
    }

    /// Starts `canon works <args> --json`, and comes back once it said that it waits for the server, with what it said.
    fn waiting(&self, agent: Agent, args: &[&str]) -> (Waiting, String) {
        let args = [&["works"], args, &["--json"]].concat();
        let mut child = self
            .works(agent, &args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut says = BufReader::new(child.stderr.take().unwrap());
        let mut notice = String::new();
        says.read_line(&mut notice).unwrap();
        assert!(notice.contains("canon tries again for"), "{notice}");
        (Waiting { child, says }, notice)
    }

    fn mine(&self, agent: Agent) -> Value {
        self.done(agent, &["list", "--mine"])
    }

    fn draft(&self, name: &str, text: &str) -> String {
        let path = self.folder("drafts").join(name);
        fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    /// The folders of what the machine of `agent` keeps.
    fn kept(&self, agent: Agent) -> Vec<PathBuf> {
        let state = self.home(agent).join(".local/state/canon/works");
        let folders = |dir: PathBuf| -> Vec<PathBuf> {
            fs::read_dir(dir)
                .into_iter()
                .flatten()
                .map(|entry| entry.unwrap().path())
                .collect()
        };
        folders(state)
            .into_iter()
            .flat_map(|shelf| folders(shelf.join("kept")))
            .filter(|call| call.join("call.json").is_file())
            .collect()
    }
}

/// The messages of the warnings with `code`.
fn warned<'a>(envelope: &'a Value, code: &str) -> Vec<&'a str> {
    envelope["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|warning| warning["code"] == code)
        .map(|warning| warning["message"].as_str().unwrap())
        .collect()
}

/// The id of the one opening that `list`, an answer without the server, says is kept.
fn kept_opening(list: &Value) -> String {
    let told = warned(list, "WORK_KEPT")[0];
    let (_, id) = told.split_once("the opening of ").unwrap();
    id.split(' ').next().unwrap().to_string()
}

fn ids(works: &Value) -> Vec<&str> {
    let works = works.as_array().unwrap();
    works
        .iter()
        .map(|work| work["id"].as_str().unwrap())
        .collect()
}

#[test]
fn works_hold_06_a_work_written_down_without_the_server_opens_once() {
    let mut server = Server::with_machines();
    server.stop();
    let open = ["open", ITEM, "--title", "Written down"];
    let away = server.refused(ADA, &open, "REMOTE_UNAVAILABLE");
    let message = away["error"]["message"].as_str().unwrap();
    assert!(message.contains("is not open yet"), "{message}");
    // it is kept, and seen without the server; the same command keeps it no second time
    let list = server.refused(ADA, &["list", "--mine"], "REMOTE_UNAVAILABLE");
    assert_eq!(warned(&list, "WORK_KEPT").len(), 1, "{list:#}");
    server.refused(ADA, &open, "REMOTE_UNAVAILABLE");
    let kept = server.kept(ADA);
    assert_eq!(kept.len(), 1);
    let copy = server.folder("copies").join("call");
    let copied = |from: &Path, to: &Path| {
        let done = Command::new("cp").arg("-a").args([from, to]).status();
        assert!(done.unwrap().success());
    };
    copied(&kept[0], &copy);

    server.start_again();
    let list = server.mine(ADA);
    let id = ids(&list["data"]["works"])[0].to_string();
    assert!(message.contains(&id), "{message}");
    assert_eq!(warned(&list, "WORK_KEPT_SENT").len(), 1, "{list:#}");
    assert_eq!(list["data"].get("kept"), None, "{list:#}");
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());

    // sent, and killed before it was forgotten
    copied(&copy, &kept[0]);
    let list = server.mine(ADA);
    assert_eq!(ids(&list["data"]["works"]), [id.as_str()]);
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
    let all = server.done(BO, &["list"]);
    assert_eq!(ids(&all["data"]["works"]), [id.as_str()]);
    let work = server.done(BO, &["get", &id]);
    assert_eq!(work["data"]["events"], 1, "{work:#}");
    assert_eq!(work["data"]["holder"]["actor"], "ada");
}

#[test]
fn the_request_log_says_whether_a_read_of_a_work_was_kept() {
    let server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap();
    // a question of its own: the client of the holder took a copy of the work, without its events, when it opened it
    let events = ["get", id, "--events"];
    assert_eq!(server.done(BO, &events), server.done(BO, &events));
    server.done(BO, &["list"]);

    // a line is written before its answer is sent, and read from the pipe a moment later
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let requests = loop {
        let requests: Vec<Value> = server
            .log
            .lock()
            .unwrap()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|line| line["event"] == "request")
            .collect();
        if requests
            .iter()
            .any(|line| line["operation"] == "works.list")
        {
            break requests;
        }
        assert!(std::time::Instant::now() < deadline, "{requests:?}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let of = |operation: &str| -> Vec<Option<bool>> {
        requests
            .iter()
            .filter(|line| line["operation"] == operation)
            .map(|line| line.get("kept").and_then(Value::as_bool))
            .collect()
    };
    // the copy first, then the same question twice
    assert_eq!(of("works.get"), [Some(false), Some(false), Some(true)]);
    // what is not kept says nothing of it
    assert_eq!(of("works.list"), [None]);
    assert_eq!(of("works.open"), [None]);
}

#[test]
fn works_hold_07_a_draft_that_comes_too_late_stays_on_the_machine() {
    let mut server = Server::with_machines();
    // a person reads the answer: the number of the hold is known from it as well
    let opened = server
        .works(ADA, &["works", "open", ITEM])
        .output()
        .unwrap();
    let opened = said(&opened);
    let id = opened.split_whitespace().nth(1).unwrap().to_string();
    let mine = server.draft("ada.md", "what ada found");
    server.stop();
    let away = server.refused(ADA, &["save", &id, "--file", &mine], "REMOTE_UNAVAILABLE");
    let message = away["error"]["message"].as_str().unwrap();
    assert!(message.contains("the draft is kept"), "{message}");

    server.start_again();
    server.done(BO, &["take-over", &id, "--reason", "ada is away"]);
    let theirs = server.draft("bo.md", "what bo found");
    server.done(BO, &["save", &id, "--file", &theirs]);
    // the caller's own copy may be gone
    fs::remove_file(&mine).unwrap();
    let list = server.mine(ADA);
    let kept = &list["data"]["kept"][0];
    assert_eq!(kept["refused"]["code"], "WORK_HOLD_STALE", "{list:#}");
    let again = kept["again"].as_str().unwrap();
    assert!(again.contains("--number=1"), "{again}");
    let place = kept["place"].as_str().unwrap();
    assert_eq!(fs::read_to_string(place).unwrap(), "what ada found");
    let told = warned(&list, "WORK_KEPT_REFUSED");
    assert!(told.len() == 1 && told[0].contains(place), "{list:#}");
    // the refused run was the one that told of the take-over
    assert_eq!(warned(&list, "WORK_TAKEN_OVER").len(), 1, "{list:#}");
    let work = server.done(BO, &["get", &id]);
    assert_eq!(work["data"]["draft"]["text"], "what bo found", "{work:#}");

    // it is not sent again by itself, is said once, and goes when it is given up
    let list = server.mine(ADA);
    assert_eq!(warned(&list, "WORK_KEPT_REFUSED").len(), 0, "{list:#}");
    let name = list["data"]["kept"][0]["id"].as_str().unwrap();
    let gone = server.done(ADA, &["withdraw", name, "--reason", "bo has it"]);
    assert_eq!(gone["data"].get("event"), None, "{gone:#}");
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
    let work = server.done(BO, &["get", &id]);
    assert_eq!(work["data"]["state"], "open", "{work:#}");
}

/// The same for a draft of a person who reads the answers: what was told stands on standard error, before the refusal.
#[test]
fn a_refused_kept_draft_of_a_person_passes_on_what_was_told_and_not_the_refusal() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap();
    let mine = server.draft("ada.md", "what ada found");
    server.stop();
    let save = ["works", "save", id, "--file", &mine];
    let away = server.works(ADA, &save).output().unwrap();
    assert!(said(&away).contains("the draft is kept"), "{}", said(&away));
    server.start_again();
    server.done(BO, &["take-over", id, "--reason", "ada is away"]);
    let list = server.mine(ADA);
    let told = warned(&list, "WORK_TAKEN_OVER");
    assert!(
        told.len() == 1 && told[0].starts_with("bo took over the work "),
        "{list:#}"
    );
}

/// The read with which the client keeps a copy is not what tells the claimer of a changed item.
#[test]
fn a_claim_through_a_server_says_that_an_item_of_the_work_changed() {
    let server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap();
    server.done(ADA, &["release", id]);
    let mark = [
        "items",
        "mark",
        ITEM,
        "changed",
        "--decision",
        "#1",
        "--json",
    ];
    let marked = server.works(ADA, &mark).output().unwrap();
    assert!(marked.status.success(), "{}", said(&marked));
    let claimed = server.done(BO, &["claim", id]);
    assert_eq!(
        warned(&claimed, "WORK_ITEM_CHANGED").len(),
        1,
        "{claimed:#}"
    );
}

/// A draft that is refused while its holder waits for the answer stays as well.
#[test]
fn a_late_draft_that_is_refused_at_once_names_its_place() {
    let server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap();
    server.done(BO, &["take-over", id, "--reason", "ada is away"]);
    let mine = server.draft("ada.md", "what ada found");
    let refusal = server.refused(ADA, &["save", id, "--file", &mine], "WORK_HOLD_STALE");
    let told = warned(&refusal, "WORK_KEPT_REFUSED");
    let kept = server.kept(ADA);
    assert_eq!(kept.len(), 1);
    assert!(told[0].contains(kept[0].to_str().unwrap()), "{told:?}");
    // a mistake in the call is no draft that came too late
    server.refused(ADA, &["save", "nothing", "--file", &mine], "WORK_NOT_FOUND");
    assert_eq!(server.kept(ADA), kept);
}

#[test]
fn a_client_killed_before_it_sent_a_draft_has_it_and_sends_it_later() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    server.stop();
    // takes the connection and never answers, so the client gets no further than its first request, the file
    let silent = std::net::TcpListener::bind(server.url.strip_prefix("http://").unwrap()).unwrap();
    let draft = server.draft("ada.md", "written before the kill");
    let mut client = server
        .works(ADA, &["works", "save", &id, "--file", &draft])
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (socket, _) = silent.accept().unwrap();
    client.kill().unwrap();
    client.wait().unwrap();
    assert_eq!(server.kept(ADA).len(), 1);
    fs::remove_file(&draft).unwrap();
    drop((socket, silent));

    server.start_again();
    let work = server.done(ADA, &["get", &id]);
    let text = &work["data"]["draft"]["text"];
    assert_eq!(text, "written before the kill", "{work:#}");
    assert_eq!(warned(&work, "WORK_KEPT_SENT").len(), 1, "{work:#}");
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
}

/// The older draft is on its way in another process while the newer one is saved, and then gets no answer.
#[test]
fn an_older_draft_is_not_sent_over_a_newer_one() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    server.stop();
    let older = server.draft("older.md", "the older text");
    server.refused(ADA, &["save", &id, "--file", &older], "REMOTE_UNAVAILABLE");
    let kept = server.kept(ADA).remove(0);
    let turns = kept.parent().unwrap().with_file_name("turns");
    let turn = fs::File::open(turns.join(kept.file_name().unwrap())).unwrap();
    turn.lock().unwrap();
    server.start_again();
    // a draft that is refused for a mistake takes nothing's place
    let newer = server.draft("newer.md", "the newer text");
    let wrong = ["save", &id, "--file", &newer, "--rows", &newer];
    let (code, answer) = server.say(ADA, &wrong);
    assert_eq!(code, Some(2), "{answer:#}");
    assert_eq!(server.kept(ADA), std::slice::from_ref(&kept));
    server.done(ADA, &["save", &id, "--file", &newer]);
    assert_eq!(server.kept(ADA), [kept]);
    drop(turn);

    let work = server.done(ADA, &["get", &id]);
    assert_eq!(work["data"]["draft"]["text"], "the newer text", "{work:#}");
    assert_eq!(warned(&work, "WORK_KEPT_REPLACED").len(), 1, "{work:#}");
    assert_eq!(warned(&work, "WORK_KEPT_SENT").len(), 0, "{work:#}");
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
    // the older text again, on purpose, is a new draft
    server.done(ADA, &["save", &id, "--file", &older]);
    let work = server.done(ADA, &["get", &id]);
    assert_eq!(work["data"]["draft"]["text"], "the older text");
}

/// A draft kept while the server was away outlives a later one that is refused for a mistake.
#[test]
fn a_kept_draft_is_not_lost_to_a_later_one_with_a_mistake() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    server.stop();
    let first = server.draft("first.md", "the first text");
    server.refused(ADA, &["save", &id, "--file", &first], "REMOTE_UNAVAILABLE");
    server.start_again();
    let (code, answer) = server.say(ADA, &["save", &id, "--file", &first, "--rows", &first]);
    assert_eq!(code, Some(2), "{answer:#}");
    let work = server.done(ADA, &["get", &id]);
    assert_eq!(work["data"]["draft"]["text"], "the first text", "{work:#}");
}

#[test]
fn two_sessions_on_one_machine_each_open_their_own_work_once() {
    let mut server = Server::with_machines();
    server.stop();
    server.refused(ADA, &["open", ITEM], "REMOTE_UNAVAILABLE");
    server.refused(CY, &["open", "standing#issues"], "REMOTE_UNAVAILABLE");
    assert_eq!(server.kept(ADA).len(), 2);
    server.start_again();
    // both at once: what one of them sends the other leaves alone
    std::thread::scope(|scope| {
        for agent in [ADA, CY, ADA, CY] {
            let server = &server;
            scope.spawn(move || server.done(agent, &["list"]));
        }
    });
    let all = server.done(BO, &["list"]);
    assert_eq!(all["data"]["works"].as_array().unwrap().len(), 2, "{all:#}");
    for (agent, item) in [(ADA, ITEM), (CY, "standing#issues")] {
        let mine = server.mine(agent);
        let works = mine["data"]["works"].as_array().unwrap();
        assert_eq!(works.len(), 1, "{mine:#}");
        assert_eq!(works[0]["about"], json!([item]));
        assert_eq!(works[0]["holder"]["session"], agent.session);
    }
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
}

/// What a call of one session finds out about a kept call of another one is said to that other one.
#[test]
fn a_kept_opening_that_meets_an_open_work_waits_for_its_answer() {
    let mut server = Server::with_machines();
    let first = server.done(BO, &["open", ITEM]);
    let first = first["data"]["id"].as_str().unwrap().to_string();
    server.stop();
    server.refused(ADA, &["open", ITEM], "REMOTE_UNAVAILABLE");
    let list = server.refused(ADA, &["list", "--mine"], "REMOTE_UNAVAILABLE");
    let id = kept_opening(&list);
    let draft = server.draft("ada.md", "begun while away");
    server.refused(ADA, &["save", &id, "--file", &draft], "REMOTE_UNAVAILABLE");

    server.start_again();
    let other = server.done(CY, &["list"]);
    assert_eq!(warned(&other, "WORK_KEPT_REFUSED").len(), 0, "{other:#}");
    let list = server.mine(ADA);
    assert_eq!(warned(&list, "WORK_KEPT_REFUSED").len(), 1, "{list:#}");
    let kept = &list["data"]["kept"];
    assert_eq!(kept[0]["id"], id.as_str(), "{list:#}");
    assert_eq!(kept[0]["refused"]["code"], "WORK_ANSWER_REQUIRED");
    assert!(
        kept[0]["again"]
            .as_str()
            .unwrap()
            .contains(&format!("--work={id}"))
    );
    // the draft waits for the opening, and is no refused one
    assert_eq!(kept[1]["operation"], "works.save", "{list:#}");
    assert_eq!(kept[1].get("refused"), None, "{list:#}");

    let answer = format!("separately:{first}");
    let reason = "bo tests another thing";
    let opened = server.done(
        ADA,
        &[
            "open", ITEM, "--work", &id, "--answer", &answer, "--reason", reason,
        ],
    );
    assert_eq!(opened["data"]["id"], id.as_str());
    assert_eq!(warned(&opened, "WORK_KEPT_SENT").len(), 1, "{opened:#}");
    let work = server.done(ADA, &["get", &id]);
    assert_eq!(work["data"]["draft"]["text"], "begun while away");
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
}

/// A call that waits for the server, and what it says further.
struct Waiting {
    child: Child,
    says: BufReader<std::process::ChildStderr>,
}

/// The end of a call that waited; it said so once.
fn ended(mut waiting: Waiting) -> Value {
    let mut further = String::new();
    waiting.says.read_to_string(&mut further).unwrap();
    assert!(!further.contains("tries again"), "{further}");
    let out = waiting.child.wait_with_output().unwrap();
    assert!(out.status.success(), "{further}{}", said(&out));
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn works_movein_16_a_claim_and_a_hand_over_wait_for_the_server_and_are_recorded_once() {
    let mut server = Server::with_machines();
    let id_of = |opened: Value| opened["data"]["id"].as_str().unwrap().to_string();
    let handed = id_of(server.done(ADA, &["open", ITEM]));
    let claimed = id_of(server.done(ADA, &["open", "standing#issues"]));
    server.done(ADA, &["release", &claimed]);
    let brief = server.draft("brief.md", "go on here");
    server.stop();
    let (claim, first) = server.waiting(BO, &["claim", &claimed]);
    let hand = ["hand", &handed, "--receiver", "bo", "--file", &brief];
    let (hand, notice) = server.waiting(ADA, &hand);
    for notice in [first, notice] {
        assert!(notice.contains("5 min"), "{notice}");
    }
    server.start_again();
    assert_eq!(ended(claim)["data"]["hold"], 2);
    assert_eq!(ended(hand)["data"]["id"], handed.as_str());
    let work = server.done(BO, &["get", &handed]);
    assert_eq!(work["data"]["events"], 2, "{work:#}");
    assert_eq!(work["data"]["brief"]["text"], "go on here", "{work:#}");
    let work = server.done(BO, &["get", &claimed]);
    assert_eq!(work["data"]["holder"]["number"], 2, "{work:#}");
}

/// The server has a newer canon than its records, until whoever runs it moves them.
#[test]
fn works_movein_17_a_claim_waits_while_the_server_migrates_its_records() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    server.done(ADA, &["release", &id]);
    server.stop();
    let store = Store::open(&server.folder("data")).unwrap();
    let writer = Writer {
        token: "host-a",
        actor: "rev",
        session: "rev-1",
        call: "",
    };
    let digest8 = |bytes: &[u8]| {
        let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
        let first = &hash.as_ref()[..4];
        first.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    let widget = Repository::parse(REPOSITORY).unwrap();
    let mut older = |folder: &canon_server::run::Folder<'_>| {
        before_0631::take_apart(&folder.path.join(".canon"), digest8);
        true
    };
    store
        .write(
            &widget,
            &server.fixture.main,
            &writer,
            "findings.create",
            &[],
            &mut older,
        )
        .unwrap();
    drop(store);
    server.start_again();
    let (claim, notice) = server.waiting(BO, &["claim", &id]);
    assert!(notice.contains("migrates its records"), "{notice}");
    let moved = Command::new(env!("CARGO_BIN_EXE_canon-server"))
        .args(["migrate", "--repository", REPOSITORY, "--config"])
        .arg(&server.settings)
        .output()
        .unwrap();
    assert!(moved.status.success(), "{}", said(&moved));
    assert_eq!(ended(claim)["data"]["hold"], 2);
}

#[test]
fn works_movein_18_a_claim_that_waited_long_enough_fails_and_leaves_nothing() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    server.done(ADA, &["release", &id]);
    server.stop();
    let claim = |more: &[&str]| {
        let out = server
            .works(BO, &[&["works", "claim", &id, "--json"], more].concat())
            .env("CANON_TEST_SERVER_PATIENCE_MS", "3000")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{}", said(&out));
        said(&out)
    };
    let since = std::time::Instant::now();
    let waited = claim(&[]);
    let lasted = since.elapsed().as_secs();
    assert!(
        waited.contains("REMOTE_UNAVAILABLE")
            && waited.contains("canon tries again for 3 s")
            && waited.contains("canon tried again for"),
        "{waited}"
    );
    // it said 3 s; without the setting of this test it would be 5 minutes
    assert!((3..60).contains(&lasted), "{lasted} s: {waited}");
    let hasty = claim(&["--no-wait"]);
    assert!(
        hasty.contains("REMOTE_UNAVAILABLE") && !hasty.contains("again for"),
        "{hasty}"
    );
    server.start_again();
    let work = server.done(ADA, &["get", &id]);
    assert_eq!(work["data"].get("holder"), None, "{work:#}");
}

/// What the machine keeps of the work goes first in each try.
#[test]
fn works_movein_19_a_waiting_call_does_not_come_before_the_opening_of_its_work() {
    let mut server = Server::with_machines();
    server.stop();
    server.refused(ADA, &["open", ITEM], "REMOTE_UNAVAILABLE");
    let id = kept_opening(&server.refused(ADA, &["list", "--mine"], "REMOTE_UNAVAILABLE"));
    let (ask, _) = server.waiting(ADA, &["ask", &id, "--whom", "sam", "--note", "which one?"]);
    server.start_again();
    ended(ask);
    let work = server.done(ADA, &["get", &id]);
    assert_eq!(work["data"]["events"], 2, "{work:#}");
    assert_eq!(work["data"]["waits"][0]["on"], "sam", "{work:#}");
}

#[test]
fn works_movein_20_a_work_that_is_held_is_read_without_the_server_as_it_was_saved_last() {
    let mut server = Server::with_machines();
    let opened = server.done(ADA, &["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    let draft = server.draft("ada.md", "what ada found");
    let saved = server.done(ADA, &["save", &id, "--file", &draft]);
    let there = server.done(ADA, &["get", &id]);
    server.stop();
    let mut copy = server.done(ADA, &["get", &id]);
    let told = warned(&copy, "WORK_COPY");
    assert_eq!(told.len(), 1, "{copy:#}");
    let (_, since) = told[0].split_once(", from ").unwrap();
    let since = since.split(": ").next().unwrap();
    // both are written alike, so the later one is the greater text
    let saved = saved["data"]["at"].as_str().unwrap();
    assert!(
        since.len() == saved.len() && since >= saved,
        "{since} {saved}"
    );
    // the time of the last call of the holder moves with each of them
    let mut there = there["data"].clone();
    for work in [&mut there, &mut copy["data"]] {
        work["holder"].as_object_mut().unwrap().remove("seen");
    }
    assert_eq!(copy["data"], there);
    let text = server.works(ADA, &["works", "get", &id]).output().unwrap();
    assert!(
        text.status.success() && said(&text).contains("what ada found"),
        "{}",
        said(&text)
    );
    // it is the holder's own, and it has no events
    server.refused(CY, &["get", &id], "REMOTE_UNAVAILABLE");
    server.refused(ADA, &["get", &id, "--events"], "REMOTE_UNAVAILABLE");
    let newer = server.draft("newer.md", "found later");
    server.refused(ADA, &["save", &id, "--file", &newer], "REMOTE_UNAVAILABLE");
    let copy = server.done(ADA, &["get", &id]);
    assert_eq!(warned(&copy, "WORK_KEPT").len(), 1, "{copy:#}");

    server.start_again();
    server.done(ADA, &["release", &id]);
    server.stop();
    server.refused(ADA, &["get", &id], "REMOTE_UNAVAILABLE");
}

#[test]
fn a_kept_opening_is_given_up_without_the_server() {
    let mut server = Server::with_machines();
    server.stop();
    server.refused(ADA, &["open", ITEM], "REMOTE_UNAVAILABLE");
    let list = server.refused(ADA, &["list", "--mine"], "REMOTE_UNAVAILABLE");
    let id = kept_opening(&list);
    server.done(ADA, &["withdraw", &id, "--reason", "not needed"]);
    assert_eq!(server.kept(ADA), Vec::<PathBuf>::new());
    server.start_again();
    let all = server.done(BO, &["list"]);
    assert_eq!(all["data"]["works"], json!([]));
}

#[test]
fn without_a_server_nothing_is_kept_outside_the_folder() {
    let server = Server::with_machines();
    let out = server
        .works(ADA, &["works", "open", ITEM, "--json"])
        .current_dir(server.fixture.work())
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env_remove("CANON_SERVER")
        .env_remove("CANON_REPOSITORY")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", said(&out));
    assert!(!server.home(ADA).join(".local/state/canon/works").exists());
}

/// The refusal of `out` as an exit status 2 naming `code`.
fn assert_refused(out: &Output, code: &str) {
    assert_eq!(out.status.code(), Some(2), "{}", said(out));
    assert!(said(out).contains(code), "not {code}: {}", said(out));
}

#[test]
fn remote_release051_12_a_write_is_refused_without_a_server_credential_or_write_access() {
    let mut server = start();
    let dir = server.folder("refused");
    let reviewed = server.fixture.reviewed.clone();
    let review = [
        "reviews",
        "scenario",
        "auth.sign-in.01",
        "--actor",
        "rev",
        "--review-outcome",
        "signed",
        "--original-spec-ref",
        "never-recorded",
        "--rev",
        &reviewed,
        "--json",
    ];
    assert_refused(
        &server.canon(&dir, REVIEWER, &review),
        "AUTHENTICATION_REQUIRED",
    );

    let made = Command::new(env!("CARGO_BIN_EXE_canon-server"))
        .args(["tokens", "create", "--name", "reader", "--read-only"])
        .args(["--repositories", REPOSITORY, "--config"])
        .arg(&server.settings)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&made.stdout).unwrap();
    server.token = report["data"]["token"].as_str().unwrap().to_string();
    server.login(&dir);
    assert_refused(&server.canon(&dir, REVIEWER, &review), "OWNER_DENIED");
    let watch = ["ingest-records", "--watch", "--json"];
    assert_refused(
        &server.canon(&dir, LEAD, &watch),
        "REMOTE_OPERATION_UNSUPPORTED",
    );
    let kept = server.canon(&dir, LEAD, &["query", "--kind", "review", "--json"]);
    assert!(kept.status.success(), "{}", said(&kept));
    assert!(!said(&kept).contains("never-recorded"), "{}", said(&kept));

    server.stop();
    assert_refused(&server.canon(&dir, REVIEWER, &review), "REMOTE_UNAVAILABLE");
    assert_refused(
        &server.canon(&dir, LEAD, &["gate", "check", "--json"]),
        "REMOTE_UNAVAILABLE",
    );
    let hook = |advisory: &str| {
        Command::new("/bin/sh")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../canon-gate/scripts/canon-gate-pre-commit.sh"
            ))
            .current_dir(&dir)
            .env_clear()
            .env("PATH", canon_binary().parent().unwrap())
            .env("HOME", server.fixture.scratch("home"))
            .env("CANON_SERVER", &server.url)
            .env("CANON_REPOSITORY", REPOSITORY)
            .env("CANON_GATE_ADVISORY", advisory)
            .output()
            .unwrap()
    };
    for (advisory, passes) in [("1", true), ("0", false)] {
        let ran = hook(advisory);
        assert_eq!(ran.status.success(), passes, "{advisory}: {}", said(&ran));
        assert!(said(&ran).contains("REMOTE_UNAVAILABLE"), "{}", said(&ran));
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{}", dir.display());
}

#[test]
fn remote_release051_29_a_folder_of_a_server_refuses_migrate_and_no_file_changes() {
    let server = start();
    let dir = server.folder("old");
    server.login(&dir);
    fs::create_dir_all(dir.join(".canon")).unwrap();
    fs::write(
        dir.join(".gitignore"),
        format!("{}\n", paths::LEGACY_PROGRESS_DB_GITIGNORE),
    )
    .unwrap();
    fs::write(
        dir.join(paths::LEGACY_PROGRESS_DB),
        "an old progress database",
    )
    .unwrap();
    let before = files(&dir, |_| true);
    for command in ["migrate", "migrate-revert"] {
        assert_refused(
            &server.canon(&dir, LEAD, &[command, "--json"]),
            "REMOTE_OPERATION_UNSUPPORTED",
        );
        assert_eq!(files(&dir, |_| true), before, "{command}");
    }
}

#[test]
fn server_workload_01_a_pod_claims_saves_and_hands_a_work_with_its_token_file_alone() {
    // the platform's published keys
    let key = issuer::Key::new("k1");
    let platform = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let iss = format!("http://{}", platform.server_addr());
    let jwks = key.jwks().to_string();
    std::thread::spawn(move || {
        for request in platform.incoming_requests() {
            let _ = request.respond(tiny_http::Response::from_string(jwks.clone()));
        }
    });
    // the token's audience is the server's own address, so it is chosen before the server starts
    let free = std::net::TcpListener::bind(own_address()).unwrap();
    let listen = free.local_addr().unwrap().to_string();
    drop(free);
    let url = format!("http://{listen}");
    let settings = format!(
        "workloadIssuers: [{{issuer: \"{iss}\", jwksUrl: \"{iss}/jwks\", \
         allow: [{{namespace: sandboxes, repositories: [{REPOSITORY}]}}]}}]\n"
    );
    let server = serve_as(Fixture::new(), &url, &settings, &listen);
    let token = server.folder("platform").join("token");
    let claims = issuer::pod_claims(&iss, &url, "sandboxes", "worker-1");
    fs::write(&token, format!("{}\n", key.sign(&claims))).unwrap();

    let pod = |args: &[&str]| -> Value {
        let args = [&["works"], args, &["--json"]].concat();
        let out = server
            .works(ADA, &args)
            .env("CANON_TOKEN_FILE", &token)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", said(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let opened = pod(&["open", ITEM]);
    let id = opened["data"]["id"].as_str().unwrap().to_string();
    pod(&["release", &id]);
    pod(&["claim", &id]);
    let draft = server.draft("draft.md", "what the pod found");
    pod(&["save", &id, "--file", &draft]);
    let brief = server.draft("brief.md", "go on here");
    pod(&["hand", &id, "--receiver", "bo", "--file", &brief]);
    assert_eq!(pod(&["get", &id])["data"]["brief"]["text"], "go on here");

    let folder = Store::open(&server.fixture.scratch("data"))
        .unwrap()
        .folder(&Repository::parse(REPOSITORY).unwrap())
        .unwrap();
    let history = git(
        &folder,
        &["log", canon_server::run::RECORDS_REF, "--format=%B"],
    );
    assert!(
        history.contains("Canon-Token: pod:sandboxes/worker-1"),
        "{history}"
    );
}

/// The fixture whose settings name a workflow folder; its code holds a schema, `schemas/receipt.json`.
fn with_workflows() -> Fixture {
    Fixture::with(|work, reviewed| {
        fixture::records(work, reviewed);
        let settings = work.join("canon.yaml");
        let configured = fs::read_to_string(&settings).unwrap();
        fs::write(
            &settings,
            format!("{configured}\nworkflows:\n  root: workflows\n"),
        )
        .unwrap();
        for (path, body) in [
            ("workflows/.gitkeep", ""),
            ("schemas/receipt.json", "{\"type\": \"object\"}\n"),
        ] {
            let file = work.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, body).unwrap();
        }
    })
}

/// A definition of `delivery@1.0.0` with one step whose evidence is an artifact of `schema`.
fn delivery(schema: &str) -> String {
    format!(
        "schema: workflow/1\nid: delivery\nversion: 1.0.0\ntitle: Delivery\nsteps:\n  - id: review\n    title: Review\n    evidence: {{ required: true, kind: artifact, schema: {schema} }}\n    next: []\n"
    )
}

/// `canon <args> --json` as [`LEAD`] in the empty folder `dir`: whether it succeeded, and the answer.
fn called(server: &Server, dir: &Path, args: &[&str]) -> (bool, Value) {
    let out = server.canon(dir, LEAD, &[args, &["--json"]].concat());
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {}", said(&out)));
    (out.status.success(), body)
}

fn new_text<'a>(id: &'a str, body: &'a str) -> [&'a str; 7] {
    ["texts", "put", id, "--content", body, "--expected", "none"]
}

const DELIVERY_ID: &str = "workflows~delivery~1.0.0.yaml";

#[test]
fn server_ops_17_a_server_takes_a_new_workflow_and_its_schema_and_locks_it() {
    let server = serve(with_workflows());
    let dir = server.folder("workflows");
    server.login(&dir);
    let schema = "{\"type\": \"object\"}\n";
    let (ran, early) = called(
        &server,
        &dir,
        &new_text(".canon~schemas~receipt.json", schema),
    );
    assert_eq!(early["error"]["code"], "TEXT_NOT_FOUND", "{ran}: {early}");

    let definition = delivery(".canon/schemas/receipt.json");
    let (ran, saved) = called(&server, &dir, &new_text(DELIVERY_ID, &definition));
    assert!(ran, "{saved}");
    assert_eq!(
        saved["meta"]["warnings"][0]["code"], "WORKFLOW_SCHEMA_REQUIRED",
        "{saved}"
    );
    let (ran, locked) = called(&server, &dir, &["workflows", "lock"]);
    assert!(!ran, "{locked}");

    let (ran, saved) = called(
        &server,
        &dir,
        &new_text(".canon~schemas~receipt.json", schema),
    );
    assert!(ran, "{saved}");
    assert_eq!(saved["data"]["kind"], "schema", "{saved}");
    let (ran, locked) = called(&server, &dir, &["workflows", "lock"]);
    assert!(ran, "{locked}");
}

#[test]
fn server_ops_18_a_server_saves_no_schema_that_is_a_file_of_the_code() {
    let server = serve(with_workflows());
    let dir = server.folder("code-schema");
    server.login(&dir);
    let definition = delivery("schemas/receipt.json");
    let (ran, saved) = called(&server, &dir, &new_text(DELIVERY_ID, &definition));
    assert!(ran, "{saved}");
    let other = "{\"type\": \"string\"}\n";
    let (ran, refused) = called(&server, &dir, &new_text("schemas~receipt.json", other));
    assert!(!ran, "{refused}");
    assert_eq!(refused["error"]["code"], "TEXT_NOT_FOUND", "{refused}");
    assert!(
        refused["error"]["hint"].to_string().contains("commit"),
        "{refused}"
    );
    let (ran, locked) = called(&server, &dir, &["workflows", "lock"]);
    assert!(ran, "{locked}");
}
