//! The canon client against the server itself: both binaries of this build, a repository moved in, and empty folders that hold
//! nothing before and after.

#[path = "support/fixture.rs"]
mod fixture;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;

use canon_server::code::{Code, Source, Sources};
use canon_server::import::{import, Request};
use canon_server::run::Repository;
use canon_server::store::Store;
use fixture::{canon_binary, Fixture, CHANGE, FINDINGS, REPOSITORY};
use serde_json::Value;

/// `canon-server serve` over the fixture's repository, stopped when it is dropped.
struct Server {
    child: Child,
    url: String,
    token: String,
    fixture: Fixture,
}

impl Drop for Server {
    fn drop(&mut self) {
        // it may have ended already
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> Server {
    let fixture = Fixture::new();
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
    std::thread::spawn(move || std::io::copy(&mut log, &mut std::io::sink()));
    Server {
        child,
        url: format!("http://{}", started["listen"].as_str().unwrap()),
        token,
        fixture,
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
