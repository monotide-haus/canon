//! The canon client against the server itself: both binaries of this build, a repository moved in, and empty folders that hold
//! nothing before and after.

#[path = "support/fixture.rs"]
mod fixture;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use canon_server::code::{Code, Source, Sources};
use canon_server::import::{import, Request};
use canon_server::run::Repository;
use canon_server::store::Store;
use fixture::{canon, canon_binary, git, Fixture, CHANGE, FINDINGS, REPOSITORY};
use serde_json::{json, Value};

/// `canon-server serve` over the fixture's repository, stopped when it is dropped.
struct Server {
    child: Child,
    url: String,
    token: String,
    fixture: Fixture,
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
            "url: http://127.0.0.1:1\ndata: {}\ncanon: {}\nowners: [{{name: acme, code: mirror}}]\n\
             mirror: {{url: \"http://127.0.0.1:9\", usernameFile: {}, tokenFile: {}}}\n",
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
    let mut child = Command::new(binary)
        .args(["serve", "--listen", "127.0.0.1:0", "--config"])
        .arg(&settings)
        .stderr(Stdio::piped())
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
    Server {
        child,
        url: format!("http://{}", started["listen"].as_str().unwrap()),
        token,
        fixture,
        log: kept,
    }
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
    server.child.kill().unwrap();
    server.child.wait().unwrap();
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
fn server_client_19_a_delegated_approval_is_judged_on_the_server_as_in_local_mode() {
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
        println!("## {step}: canon {} (as {role} {actor}, session {session})\n   server: {}\n   local:  {}\n   says:   {}",
            args.join(" "), told(&theirs), told(&ours), theirs.1["error"]["message"].as_str().unwrap_or("done"));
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
    let author = ("orchestrator", "plan", "plan-9");
    both(
        "the author's actor approves",
        author,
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
    assert!(!shown["data"]["body"]
        .as_str()
        .unwrap()
        .contains("Approved:"));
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
    assert!(logged()
        .iter()
        .all(|line| line.contains("\"caller\":\"host-a\"")));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}
