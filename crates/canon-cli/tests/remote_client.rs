//! canon as a client of a canon server (`canon-0-63-server`): a command run in an empty folder with no git on `PATH`, against a
//! server on the loopback interface.
//!
//! The server here is a double of the front of `canon-server`: it speaks the wire format of [`canon_model::server`] over one
//! folder and runs this build's `canon` in it, so what is tested is the client alone.

mod harness;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::collections::{BTreeMap, HashMap};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::process::Output;
use std::sync::{Arc, Mutex};

use canon_model::server::{self, Run};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

const TOKEN: &str = "0123456789abcdef0123456789abcdef01234567";
/// The ref the history of the served records hangs under, as `canon-server` names it to its canon.
const RECORDS_REF: &str = "refs/canon/records";
const REPOSITORY: &str = "acme/widget";

/// What a test makes the server do, and what it saw.
#[derive(Debug, Default)]
struct Script {
    /// The surface the server says it speaks, in place of its own.
    surface: Option<&'static str>,
    /// The `Idempotency-Key` of each operation that arrived, `None` for none.
    keys: Vec<Option<String>>,
    /// The operations that ran.
    ran: Vec<String>,
    /// The names under which uploaded files were put for a run.
    placed: Vec<String>,
    /// What each run printed on its standard output.
    printed: Vec<String>,
    /// The bearer token it takes, in place of the agent token.
    accepts: Option<String>,
    /// A token file it writes this into when it next refuses a bearer.
    renews: Option<(std::path::PathBuf, String)>,
    /// The requests that arrived, and those of them it refused for their bearer.
    seen: usize,
    refused: usize,
}

struct Double {
    url: String,
    script: Arc<Mutex<Script>>,
    /// The served folder.
    folder: std::path::PathBuf,
    /// The commit of the served code.
    commit: String,
    home: TempDir,
    _scratch: TempDir,
    _served: TempDir,
}

fn header(request: &tiny_http::Request, name: &str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|header| header.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str().to_string())
}

fn decode(text: &str) -> String {
    atip::http::decode_segment(text).expect("percent-encoded UTF-8")
}

/// An answer before it is sent: the status and the body.
type Reply = (u16, Value);

fn problem(status: u16, code: &str) -> Reply {
    (
        status,
        json!({"ok": false, "error": {"code": code, "message": format!("the double says {code}"), "refused": true}}),
    )
}

/// The input document of a request: its body, the operands of its path and the control arguments of its query.
fn document(
    body: &[u8],
    route: &atip::http::Route<'_>,
    item: bool,
    query: Option<&str>,
) -> Map<String, Value> {
    let mut document: Map<String, Value> = if body.is_empty() {
        Map::new()
    } else {
        serde_json::from_slice(body).expect("the body is an object")
    };
    if let Some(id) = route.id.as_ref().filter(|_| item) {
        document.insert("id".into(), json!(id));
    }
    if let Some(parent) = &route.parent {
        document.insert("parent".into(), json!(parent));
    }
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        let (name, value) = pair.split_once('=').expect("a pair");
        let value = match name {
            "fields" => json!(value.split(',').map(decode).collect::<Vec<_>>()),
            _ => decode(value)
                .parse::<u64>()
                .map_or_else(|_| json!(decode(value)), |number| json!(number)),
        };
        document.insert(name.to_string(), value);
    }
    document
}

/// The request as the front reads it, and what answers it.
struct Front {
    folder: std::path::PathBuf,
    commit: String,
    home: std::path::PathBuf,
    uploads: HashMap<String, Vec<u8>>,
    answered: HashMap<String, Reply>,
    script: Arc<Mutex<Script>>,
}

impl Front {
    fn answer(&mut self, request: &mut tiny_http::Request) -> Reply {
        {
            let mut script = self.script.lock().unwrap();
            script.seen += 1;
            let accepted = script.accepts.as_deref().unwrap_or(TOKEN);
            if header(request, "Authorization") != Some(format!("Bearer {accepted}")) {
                script.refused += 1;
                if let Some((file, token)) = script.renews.take() {
                    std::fs::write(file, token).unwrap();
                }
                return problem(401, "AUTHENTICATION_REQUIRED");
            }
        }
        let mut body = Vec::new();
        request.as_reader().read_to_end(&mut body).expect("a body");
        let url = request.url().to_string();
        if url.starts_with("/repos/acme/forbidden") {
            return problem(403, "OWNER_DENIED");
        }
        let Some(rest) = url.strip_prefix(&format!("/repos/{REPOSITORY}")) else {
            return problem(404, "REPOSITORY_NOT_FOUND");
        };
        if let Some(sha256) = rest.strip_prefix("/uploads/") {
            assert_eq!(canon_cli::brief_approve::sha256_hex(&body), sha256);
            self.uploads.insert(sha256.to_string(), body);
            return (201, json!({}));
        }
        let key = header(request, "Idempotency-Key");
        self.script.lock().unwrap().keys.push(key.clone());
        if let Some(reply) = key.as_ref().and_then(|key| self.answered.get(key)) {
            return reply.clone();
        }
        let reply = self.run(request, rest, &body);
        if let Some(key) = key {
            self.answered.insert(key, reply.clone());
        }
        reply
    }

    fn run(&self, request: &tiny_http::Request, rest: &str, body: &[u8]) -> Reply {
        let catalog = harness::catalog();
        let (path, query) = rest
            .split_once('?')
            .map_or((rest, None), |(path, query)| (path, Some(query)));
        let route = path
            .strip_prefix(&format!("/{}", server::SURFACE))
            .expect("the surface leads the path");
        let path = format!("/{}{route}", catalog.surface());
        let atip::http::Target::Route(route) = atip::http::resolve(catalog, "", &path) else {
            return problem(404, "OPERATION_NOT_FOUND");
        };
        let method = request.method().to_string();
        let operation = route
            .operation(catalog, &method)
            .unwrap_or_else(|| panic!("{method} {path} is no operation"));
        let id = operation["operation"]
            .as_str()
            .expect("an operation has its id");
        if id == "migrate" {
            return problem(404, "OPERATION_NOT_FOUND");
        }
        if id == "purge" {
            return problem(422, "ROLE_INVALID");
        }
        let input = document(body, &route, catalog.is_item_operation(operation), query);

        let mut placed = Vec::new();
        for file in request.headers().iter().filter(|header| {
            header
                .field
                .as_str()
                .as_str()
                .eq_ignore_ascii_case(server::FILE_HEADER)
        }) {
            let (sha256, name) = file.value.as_str().split_once(' ').expect("two words");
            let name = decode(name);
            let Some(bytes) = self.uploads.get(sha256) else {
                return problem(404, "UPLOAD_NOT_FOUND");
            };
            let target = self.folder.join(&name);
            std::fs::create_dir_all(target.parent().expect("a parent")).unwrap();
            std::fs::write(&target, bytes).unwrap();
            placed.push(target);
            self.script.lock().unwrap().placed.push(name);
        }

        let mut command = hermetic::canon();
        command
            .args(id.split('.'))
            .args(["--repo", "."])
            .current_dir(&self.folder)
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .envs(served_env(&self.commit));
        let sent = self.script.lock().unwrap().placed.clone();
        if !placed.is_empty() {
            let sent: BTreeMap<_, _> = sent[sent.len() - placed.len()..]
                .iter()
                .map(|name| (name, name))
                .collect();
            command.env("CANON_REQUEST_FILES", json!(sent).to_string());
        }
        if !input.is_empty() {
            command.args(["--input", &Value::Object(input).to_string()]);
        }
        if header(request, server::OUTPUT_HEADER).as_deref() == Some("json") {
            command.arg("--json");
        }
        for (name, variable) in [
            (server::ACTOR_HEADER, "CANON_ACTOR"),
            (server::SESSION_HEADER, "CANON_SESSION"),
            (server::SESSION_ORIGIN_HEADER, server::SESSION_ORIGIN_ENV),
            (server::ROLE_HEADER, "CANON_ROLE"),
        ] {
            if let Some(value) = header(request, name) {
                command.env(variable, decode(&value));
            }
        }
        let output = command.output().expect("run canon");
        for file in placed {
            std::fs::remove_file(file).unwrap();
        }
        let run = Run {
            exit: u8::try_from(output.status.code().expect("an exit status")).expect("a small one"),
            stdout: String::from_utf8(output.stdout).expect("text"),
            stderr: String::from_utf8(output.stderr).expect("text"),
        };
        let mut script = self.script.lock().unwrap();
        script.ran.push(id.to_string());
        script.printed.push(run.stdout.clone());
        (200, serde_json::to_value(run).expect("serializes"))
    }
}

/// What `canon-server` tells the canon of every run.
fn served_env(commit: &str) -> [(&'static str, &str); 3] {
    [
        ("CANON_SERVED", "1"),
        ("CANON_CODE_COMMIT", commit),
        ("CANON_RECORDS_REF", RECORDS_REF),
    ]
}

impl Double {
    /// A server that holds the fixture's repository.
    fn start() -> Double {
        let home = TempDir::new().unwrap();
        let served = harness::fixture(home.path());
        let folder = served.path().canonicalize().unwrap();
        harness::git(&folder, &["update-ref", RECORDS_REF, "HEAD"]);
        let commit = harness::git(&folder, &["rev-parse", "HEAD"])
            .trim()
            .to_string();
        let scratch = TempDir::new().unwrap();
        let script = Arc::new(Mutex::new(Script::default()));
        let listener = tiny_http::Server::http("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", listener.server_addr());
        let mut front = Front {
            folder: folder.clone(),
            commit: commit.clone(),
            home: scratch.path().to_path_buf(),
            uploads: HashMap::new(),
            answered: HashMap::new(),
            script: Arc::clone(&script),
        };
        std::thread::spawn(move || {
            for mut request in listener.incoming_requests() {
                let (status, body) = front.answer(&mut request);
                let surface = front.script.lock().unwrap().surface;
                let surface = surface.unwrap_or(server::SURFACE);
                let mut response =
                    tiny_http::Response::from_string(body.to_string()).with_status_code(status);
                for (name, value) in [
                    (server::SURFACE_HEADER, surface),
                    (server::VERSION_HEADER, env!("CARGO_PKG_VERSION")),
                ] {
                    response
                        .add_header(tiny_http::Header::from_bytes(name, value).expect("a header"));
                }
                // a client that went away reads no answer
                let _ = request.respond(response);
            }
        });
        Double {
            url,
            script,
            folder,
            commit,
            home: TempDir::new().unwrap(),
            _scratch: scratch,
            _served: served,
        }
    }

    /// `canon <args>` of a client that is told the server and the repository by its environment, in `dir`.
    fn canon(&self, dir: &Path, args: &[&str]) -> Output {
        client(
            dir,
            self.home.path(),
            args,
            &[
                ("CANON_SERVER", &self.url),
                ("CANON_REPOSITORY", REPOSITORY),
            ],
        )
    }

    fn login(&self) {
        let out = login(self.home.path(), &self.url, TOKEN);
        assert!(out.status.success(), "{}", said(&out));
    }

    /// The same command in local mode, in the served folder.
    fn local(&self, args: &[&str]) -> Output {
        self.local_in(&self.folder, args)
    }

    fn local_in(&self, folder: &Path, args: &[&str]) -> Output {
        hermetic::canon()
            .args(args)
            .args(["--repo", "."])
            .current_dir(folder)
            .env("HOME", self.home.path())
            .env("CANON_ACTOR", "alice")
            .env("CANON_SESSION", "alice-session")
            .output()
            .expect("run canon")
    }
}

/// The address of a network in front of the server at `url` that breaks its first `answers` connections where the answer
/// would begin: the server did its work and the client never hears of it.
fn losing(url: &str, mut answers: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().unwrap());
    let to = url.trim_start_matches("http://").to_string();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let client = client.expect("a connection");
            let server = TcpStream::connect(&to).expect("the server listens");
            let lost = answers > 0;
            answers = answers.saturating_sub(1);
            let (mut asks, mut asked) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            // either side may end the connection first
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut asks, &mut asked);
            });
            std::thread::spawn(move || {
                let _ = if lost {
                    server.peek(&mut [0]).map(|_| 0)
                } else {
                    std::io::copy(&mut &server, &mut &client)
                };
                let _ = client.shutdown(Shutdown::Both);
                let _ = server.shutdown(Shutdown::Both);
            });
        }
    });
    address
}

/// `theirs` printed and ended as `ours`.
fn assert_same(theirs: &Output, ours: &Output, args: &[&str]) {
    assert_eq!(theirs.status.code(), ours.status.code(), "{args:?}");
    for (theirs, ours) in [
        (&theirs.stdout, &ours.stdout),
        (&theirs.stderr, &ours.stderr),
    ] {
        assert_eq!(
            String::from_utf8_lossy(theirs),
            String::from_utf8_lossy(ours),
            "{args:?}"
        );
    }
}

/// `canon <args>` in `dir` with nothing on `PATH`: a client that started git, or any other program, would fail.
fn client(dir: &Path, home: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(dir)
        .env("PATH", home.join("no-programs"))
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_STATE_HOME", home.join(".state"))
        .env("CANON_ACTOR", "alice")
        .env("CANON_SESSION", "alice-session")
        .env_remove("CANON_SERVER")
        .env_remove("CANON_REPOSITORY");
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("run canon")
}

fn login(home: &Path, url: &str, token: &str) -> Output {
    use std::io::Write as _;
    let mut child = hermetic::canon()
        .args(["login", "--server", url, "--token-stdin"])
        .current_dir(home)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run canon");
    child
        .stdin
        .take()
        .expect("piped")
        .write_all(token.as_bytes())
        .expect("the token is read");
    child.wait_with_output().expect("canon ends")
}

fn said(out: &Output) -> String {
    format!(
        "{:?}\n{}{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The exit status and the error code of a refusal in JSON.
fn code(out: &Output) -> (Option<i32>, String) {
    let envelope = harness::document(out);
    (
        out.status.code(),
        envelope["error"]["code"]
            .as_str()
            .unwrap_or_else(|| panic!("no error: {envelope}"))
            .to_string(),
    )
}

fn is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().next().is_none()
}

const REVIEW: &[&str] = &[
    "reviews",
    "scenario",
    "auth.login.01",
    "--actor",
    "alice",
    "--session",
    "reviewer-session",
    "--role",
    "reviewer",
    "--original-spec-ref",
    "docs/prd.md",
];

#[test]
fn server_client_01_a_review_written_in_one_empty_folder_is_read_in_another_without_git() {
    let server = Double::start();
    server.login();
    let (here, there) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let wrote = server.canon(here.path(), &[REVIEW, &["--json"]].concat());
    assert!(wrote.status.success(), "{}", said(&wrote));
    let read = server.canon(there.path(), &["query", "--kind", "review", "--json"]);
    assert!(read.status.success(), "{}", said(&read));
    let found = String::from_utf8_lossy(&read.stdout);
    assert!(
        found.contains("reviewer-session") && found.contains("auth.login.01"),
        "{found}"
    );
    assert!(is_empty(here.path()) && is_empty(there.path()));
    let script = server.script.lock().unwrap();
    let keyed: Vec<bool> = script.keys.iter().map(Option::is_some).collect();
    assert_eq!(keyed, [true, false], "a write carries a key, a read none");
}

/// The reads and refusals people run every day print what they print in the folder itself, byte for byte, and end as they end
/// there. Where local mode names a file or says nothing of a commit, a server's canon words its answer otherwise
/// (`server.client.15`): there the client prints what the server's canon printed.
#[test]
fn server_client_02_a_command_prints_what_it_prints_in_local_mode() {
    let server = Double::start();
    server.login();
    let elsewhere = TempDir::new().unwrap();
    // the served folder's canon run as the server runs it
    let served = |folder: &Path, args: &[&str]| {
        hermetic::canon()
            .args(args)
            .args(["--repo", "."])
            .current_dir(folder)
            .env("HOME", server.home.path())
            .env("CANON_ACTOR", "alice")
            .env("CANON_SESSION", "alice-session")
            .envs(served_env(&server.commit))
            .output()
            .expect("run canon")
    };

    // A read that finds the scenario index behind its feature files brings it up to date and says so, once for each folder:
    // the server's folder and a copy of it start from the same state.
    let (_copy, copy) = harness::copy_of(&server.folder);
    let read = &["subjects", "get", "demo"][..];
    let theirs = server.canon(elsewhere.path(), read);
    assert!(
        String::from_utf8_lossy(&theirs.stderr).contains("refreshed the scenario index"),
        "{}",
        said(&theirs)
    );
    assert_same(&theirs, &server.local_in(&copy, read), read);

    for args in [
        &["changes", "list"][..],
        &["findings", "list", "--change", "add-login"],
        &["findings", "list", "--change", "add-login", "--json"],
        &["scenarios", "list"],
        &["subjects", "get", "demo"],
        &["subjects", "get", "demo", "--json"],
        &["briefs", "check", "add-login"],
        &["workflows", "status", "add-login"],
        &["workflows", "status", "add-login", "--json"],
        &["query", "--kind", "evidence"],
        &["query", "--kind", "evidence", "--json"],
        &[
            "findings",
            "close",
            "add-login_9_9",
            "--disposition",
            "rejected",
        ],
        &[
            "findings",
            "close",
            "add-login_9_9",
            "--disposition",
            "rejected",
            "--json",
        ],
    ] {
        let theirs = server.canon(elsewhere.path(), args);
        assert_same(&theirs, &server.local(args), args);
    }
    for args in [
        &["changes", "list", "--json"][..],
        &["briefs", "get", "add-login"],
        &["briefs", "get", "add-login", "--json"],
        &["briefs", "check", "add-login", "--json"],
        &["status"],
        &["status", "--json"],
        &["gate", "check"],
        &["gate", "check", "--json"],
    ] {
        let theirs = server.canon(elsewhere.path(), args);
        assert_same(&theirs, &served(&server.folder, args), args);
        assert_eq!(
            theirs.status.code(),
            server.local(args).status.code(),
            "{args:?}"
        );
    }
}

/// The actor and the session of each record of `kind` in the served folder, by the record's file; none before the first
/// record of that kind.
fn writers(folder: &Path, kind: &str) -> BTreeMap<String, (String, String)> {
    let ledger = folder.join(".canon/ledger").join(format!("kind={kind}"));
    records::record_files(&ledger)
        .into_iter()
        .map(|path| {
            let record = records::records_in(&path).remove(0);
            let who = |name: &str| {
                record["actor"][name]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            };
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                (who("agent_id"), who("session_id")),
            )
        })
        .collect()
}

/// One operation of each kind: with a required actor, with a session of its own variable, with a default for the actor.
/// None of them reads `CANON_ACTOR` in local mode.
#[test]
fn server_client_14_who_the_environment_names_is_who_writes() {
    let server = Double::start();
    server.login();
    let dir = TempDir::new().unwrap();
    let brief = server.local(&["briefs", "get", "add-login", "--body", "--json"]);
    let digest = harness::document(&brief)["data"]["digest"]
        .as_str()
        .map(|digest| format!("add-login={digest}"))
        .expect("the brief has a digest");
    let finding = |seq: u8| json!({"change": "add-login", "round": 3, "seq": seq, "severity": "note", "summary": "who"});
    let (one, two) = (finding(1).to_string(), finding(2).to_string());
    let batch = json!([finding(3), finding(4)]).to_string();
    let alice = ("alice".to_string(), "alice-session".to_string());
    let bob = ("bob".to_string(), "alice-session".to_string());
    for (kind, args, who) in [
        (
            "review",
            &[
                "reviews",
                "brief",
                "add-login",
                "--round",
                "1",
                "--verdict",
                "revise",
                "--digest",
                &digest,
            ][..],
            vec![&alice],
        ),
        (
            "finding",
            &["findings", "create", "--input", &one][..],
            vec![&alice],
        ),
        (
            "evidence",
            &[
                "evidence",
                "add",
                "--scenario",
                "auth.login.01",
                "--class",
                "test-run",
                "--ref",
                "ci:14",
                "--role",
                "implementer",
            ][..],
            vec![&alice],
        ),
        (
            "subject",
            &[
                "subjects", "create", "--id", "other", "--domain", "auth", "--title", "Other",
            ][..],
            vec![&alice],
        ),
        (
            "finding",
            &["findings", "create", "--input", &batch][..],
            vec![&alice, &alice],
        ),
        (
            "finding",
            &["findings", "create", "--input", &two, "--actor", "bob"][..],
            vec![&bob],
        ),
    ] {
        let before = writers(&server.folder, kind);
        let out = server.canon(dir.path(), args);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        let after = writers(&server.folder, kind);
        let new: Vec<_> = after
            .iter()
            .filter(|(file, _)| !before.contains_key(*file))
            .map(|(_, who)| who)
            .collect();
        assert_eq!(new, who, "{args:?}");
    }

    // nobody is named: refused before anything is sent, with the variable to set
    let ran = server.script.lock().unwrap().ran.len();
    let out = client(
        dir.path(),
        server.home.path(),
        &["findings", "create", "--input", &two, "--json"],
        &[
            ("CANON_SERVER", &server.url),
            ("CANON_REPOSITORY", REPOSITORY),
            ("CANON_ACTOR", ""),
        ],
    );
    let refusal = harness::document(&out);
    assert_eq!(refusal["error"]["field"], "/actor", "{refusal}");
    assert_eq!(refusal["error"]["reason"], "MISSING_ARGUMENT", "{refusal}");
    let hint = refusal["error"]["hint"]["text"].as_str().unwrap();
    assert!(hint.contains("CANON_ACTOR"), "{hint}");
    assert_eq!(server.script.lock().unwrap().ran.len(), ran);
}

const FINDING: &[&str] = &[
    "findings",
    "create",
    "--change",
    "add-login",
    "--round",
    "2",
    "--seq",
    "7",
    "--severity",
    "note",
    "--actor",
    "alice",
    "--summary",
    "Lost once",
];

/// Every attempt of the first run loses its answer. The same command run again sends the same key and is told what happened;
/// run once more after that answer it is a write of its own, which canon judges as in local mode.
#[test]
fn server_client_03_a_command_repeated_after_a_lost_answer_adds_nothing() {
    let mut server = Double::start();
    server.url = losing(&server.url, 3);
    server.login();
    let dir = TempDir::new().unwrap();
    let args = [FINDING, &["--json"]].concat();
    let lost = server.canon(dir.path(), &args);
    assert_eq!(code(&lost), (Some(2), "REMOTE_UNAVAILABLE".into()));
    let message = harness::document(&lost)["error"]["message"].to_string();
    assert!(message.contains("may or may not be recorded"), "{message}");

    let again = server.canon(dir.path(), &args);
    assert!(again.status.success(), "{}", said(&again));
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        server.script.lock().unwrap().printed[0],
        "the first answer"
    );
    let after = server.canon(dir.path(), &args);
    let script = server.script.lock().unwrap();
    assert_eq!(script.ran, ["findings.create", "findings.create"]);
    let keys: Vec<&str> = script
        .keys
        .iter()
        .map(|key| key.as_deref().unwrap())
        .collect();
    assert_eq!(keys.len(), 5, "{}", said(&after));
    assert!(keys[..4].iter().all(|key| *key == keys[0]), "{keys:?}");
    assert_ne!(keys[4], keys[0]);
    drop(script);
    let list = server.canon(
        dir.path(),
        &["findings", "list", "--change", "add-login", "--json"],
    );
    let list = String::from_utf8_lossy(&list.stdout).into_owned();
    assert_eq!(list.matches("Lost once").count(), 1, "{list}");
}

#[test]
fn server_client_04_what_keeps_a_command_from_its_server_has_a_code_of_its_own() {
    let server = Double::start();
    let dir = TempDir::new().unwrap();
    let home = server.home.path();
    let status = &["status", "--json"][..];
    let at = |url: &str, repository: &str| {
        client(
            dir.path(),
            home,
            status,
            &[("CANON_SERVER", url), ("CANON_REPOSITORY", repository)],
        )
    };

    assert_eq!(
        code(&at(&server.url, REPOSITORY)),
        (Some(2), "AUTHENTICATION_REQUIRED".into()),
        "no token is kept"
    );
    assert!(login(home, &server.url, "not-the-token").status.success());
    let wrong = at(&server.url, REPOSITORY);
    assert_eq!(code(&wrong), (Some(2), "AUTHENTICATION_REQUIRED".into()));
    assert!(!said(&wrong).contains("not-the-token"));
    server.login();
    assert_eq!(
        code(&at(&server.url, "acme/gadget")),
        (Some(2), "REPOSITORY_NOT_FOUND".into())
    );
    assert_eq!(
        code(&server.canon(dir.path(), &["migrate", "--json"])),
        (Some(2), "REMOTE_OPERATION_UNSUPPORTED".into())
    );
    let purge = [
        "purge",
        "--kind",
        "run",
        "--before",
        "2020-01-01T00:00:00Z",
        "--json",
    ];
    assert_eq!(
        code(&server.canon(dir.path(), &purge)),
        (Some(2), "ROLE_INVALID".into()),
        "a refusal of the server's own keeps its code"
    );
    let hint = harness::document(&server.canon(dir.path(), &purge))["error"]["hint"].to_string();
    assert!(
        hint.contains("CANON_ROLE") && hint.contains("orchestrator") && hint.contains("--as"),
        "{hint}"
    );
    server.script.lock().unwrap().surface = Some("v9");
    assert_eq!(
        code(&at(&server.url, REPOSITORY)),
        (Some(2), "REMOTE_SERVER_UNSUPPORTED".into())
    );
    // a port that was free a moment ago and that nobody listens on
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    for args in [status, &[FINDING, &["--json"]].concat()] {
        let gone = client(
            dir.path(),
            home,
            args,
            &[
                ("CANON_SERVER", &format!("http://{closed}")),
                ("CANON_REPOSITORY", REPOSITORY),
            ],
        );
        assert_eq!(code(&gone), (Some(2), "REMOTE_UNAVAILABLE".into()));
    }
    let half = client(dir.path(), home, status, &[("CANON_SERVER", &server.url)]);
    assert_eq!(code(&half), (Some(2), "REMOTE_SETTINGS_REQUIRED".into()));
    assert!(is_empty(dir.path()));
}

/// A token as a platform writes one, for `audience`; `name` tells two apart. The client checks no signature.
fn platform_token(audience: Option<&str>, name: &str) -> String {
    use base64::Engine as _;
    let part =
        |value: &Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(value.to_string());
    let mut claims = json!({"sub": name});
    if let Some(audience) = audience {
        claims["aud"] = json!([audience]);
    }
    format!(
        "{}.{}.c2ln{name}",
        part(&json!({"alg": "RS256", "kid": "k1"})),
        part(&claims)
    )
}

/// `canon status` in `dir`, told the server at `url` and the token file `file`.
fn with_token_file(server: &Double, dir: &Path, url: &str, file: &str) -> Output {
    client(
        dir,
        server.home.path(),
        &["status", "--json"],
        &[
            ("CANON_SERVER", url),
            ("CANON_REPOSITORY", REPOSITORY),
            ("CANON_TOKEN_FILE", file),
            // a proxy of the environment is not asked for this machine's own server: nobody listens there
            ("ALL_PROXY", "http://127.0.0.1:9"),
            ("NO_PROXY", ""),
        ],
    )
}

#[test]
fn server_workload_07_the_token_file_is_read_at_each_call_and_a_renewed_token_is_sent_once_more() {
    let server = Double::start();
    // a kept token, which the file takes the place of
    server.login();
    let dir = TempDir::new().unwrap();
    let file = server.home.path().join("platform-token");
    let named = file.display().to_string();
    let [first, second, third] =
        ["first", "second", "third"].map(|name| platform_token(Some(&server.url), name));
    let run = || with_token_file(&server, dir.path(), &server.url, &named);
    let script = || server.script.lock().unwrap();

    std::fs::write(&file, format!("  {first}\n\n")).unwrap();
    script().accepts = Some(first);
    let out = run();
    assert!(out.status.success(), "{}", said(&out));

    // renewed between two calls
    std::fs::write(&file, &second).unwrap();
    script().accepts = Some(second);
    let out = run();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(script().refused, 0);

    // renewed while the call was on its way
    script().accepts = Some(third.clone());
    script().renews = Some((file.clone(), third.clone()));
    let out = run();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(script().refused, 1);

    // refused and not renewed: asked once, and told where the token came from
    script().accepts = Some("another".to_string());
    script().refused = 0;
    let out = run();
    assert_eq!(code(&out), (Some(2), "AUTHENTICATION_REQUIRED".into()));
    assert_eq!(script().refused, 1);
    let told = said(&out);
    assert!(told.contains(&named), "{told}");
    assert!(!told.contains(third.split('.').nth(1).unwrap()), "{told}");

    // a file that is gone bad by the time of the refusal: the request was sent, and the server's answer stands
    script().renews = Some((file, String::new()));
    let out = run();
    assert_eq!(code(&out), (Some(2), "AUTHENTICATION_REQUIRED".into()));
    assert!(!said(&out).contains("nothing was sent"), "{}", said(&out));
}

#[test]
fn server_workload_08_a_token_file_that_holds_none_for_this_server_sends_nothing() {
    let server = Double::start();
    // the kept token would be taken: a fall-back to it would succeed
    server.login();
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let own = platform_token(Some(&server.url), "own");
    let held = [
        ("missing", None),
        ("empty", Some("  \n".to_string())),
        ("two", Some(format!("{own} {own}"))),
        ("opaque", Some("canon_0123456789".to_string())),
        (
            "elsewhere",
            Some(platform_token(Some("https://canon.example.com"), "far")),
        ),
        ("unbound", Some(platform_token(None, "free"))),
        // a token, and more than any token: the file is not read whole
        ("large", Some(format!("{own}{}", " ".repeat(64 * 1024)))),
    ];
    let refused = |url: &str, file: &str, value: Option<&str>| {
        let out = with_token_file(&server, dir.path(), url, file);
        assert_eq!(
            code(&out),
            (Some(2), "REMOTE_CREDENTIALS_INVALID".into()),
            "{file}: {}",
            said(&out)
        );
        for word in value.unwrap_or_default().split_whitespace() {
            let part = word.split('.').nth(1).unwrap_or(word);
            assert!(!said(&out).contains(part), "{file}: {}", said(&out));
        }
    };
    for (name, value) in &held {
        let file = scratch.path().join(name);
        if let Some(value) = value {
            std::fs::write(&file, value).unwrap();
        }
        refused(&server.url, &file.display().to_string(), value.as_deref());
    }
    // opening a FIFO would wait for a writer
    let pipe = scratch.path().join("pipe");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    refused(&server.url, &pipe.display().to_string(), None);
    std::fs::write(dir.path().join("relative"), &own).unwrap();
    refused(&server.url, "relative", Some(&own));
    std::fs::remove_file(dir.path().join("relative")).unwrap();
    // never over plain http to another machine
    let far = "http://canon.example.invalid";
    let value = platform_token(Some(far), "far");
    let file = scratch.path().join("far");
    std::fs::write(&file, &value).unwrap();
    refused(far, &file.display().to_string(), Some(&value));
    assert_eq!(server.script.lock().unwrap().seen, 0);

    // an empty variable names no file
    let out = with_token_file(&server, dir.path(), &server.url, "");
    assert!(out.status.success(), "{}", said(&out));
}

/// `canon init` in a repository that points to a server writes the instructions that are true there, those of the storage
/// guide, and none of the files of local mode.
#[test]
fn server_client_16_init_writes_the_instructions_of_a_server_where_canon_yaml_points_to_one() {
    let (here, there) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let home = TempDir::new().unwrap();
    let init = |dir: &TempDir| {
        let out = client(dir.path(), home.path(), &["init", "--json"], &[]);
        assert!(out.status.success(), "{}", said(&out));
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap()
    };
    harness::put(here.path(), "canon.yaml", "storage: { mode: local }\n");
    let local = init(&here);
    assert_eq!(local, format!("{}\n", canon_cli::init::AGENTS_BLOCK));

    harness::put(
        there.path(),
        "canon.yaml",
        "remote:\n  url: https://canon.example.com\n  repository: acme/widget\n",
    );
    harness::put(
        there.path(),
        "AGENTS.md",
        &format!("# Ours\n\n{local}\nafter\n"),
    );
    let served = init(&there);
    assert!(
        served.starts_with("# Ours\n\n<!-- canon:begin -->\n") && served.ends_with("\nafter\n")
    );
    assert!(served.contains(canon_cli::guide::on_a_server()), "{served}");
    for file in [
        "in the change's `.canon/changes/<slug>/brief.md`",
        "skeleton `.canon/changes/<slug>/brief.md`",
    ] {
        assert!(local.contains(file), "the block no longer says {file}");
        assert!(!served.contains(file), "{served}");
    }
    assert_eq!(init(&there), served, "a second run changes nothing");
    assert!(!there.path().join(".gitignore").exists());
    assert!(!there.path().join(".canon/repo-write.lock").exists());
}

/// The options win over the environment, which wins over the pointer, each of the two values on its own.
#[test]
fn server_client_05_the_server_comes_from_the_options_the_environment_or_the_pointer() {
    let server = Double::start();
    server.login();
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        format!(
            "remote: {{url: '{}', repository: {REPOSITORY}}}\n",
            server.url
        ),
    )
    .unwrap();
    let below = dir.path().join("src/deep");
    std::fs::create_dir_all(&below).unwrap();
    let list = &["changes", "list", "--json"][..];
    let run = |args: &[&str], env: &[(&str, &str)]| client(&below, server.home.path(), args, env);
    let pointed = run(list, &[]);
    assert!(pointed.status.success(), "{}", said(&pointed));
    assert_eq!(server.script.lock().unwrap().ran, ["changes.list"]);
    let gadget = [("CANON_REPOSITORY", "acme/gadget")];
    assert_eq!(code(&run(list, &gadget)).1, "REPOSITORY_NOT_FOUND");
    let named = run(&[&["--repository", REPOSITORY], list].concat(), &gadget);
    assert!(named.status.success(), "{}", said(&named));
}

/// A file named on the command line is read here and stands in the server's folder for the run only, under its own name when
/// the folder can hold it.
#[test]
fn server_client_06_the_files_a_command_names_go_with_it() {
    let server = Double::start();
    server.login();
    let (dir, outside) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::write(dir.path().join("shot.png"), b"inside").unwrap();
    let far = outside.path().join("log.txt");
    std::fs::write(&far, b"outside").unwrap();
    let before = harness::tree(&server.folder);
    let out = server.canon(
        dir.path(),
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "auth.login.01",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
            "--artifact",
            "shot.png",
            "--artifact",
            far.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", said(&out));
    let placed = server.script.lock().unwrap().placed.clone();
    let digest = canon_cli::brief_approve::sha256_hex(b"outside");
    assert_eq!(placed.len(), 2, "{placed:?}");
    assert!(placed.contains(&"shot.png".to_string()), "{placed:?}");
    assert!(
        placed.contains(&format!("uploads/{}/log.txt", &digest[..8])),
        "{placed:?}"
    );
    let changed = harness::changed(&before, &harness::tree(&server.folder));
    assert!(
        changed
            .iter()
            .all(|path| path.starts_with(".canon") || path.starts_with("uploads")),
        "{changed:?}"
    );
    let inside = canon_cli::brief_approve::sha256_hex(b"inside");
    let attached: Vec<(String, String)> = records(&server.folder, &changed, "evidence")
        .iter()
        .flat_map(|record| record["attachments"].as_array().into_iter().flatten())
        .map(|file| {
            let text = |name: &str| file[name].as_str().unwrap_or_default().to_string();
            (text("path"), text("sha256"))
        })
        .collect();
    assert_eq!(
        attached,
        [
            ("shot.png".to_string(), inside),
            (format!("uploads/{}/log.txt", &digest[..8]), digest),
        ],
        "{changed:?}"
    );
}

/// The records of `kind` among `changed` of the served folder.
fn records(folder: &Path, changed: &[std::path::PathBuf], kind: &str) -> Vec<Value> {
    let ledger = Path::new(".canon/ledger").join(format!("kind={kind}"));
    changed
        .iter()
        .filter(|path| path.starts_with(&ledger))
        .map(|path| folder.join(path))
        .filter(|path| path.is_file())
        .flat_map(|path| records::records_in(&path))
        .collect()
}

/// A batch is one call for each element, which the server answers as it answers a single one.
#[test]
fn server_client_07_a_batch_is_one_call_for_each_element() {
    let server = Double::start();
    server.login();
    let dir = TempDir::new().unwrap();
    let finding = |seq: u8| json!({"change": "add-login", "round": 3, "seq": seq, "severity": "note", "actor": "alice", "summary": "one of two"});
    let before = harness::tree(&server.folder);
    let out = server.canon(
        dir.path(),
        &[
            "findings",
            "create",
            "--input",
            &json!([finding(1), finding(2)]).to_string(),
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", said(&out));
    let items = harness::document(&out)["data"]["items"].clone();
    assert_eq!(items.as_array().map(Vec::len), Some(2), "{items}");
    let changed = harness::changed(&before, &harness::tree(&server.folder));
    let mut recorded: Vec<u64> = records(&server.folder, &changed, "finding")
        .iter()
        .filter(|record| record["summary"] == "one of two")
        .filter_map(|record| record["seq"].as_u64())
        .collect();
    recorded.sort_unstable();
    assert_eq!(recorded, [1, 2], "{changed:?}");
    let script = server.script.lock().unwrap();
    assert_eq!(script.ran, ["findings.create", "findings.create"]);
    assert_ne!(script.keys[0], script.keys[1]);
    drop(script);
    assert!(is_empty(dir.path()));
}

/// Only the owner may read or write `file`.
#[cfg(unix)]
fn assert_private(file: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = std::fs::metadata(file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn server_client_08_a_token_is_kept_per_server_for_its_owner_alone_and_forgotten() {
    let home = TempDir::new().unwrap();
    for (url, token) in [
        ("https://a.example", "token-a"),
        ("https://b.example/", "token-b"),
    ] {
        let out = login(home.path(), url, token);
        assert!(out.status.success(), "{}", said(&out));
        assert!(!said(&out).contains(token));
    }
    let file = home.path().join(".config/canon/credentials.json");
    let kept = || -> BTreeMap<String, String> {
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
    };
    assert_eq!(
        kept().into_iter().collect::<Vec<_>>(),
        [
            ("https://a.example".to_string(), "token-a".to_string()),
            ("https://b.example".to_string(), "token-b".to_string())
        ]
    );
    #[cfg(unix)]
    assert_private(&file);
    let out = client(
        home.path(),
        home.path(),
        &["logout", "--server", "https://a.example"],
        &[],
    );
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        kept().into_keys().collect::<Vec<_>>(),
        ["https://b.example"]
    );
}

/// Writing over a file that does not read would drop the tokens of other servers.
#[test]
fn server_client_12_a_damaged_credentials_file_is_refused_and_kept() {
    let home = TempDir::new().unwrap();
    let file = ".config/canon/credentials.json";
    let damaged = "{\"https://a.example\": \"token-a\"";
    harness::put(home.path(), file, damaged);
    let named = [
        ("CANON_SERVER", "https://a.example"),
        ("CANON_REPOSITORY", REPOSITORY),
    ];
    let run = |args: &[&str]| client(home.path(), home.path(), args, &named);
    for out in [
        login(home.path(), "https://b.example", "token-b"),
        run(&["logout"]),
        run(&["status"]),
    ] {
        assert_eq!(out.status.code(), Some(2), "{}", said(&out));
        assert!(said(&out).contains("REMOTE_CREDENTIALS_INVALID"));
        assert!(!said(&out).contains("token-a"));
    }
    let kept = std::fs::read_to_string(home.path().join(file)).unwrap();
    assert_eq!(kept, damaged);
}

/// A folder of the remote mode before 0.63 may hold the only copy of a record. Every command that would read or write records in it,
/// or on a server in its place, says where the records are and leaves each file as it is. The commands that keep canon's
/// instructions touch no record and are not stopped; neither is a repository whose `.canon/` is in its own git.
#[test]
fn server_client_09_a_folder_with_an_old_copy_is_refused_and_left_as_it_is() {
    let home = TempDir::new().unwrap();
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    harness::put(
        root,
        "canon.yaml",
        "storage: {mode: remote}\nremote: {url: 'https://canon.example.com'}\n",
    );
    harness::put(root, ".canon/format", "0.58\n");
    harness::put(
        root,
        ".canon/ledger/kind=finding/draft.json",
        "{\"never\": \"sent\"}\n",
    );
    harness::git(&root.join(".canon"), &["init", "-q", "."]);
    let before = harness::tree(root);
    let named = [
        ("CANON_SERVER", "https://canon.example.com"),
        ("CANON_REPOSITORY", REPOSITORY),
    ];
    let check = |env: &[(&str, &str)]| {
        for args in [
            &["status", "--json"][..],
            &["init", "--json"],
            &["migrate", "--json"],
            &[FINDING, &["--json"]].concat(),
        ] {
            let out = client(root, home.path(), args, env);
            assert_eq!(
                code(&out),
                (Some(2), "REMOTE_COPY_CONFLICT".into()),
                "{args:?}"
            );
            let error = harness::document(&out)["error"].to_string();
            assert!(
                error.contains(".canon") && error.contains("canon-server import"),
                "{error}"
            );
            assert_eq!(
                harness::changed(&before, &harness::tree(root)),
                Vec::<std::path::PathBuf>::new()
            );
        }
    };
    check(&[]);
    check(&named);
    // the pointer of 0.63 written over the old settings does not hide the copy either
    let pointer = "remote: {url: 'https://canon.example.com', repository: acme/widget}\n";
    harness::put(root, "canon.yaml", pointer);
    let out = client(root, home.path(), &["status", "--json"], &[]);
    assert_eq!(code(&out), (Some(2), "REMOTE_COPY_CONFLICT".into()));
    for command in [
        "init-check",
        "skills-check",
        "skills-doctor",
        "skills-install",
    ] {
        let out = client(root, home.path(), &[command, "--json"], &[]);
        assert!(out.status.success(), "{command}: {}", said(&out));
    }
    assert_eq!(
        std::fs::read_to_string(root.join(".canon/ledger/kind=finding/draft.json")).unwrap(),
        "{\"never\": \"sent\"}\n"
    );

    // a repository that moved to a server and keeps its old `.canon/` in its own git holds no copy
    let server = Double::start();
    server.login();
    let moved = TempDir::new().unwrap();
    let pointer = format!(
        "remote: {{url: '{}', repository: {REPOSITORY}}}\n",
        server.url
    );
    harness::put(moved.path(), "canon.yaml", &pointer);
    harness::put(moved.path(), ".canon/format", "0.58\n");
    harness::put(moved.path(), ".canon/ledger/kind=finding/kept.json", "{}\n");
    harness::git(moved.path(), &["init", "-q", "."]);
    harness::git(moved.path(), &["add", "-A"]);
    harness::git(moved.path(), &["commit", "-q", "-m", "moved"]);
    for args in [
        &["skills-install", "--json"][..],
        &["changes", "list", "--json"],
    ] {
        let out = client(moved.path(), server.home.path(), args, &[]);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
    }
    assert_eq!(server.script.lock().unwrap().ran, ["changes.list"]);
}

/// Once the old copy is out of the folder, the pointer is all it needs.
#[test]
fn server_client_11_a_folder_without_its_old_copy_works_by_the_pointer() {
    let server = Double::start();
    server.login();
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let pointer = format!(
        "remote: {{url: '{}', repository: {REPOSITORY}}}\n",
        server.url
    );
    harness::put(root, "canon.yaml", &pointer);
    harness::put(root, ".canon/ledger/kind=finding/draft.json", "{}\n");
    harness::git(&root.join(".canon"), &["init", "-q", "."]);
    let list = &["changes", "list", "--json"][..];
    let run = || client(root, server.home.path(), list, &[]);
    assert_eq!(code(&run()), (Some(2), "REMOTE_COPY_CONFLICT".into()));
    let away = TempDir::new().unwrap();
    harness::copy_dir(&root.join(".canon"), away.path());
    std::fs::remove_dir_all(root.join(".canon")).unwrap();
    let out = run();
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("add-login"), "{}", said(&out));
    assert_eq!(server.script.lock().unwrap().ran, ["changes.list"]);
    assert!(!root.join(".canon").exists());
}

#[test]
fn server_client_10_the_commands_of_the_first_remote_mode_say_what_replaced_them() {
    let home = TempDir::new().unwrap();
    for (old, new) in [
        ("login", "canon login"),
        ("logout", "canon logout"),
        ("sync", "canon status"),
        ("get", "canon status"),
        ("enable", "canon-server import"),
        ("disable", "canon-server export"),
        ("publish", "a write is on the server"),
        ("land", "need no landing"),
    ] {
        let out = client(home.path(), home.path(), &["remote", old, "--json"], &[]);
        assert_eq!(out.status.code(), Some(2), "{}", said(&out));
        let error = harness::document(&out)["error"].to_string();
        assert!(error.contains(new), "remote {old}: {error}");
    }
}

#[test]
fn server_client_13_a_canon_yaml_of_the_old_remote_mode_is_refused() {
    let (home, dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    for settings in [
        "storage: {mode: remote}\n",
        "storage: {mode: remote}\nremote: {url: 'https://canon.example.com'}\n",
    ] {
        harness::put(dir.path(), "canon.yaml", settings);
        let before = harness::tree(dir.path());
        for args in [
            &["status", "--json"][..],
            &["gate", "check", "--json"],
            &[FINDING, &["--json"]].concat(),
        ] {
            let out = client(dir.path(), home.path(), args, &[]);
            assert_eq!(code(&out), (Some(2), "CONFIG_INVALID".into()), "{args:?}");
            let error = harness::document(&out)["error"].clone();
            assert_eq!(error["reason"], "STORAGE", "{error}");
            assert!(error["hint"].to_string().contains("repository"), "{error}");
        }
        assert_eq!(
            harness::changed(&before, &harness::tree(dir.path())),
            Vec::<std::path::PathBuf>::new()
        );
    }
}

/// A command gives up a server that takes its call and never answers after the wait every command has, which the test shortens;
/// how long that wait is, longer than a server lets one run take, is pinned beside it (`remote::http`).
#[test]
fn server_client_18_a_command_gives_up_a_silent_server_after_its_wait() {
    let silent = TcpListener::bind("127.0.0.1:0").expect("a port");
    let url = format!("http://{}", silent.local_addr().unwrap());
    let (home, dir) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    assert!(login(home.path(), &url, TOKEN).status.success());
    let env = [
        ("CANON_SERVER", url.as_str()),
        ("CANON_REPOSITORY", REPOSITORY),
        ("CANON_TEST_SERVER_WAIT_MS", "1000"),
    ];
    let out = client(dir.path(), home.path(), &["status", "--json"], &env);
    assert_eq!(code(&out), (Some(2), "REMOTE_UNAVAILABLE".into()));
    assert!(said(&out).contains("no answer within 1s"), "{}", said(&out));
    silent.set_nonblocking(true).expect("a listener");
    assert!(silent.accept().is_ok(), "the call arrived");
    assert!(silent.accept().is_err(), "and was not sent again");
}

/// Every `session_origin` recorded beside `session` in `value`.
fn origins_of<'a>(value: &'a Value, session: &str, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(members) => {
            if members.get("session_id").and_then(Value::as_str) == Some(session) {
                found.push(&value["session_origin"]);
            }
            for member in members.values() {
                origins_of(member, session, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                origins_of(item, session, found);
            }
        }
        _ => {}
    }
}

#[test]
fn server_client_19_the_server_records_how_the_client_knew_the_session() {
    let server = Double::start();
    server.login();
    let here = TempDir::new().unwrap();
    let env = [
        ("CANON_SERVER", server.url.as_str()),
        ("CANON_REPOSITORY", REPOSITORY),
    ];
    let declared = client(
        here.path(),
        server.home.path(),
        &[REVIEW, &["--json"]].concat(),
        &env,
    );
    assert!(declared.status.success(), "{}", said(&declared));
    // a second reviewer, whose harness names the session the client sends
    let mut by_harness = REVIEW.to_vec();
    by_harness[4] = "bob";
    by_harness[6] = "bob-session";
    let harness_env = [env[0], env[1], ("PI_SESSION_ID", "bob-session")];
    let named = client(here.path(), server.home.path(), &by_harness, &harness_env);
    assert!(named.status.success(), "{}", said(&named));
    let read = server.canon(here.path(), &["query", "--kind", "review", "--json"]);
    let read = harness::document(&read);
    for (session, origin) in [("reviewer-session", "declared"), ("bob-session", "harness")] {
        let mut found = Vec::new();
        origins_of(&read, session, &mut found);
        assert_eq!(found, [&Value::from(origin)], "{read}");
    }
}

#[test]
fn server_client_20_a_call_that_does_not_say_how_it_knew_records_no_origin() {
    let server = Double::start();
    // the served folder's canon as a server runs it: for a client that says how it knew the session, for one of 0.68,
    // which sends the session alone, and for one that says something else
    let calls = [
        ("new-client", Some("harness"), Value::from("harness")),
        ("old-client", None, Value::Null),
        ("odd-client", Some("sworn"), Value::Null),
    ];
    for (session, told, _) in &calls {
        // the session the call names is the one of its header
        let at = REVIEW.iter().position(|word| *word == "--session").unwrap();
        let mut args = REVIEW.to_vec();
        args[at + 1] = *session;
        args[4] = *session;
        let mut command = hermetic::canon();
        command
            .args(args)
            .args(["--repo", "."])
            .current_dir(&server.folder)
            .env("HOME", server.home.path())
            .env("CANON_SESSION", session)
            .envs(served_env(&server.commit));
        if let Some(told) = told {
            command.env(server::SESSION_ORIGIN_ENV, told);
        }
        let out = command.output().expect("run canon");
        assert!(out.status.success(), "{}", said(&out));
    }
    let read = harness::document(&server.local(&["query", "--kind", "review", "--json"]));
    for (session, _, origin) in &calls {
        let mut found = Vec::new();
        origins_of(&read, session, &mut found);
        assert_eq!(found, [origin], "{read}");
    }
}

#[test]
fn server_client_21_board_repos_aggregates_remote_repositories_without_repository_setting() {
    let server = Double::start();
    server.login();
    let here = TempDir::new().unwrap();
    // Only `--server` (via CANON_SERVER) is set, with no `--repository` / CANON_REPOSITORY / canon.yaml.
    let env = [("CANON_SERVER", server.url.as_str())];

    let out = client(
        here.path(),
        server.home.path(),
        &[
            "board",
            "--repos",
            &format!("{REPOSITORY},acme/missing,acme/forbidden"),
            "--json",
        ],
        &env,
    );
    assert!(out.status.success(), "{}", said(&out));
    let doc = harness::document(&out);
    assert_eq!(doc["ok"], true, "{doc:#}");
    assert_eq!(doc["meta"]["output"], "PortfolioBoardReport", "{doc:#}");
    assert_eq!(
        doc["data"]["repos"].as_array().map(Vec::len),
        Some(1),
        "{doc:#}"
    );
    assert_eq!(doc["data"]["repos"][0]["repo"], REPOSITORY, "{doc:#}");
    assert_eq!(doc["data"]["omittedRepos"], 2, "{doc:#}");
    assert_eq!(doc["data"]["errors"], json!([]), "{doc:#}");
    assert_eq!(doc["data"]["summary"]["reposTotal"], 1, "{doc:#}");

    let unauth_home = TempDir::new().unwrap();
    let unauth = client(
        here.path(),
        unauth_home.path(),
        &["board", "--repos", REPOSITORY, "--json"],
        &env,
    );
    assert_eq!(
        code(&unauth),
        (Some(2), "AUTHENTICATION_REQUIRED".into()),
        "{}",
        said(&unauth)
    );

    let blank = client(
        here.path(),
        server.home.path(),
        &["board", "--repos", " , ", "--json"],
        &env,
    );
    assert_eq!(
        code(&blank),
        (Some(2), "INPUT_INVALID".into()),
        "{}",
        said(&blank)
    );

    let projected = client(
        here.path(),
        server.home.path(),
        &[
            "board",
            "--repos",
            &format!("{REPOSITORY},acme/missing"),
            "--fields",
            "summary,omittedRepos",
            "--json",
        ],
        &env,
    );
    assert!(projected.status.success(), "{}", said(&projected));
    let proj_doc = harness::document(&projected);
    assert!(proj_doc["data"].get("summary").is_some(), "{proj_doc:#}");
    assert_eq!(proj_doc["data"]["omittedRepos"], 1, "{proj_doc:#}");
    assert!(proj_doc["data"].get("repos").is_none(), "{proj_doc:#}");

    let invalid = client(
        here.path(),
        server.home.path(),
        &["board", "--repos", "not-a-repo", "--json"],
        &env,
    );
    assert_eq!(code(&invalid), (Some(2), "INPUT_INVALID".into()));
}
