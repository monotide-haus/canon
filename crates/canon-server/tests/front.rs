//! The HTTP front with the real `canon` binary on loopback: each daily operation answers as the same call run in the
//! repository's folder, a repeated write adds nothing, and every refusal the server makes of its own.

#[path = "support/fixture.rs"]
mod fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use canon_model::works_place::{CoveredRepository, WORKS_ENV, WorksPlace};
use canon_server::catalog::Served;
use canon_server::code::{Code, Source, Sources};
use canon_server::http::Front;
use canon_server::import::{Request, export, import};
use canon_server::line::Line;
use canon_server::run::{
    Caller, CiContext, Identify, Kind, Operations, RECORDS_REF, Repositories, Repository,
};
use canon_server::store::Store;
use canon_server::uploads::Uploads;
use fixture::{CHANGE, FINDINGS, Fixture, REPOSITORY, canon, canon_binary, files, git, junit};
use serde_json::{Map, Value, json};

/// The change of this file's tests whose brief nobody approved yet.
const SECOND: &str = "sign-out-page";

const WORKFLOW: &str = "\
schema: workflow/1
id: smoke
version: 1.0.0
title: Smoke
steps:
  - id: design
    title: Design
    requires: []
    evidence: { required: false, kind: path }
    next: [build]
  - id: build
    title: Build
    requires: []
    evidence: { required: false, kind: path }
    next: []
";

const BRIEF: &str = "\
---
touches: []
---
# The sign-out page

## Intent

People on a shared computer cannot leave their account.

## Desired outcome

A person signs out and the next one sees nothing of theirs.

## User flow

1. F1 A person clicks sign out → the page ends the session → the sign-in page shows.

## Step detail

### F1 Signing out

- A second click does nothing.

## Acceptance

- F1: after a click the sign-in page shows. Failure: a kept link to the account shows the sign-in page too.

## Questions and assumptions

- Assumption: one account per person.

## Out of scope

Ending other sessions.
";

/// The callers of the tests, by token. A test of `identity.rs` covers the real ones.
struct Tokens;

impl Identify for Tokens {
    fn identify(&self, _path: &str, headers: &[(String, String)]) -> Result<Caller, atip::Error> {
        let token = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
            .and_then(|(_, value)| value.strip_prefix("Bearer "));
        if let Some(rest) = token.and_then(|t| t.strip_prefix("ci-oidc:")) {
            let Some((sha, event)) = rest.split_once(':') else {
                return Err(atip::Error::core(
                    "AUTHENTICATION_REQUIRED",
                    "malformed test ci-oidc token",
                ));
            };
            return Ok(Caller {
                kind: Kind::Ci,
                name: REPOSITORY.to_string(),
                repositories: Repositories::Named(vec![REPOSITORY.to_string()]),
                may_approve: false,
                may_write: true,
                ci: Some(CiContext {
                    run_id: "7701".to_string(),
                    run_attempt: "2".to_string(),
                    server_url: "https://github.com".to_string(),
                    repository: REPOSITORY.to_string(),
                    sha: sha.to_string(),
                    workflow: Some("Test".to_string()),
                    event_name: Some(event.to_string()),
                }),
            });
        }
        let (kind, name, repositories, may_write) = match token {
            Some("agent-secret") => (Kind::Agent, "agent", Repositories::All, true),
            Some("reader-secret") => (Kind::Agent, "reader", Repositories::All, false),
            Some("ci-secret") => (
                Kind::Ci,
                "ci",
                Repositories::Named(vec![REPOSITORY.to_string()]),
                true,
            ),
            Some("stranger-secret") => (
                Kind::Agent,
                "stranger",
                Repositories::Named(vec!["other/*".to_string()]),
                true,
            ),
            Some("person-secret") => (Kind::Person, "sam", Repositories::All, true),
            _ => {
                return Err(atip::Error::core(
                    "AUTHENTICATION_REQUIRED",
                    "the request has no credential",
                )
                .reason("MISSING"));
            }
        };
        Ok(Caller {
            kind,
            name: name.to_string(),
            repositories,
            may_approve: kind == Kind::Person,
            may_write,
            ci: None,
        })
    }
}

/// The fixture with a locked workflow and a second change, imported into a store of its own.
struct Moved {
    fixture: Fixture,
    store: Arc<Store>,
    code: Arc<Code>,
    data: PathBuf,
    /// The tip of `main`, which the server judges when a call names no commit.
    main: String,
}

fn widget() -> Repository {
    Repository::parse(REPOSITORY).expect("the fixture's name")
}

/// Adds what the tests need to the fixture's records and returns the new tip of `main`. `reviewing`: the policy also
/// asks a review of every scenario, so that an open blocker fails the gate.
fn prepare(fixture: &Fixture, reviewing: bool) -> String {
    let work = fixture.work();
    let settings = work.join("canon.yaml");
    let mut text = fs::read_to_string(&settings).expect("read canon.yaml");
    text.push_str(
        "\nworkflows:\n  root: workflows\n  triggers:\n    - id: ui\n      paths: [\"ui/**\"]\n      require_workflows: [\"smoke@1.0.0\"]\n      waive_roles: [lead]\n",
    );
    fs::write(&settings, text).expect("write canon.yaml");
    fs::create_dir_all(work.join("workflows/smoke")).expect("make the workflow folder");
    fs::write(work.join("workflows/smoke/1.0.0.yaml"), WORKFLOW).expect("write the workflow");
    let successor = WORKFLOW.replace("version: 1.0.0", "version: 2.0.0");
    fs::write(work.join("workflows/smoke/2.0.0.yaml"), successor).expect("write the successor");
    let run = |operation: &str, role: &str, actor: &str, input: Value| {
        let (code, answer) = canon(&work, &[], operation, role, actor, &input);
        assert_eq!(code, 0, "canon {operation} {input}: {answer}");
    };
    run("workflows.lock", "orchestrator", "lead", json!({}));
    let subject = json!({"id": "sign-out", "domain": "auth", "title": "Sign out"});
    run("subjects.create", "planner", "plan", subject);
    let change =
        json!({"id": SECOND, "subject": "sign-out", "title": "The sign-out page", "actor": "plan"});
    run("changes.create", "planner", "plan", change);
    fs::write(
        work.join(format!(".canon/changes/{SECOND}/brief.md")),
        BRIEF,
    )
    .expect("write the brief");
    run("briefs.attribute", "planner", "plan", json!({"id": SECOND}));
    if reviewing {
        let policy = work.join(".canon/policy.yaml");
        let text = fs::read_to_string(&policy).expect("read the policy");
        let cases = "    case-missing: ";
        assert!(text.contains(cases), "{text}");
        let reviews =
            "    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n";
        let text = text.replacen(cases, &format!("{reviews}{cases}"), 1);
        fs::write(&policy, text).expect("write the policy");
        let approval =
            json!({"approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:9"});
        run("policy.approve", "orchestrator", "lead", approval);
    }
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "canon: the next change"]);
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
    git(&work, &["rev-parse", "HEAD"])
}

fn moved() -> Moved {
    moved_with(false)
}

fn moved_with(reviewing: bool) -> Moved {
    let fixture = Fixture::new();
    let main = prepare(&fixture, reviewing);
    imported(fixture, main)
}

/// The fixture moved into a store of its own, its `main` at `main`.
fn imported(fixture: Fixture, main: String) -> Moved {
    let data = fixture.scratch("data");
    let store = Arc::new(Store::open(&data).expect("open the store"));
    let source = Source {
        base: format!("file://{}", fixture.hosts().display()),
        credentials: None,
        proves_absence: true,
    };
    let sources: Sources = BTreeMap::from([("acme".to_string(), source)]);
    let code = Arc::new(Code::new(Arc::clone(&store), sources));
    let request = Request {
        canon: &canon_binary(),
        ..Request::default()
    };
    import(&store, &code, &widget(), &request).expect("import the fixture");
    Moved {
        fixture,
        store,
        code,
        data,
        main,
    }
}

/// A front on a loopback port, running `binary` as canon.
struct Server {
    address: SocketAddr,
    keys: AtomicU64,
}

fn start(moved: &Moved, binary: PathBuf, timeout: Duration) -> Server {
    start_with(moved, binary, timeout, 25)
}

/// [`start`], with files of up to `mib` MiB.
fn start_with(moved: &Moved, binary: PathBuf, timeout: Duration, mib: u64) -> Server {
    // two runs at once whatever machine the tests run on
    start_in_line(moved, binary, timeout, mib, (2, Duration::from_secs(60)))
}

/// [`start_with`], with as many places for runs at the same time as `line` says, for which a call waits as long as it says.
fn start_in_line(
    moved: &Moved,
    binary: PathBuf,
    timeout: Duration,
    mib: u64,
    (places, patience): (usize, Duration),
) -> Server {
    let uploads = Uploads::new(&moved.data).of_at_most(mib);
    let server = canon_server::http::listen("127.0.0.1:0", &uploads).expect("listen on loopback");
    let address = server.server_addr().to_ip().expect("an address");
    let operations = Arc::new(
        Operations::new(
            Arc::<Store>::clone(&moved.store),
            Arc::<Code>::clone(&moved.code),
            binary,
            canon_server::VERSION,
        )
        .with_timeout(timeout)
        .with_files_of(mib)
        .with_line(Line::new(
            NonZeroUsize::new(places).expect("a place"),
            u64::MAX,
            patience,
        ))
        .with_works(&moved.data, None),
    );
    let front = Arc::new(Front::new(
        operations,
        Arc::new(Tokens),
        None,
        uploads,
        &format!("http://{address}"),
    ));
    std::thread::spawn(move || canon_server::http::serve(&front, &server));
    Server {
        address,
        keys: AtomicU64::new(0),
    }
}

fn serving(moved: &Moved) -> Server {
    start(moved, canon_binary(), Duration::from_secs(60))
}

#[derive(Debug)]
struct Answered {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Answered {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| {
            panic!(
                "{} is not JSON: {}",
                self.status,
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The status and the error code of a refusal.
    fn code(&self) -> (u16, String) {
        let code = self.json()["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (self.status, code)
    }
}

/// One HTTP/1.1 exchange over a socket: what the server says, byte for byte, and any method.
fn send(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    declared: Option<usize>,
) -> Answered {
    let mut socket = TcpStream::connect(address).expect("connect to the server");
    socket
        .set_read_timeout(Some(Duration::from_secs(90)))
        .expect("a read timeout");
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    let length = declared.unwrap_or(body.len());
    if length > 0 {
        head.push_str(&format!("Content-Length: {length}\r\n"));
    }
    head.push_str("\r\n");
    socket.write_all(head.as_bytes()).expect("send the head");
    socket.write_all(body).expect("send the body");
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read the status");
    let status = line
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap_or_else(|| panic!("no status in {line:?}"));
    let mut headers = BTreeMap::new();
    loop {
        line.clear();
        reader.read_line(&mut line).expect("read a header");
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_string());
    }
    let mut body = Vec::new();
    if let Some(length) = headers.get("content-length").and_then(|l| l.parse().ok()) {
        body.resize(length, 0);
        reader.read_exact(&mut body).expect("read the body");
    } else if headers.get("transfer-encoding").map(String::as_str) == Some("chunked") {
        loop {
            line.clear();
            reader.read_line(&mut line).expect("read a chunk size");
            let size = usize::from_str_radix(line.trim(), 16).expect("a chunk size");
            let mut chunk = vec![0; size + 2];
            reader.read_exact(&mut chunk).expect("read a chunk");
            if size == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..size]);
        }
    } else if status != 204 {
        reader.read_to_end(&mut body).expect("read the body");
    }
    Answered {
        status,
        headers,
        body,
    }
}

/// Who calls, as the client says it.
#[derive(Clone, Copy)]
struct As {
    token: &'static str,
    role: Option<&'static str>,
    actor: Option<&'static str>,
}

const PLANNER: As = As::agent("planner", "plan");
const LEAD: As = As::agent("orchestrator", "lead");
const REVIEWER: As = As::agent("reviewer", "rev");
const IMPLEMENTER: As = As::agent("implementer", "impl");

impl As {
    const fn agent(role: &'static str, actor: &'static str) -> As {
        As {
            token: "agent-secret",
            role: Some(role),
            actor: Some(actor),
        }
    }
}

/// How the answer is asked for.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Envelope,
    Run(&'static str),
}

impl Server {
    fn get(&self, path: &str) -> Answered {
        let bearer = [("Authorization", "Bearer agent-secret")];
        send(self.address, "GET", path, &bearer, b"", None)
    }

    #[expect(clippy::too_many_arguments, reason = "one request has this many parts")]
    fn request(
        &self,
        method: &str,
        route: &str,
        input: &Value,
        caller: As,
        form: Form,
        key: Option<&str>,
        uploads: &[(&str, &str)],
    ) -> Answered {
        let path = format!("/repos/{REPOSITORY}/v2/{route}");
        let session = caller.actor.map(|actor| format!("{actor}-1"));
        let bearer = format!("Bearer {}", caller.token);
        let quoted = key.map(|key| format!("\"{key}\""));
        let files: Vec<String> = uploads
            .iter()
            .map(|(sha256, name)| format!("{sha256} {name}"))
            .collect();
        let mut headers = vec![("Authorization", bearer.as_str())];
        for (name, value) in [
            ("Canon-Role", caller.role),
            ("Canon-Actor", caller.actor),
            ("Canon-Session", session.as_deref()),
            ("Idempotency-Key", quoted.as_deref()),
        ] {
            if let Some(value) = value {
                headers.push((name, value));
            }
        }
        headers.extend(files.iter().map(|file| ("Canon-File", file.as_str())));
        if let Form::Run(output) = form {
            headers.push(("Accept", "application/vnd.canon.run+json"));
            headers.push(("Canon-Output", output));
        }
        let body = if method == "GET" {
            Vec::new()
        } else {
            headers.push(("Content-Type", "application/json"));
            serde_json::to_vec(input).expect("the input serializes")
        };
        send(self.address, method, &path, &headers, &body, None)
    }

    fn read(&self, route: &str, input: &Value, caller: As) -> Answered {
        let method = if input.as_object().is_some_and(serde_json::Map::is_empty) {
            "GET"
        } else {
            "QUERY"
        };
        self.request(method, route, input, caller, Form::Envelope, None, &[])
    }

    /// A write with a key of its own.
    fn write(&self, route: &str, input: &Value, caller: As) -> Answered {
        let key = format!("key-{}", self.keys.fetch_add(1, Ordering::Relaxed));
        self.request(
            "POST",
            route,
            input,
            caller,
            Form::Envelope,
            Some(&key),
            &[],
        )
    }

    fn upload(&self, bytes: &[u8]) -> (String, Answered) {
        let sha256: String = ring::digest::digest(&ring::digest::SHA256, bytes)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = format!("/repos/{REPOSITORY}/uploads/{sha256}");
        let bearer = [("Authorization", "Bearer agent-secret")];
        let answered = send(self.address, "PUT", &path, &bearer, bytes, None);
        (sha256, answered)
    }
}

impl Moved {
    fn folder(&self) -> PathBuf {
        self.store.folder(&widget()).expect("the folder")
    }

    /// The records of the folder and the revision of the repository.
    fn state(&self) -> (BTreeMap<String, Vec<u8>>, String) {
        let kept = files(&self.folder(), |path| path.starts_with(".canon/ledger"));
        let head = git(&self.folder(), &["rev-parse", RECORDS_REF]);
        (kept, head)
    }

    /// A copy of the folder as it is now, for the local run of a write.
    fn copy(&self, name: &str) -> PathBuf {
        let to = self.fixture.scratch("copies").join(name);
        let copied = Command::new("cp")
            .arg("-a")
            .arg(self.folder())
            .arg(&to)
            .status()
            .expect("run cp");
        assert!(copied.success());
        to
    }
}

/// `canon <operation> <options>` run in `folder` as the server runs it: the exit code and stdout.
fn canon_in(
    folder: &Path,
    operation: &str,
    options: &[&str],
    commit: &str,
    caller: As,
    input: &Value,
    json: bool,
) -> (i32, String) {
    let (exit, stdout, _) = canon_printed(folder, operation, options, commit, caller, input, json);
    (exit, stdout)
}

/// As `canon_in`, with what was printed on both streams.
fn canon_printed(
    folder: &Path,
    operation: &str,
    options: &[&str],
    commit: &str,
    caller: As,
    input: &Value,
    json: bool,
) -> (i32, String, String) {
    let mut command = Command::new(canon_binary());
    command
        .args(operation.split('.'))
        .args(options)
        .args(["--repo", ".", "--input", "-"])
        .current_dir(folder)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", std::env::var_os("HOME").unwrap_or_default())
        .env("CANON_CODE_COMMIT", commit)
        .env("CANON_RECORDS_REF", RECORDS_REF)
        .env("CANON_TOKEN_NAME", "agent")
        .env("CANON_SERVED", "1")
        .env(WORKS_ENV, works_of(folder))
        .env("CANON_ROLE", caller.role.expect("a role"))
        .env("CANON_ACTOR", caller.actor.expect("an actor"))
        .env(
            "CANON_SESSION",
            format!("{}-1", caller.actor.expect("an actor")),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let brought: BTreeMap<&str, &str> = ["approval", "evaluation", "file", "signatureFile"]
        .iter()
        .filter_map(|name| input[name].as_str())
        .filter(|path| folder.join(path).is_file())
        .map(|path| (path, path))
        .collect();
    if !brought.is_empty() {
        command.env("CANON_REQUEST_FILES", json!(brought).to_string());
    }
    if json {
        command.arg("--json");
    }
    let mut child = command.spawn().expect("start canon");
    serde_json::to_writer(child.stdin.take().expect("a pipe"), input).expect("send the input");
    let output = child.wait_with_output().expect("wait for canon");
    (
        output.status.code().expect("an exit code"),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8(output.stderr).expect("UTF-8"),
    )
}

/// What a server tells canon of the works, for a server of the repository in `folder` alone. The database is where git and the
/// server do not look.
fn works_of(folder: &Path) -> String {
    let place = WorksPlace {
        db: folder.join(".git/works.db").display().to_string(),
        here: REPOSITORY.to_string(),
        private: None,
        repositories: vec![CoveredRepository {
            name: REPOSITORY.to_string(),
            readable: true,
            writable: true,
            without_code: false,
            not_ready: None,
            path: None,
        }],
        repeat: false,
        seen: Vec::new(),
        state: None,
        asks: false,
        merged: None,
    };
    serde_json::to_string(&place).expect("it serializes")
}

/// `value` without what differs between two runs of one call: times, and the ids made from them.
fn masked(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(masked_text(text)),
        Value::Array(items) => Value::Array(items.iter().map(masked).collect()),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, value)| (masked_text(name), masked(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Every word that holds a time (`2026-12-24T…`), a ULID, a digest or the made name of a record file, replaced.
fn masked_text(text: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '.' | '+');
    let volatile = |found: &str| {
        let bytes = found.as_bytes();
        let time = bytes.len() >= 19
            && bytes[4] == b'-'
            && bytes[10] == b'T'
            && bytes[13] == b':'
            && bytes[..4].iter().all(u8::is_ascii_digit);
        let ulid = found.len() >= 26
            && found.split(['.', '-']).any(|part| {
                part.len() == 26
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
            });
        let digest = found
            .split([':', '.', '-'])
            .any(|part| part.len() == 64 && part.bytes().all(|b| b.is_ascii_hexdigit()));
        // `<name>_<8 hex>.json`: `_` ends a word, so the suffix stands alone
        let record = found
            .strip_suffix(".json")
            .or_else(|| found.strip_suffix(".jsonl"))
            .is_some_and(|made| made.len() == 8 && made.bytes().all(|b| b.is_ascii_hexdigit()));
        // the time an evidence file's name starts with: `20261224t092754153z`
        let file_time = bytes.len() == 19
            && bytes[8] == b't'
            && bytes[18] == b'z'
            && bytes.iter().filter(|b| b.is_ascii_digit()).count() == 17;
        time || ulid || digest || record || file_time
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
        if end == 0 {
            let mut chars = rest.chars();
            out.extend(chars.next());
            rest = chars.as_str();
            continue;
        }
        let (found, after) = rest.split_at(end);
        out.push_str(if volatile(found) { "<made>" } else { found });
        rest = after;
    }
    out
}

/// What two answers of one call have in common: whether it worked, its data and its error code.
fn said(envelope: &Value) -> Value {
    masked(
        &json!({"ok": envelope["ok"], "data": envelope["data"], "code": envelope["error"]["code"]}),
    )
}

/// [`said`] of an answer of `operation`. `search` and `trace` say whether that call built the index: who asked first in
/// the shared folder, not what was found, so that is left out.
fn said_by(operation: &str, envelope: &Value) -> Value {
    let mut said = said(envelope);
    if matches!(operation, "search" | "trace")
        && let Some(index) = said
            .pointer_mut("/data/index")
            .and_then(Value::as_object_mut)
    {
        index.remove("rebuilt");
    }
    if operation == "ci-runs.add"
        && let Some(data) = said.pointer_mut("/data").and_then(Value::as_object_mut)
        && data.contains_key("location")
    {
        data.insert("location".into(), Value::String("<made>".into()));
    }
    if operation == "board"
        && let Some(data) = said.pointer_mut("/data").and_then(Value::as_object_mut)
        && data.contains_key("repository")
    {
        data.insert("repository".into(), Value::String("<repo>".into()));
    }
    if operation == "milestones.reschedule"
        && let Some(data) = said.pointer_mut("/data").and_then(Value::as_object_mut)
    {
        data.remove("roadmapUpdated");
    }
    said
}

/// The server's answer to a read, held against the same call run in the folder; the answer.
fn same_read(
    moved: &Moved,
    server: &Server,
    operation: &str,
    route: &str,
    input: Value,
    local_input: Value,
    caller: As,
) -> Value {
    let over_http = server.read(route, &input, caller);
    let answered = over_http.json();
    let (_, stdout) = canon_in(
        &moved.folder(),
        operation,
        &[],
        &moved.main,
        caller,
        &local_input,
        true,
    );
    let local: Value = serde_json::from_str(&stdout).expect("canon answers JSON");
    assert_eq!(said(&answered), said(&local), "{operation}");
    assert_eq!(
        answered["meta"]["x-canon"]["commit"], moved.main,
        "{operation}"
    );
    answered
}

/// The server's answer to a write, held against the same call run in a copy of the folder as it was; the answer.
#[expect(clippy::too_many_arguments, reason = "one call has this many parts")]
fn same_write(
    moved: &Moved,
    server: &Server,
    operation: &str,
    route: &str,
    input: Value,
    local_input: Value,
    commit: &str,
    caller: As,
) -> Value {
    let copy = moved.copy(&format!(
        "{}-{operation}",
        server.keys.load(Ordering::Relaxed)
    ));
    let before = moved.state();
    let over_http = server.write(route, &input, caller);
    let answered = over_http.json();
    let (_, stdout) = canon_in(&copy, operation, &[], commit, caller, &local_input, true);
    let local: Value = serde_json::from_str(&stdout).expect("canon answers JSON");
    assert_eq!(said(&answered), said(&local), "{operation}");
    assert_eq!(answered["ok"], true, "{operation}: {answered}");
    assert!(
        over_http.status == 200 || over_http.status == 201,
        "{operation}: {}",
        over_http.status
    );
    assert_ne!(moved.state().1, before.1, "{operation} was not committed");
    answered
}

fn with(mut value: Value, name: &str, member: Value) -> Value {
    value[name] = member;
    value
}

#[test]
fn server_front_01_each_daily_operation_answers_as_the_same_call_run_in_the_folder() {
    let moved = moved();
    let server = serving(&moved);
    let reviewed = moved.fixture.reviewed.clone();
    let main = moved.main.clone();

    same_read(
        &moved,
        &server,
        "status",
        "status",
        json!({}),
        json!({}),
        PLANNER,
    );
    let brief = same_read(
        &moved,
        &server,
        "briefs.get",
        &format!("briefs/{SECOND}"),
        json!({"body": true}),
        json!({"id": SECOND, "body": true}),
        LEAD,
    );
    let digest = brief["data"]["digest"].as_str().expect("a digest");
    same_read(
        &moved,
        &server,
        "briefs.check",
        &format!("briefs/{SECOND}/check"),
        json!({}),
        json!({"id": SECOND}),
        PLANNER,
    );
    // a review names the commit its reviewer had
    let review = json!({
        "change": SECOND, "round": 1, "verdict": "approve", "rev": main, "actor": "rev", "session": "rev-1",
        "digest": format!("{SECOND}={digest}"),
    });
    same_write(
        &moved,
        &server,
        "reviews.brief",
        "reviews/brief",
        review.clone(),
        review,
        &main,
        REVIEWER,
    );
    let approval = json!({
        "changes": [SECOND], "approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:2",
        "digest": [format!("{SECOND}={digest}")],
    });
    same_write(
        &moved,
        &server,
        "briefs.approve",
        "briefs/approve",
        approval.clone(),
        approval,
        &main,
        LEAD,
    );
    let scenario_review = json!({
        "scenarios": ["auth.sign-in.01"], "rev": reviewed, "reviewOutcome": "signed", "originalSpecRef": "brief",
        "actor": "rev-two", "session": "rev-two-1",
    });
    same_write(
        &moved,
        &server,
        "reviews.scenario",
        "reviews/scenario",
        scenario_review.clone(),
        scenario_review,
        &reviewed,
        As::agent("reviewer", "rev-two"),
    );
    let found = fixture::finding(2, 1, &reviewed);
    same_write(
        &moved,
        &server,
        "findings.create",
        "findings",
        found.clone(),
        found,
        &reviewed,
        REVIEWER,
    );
    let id = format!("{CHANGE}_2_1");
    let closed = json!({"disposition": "fixed", "resolutionRev": reviewed, "actor": "impl"});
    same_write(
        &moved,
        &server,
        "findings.close",
        &format!("findings/{id}/close"),
        closed.clone(),
        with(closed, "id", json!(id)),
        &reviewed,
        IMPLEMENTER,
    );

    // evidence add with its report uploaded first
    let report = junit(&["auth.sign-in.01".to_string()]);
    let (sha256, uploaded) = server.upload(report.as_bytes());
    assert_eq!(uploaded.status, 201);
    let evidence = json!({
        "scenario": "auth.sign-in.01", "rev": reviewed, "report": ["junit:target/junit.xml"], "ref": "ci:2",
    });
    let copy = moved.copy("evidence");
    fs::create_dir_all(copy.join("target")).expect("make the report folder");
    fs::write(copy.join("target/junit.xml"), &report).expect("write the report");
    let added = server.request(
        "POST",
        "evidence/add",
        &evidence,
        IMPLEMENTER,
        Form::Envelope,
        Some("evidence-1"),
        &[(&sha256, "target/junit.xml")],
    );
    let (_, stdout) = canon_in(
        &copy,
        "evidence.add",
        &[],
        &reviewed,
        IMPLEMENTER,
        &with(evidence, "idempotencyKey", json!("evidence-1")),
        true,
    );
    let local: Value = serde_json::from_str(&stdout).expect("canon answers JSON");
    assert_eq!(said(&added.json()), said(&local));
    assert_eq!(added.json()["ok"], true, "{:?}", added.json());
    assert!(!moved.folder().join("target/junit.xml").exists());

    let done =
        json!({"change": SECOND, "workflow": "smoke@1.0.0", "step": "design", "actor": "plan"});
    same_write(
        &moved,
        &server,
        "workflows.done",
        "workflows/done",
        done.clone(),
        done,
        &main,
        PLANNER,
    );
}

/// `gate.fix-look.22` on a server, where the actor and the session are those of the call.
#[test]
fn gate_fix_look_22_a_server_refuses_the_first_evidence_of_whoever_looked() {
    let moved = moved_with(true);
    let server = serving(&moved);
    let reviewed = moved.fixture.reviewed.clone();
    let mut blocker = fixture::finding(2, 1, &reviewed);
    blocker["severity"] = json!("blocker");
    blocker["introducedUnknown"] = json!(true);
    let raised = server.write("findings", &blocker, REVIEWER);
    assert!(raised.status < 300, "{}", raised.json());
    let fixed = json!({"disposition": "fixed", "resolutionRev": reviewed, "actor": "impl"});
    let closed = server.write(&format!("findings/{CHANGE}_2_1/close"), &fixed, IMPLEMENTER);
    assert!(closed.status < 300, "{}", closed.json());
    let look = json!({
        "scenarios": ["auth.sign-in.01"], "rev": reviewed, "reviewOutcome": "signed", "originalSpecRef": "brief",
        "actor": "rev-two",
    });
    let looked = server.write("reviews/scenario", &look, As::agent("reviewer", "rev-two"));
    assert!(looked.status < 300, "{}", looked.json());

    let kept = moved.state();
    let evidence = json!({
        "scenario": "auth.sign-in.01", "rev": reviewed, "class": "test-run", "ref": "ci:5",
    });
    let refused = server.write(
        "evidence/add",
        &evidence,
        As::agent("implementer", "rev-two"),
    );
    let error = refused.json()["error"].clone();
    assert_eq!(error["code"], "EVIDENCE_DENIED", "{error}");
    assert_eq!(error["reason"], "SELF_REVIEW", "{error}");
    assert_eq!(moved.state(), kept);
    let taken = server.write("evidence/add", &evidence, IMPLEMENTER);
    assert!(taken.status < 300, "{}", taken.json());
}

#[test]
fn server_front_02_the_run_form_holds_what_canon_prints_byte_for_byte() {
    let moved = moved();
    let server = serving(&moved);
    let mut failed = 0;
    for (operation, route, input, local_input) in [
        ("status", "status".to_string(), json!({}), json!({})),
        (
            "briefs.get",
            format!("briefs/{CHANGE}"),
            json!({"body": true}),
            json!({"id": CHANGE, "body": true}),
        ),
        // a command that fails answers its exit status and what it says, not an HTTP refusal
        (
            "briefs.get",
            "briefs/no-such-change".to_string(),
            json!({"body": true}),
            json!({"id": "no-such-change", "body": true}),
        ),
    ] {
        for (output, as_json) in [("text", false), ("json", true)] {
            let method = if input.as_object().is_some_and(serde_json::Map::is_empty) {
                "GET"
            } else {
                "QUERY"
            };
            let answered = server.request(
                method,
                &route,
                &input,
                PLANNER,
                Form::Run(output),
                None,
                &[],
            );
            assert_eq!(answered.status, 200);
            assert_eq!(
                answered.headers["content-type"],
                "application/vnd.canon.run+json"
            );
            let (exit, stdout, stderr) = canon_printed(
                &moved.folder(),
                operation,
                &[],
                &moved.main,
                PLANNER,
                &local_input,
                as_json,
            );
            assert_eq!(answered.json()["exit"], exit, "{operation} {output}");
            for (name, printed) in [("stdout", &stdout), ("stderr", &stderr)] {
                assert_eq!(
                    masked_text(answered.json()[name].as_str().unwrap_or_default()),
                    masked_text(printed),
                    "{operation} {output} {name}"
                );
            }
            failed += usize::from(exit != 0);
        }
    }
    assert_eq!(failed, 2, "the failing command, in text and in JSON");
}

#[test]
fn server_front_03_a_repeated_key_adds_nothing_and_another_input_under_it_conflicts() {
    let moved = moved();
    let server = serving(&moved);
    let found = fixture::finding(3, 1, &moved.fixture.reviewed);
    let send = |input: &Value| {
        server.request(
            "POST",
            "findings",
            input,
            REVIEWER,
            Form::Envelope,
            Some("finding-3-1"),
            &[],
        )
    };
    let first = send(&found);
    assert!(
        first.status == 200 || first.status == 201,
        "{}",
        first.json()
    );
    let kept = moved.state();
    let again = send(&found);
    assert_eq!(again.status, first.status);
    assert_eq!(said(&again.json()), said(&first.json()));
    assert_eq!(moved.state(), kept, "the repeat wrote something");
    let other = send(&with(found.clone(), "seq", json!(2)));
    assert_eq!(other.code(), (409, "IDEMPOTENCY_KEY_CONFLICT".to_string()));
    assert_eq!(moved.state(), kept);

    // the stored outcome is what one run printed: the other form that prints the same gets it, any other a conflict
    let asked = |input: &Value, form: Form, key: &str| {
        server.request("POST", "findings", input, REVIEWER, form, Some(key), &[])
    };
    let run = asked(&found, Form::Run("json"), "finding-3-1");
    assert_eq!(run.status, 200, "{}", run.json());
    assert_eq!(run.json()["exit"], 0);
    let text = asked(&found, Form::Run("text"), "finding-3-1");
    assert_eq!(text.code(), (409, "IDEMPOTENCY_KEY_CONFLICT".to_string()));
    assert_eq!(moved.state(), kept);

    let second = with(found, "seq", json!(3));
    let printed = asked(&second, Form::Run("text"), "finding-3-3");
    assert_eq!(printed.json()["exit"], 0, "{}", printed.json());
    let kept = moved.state();
    let envelope = asked(&second, Form::Envelope, "finding-3-3");
    assert_eq!(
        envelope.code(),
        (409, "IDEMPOTENCY_KEY_CONFLICT".to_string())
    );
    let again = asked(&second, Form::Run("text"), "finding-3-3");
    assert_eq!(again.json()["stdout"], printed.json()["stdout"]);
    assert_eq!(moved.state(), kept, "a repeat wrote something");
}

#[test]
fn server_front_04_an_unknown_repository_and_a_route_of_nothing_are_404() {
    let moved = moved();
    let server = serving(&moved);
    let unknown = server.get("/repos/acme/gadget/v2/status");
    assert_eq!(unknown.code(), (404, "REPOSITORY_NOT_FOUND".to_string()));
    assert_eq!(unknown.headers["canon-surface"], "v2");
    assert_eq!(unknown.headers["canon-version"], canon_server::VERSION);
    let old = server.get("/v1/server");
    assert_eq!(old.code(), (404, "OPERATION_NOT_FOUND".to_string()));
    let local = server.get(&format!("/repos/{REPOSITORY}/v2/init-check"));
    assert_eq!(local.code(), (404, "OPERATION_NOT_FOUND".to_string()));
    assert_eq!(server.get("/healthz").json()["ok"], true);
}

#[test]
fn server_front_05_the_openapi_document_is_derived_without_the_arguments_of_a_machine() {
    let moved = moved();
    let server = serving(&moved);
    let document = server
        .get(&format!("/repos/{REPOSITORY}/v2/openapi.json"))
        .json();
    assert_eq!(
        document["servers"][0]["url"],
        format!("http://{}/repos/{REPOSITORY}", server.address)
    );
    let scenario = &document["paths"]["/v2/reviews/scenario"]["post"];
    let body = &scenario["requestBody"]["content"]["application/json"]["schema"]["properties"];
    assert!(body["rev"].is_object(), "{body}");
    let mut writes = 0;
    for (route, item) in document["paths"].as_object().expect("the paths") {
        for method in ["get", "query", "post", "patch", "delete"] {
            let Some(operation) = item.get(method) else {
                continue;
            };
            let parameters = operation["parameters"].as_array().expect("the parameters");
            let body = &operation["requestBody"]["content"]["application/json"]["schema"];
            for dropped in ["repo", "as", "branch"] {
                assert!(
                    body["properties"][dropped].is_null()
                        && parameters.iter().all(|held| held["name"] != dropped),
                    "{method} {route}: {dropped}"
                );
            }
            if matches!(method, "post" | "patch" | "delete") {
                writes += 1;
                assert!(
                    parameters
                        .iter()
                        .any(|held| held["name"] == "Idempotency-Key"),
                    "{method} {route}"
                );
            }
        }
    }
    assert!(writes > 10, "{writes} writes");
}

#[test]
fn server_front_06_a_body_over_the_limit_is_refused_before_it_is_read() {
    let moved = moved();
    let server = serving(&moved);
    let bearer = ("Authorization", "Bearer agent-secret");
    let sha256 = "0".repeat(64);
    // the head alone is sent: the answer comes without one byte of the body
    let upload = send(
        server.address,
        "PUT",
        &format!("/repos/{REPOSITORY}/uploads/{sha256}"),
        &[bearer],
        b"",
        Some(25 * 1024 * 1024 + 1),
    );
    assert_eq!(upload.code(), (413, "INPUT_TOO_LARGE".to_string()));
    let call = send(
        server.address,
        "POST",
        &format!("/repos/{REPOSITORY}/v2/findings"),
        &[bearer, ("Content-Type", "application/json")],
        b"",
        Some(9 * 1024 * 1024),
    );
    assert_eq!(call.code(), (413, "INPUT_TOO_LARGE".to_string()));
}

/// A declared body is never read past what its call takes: the answer comes with none of it sent, the connection is
/// closed, and the next call is answered. A head past its limit gets no answer of a route.
#[test]
fn a_declared_body_is_never_read_past_the_limit() {
    const FAR: usize = 1_000_000_000_000_000;
    let moved = moved();
    let server = serving(&moved);
    let bearer = ("Authorization", "Bearer agent-secret");
    let upload = format!("/repos/{REPOSITORY}/uploads/{}", "0".repeat(64));
    let findings = format!("/repos/{REPOSITORY}/v2/findings");
    for (method, path, headers, status) in [
        ("POST", findings.as_str(), &[][..], 401),
        ("POST", "/nothing", &[][..], 404),
        ("PUT", upload.as_str(), &[bearer][..], 413),
        ("GET", "/healthz", &[][..], 200),
    ] {
        let answered = send(server.address, method, path, headers, b"", Some(FAR));
        assert_eq!(answered.status, status, "{path}");
        assert_eq!(answered.headers["connection"], "close", "{path}");
        assert_eq!(server.get("/healthz").status, 200, "after {path}");
    }

    let mut socket = TcpStream::connect(server.address).expect("connect to the server");
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a read timeout");
    let head = format!(
        "GET /healthz HTTP/1.1\r\nHost: x\r\nLong: {}\r\n\r\n",
        "a".repeat(70_000)
    );
    // the server closes before the last bytes are sent, so either call may fail
    let _ = socket.write_all(head.as_bytes());
    let mut answer = Vec::new();
    let _ = socket.read_to_end(&mut answer);
    assert!(!answer.starts_with(b"HTTP/1.1 200"), "a head of 70 kB");
    assert_eq!(server.get("/healthz").status, 200);
}

/// Connections that send nothing, or a head and no body, hold no other call back.
#[test]
fn a_waiting_connection_holds_no_other_call() {
    let moved = moved();
    let server = serving(&moved);
    let mut waiting: Vec<TcpStream> = (0..70)
        .map(|_| TcpStream::connect(server.address).expect("connect to the server"))
        .collect();
    for socket in &mut waiting[..35] {
        socket
            .write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\n\r\n")
            .expect("send a head");
    }
    let started = Instant::now();
    assert_eq!(server.get("/healthz").status, 200);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

/// canon-server keeps at most 256 connections.
#[test]
fn canon_server_keeps_at_most_256_connections() {
    let moved = moved();
    let server = serving(&moved);
    // more than the 256 and the places kept for health checks together
    let mut waiting: Vec<TcpStream> = (0..280)
        .map(|index| {
            // the server takes what has arrived before its queue is full
            if index % 64 == 63 {
                std::thread::sleep(Duration::from_millis(20));
            }
            TcpStream::connect(server.address).expect("connect to the server")
        })
        .collect();
    let mut read = |index: usize, wait: Duration| {
        let socket = &mut waiting[index];
        socket.set_read_timeout(Some(wait)).expect("a read timeout");
        socket.read(&mut [0]).map_err(|problem| problem.kind())
    };

    assert_eq!(server.get("/healthz").status, 200);
    // nothing else is answered on those places
    assert_eq!(server.get("/nothing").status, 503);
    // the first 256 are open, and of those over them only the newest
    for open in [0, 255, 279] {
        let answer = read(open, Duration::from_millis(100));
        assert_eq!(answer, Err(std::io::ErrorKind::WouldBlock), "{open}");
    }
    assert_eq!(read(256, Duration::from_secs(5)), Ok(0));

    // the server ends them itself, and the places are free again
    assert_eq!(read(255, Duration::from_secs(20)), Ok(0));
    assert_eq!(server.get("/nothing").status, 404);
}

/// A head that does not arrive whole in time is answered 408.
#[test]
fn a_head_that_does_not_arrive_whole_is_answered_408() {
    let moved = moved();
    let server = serving(&moved);
    let mut socket = TcpStream::connect(server.address).expect("connect to the server");
    socket
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a read timeout");
    socket
        .write_all(b"GET /healthz HTTP/1.1\r\n")
        .expect("send a part of the head");
    let mut answer = Vec::new();
    socket
        .read_to_end(&mut answer)
        .expect("the server answers and closes");
    assert!(
        answer.starts_with(b"HTTP/1.1 408"),
        "{}",
        String::from_utf8_lossy(&answer)
    );
}

/// canon-server answers again once connections close, whatever its limit of open files.
#[test]
fn canon_server_answers_again_at_any_limit_of_open_files() {
    let moved = moved();
    let settings = settings_of(&moved, &canon_binary());
    // a connection takes two files, so an odd and an even number left end in different calls
    for limit in ["48", "49"] {
        let mut child = Command::new("sh")
            .args([
                "-c",
                "ulimit -n \"$1\" && shift && exec \"$@\"",
                "sh",
                limit,
            ])
            .arg(env!("CARGO_BIN_EXE_canon-server"))
            .args(["serve", "--listen", "127.0.0.1:0", "--config"])
            .arg(&settings)
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the server");
        // kept open to the end: the server logs to it
        let mut log = BufReader::new(child.stderr.take().expect("a pipe"));
        let _served = Running(child);
        let mut line = String::new();
        log.read_line(&mut line)
            .expect("the server says it listens");
        let started: Value = serde_json::from_str(&line).expect("one JSON line");
        let address: SocketAddr = started["listen"]
            .as_str()
            .and_then(|listen| listen.parse().ok())
            .expect("an address");

        let waiting: Vec<TcpStream> = (0..40)
            .map(|_| TcpStream::connect(address).expect("connect to the server"))
            .collect();
        std::thread::sleep(Duration::from_millis(500));
        drop(waiting);

        let started = Instant::now();
        let answered = loop {
            let mut socket = TcpStream::connect(address).expect("connect to the server");
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .expect("a read timeout");
            let mut answer = Vec::new();
            let asked = socket
                .write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\n\r\n")
                .and_then(|()| socket.read_to_end(&mut answer));
            if asked.is_ok() && answer.starts_with(b"HTTP/1.1 200") {
                break true;
            }
            if started.elapsed() > Duration::from_secs(15) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(answered, "with {limit} files");
    }
}

#[test]
fn server_front_07_an_upload_is_kept_by_its_hash_for_a_day() {
    let moved = moved();
    let server = serving(&moved);
    let kept = moved.state();
    let report = junit(&["auth.sign-in.02".to_string()]);
    let (sha256, first) = server.upload(report.as_bytes());
    assert_eq!(first.status, 201);
    assert_eq!(server.upload(report.as_bytes()).1.status, 200);
    let wrong = send(
        server.address,
        "PUT",
        &format!("/repos/{REPOSITORY}/uploads/{}", "0".repeat(64)),
        &[("Authorization", "Bearer agent-secret")],
        b"other bytes",
        None,
    );
    assert_eq!(wrong.code(), (422, "INPUT_INVALID".to_string()));
    let uploads = Uploads::new(&moved.data);
    uploads.sweep(SystemTime::now() + Duration::from_hours(23));
    assert!(uploads.find(&widget(), &sha256).is_some());
    uploads.sweep(SystemTime::now() + Duration::from_hours(25));
    assert!(uploads.find(&widget(), &sha256).is_none());
    let evidence = json!({
        "scenario": "auth.sign-in.02", "rev": moved.fixture.reviewed, "report": ["junit:target/junit.xml"],
        "ref": "ci:3",
    });
    let gone = server.request(
        "POST",
        "evidence/add",
        &evidence,
        IMPLEMENTER,
        Form::Envelope,
        Some("evidence-gone"),
        &[(&sha256, "target/junit.xml")],
    );
    assert_eq!(gone.code(), (404, "UPLOAD_NOT_FOUND".to_string()));
    assert_eq!(moved.state(), kept);

    // the server sweeps by itself, from its start
    let (sha256, _) = server.upload(report.as_bytes());
    let path = Uploads::new(&moved.data)
        .find(&widget(), &sha256)
        .expect("the upload");
    fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_hours(25)))
        .expect("age the upload");
    let _second = serving(&moved);
    let started = Instant::now();
    while path.exists() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!path.exists(), "an upload a day old is still there");
}

/// HTTP lets whatever stands between join the header lines of one name with a comma: both files still reach canon.
#[test]
fn files_named_in_one_header_line_are_each_found() {
    let moved = moved();
    let body = format!(
        "case \"$1\" in works) ;; works-*) exit 0 ;; *) exec '{}' \"$@\" ;; esac\ncat > /dev/null\n\
         case \"$CANON_REQUEST_FILES\" in *'\"draft.md\"'*'\"one,two.json\"'*|*'\"one,two.json\"'*'\"draft.md\"'*) ;; *) exit 9 ;; esac\n\
         echo '{{\"ok\":true,\"data\":{{}}}}'",
        canon_binary().display()
    );
    let canon = script(&moved, "works", &body);
    let server = start(&moved, canon, Duration::from_secs(60));
    let save = |files: &[(&str, &str)]| {
        let input = json!({"file": "draft.md", "rows": "one,two.json"});
        let route = "works/w1/save";
        server.request(
            "POST",
            route,
            &input,
            IMPLEMENTER,
            Form::Envelope,
            Some("k"),
            files,
        )
    };
    for joined in [false, true] {
        let (draft, _) = server.upload(b"# a draft\n");
        let (rows, _) = server.upload(b"[]");
        let both = format!("draft.md, {rows} one%2Ctwo.json");
        let answered = if joined {
            save(&[(&draft, &both)])
        } else {
            save(&[(&draft, "draft.md"), (&rows, "one%2Ctwo.json")])
        };
        assert_eq!(
            answered.status,
            200,
            "joined: {joined}: {}",
            answered.json()
        );
    }
    let cut = save(&[("0", "draft.md,")]);
    assert_eq!(cut.code(), (400, "INPUT_INVALID".to_string()));
}

#[test]
fn a_file_sent_for_a_work_is_gone_when_the_call_ends_however_it_ends() {
    const TITLE: &str = "the-hidden-title";
    let moved = moved();
    let left = moved.data.join(format!("uploads/{REPOSITORY}/.taken-1-0"));
    fs::create_dir_all(&left).expect("what a killed server left");
    fs::write(left.join("a"), TITLE).expect("write it");
    // it takes the draft of w1, refuses the one of w2 and breaks at the one of w3
    let body = format!(
        "case \"$1\" in works) ;; works-*) exit 0 ;; *) exec '{}' \"$@\" ;; esac\ncat > /dev/null\n\
         grep -q {TITLE} \"$(printf %s \"$CANON_REQUEST_FILES\" | sed 's/.*:\"\\(.*\\)\"}}/\\1/')\" || exit 9\n\
         case \"$CANON_ROLE\" in planner) echo '{{\"ok\":false,\"error\":{{\"code\":\"INPUT_INVALID\",\"category\":\"INVALID\",\"message\":\"no\"}}}}'; exit 2 ;; reviewer) kill -9 $$ ;; esac\n\
         echo '{{\"ok\":true,\"data\":{{}}}}'",
        canon_binary().display()
    );
    let canon = script(&moved, "works", &body);
    let server = start(&moved, canon, Duration::from_secs(60));
    let holding = || {
        let uploads = files(&moved.data.join("uploads"), |_| true);
        let mut held = Vec::new();
        for (path, bytes) in uploads {
            if String::from_utf8_lossy(&bytes).contains(TITLE) {
                held.push(path);
            }
        }
        held
    };
    let draft = format!("# {TITLE}\n");
    let save = |caller: As, input: &Value, sha256: &str| {
        let files = [(sha256, "draft.md")];
        server.request(
            "POST",
            "works/w1/save",
            input,
            caller,
            Form::Envelope,
            Some("k"),
            &files,
        )
    };
    let as_role = |role: &'static str| As {
        role: Some(role),
        ..IMPLEMENTER
    };
    let named = json!({"file": "draft.md"});
    let reader = As {
        token: "reader-secret",
        ..IMPLEMENTER
    };
    for (what, caller, input, status) in [
        ("saved", IMPLEMENTER, &named, 200),
        ("refused by canon", as_role("planner"), &named, 422),
        ("a broken canon", as_role("reviewer"), &named, 500),
        ("refused before the run", reader, &named, 403),
        (
            "an input of another form",
            IMPLEMENTER,
            &json!({"file": 7}),
            422,
        ),
    ] {
        let (sha256, sent) = server.upload(draft.as_bytes());
        assert_eq!(sent.status, 201, "{what}: the file was gone before");
        assert_eq!(holding().len(), 1, "{what}");
        let answered = save(caller, input, &sha256);
        assert_eq!(answered.status, status, "{what}: {}", answered.json());
        assert_eq!(holding(), Vec::<String>::new(), "{what}");
    }

    // a repeat is told to send the file again, and then it is taken
    let (sha256, _) = server.upload(draft.as_bytes());
    assert_eq!(save(IMPLEMENTER, &named, &sha256).status, 200);
    let gone = save(IMPLEMENTER, &named, &sha256);
    assert_eq!(gone.code(), (404, "UPLOAD_NOT_FOUND".to_string()));
    server.upload(draft.as_bytes());
    assert_eq!(save(IMPLEMENTER, &named, &sha256).status, 200);
    assert_eq!(
        files(&moved.data, |_| true)
            .values()
            .filter(|bytes| String::from_utf8_lossy(bytes).contains(TITLE))
            .count(),
        0
    );
}

#[test]
fn a_file_sent_for_a_work_is_gone_when_its_run_takes_too_long() {
    let moved = moved();
    let body = format!(
        "case \"$1\" in works) exec sleep 5 ;; works-*) exit 0 ;; *) exec '{}' \"$@\" ;; esac",
        canon_binary().display()
    );
    let server = start(
        &moved,
        script(&moved, "slow", &body),
        Duration::from_secs(1),
    );
    let (sha256, _) = server.upload(b"a draft\n");
    let left = || files(&moved.data.join("uploads"), |_| true).len();
    assert_eq!(left(), 1);
    let answered = server.request(
        "POST",
        "works/w1/save",
        &json!({"file": "draft.md"}),
        IMPLEMENTER,
        Form::Envelope,
        Some("k"),
        &[(sha256.as_str(), "draft.md")],
    );
    assert_eq!(answered.code(), (503, "CANON_TIMEOUT".to_string()));
    assert_eq!(left(), 0);
}

#[test]
fn server_front_08_no_call_reads_or_places_a_file_of_the_server() {
    let moved = moved();
    let server = serving(&moved);
    let kept = moved.state();
    let (sha256, _) = server.upload(b"x");
    let evidence = |artifact: &str| json!({"scenario": "auth.sign-in.01", "rev": moved.fixture.reviewed, "artifact": [artifact], "ref": "ci:4"});
    for (input, uploads) in [
        (evidence("/etc/hostname"), Vec::new()),
        (evidence("../../tokens.json"), Vec::new()),
        (evidence("canon.yaml"), Vec::new()),
        (evidence(".git/config"), Vec::new()),
        (
            evidence(".canon/policy.yaml"),
            vec![(sha256.as_str(), ".canon/policy.yaml")],
        ),
        (
            evidence("shot.png"),
            vec![
                (sha256.as_str(), "shot.png"),
                (sha256.as_str(), "extra.json"),
            ],
        ),
    ] {
        let answered = server.request(
            "POST",
            "evidence/add",
            &input,
            IMPLEMENTER,
            Form::Envelope,
            Some("placed"),
            &uploads,
        );
        assert_eq!(
            answered.code(),
            (422, "INPUT_INVALID".to_string()),
            "{input}"
        );
    }
    // the profile is a setting like canon.yaml, whatever the case of its letters
    for name in ["canon.project.yaml", "Canon.Project.yaml"] {
        let answered = server.request(
            "POST",
            "evidence/add",
            &evidence(name),
            IMPLEMENTER,
            Form::Envelope,
            Some("placed"),
            &[(sha256.as_str(), name)],
        );
        assert_eq!(
            (answered.code(), &answered.json()["error"]["message"]),
            (
                (422, "INPUT_INVALID".to_string()),
                &json!("a file cannot be placed there")
            ),
            "{name}"
        );
    }
    assert_eq!(moved.state(), kept);

    // a test file is one of the code: no path to a file of the server's folder is taken, not through a link either
    let link = moved.folder().join("linked");
    let tested = |path: &str| json!({"scenario": "auth.sign-in.02", "rev": moved.fixture.reviewed, "ref": "ci:4", "testFile": path});
    for path in [
        "/etc/hostname",
        "../../tokens.json",
        "canon.yaml",
        "./canon.yaml",
        ".git/config",
        ".canon/policy.yaml",
        "linked/hostname",
    ] {
        // a refused call puts the folder back, and the link with it
        if link.symlink_metadata().is_err() {
            std::os::unix::fs::symlink("/etc", &link).expect("make a link");
        }
        let answered = server.write("evidence/add", &tested(path), IMPLEMENTER);
        assert_eq!(
            (answered.code(), &answered.json()["error"]["field"]),
            ((422, "INPUT_INVALID".to_string()), &json!("/testFile")),
            "{path}"
        );
    }
    drop(fs::remove_file(&link));
    assert_eq!(moved.state(), kept);
    let report = junit(&["auth.sign-in.02".to_string()]);
    let (report_sha256, _) = server.upload(report.as_bytes());
    let taken = server.request(
        "POST",
        "evidence/add",
        &with(
            tested("src/lib.rs"),
            "report",
            json!(["junit:target/junit.xml"]),
        ),
        IMPLEMENTER,
        Form::Envelope,
        Some("tested"),
        &[(&report_sha256, "target/junit.xml")],
    );
    assert!(taken.status < 300, "{}", taken.json());

    // a path inside a report opens a file of the call or of the code, never another one of the server's folder
    fs::write(moved.folder().join("own.txt"), "kept by the server\n").expect("write a file");
    let reported = |attributes: &str, inside: &str, key: &str| {
        let report = format!(
            "<testsuites><testsuite name=\"page\" tests=\"1\" failures=\"0\"><testcase classname=\"page\" \
             name=\"auth_sign_in_02\" time=\"0.1\"{attributes}>{inside}</testcase></testsuite></testsuites>\n"
        );
        let (sha256, _) = server.upload(report.as_bytes());
        let input = json!({
            "scenario": "auth.sign-in.02", "rev": moved.fixture.reviewed, "ref": "ci:6",
            "report": ["junit:target/junit.xml"],
        });
        let uploads = [(sha256.as_str(), "target/junit.xml")];
        server.request(
            "POST",
            "evidence/add",
            &input,
            IMPLEMENTER,
            Form::Envelope,
            Some(key),
            &uploads,
        )
    };
    let kept = moved.state();
    for (path, key) in [
        ("../own.txt", "attached-own"),
        ("../canon.yaml", "attached-settings"),
        ("../.git/config", "attached-git"),
    ] {
        let attached = format!("<system-out>[[ATTACHMENT|{path}]]</system-out>");
        let answered = reported("", &attached, key);
        assert_eq!(
            answered.code().1,
            "EVIDENCE_BINDING_DENIED",
            "{path}: {}",
            answered.json()
        );
        assert_eq!(moved.state(), kept, "{path}");
    }
    for (path, key) in [("own.txt", "source-own"), (".git/config", "source-git")] {
        let answered = reported(&format!(" file=\"{path}\""), "", key);
        assert!(answered.status < 300, "{}", answered.json());
        let quoted = format!("\"{path}\"");
        for (name, record) in moved.state().0 {
            let record = String::from_utf8_lossy(&record);
            assert!(!record.contains(&quoted), "{name}: {record}");
        }
    }
}

/// Every check of who calls, in both forms: the status and the code are the same.
#[test]
fn server_front_09_role_token_and_scope_are_checked_alike_in_both_forms() {
    let moved = moved();
    let server = serving(&moved);
    let kept = moved.state();
    let found = fixture::finding(4, 1, &moved.fixture.reviewed);
    let caller = |token: &'static str, role: Option<&'static str>| As {
        token,
        role,
        actor: Some("rev"),
    };
    let cases: [(As, (u16, &str)); 8] = [
        (
            caller("no-such-token", Some("reviewer")),
            (401, "AUTHENTICATION_REQUIRED"),
        ),
        (
            caller("person-secret", Some("reviewer")),
            (403, "OWNER_DENIED"),
        ),
        (
            caller("stranger-secret", Some("reviewer")),
            (403, "OWNER_DENIED"),
        ),
        (
            caller("reader-secret", Some("reviewer")),
            (403, "OWNER_DENIED"),
        ),
        (caller("ci-secret", Some("reviewer")), (403, "OWNER_DENIED")),
        (caller("agent-secret", None), (422, "ROLE_INVALID")),
        (caller("agent-secret", Some("human")), (422, "ROLE_INVALID")),
        (
            As {
                token: "agent-secret",
                role: Some("reviewer"),
                actor: None,
            },
            (422, "INPUT_INVALID"),
        ),
    ];
    for (as_who, (status, code)) in cases {
        for form in [Form::Envelope, Form::Run("json"), Form::Run("text")] {
            let answered =
                server.request("POST", "findings", &found, as_who, form, Some("who"), &[]);
            assert_eq!(
                answered.code(),
                (status, code.to_string()),
                "{} {:?}",
                as_who.token,
                as_who.role
            );
        }
    }
    // a read needs no role, but a wrong one is refused, and no sign-on is taken for one
    for (as_who, code) in [
        (caller("agent-secret", Some("human")), "ROLE_INVALID"),
        (caller("person-secret", Some("reviewer")), "OWNER_DENIED"),
    ] {
        assert_eq!(server.read("status", &json!({}), as_who).code().1, code);
    }
    let dropped = server.write("findings", &with(found, "as", json!("planner")), REVIEWER);
    assert_eq!(dropped.code(), (422, "INPUT_INVALID".to_string()));
    // no token at all, in each form
    let body = serde_json::to_vec(&fixture::finding(4, 1, &moved.fixture.reviewed))
        .expect("the finding serializes");
    for output in [None, Some("json"), Some("text")] {
        let mut headers = vec![
            ("Content-Type", "application/json"),
            ("Canon-Role", "reviewer"),
            ("Canon-Actor", "rev"),
        ];
        if let Some(output) = output {
            headers.push(("Accept", "application/vnd.canon.run+json"));
            headers.push(("Canon-Output", output));
        }
        let path = format!("/repos/{REPOSITORY}/v2/findings");
        let answered = send(server.address, "POST", &path, &headers, &body, None);
        assert_eq!(
            answered.code(),
            (401, "AUTHENTICATION_REQUIRED".to_string()),
            "{output:?}"
        );
    }
    assert_eq!(moved.state(), kept);
}

#[test]
fn server_client_17_a_read_asks_for_neither_a_role_nor_an_actor() {
    let moved = moved();
    let server = serving(&moved);
    let kept = moved.state();
    let nobody = As {
        token: "agent-secret",
        role: None,
        actor: None,
    };
    let status = server.read("status", &json!({}), nobody);
    assert_eq!(status.status, 200, "{}", status.json());
    let told = |answered: &Answered| answered.json()["data"].get("waitingOn").is_some();
    // JSON lists as `meta.next` only what runs as it stands, as in local mode: the steps are counted in the text
    let listed = |who: As| {
        let form = Form::Run("text");
        let answered = server.request("GET", "status", &json!({}), who, form, None, &[]);
        let text = answered.json()["stdout"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let shown = text.lines().filter(|line| line.starts_with("  # ")).count();
        let more = text
            .lines()
            .find_map(|line| line.strip_prefix("  … ")?.split(' ').next()?.parse().ok());
        shown + more.unwrap_or(0_usize)
    };
    assert!(
        !told(&status)
            && told(&server.read("status", &json!({}), REVIEWER))
            && listed(nobody) > listed(REVIEWER),
        "without a role no step is held back for another role: {} and {}",
        listed(nobody),
        listed(REVIEWER)
    );
    for (who, logged) in [(nobody, "agent"), (REVIEWER, "rev")] {
        let answered = server.read("query", &json!({"kind": "evidence"}), who);
        assert_eq!(answered.status, 200, "{}", answered.json());
        let log = std::fs::read_to_string(moved.folder().join(".canon/audit/access.jsonl"))
            .expect("the access log");
        let last: Value = serde_json::from_str(log.lines().last().expect("a line")).expect("JSON");
        assert_eq!(last["actor"], logged, "{last}");
    }
    let stranger = As {
        role: Some("human"),
        ..nobody
    };
    let refused = server.read("status", &json!({}), stranger);
    assert_eq!(refused.code(), (422, "ROLE_INVALID".to_string()));
    let found = fixture::finding(4, 1, &moved.fixture.reviewed);
    let no_actor = As {
        actor: None,
        ..REVIEWER
    };
    for (who, code) in [(nobody, "ROLE_INVALID"), (no_actor, "INPUT_INVALID")] {
        let refused = server.write("findings", &found, who);
        assert_eq!(refused.code(), (422, code.to_string()));
    }
    assert_eq!(moved.state(), kept);
}

#[test]
fn server_front_20_a_record_about_code_names_a_commit_the_host_has() {
    let moved = moved();
    let server = serving(&moved);
    let kept = moved.state();
    let finding = fixture::finding(4, 1, &moved.fixture.reviewed);
    let review = json!({
        "scenarios": ["auth.sign-in.01"], "rev": moved.fixture.reviewed, "reviewOutcome": "signed",
        "originalSpecRef": "brief", "actor": "rev-two",
    });
    let evidence =
        json!({"scenario": "auth.sign-in.01", "rev": moved.fixture.reviewed, "ref": "ci:5"});
    for (route, input, caller) in [
        ("findings", finding, REVIEWER),
        ("reviews/scenario", review, As::agent("reviewer", "rev-two")),
        ("evidence/add", evidence, IMPLEMENTER),
    ] {
        let mut unnamed = input.clone();
        unnamed.as_object_mut().expect("an object").remove("rev");
        let answered = server.write(route, &unnamed, caller);
        assert_eq!(
            answered.code(),
            (400, "COMMIT_REQUIRED".to_string()),
            "{route}"
        );
        let answered = server.write(route, &with(input, "rev", json!("1".repeat(40))), caller);
        assert_eq!(
            answered.code(),
            (404, "COMMIT_NOT_FOUND".to_string()),
            "{route}"
        );
        assert_eq!(moved.state(), kept, "{route} wrote something");
    }
    // the commit a finding names as its resolution is judged by the same rule
    let resolved = |sha: String| {
        let finding = fixture::finding(4, 1, &moved.fixture.reviewed);
        with(finding, "resolutionRev", json!(sha))
    };
    let answered = server.write("findings", &resolved("3".repeat(40)), REVIEWER);
    assert_eq!(
        (answered.code(), &answered.json()["error"]["field"]),
        (
            (404, "COMMIT_NOT_FOUND".to_string()),
            &json!("/resolutionRev")
        )
    );
    let answered = server.write("findings", &resolved("3".repeat(8)), REVIEWER);
    assert_eq!(answered.code(), (422, "INPUT_INVALID".to_string()));
    assert_eq!(moved.state(), kept, "a resolution nobody has was written");

    // while the code host does not answer, a commit the server does not have yet cannot be judged
    let mut moved = moved;
    let silent = Source {
        base: "http://127.0.0.1:9".to_string(),
        credentials: None,
        proves_absence: true,
    };
    moved.code = Arc::new(Code::new(
        Arc::clone(&moved.store),
        BTreeMap::from([("acme".to_string(), silent)]),
    ));
    let server = serving(&moved);
    let finding = fixture::finding(4, 1, &"2".repeat(40));
    let answered = server.write("findings", &finding, REVIEWER);
    assert_eq!(answered.code(), (503, "UPSTREAM_UNAVAILABLE".to_string()));
    assert_eq!(moved.state(), kept, "written without the code host");
    let finding = with(
        fixture::finding(4, 1, &moved.fixture.reviewed),
        "resolutionRev",
        json!("2".repeat(40)),
    );
    let answered = server.write("findings", &finding, REVIEWER);
    assert_eq!(answered.code(), (503, "UPSTREAM_UNAVAILABLE".to_string()));
    assert_eq!(
        moved.state(),
        kept,
        "a resolution written without the code host"
    );
}

#[test]
fn server_front_25_a_review_of_a_brief_that_names_no_commit_takes_the_default_branch_s_tip() {
    let moved = moved();
    let server = serving(&moved);
    let main = moved.main.as_str();
    let note = format!(
        "no --rev was given: took {}, the tip of the default branch",
        &main[..8]
    );
    let change = format!("changes/{SECOND}");
    let asked = json!({"body": true});
    let shown = server.read(&format!("briefs/{SECOND}"), &asked, REVIEWER);
    let digest = shown.json()["data"]["digest"].clone();
    let digest = format!("{SECOND}={}", digest.as_str().expect("a digest"));
    let review = |round: u32, verdict: &str| {
        json!({
            "change": SECOND, "round": round, "verdict": verdict, "actor": "rev", "session": "rev-1",
            "digest": digest.as_str(),
        })
    };

    let first = server.write("reviews/brief", &review(1, "revise"), REVIEWER);
    let first = first.json();
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["meta"]["x-canon"]["note"], note.as_str(), "{first}");
    let held = server.read(&change, &json!({}), REVIEWER).json();
    let reviews = &held["data"]["reviews"]["items"];
    assert_eq!(reviews[0]["commit"], main, "{held}");

    let finding = json!({
        "change": SECOND, "round": 1, "seq": 1, "severity": "note", "actor": "rev",
        "summary": "A step is unclear", "introducedUnknown": true,
        "review": reviews[0]["record"]["review_id"],
    });
    let found = server.write("findings", &finding, REVIEWER).json();
    assert_eq!(found["ok"], true, "{found}");
    assert_eq!(found["meta"]["x-canon"]["note"], note.as_str(), "{found}");
    let held = server.read(&change, &json!({}), REVIEWER).json();
    assert_eq!(
        held["data"]["findings"]["items"][0]["commit"], main,
        "{held}"
    );

    let reviewed = moved.fixture.reviewed.as_str();
    // by another reviewer: a later review by the same one would supersede the first
    let named = with(review(1, "approve"), "rev", json!(reviewed));
    let named = with(named, "actor", json!("rev-two"));
    let named = with(named, "session", json!("rev-two-1"));
    let second = As::agent("reviewer", "rev-two");
    let named = server.write("reviews/brief", &named, second).json();
    assert_eq!(named["ok"], true, "{named}");
    assert!(named["meta"]["x-canon"]["note"].is_null(), "{named}");
    let held = server.read(&change, &json!({}), REVIEWER).json();
    let items = held["data"]["reviews"]["items"].as_array();
    assert!(
        items.is_some_and(|items| items.iter().any(|item| item["commit"] == reviewed)),
        "{held}"
    );

    // a close keeps what the record says of its commit
    let closed = json!({"disposition": "fixed", "resolutionRev": reviewed, "actor": "impl"});
    let route = format!("findings/{SECOND}_1_1/close");
    let closed = server.write(&route, &closed, IMPLEMENTER).json();
    assert_eq!(closed["ok"], true, "{closed}");

    // the export still tells a filled commit from a named one, in JSON and to a person
    let out = moved.fixture.scratch("out");
    export(&moved.store, &widget(), &out).expect("export");
    let asked = json!({"id": SECOND});
    let (_, answered) = canon_in(&out, "changes.get", &[], main, REVIEWER, &asked, true);
    let answered: Value = serde_json::from_str(&answered).expect("canon answers JSON");
    let listed = answered["data"]["reviews"]["items"]
        .as_array()
        .expect("reviews");
    let marks: BTreeSet<(&str, bool)> = listed
        .iter()
        .map(|item| {
            let commit = item["commit"].as_str().unwrap_or_default();
            (commit, item["record"]["commit_defaulted"] == true)
        })
        .collect();
    assert_eq!(marks, BTreeSet::from([(main, true), (reviewed, false)]));
    let record = &answered["data"]["findings"]["items"][0]["record"];
    assert_eq!(record["disposition"], "fixed", "{answered}");
    assert_eq!(record["commit_defaulted"], true, "{answered}");
    let (_, text) = canon_in(&out, "changes.get", &[], main, REVIEWER, &asked, false);
    for kind in ["review", "finding"] {
        let line = format!("{kind} by rev on {} (defaulted)", &main[..8]);
        assert!(text.contains(&line), "{text}");
    }
    assert!(!text.contains(&reviewed[..8]), "{text}");

    // what judges code is never guessed: a scenario review, and a finding of one
    let kept = moved.state();
    let of_code = kept
        .0
        .iter()
        .filter(|(path, _)| path.contains("kind=review/"))
        .filter_map(|(_, bytes)| serde_json::from_slice::<Value>(bytes).ok())
        .find(|record| record["review_id"].is_string() && record["plan"].is_null())
        .expect("the fixture reviews its scenarios");
    let scenario_review = json!({
        "scenarios": ["auth.sign-in.01"], "reviewOutcome": "signed", "originalSpecRef": "brief",
        "actor": "rev-two",
    });
    let finding = with(finding, "review", of_code["review_id"].clone());
    let finding = with(finding, "seq", json!(2));
    for (route, input, caller) in [
        (
            "reviews/scenario",
            scenario_review,
            As::agent("reviewer", "rev-two"),
        ),
        ("findings", finding, REVIEWER),
    ] {
        let answered = server.write(route, &input, caller);
        assert_eq!(
            answered.code(),
            (400, "COMMIT_REQUIRED".to_string()),
            "{route}"
        );
        let said = answered.json().to_string();
        assert!(!said.contains(&main[..8]), "{route}: {said}");
        assert_eq!(moved.state(), kept, "{route} wrote something");
    }
}

#[test]
fn server_front_21_a_gate_is_asked_about_the_route_s_repository_only() {
    let moved = moved();
    let seen = moved.fixture.scratch("asked").join("input");
    let body = format!(
        "cat > {}\necho '{{\"ok\":true,\"data\":{{}},\"meta\":{{}}}}'",
        seen.display()
    );
    let server = start(
        &moved,
        script(&moved, "asked", &body),
        Duration::from_secs(30),
    );
    for named in [
        json!(7),
        json!("Acme/Widget#7"),
        json!("https://github.com/acme/widget/pull/7"),
    ] {
        let answered = server.read("gate/check", &json!({"pullRequest": named}), LEAD);
        assert_eq!(answered.status, 200, "{named}: {}", answered.json());
        let input: Value = serde_json::from_slice(&fs::read(&seen).expect("canon got its input"))
            .expect("the input is JSON");
        assert_eq!(input["pullRequest"], "acme/widget#7", "{named}");
    }
    fs::remove_file(&seen).expect("forget the last input");
    for named in [
        json!("acme/gadget#7"),
        json!("https://github.com/other/widget/pull/7"),
    ] {
        let answered = server.read("gate/check", &json!({"pullRequest": named}), LEAD);
        assert_eq!(
            answered.code(),
            (422, "INPUT_INVALID".to_string()),
            "{named}"
        );
        assert!(!seen.exists(), "canon ran for {named}");
    }
}

/// canon takes `limit`, `cursor`, `all`, `commit` and `planDigest` as options only; over HTTP they travel in the query.
#[test]
fn server_front_23_a_list_is_paged_and_a_plan_is_previewed_and_committed() {
    let moved = moved();
    let server = serving(&moved);
    let of_change = json!({"change": CHANGE});
    let listed = |query: &str, options: &[&str]| -> Value {
        let route = format!("findings?{query}");
        let answered = server.read(&route, &of_change, LEAD).json();
        let (_, stdout) = canon_in(
            &moved.folder(),
            "findings.list",
            options,
            &moved.main,
            LEAD,
            &of_change,
            true,
        );
        let local: Value = serde_json::from_str(&stdout).expect("canon answers JSON");
        assert_eq!(said(&answered), said(&local), "{query}");
        assert_eq!(answered["ok"], true, "{query}: {answered}");
        answered
    };
    let first = listed("limit=1", &["--limit=1"]);
    let cursor = first["meta"]["page"]["nextCursor"]
        .as_str()
        .expect("a second page");
    let second = listed(
        &format!("limit=1&cursor={}", atip::step::encode_component(cursor)),
        &["--limit=1", &format!("--cursor={cursor}")],
    );
    assert_ne!(second["data"]["items"], first["data"]["items"]);
    let all = listed("all=true", &["--all"]);
    assert_eq!(
        all["data"]["items"].as_array().map(Vec::len),
        Some(FINDINGS)
    );

    // the change took a step of the older workflow version, so that version can be retired
    let done =
        json!({"change": SECOND, "workflow": "smoke@1.0.0", "step": "design", "actor": "plan"});
    let answered = server.write("workflows/done", &done, PLANNER).json();
    assert_eq!(answered["ok"], true, "{answered}");
    let retire =
        json!({"changes": [SECOND], "workflow": "smoke@1.0.0", "successor": "smoke@2.0.0"});
    let records = moved.state().0;
    let preview = server.write("workflows/retire", &retire, LEAD).json();
    assert_eq!(preview["data"]["committed"], false, "{preview}");
    assert_eq!(moved.state().0, records, "a preview records nothing");
    let plan = preview["data"]["planDigest"]
        .as_str()
        .expect("a plan digest");
    let relayed = json!({
        "changes": [SECOND], "workflow": "smoke@1.0.0", "successor": "smoke@2.0.0", "rationale": "moved",
        "approver": "sam", "relayedVia": "chat", "relayRef": "chat:4",
    });
    let route = format!("workflows/retire?commit=true&planDigest={plan}");
    let committed = server.write(&route, &relayed, LEAD).json();
    assert_eq!(committed["data"]["committed"], true, "{committed}");
    // what was recorded is what the preview listed
    let previewed = &preview["data"]["changes"];
    assert_eq!(&committed["data"]["changes"], previewed, "{committed}");
    let events = committed["data"]["events"].as_array().expect("the events");
    let named: Vec<&Value> = previewed
        .as_array()
        .expect("the changes")
        .iter()
        .map(|item| &item["change"])
        .collect();
    assert!(!named.is_empty(), "{preview}");
    let recorded: Vec<&Value> = events.iter().map(|event| &event["change_id"]).collect();
    assert_eq!(recorded, named, "{committed}");
    for event in events {
        assert_eq!(
            [&event["event"], &event["workflow"], &event["successor"]],
            ["retire", "smoke@1.0.0", "smoke@2.0.0"],
            "{committed}"
        );
    }
    assert_ne!(moved.state().0, records);
}

/// No command records a person's own answer for an agent, whatever role the agent names.
#[test]
fn server_front_10_no_agent_call_records_a_person_s_own_answer() {
    let moved = moved();
    let server = serving(&moved);
    let digest = second_digest(&server);
    let reviewed = moved.fixture.reviewed.clone();
    let scenario = "auth.sign-in.02";
    let strategy = "01J00000000000000000000000";
    // a commit of a settle or a retirement names the digest of its preview; on HTTP both travel in the query
    let of_a_plan = format!("commit=true&planDigest=sha256:{}", "0".repeat(64));
    let settle_route = format!("findings/settle?{of_a_plan}");
    let retire_route = format!("workflows/retire?{of_a_plan}");
    let retire = json!({
        "changes": [SECOND], "workflow": "smoke@1.0.0", "successor": "smoke@2.0.0", "rationale": "moved",
    });
    let settle = json!({"missingChange": ["gone-page"], "reason": "gone"});
    let accept = json!({
        "scenarios": [scenario], "reason": "a gap", "tracking": "issue:1", "actor": "lead",
    });
    // complete calls, refused as `ACTOR_DENIED`: by the server before canon runs when they carry a person's name that
    // nobody relayed, a signature or an approval, else by canon at its identity check
    let answers: Vec<(String, Value)> = vec![
        (settle_route.clone(), settle.clone()),
        (retire_route.clone(), retire.clone()),
        (settle_route, with(settle, "approver", json!("sam"))),
        (retire_route, with(retire, "approver", json!("sam"))),
        (
            "divergences/accept".into(),
            with(accept.clone(), "approver", json!("sam")),
        ),
        (
            "briefs/approve".into(),
            json!({"changes": [SECOND], "approver": "sam", "note": "yes", "digest": [digest]}),
        ),
        (
            "policy/approve".into(),
            json!({"approver": "sam", "note": "yes"}),
        ),
        (
            format!("scenarios/{scenario}/retire"),
            json!({"approver": "sam", "reason": "gone", "ref": ["chat:3"]}),
        ),
        (
            format!("scenarios/{scenario}/supersede"),
            json!({"approver": "sam", "by": "auth.sign-in.03", "reason": "gone"}),
        ),
        (
            format!("changes/{SECOND}/defer"),
            json!({"approver": "sam", "reason": "later", "ref": ["chat:3"]}),
        ),
        (
            format!("changes/{SECOND}/drop"),
            json!({"approver": "sam", "reason": "no", "ref": ["chat:3"]}),
        ),
        (
            format!("changes/{SECOND}/reopen"),
            json!({"approver": "sam", "reason": "again"}),
        ),
        (
            format!("strategies/{strategy}/promote"),
            json!({"evaluation": "evaluation.json", "approval": "approval.json"}),
        ),
        (
            format!("strategies/{strategy}/rollback"),
            json!({"reason": "worse", "actor": "sam", "signatureFile": "signature", "approvalAt": "2026-01-01T00:00:00Z"}),
        ),
        (
            "evidence/add".into(),
            json!({
                "scenario": "auth.sign-in.01", "rev": reviewed, "ref": "ci:9", "class": "review", "approver": "sam",
                "approvalRole": "human", "signatureFile": "signature", "approvalAt": "2026-01-01T00:00:00Z",
            }),
        ),
    ];
    // calls canon or the schema of the operation refuses by itself, each for its own reason; none records anything
    let unnamed: Vec<(String, Value, u16, &str)> = vec![
        (
            "briefs/approve".into(),
            json!({"changes": [SECOND]}),
            422,
            "INPUT_INVALID",
        ),
        ("policy/approve".into(), json!({}), 422, "INPUT_INVALID"),
        ("divergences/accept".into(), accept, 403, "ACTOR_DENIED"),
        (
            format!("strategies/{strategy}/promote"),
            json!({}),
            500,
            "STRATEGY_PROMOTION_FAILED",
        ),
    ];
    let kept = moved.state();
    for (route, input) in &answers {
        let answered = server.write(route, input, LEAD);
        assert_eq!(
            answered.code(),
            (403, "ACTOR_DENIED".to_string()),
            "{route} {input}"
        );
        // the refusal says what to do instead
        let hint = answered.json()["error"]["hint"].to_string();
        assert!(hint.contains("--relayed-via"), "{route} {input}: {hint}");
        assert_eq!(moved.state(), kept, "{route} {input} wrote something");
    }
    for (route, input, status, code) in &unnamed {
        let answered = server.write(route, input, LEAD);
        assert_eq!(
            answered.code(),
            (*status, (*code).to_string()),
            "{route} {input}"
        );
        assert_eq!(moved.state(), kept, "{route} {input} wrote something");
    }
}

fn second_digest(server: &Server) -> String {
    let brief = server
        .read(&format!("briefs/{SECOND}"), &json!({"body": true}), LEAD)
        .json();
    let digest = brief["data"]["digest"].as_str().expect("a digest");
    format!("{SECOND}={digest}")
}

#[test]
fn server_front_11_an_agent_passes_on_a_person_s_answer() {
    let moved = moved();
    let server = serving(&moved);
    let relayed = json!({
        "changes": [SECOND], "approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:4",
        "digest": [second_digest(&server)],
    });
    let approved = server.write("briefs/approve", &relayed, LEAD);
    assert_eq!(approved.status, 200, "{}", approved.json());
    let brief = fs::read_to_string(
        moved
            .folder()
            .join(format!(".canon/changes/{SECOND}/brief.md")),
    )
    .expect("read the brief");
    assert!(brief.contains("Approved: sam"), "{brief}");
}

#[test]
fn server_front_12_a_person_s_sign_on_never_approves_under_repos() {
    let moved = moved();
    let server = serving(&moved);
    let approval = json!({"changes": [SECOND], "approver": "sam", "note": "yes"});
    let kept = moved.state();
    for role in [None, Some("orchestrator")] {
        let person = As {
            token: "person-secret",
            role,
            actor: Some("sam"),
        };
        let answered = server.write("briefs/approve", &approval, person);
        assert_eq!(answered.code(), (403, "OWNER_DENIED".to_string()));
    }
    assert_eq!(moved.state(), kept);
}

/// A waiver is the word of a workflow role, not a person's answer: the record names who made the call and no approver.
#[test]
fn server_front_13_an_agent_s_waiver_names_the_agent_and_no_person() {
    let moved = moved();
    let server = serving(&moved);
    let kept = moved.state().0;
    let waiver = json!({
        "change": SECOND, "trigger": "ui", "workflowRole": "lead", "rationale": "there is no screen", "actor": "waiver-agent",
    });
    let answered = server.write(
        "workflows/waive",
        &waiver,
        As::agent("orchestrator", "waiver-agent"),
    );
    assert_eq!(answered.status, 200, "{}", answered.json());
    let made: Vec<String> = moved
        .state()
        .0
        .into_iter()
        .filter(|(name, bytes)| kept.get(name) != Some(bytes))
        .map(|(_, bytes)| String::from_utf8_lossy(&bytes).into_owned())
        .collect();
    assert!(!made.is_empty(), "no record of the waiver");
    for record in made {
        assert!(record.contains("\"waiver-agent\""), "{record}");
        assert!(!record.contains("approver"), "{record}");
    }
}

#[test]
fn server_front_14_the_gate_answers_who_asks_with_the_verdict_of_the_folder() {
    let moved = moved();
    let server = serving(&moved);
    let gate = server.read("gate/check", &json!({}), LEAD);
    let (exit, stdout) = canon_in(
        &moved.folder(),
        "gate.check",
        &[],
        &moved.main,
        LEAD,
        &json!({}),
        true,
    );
    let local: Value = serde_json::from_str(&stdout).expect("canon answers JSON");
    assert_eq!(said(&gate.json()), said(&local));
    assert_eq!(gate.status == 200, exit == 0, "{}", gate.status);
}

#[test]
fn server_front_15_a_failing_gate_is_never_answered_as_a_pass() {
    let moved = moved();
    let server = serving(&moved);
    // a scenario nothing proves: the gate of this repository asks evidence for every one
    let unproven = json!({
        "id": "auth.sign-in.13", "title": "Nothing proves this one", "subject": "sign-in", "flow": "F1",
        "case": "failure", "change": CHANGE,
    });
    let added = server.write("scenarios", &unproven, PLANNER);
    assert!(added.status < 300, "{}", added.json());
    let gate = server.read("gate/check", &json!({}), LEAD);
    assert_eq!(gate.status, 422, "{}", gate.json());
    assert_eq!(gate.json()["ok"], false);
    // for this scenario, and in the run form as an exit status that is not 0
    assert!(
        gate.json().to_string().contains("auth.sign-in.13"),
        "{}",
        gate.json()
    );
    let form = Form::Run("json");
    let run = server.request("GET", "gate/check", &json!({}), LEAD, form, None, &[]);
    assert_eq!(run.status, 200);
    assert_ne!(run.json()["exit"], 0, "{}", run.json());
    assert!(
        run.json()["stdout"]
            .as_str()
            .is_some_and(|out| out.contains("auth.sign-in.13")),
        "{}",
        run.json()
    );

    // as the repositories this serves are set: every scenario reviewed, and an open blocker blocks
    let moved = moved_with(true);
    let server = serving(&moved);
    let passing = server.read("gate/check", &json!({}), LEAD);
    assert_eq!(passing.status, 200, "{}", passing.json());
    let blocker = with(
        with(
            fixture::finding(2, 1, &moved.fixture.reviewed),
            "severity",
            json!("blocker"),
        ),
        "introducedUnknown",
        json!(true),
    );
    let raised = server.write("findings", &blocker, REVIEWER);
    assert!(raised.status < 300, "{}", raised.json());
    let gate = server.read("gate/check", &json!({}), LEAD);
    assert_eq!(gate.status, 422, "{}", gate.json());
    assert!(
        gate.json().to_string().contains("open blocker finding"),
        "{}",
        gate.json()
    );
}

/// A stand-in for canon: a shell script.
fn script(moved: &Moved, name: &str, body: &str) -> PathBuf {
    let path = moved.fixture.scratch("scripts").join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write the script");
    let marked = Command::new("chmod")
        .arg("+x")
        .arg(&path)
        .status()
        .expect("run chmod");
    assert!(marked.success());
    path
}

#[test]
fn server_front_16_a_killed_or_broken_canon_is_a_5xx_and_keeps_nothing() {
    let moved = moved();
    let kept = moved.state();
    let found = fixture::finding(5, 1, &moved.fixture.reviewed);
    for (name, body, status, code) in [
        ("slow", "exec sleep 5", 503, "CANON_TIMEOUT"),
        // a write leaves half a record behind before it dies
        (
            "killed",
            "if [ \"$1\" = findings ]; then echo half > .canon/ledger/half.json; fi; kill -9 $$",
            500,
            "INTERNAL",
        ),
        ("silent", "exit 0", 500, "INTERNAL"),
        ("garbage", "echo not-json; exit 0", 500, "INTERNAL"),
        ("odd", "echo '{\"ok\":true}'; exit 7", 500, "INTERNAL"),
    ] {
        let server = start(&moved, script(&moved, name, body), Duration::from_secs(1));
        let write = server.write("findings", &found, REVIEWER);
        assert_eq!(write.code(), (status, code.to_string()), "{name}");
        let read = server.read("status", &json!({}), PLANNER);
        assert_eq!(read.code(), (status, code.to_string()), "{name}");
        assert_eq!(moved.state(), kept, "{name}");
        assert!(!moved.folder().join(".canon/ledger/half.json").exists());
        // in text a write that prints nothing is no answer either, and a read that finds nothing prints nothing
        if name == "silent" {
            let text = Form::Run("text");
            let key = Some("silent-text");
            let write = server.request("POST", "findings", &found, REVIEWER, text, key, &[]);
            assert_eq!(write.code(), (500, "INTERNAL".to_string()));
            let message = write.json()["error"]["message"].to_string();
            assert!(message.contains("printed nothing"), "{message}");
            assert_eq!(moved.state(), kept);
            let read = server.request("GET", "status", &json!({}), PLANNER, text, None, &[]);
            assert_eq!(read.status, 200, "{}", read.json());
            assert_eq!(read.json()["stdout"], "", "{}", read.json());
        }
    }

    // an empty file and an empty text print nothing, and that is their content
    let server = serving(&moved);
    let change = moved.folder().join(".canon/changes").join(fixture::CHANGE);
    for name in ["empty.txt", "brief.md"] {
        fs::write(change.join(name), "").expect("empty the file");
    }
    for route in [
        format!("changes/{}/files/empty.txt", fixture::CHANGE),
        format!("texts/.canon~changes~{}~brief.md", fixture::CHANGE),
    ] {
        let text = Form::Run("text");
        let run = server.request("GET", &route, &json!({}), LEAD, text, None, &[]);
        assert_eq!(run.status, 200, "{route}: {}", run.json());
        assert_eq!(run.json()["exit"], 0, "{route}: {}", run.json());
        assert_eq!(run.json()["stdout"], "", "{route}");
    }
}

#[test]
fn server_front_17_canon_runs_with_an_emptied_environment_and_no_answer_names_the_folder() {
    let moved = moved();
    let seen = moved.fixture.scratch("seen").join("env");
    let body = format!(
        "env > {}\necho \"{{\\\"ok\\\":true,\\\"data\\\":{{\\\"at\\\":\\\"$PWD/a\\\",\\\"here\\\":\\\"$PWD\\\"}},\\\"meta\\\":{{}}}}\"\necho \"$PWD/b\" >&2",
        seen.display()
    );
    let server = start(
        &moved,
        script(&moved, "echo", &body),
        Duration::from_secs(30),
    );
    let folder = moved.folder().display().to_string();
    for form in [Form::Envelope, Form::Run("json"), Form::Run("text")] {
        let answered = server.request("GET", "status", &json!({}), PLANNER, form, None, &[]);
        assert_eq!(answered.status, 200);
        let said = String::from_utf8_lossy(&answered.body);
        assert!(!said.contains(&folder), "{said}");
        assert!(
            said.contains("\\\"at\\\":\\\"a\\\"") || said.contains("\"at\":\"a\""),
            "{said}"
        );
    }
    let environment = fs::read_to_string(&seen).expect("the script saw its environment");
    let named: BTreeMap<&str, &str> = environment
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| !matches!(*name, "PWD" | "SHLVL" | "_" | "OLDPWD"))
        .collect();
    // what the client said of how it knew its session reaches canon, which records it
    assert!(!environment.contains("CANON_SESSION_ORIGIN"));
    let bearer = format!("Bearer {}", PLANNER.token);
    let told = [
        ("Authorization", bearer.as_str()),
        ("Canon-Role", "planner"),
        ("Canon-Actor", "plan"),
        ("Canon-Session", "plan-1"),
        ("Canon-Session-Origin", "harness"),
    ];
    let path = format!("/repos/{REPOSITORY}/v2/status");
    let answered = send(server.address, "GET", &path, &told, &[], None);
    assert_eq!(answered.status, 200);
    let after = fs::read_to_string(&seen).expect("the script saw its environment");
    assert!(
        after
            .lines()
            .any(|line| line == "CANON_SESSION_ORIGIN=harness"),
        "{after}"
    );
    // a value nobody knows, or one that does not even decode, refuses nothing
    for odd in ["sworn", "%ZZ", ""] {
        let told = told.map(|(name, value)| match name {
            "Canon-Session-Origin" => (name, odd),
            _ => (name, value),
        });
        let answered = send(server.address, "GET", &path, &told, &[], None);
        assert_eq!(answered.status, 200, "{odd:?}");
    }
    let allowed = [
        "PATH",
        "HOME",
        "TMPDIR",
        "CANON_ACTOR",
        "CANON_SESSION",
        "CANON_ROLE",
        "CANON_CODE_COMMIT",
        "CANON_RECORDS_REF",
        "CANON_TOKEN_NAME",
        "CANON_SERVED",
    ];
    assert!(
        std::env::vars().any(|(name, _)| !allowed.contains(&name.as_str())
            && !matches!(name.as_str(), "PWD" | "SHLVL" | "_" | "OLDPWD")),
        "the server process has environment variables outside the allow list"
    );
    for name in named.keys() {
        assert!(allowed.contains(name), "{name} reached canon");
    }
    assert_eq!(named["CANON_TOKEN_NAME"], "agent");
    assert_eq!(named["CANON_ROLE"], "planner");
    assert_eq!(named["CANON_ACTOR"], "plan");
    assert_eq!(named["CANON_CODE_COMMIT"], moved.main);
    assert_eq!(named["CANON_RECORDS_REF"], RECORDS_REF);
    assert_eq!(named["CANON_SERVED"], "1");
    assert!(!environment.contains("agent-secret"));
}

#[test]
fn server_front_18_two_reads_run_together() {
    let moved = moved();
    let marks = moved.fixture.scratch("marks");
    // answers only once a second run is there beside it
    let body = format!(
        "touch {marks}/$$\nn=0\nwhile [ $(ls {marks} | wc -l) -lt 2 ]; do n=$((n+1)); [ $n -gt 100 ] && exit 9; sleep 0.1; done\nexec {canon} \"$@\"",
        marks = marks.display(),
        canon = canon_binary().display()
    );
    let server = start(
        &moved,
        script(&moved, "pair", &body),
        Duration::from_secs(30),
    );
    let statuses: Vec<u16> = std::thread::scope(|scope| {
        let reads: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| server.read("status", &json!({}), PLANNER).status))
            .collect();
        reads
            .into_iter()
            .map(|read| read.join().expect("the read ends"))
            .collect()
    });
    assert_eq!(statuses, [200, 200]);
}

#[test]
fn a_call_in_line_has_the_whole_time_of_a_run_once_it_starts() {
    let moved = moved();
    // four runs of a second each, one at a time, with three seconds for each: the last one starts after its time
    let body = format!(
        "sleep 1\nexec {canon} \"$@\"",
        canon = canon_binary().display()
    );
    let server = start_in_line(
        &moved,
        script(&moved, "second", &body),
        Duration::from_secs(3),
        25,
        (1, Duration::from_secs(60)),
    );
    let began = Instant::now();
    let statuses: Vec<u16> = std::thread::scope(|scope| {
        let reads: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| server.read("status", &json!({}), PLANNER).status))
            .collect();
        reads
            .into_iter()
            .map(|read| read.join().expect("the read ends"))
            .collect()
    });
    assert_eq!(statuses, [200; 4]);
    assert!(
        began.elapsed() >= Duration::from_secs(4),
        "they ran together"
    );
}

#[test]
fn a_write_that_waits_for_the_writes_before_it_keeps_its_whole_time() {
    let moved = moved();
    // three writes of two seconds each, with four seconds for a run and one for the wait in line: the last one waits longer
    // than both for the repository's lock
    let body = format!(
        "sleep 2\nexec {canon} \"$@\"",
        canon = canon_binary().display()
    );
    let server = start_in_line(
        &moved,
        script(&moved, "writes", &body),
        Duration::from_secs(4),
        25,
        (2, Duration::from_secs(1)),
    );
    let began = Instant::now();
    let answers: Vec<Answered> = std::thread::scope(|scope| {
        let writes: Vec<_> = (1..=3)
            .map(|seq| {
                let found = fixture::finding(3, seq, &moved.fixture.reviewed);
                let server = &server;
                scope.spawn(move || server.write("findings", &found, REVIEWER))
            })
            .collect();
        writes
            .into_iter()
            .map(|write| write.join().expect("the write ends"))
            .collect()
    });
    for answered in &answers {
        assert!(answered.status < 300, "{}", answered.json());
    }
    assert!(
        began.elapsed() >= Duration::from_secs(6),
        "they ran together"
    );
}

#[test]
fn a_call_that_waited_too_long_reads_that_the_server_is_busy() {
    let moved = moved();
    let body = format!(
        "sleep 4\nexec {canon} \"$@\"",
        canon = canon_binary().display()
    );
    let server = start_in_line(
        &moved,
        script(&moved, "long", &body),
        Duration::from_secs(30),
        25,
        (1, Duration::from_secs(1)),
    );
    let mut answers: Vec<Answered> = std::thread::scope(|scope| {
        let reads: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| server.read("status", &json!({}), PLANNER)))
            .collect();
        reads
            .into_iter()
            .map(|read| read.join().expect("the read ends"))
            .collect()
    });
    answers.sort_by_key(|answer| answer.status);
    assert_eq!(answers[0].status, 200);
    assert_eq!(answers[1].code(), (503, "UPSTREAM_UNAVAILABLE".to_string()));
    let error = &answers[1].json()["error"];
    assert_eq!(
        error["message"],
        "the server is busy: this call waited 1 seconds for its turn and was not run"
    );
    assert_eq!(error["retryable"], true);
    assert_eq!(error["hint"]["text"], "run the same command again");
}

/// The running `canon-server`, stopped when the test ends.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The settings of a `canon-server` over the data of `moved` that runs `canon`.
fn settings_of(moved: &Moved, canon: &Path) -> PathBuf {
    let scratch = moved.fixture.scratch("settings");
    fs::write(scratch.join("name"), "reader").expect("write the user name");
    fs::write(scratch.join("secret"), "mirror-secret").expect("write the secret");
    let settings = scratch.join("server.yaml");
    fs::write(
        &settings,
        format!(
            "url: http://127.0.0.1:1\ndata: {data}\ncanon: {canon}\nowners: [{{name: acme, code: mirror}}]\n\
             mirror: {{url: \"http://127.0.0.1:9\", usernameFile: {name}, tokenFile: {secret}}}\n",
            data = moved.data.display(),
            canon = canon.display(),
            name = scratch.join("name").display(),
            secret = scratch.join("secret").display(),
        ),
    )
    .expect("write the settings");
    settings
}

#[test]
fn server_front_22_a_canon_with_other_operations_stops_the_server_before_it_listens() {
    let moved = moved();
    // what canon says of itself, without one operation
    let made = Command::new(canon_binary())
        .args(["schema", "--json"])
        .output()
        .expect("ask canon for its operations");
    let mut answer: Value = serde_json::from_slice(&made.stdout).expect("canon answers JSON");
    answer["meta"]["toolVersion"] = json!("0.0.1");
    let operations = answer["data"]["operations"]
        .as_array_mut()
        .expect("the operations");
    let mut extra = operations[0].clone();
    extra["operation"] = json!("extra.thing");
    operations.retain(|entry| entry["operation"] != "status");
    operations.push(extra);
    let list = moved.fixture.scratch("older").join("list.json");
    fs::write(&list, answer.to_string()).expect("write the list");
    let older = script(&moved, "canon", &format!("cat {}", list.display()));
    let server = env!("CARGO_BIN_EXE_canon-server");
    let refused = |ended: std::process::Output| {
        assert_eq!(ended.status.code(), Some(2));
        let report: Value = serde_json::from_slice(&ended.stdout).expect("one JSON line");
        let error = report["error"].as_str().expect("an error");
        for part in [
            "only the server has status",
            "only the binary has extra.thing",
            "(0.0.1)",
            concat!("this server (", env!("CARGO_PKG_VERSION"), ")"),
        ] {
            assert!(error.contains(part), "{part}: {report}");
        }
    };
    refused(
        Command::new(server)
            .args(["serve", "--listen", "127.0.0.1:0", "--config"])
            .arg(settings_of(&moved, &older))
            .output()
            .expect("run serve"),
    );
    // `check` takes no settings: it asks the `canon` found on PATH
    let check = |canon: &Path| {
        let folder = canon.parent().expect("a folder").to_path_buf();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(folder).chain(std::env::split_paths(&path)))
                .expect("a PATH");
        Command::new(server)
            .arg("check")
            .env("PATH", path)
            .output()
            .expect("run check")
    };
    refused(check(&older));
    let passed = check(&canon_binary());
    let report: Value = serde_json::from_slice(&passed.stdout).expect("one JSON line");
    assert_eq!(passed.status.code(), Some(0), "{report}");
    assert!(report["data"]["operations"].as_u64().is_some_and(|n| n > 0));
}

#[test]
fn server_front_19_the_binary_serves_with_its_own_tokens_and_logs_no_secret() {
    let moved = moved();
    let settings = settings_of(&moved, &canon_binary());
    let server = Path::new(env!("CARGO_BIN_EXE_canon-server"));
    let made = Command::new(server)
        .args([
            "tokens",
            "create",
            "--name",
            "host-a",
            "--repositories",
            "*",
            "--config",
        ])
        .arg(&settings)
        .output()
        .expect("run tokens create");
    let report: Value = serde_json::from_slice(&made.stdout).expect("one JSON line");
    let token = report["data"]["token"]
        .as_str()
        .expect("a token")
        .to_string();
    let mut child = Command::new(server)
        .args(["serve", "--listen", "127.0.0.1:0", "--config"])
        .arg(&settings)
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the server");
    let mut log = BufReader::new(child.stderr.take().expect("a pipe"));
    let _served = Running(child);
    let mut line = String::new();
    log.read_line(&mut line)
        .expect("the server says it listens");
    let started: Value = serde_json::from_str(&line).expect("one JSON line");
    let address: SocketAddr = started["listen"]
        .as_str()
        .and_then(|listen| listen.parse().ok())
        .expect("an address");
    let bearer = format!("Bearer {token}");
    let answered = send(
        address,
        "GET",
        &format!("/repos/{REPOSITORY}/v2/status?unexpected=query-secret"),
        &[
            ("Authorization", &bearer),
            ("Canon-Role", "planner"),
            ("Canon-Actor", "plan"),
        ],
        b"",
        None,
    );
    assert!((400..500).contains(&answered.status), "{}", answered.json());
    let answered = send(
        address,
        "GET",
        &format!("/repos/{REPOSITORY}/v2/status"),
        &[
            ("Authorization", &bearer),
            ("Canon-Role", "planner"),
            ("Canon-Actor", "plan"),
        ],
        b"",
        None,
    );
    assert_eq!(answered.status, 200, "{}", answered.json());
    let mut requests = Vec::new();
    while requests.len() < 2 {
        line.clear();
        assert_ne!(log.read_line(&mut line).expect("read the log"), 0);
        assert!(!line.contains(&token), "a log line holds the token");
        assert!(
            !line.contains("query-secret"),
            "a log line holds the query's value"
        );
        let entry: Value = serde_json::from_str(&line).expect("one JSON line");
        if entry["event"] == "request" {
            requests.push(entry);
        }
    }
    assert_eq!(requests[1]["status"], 200);
    assert_eq!(requests[1]["caller"], "host-a");
    assert_eq!(requests[1]["repository"], REPOSITORY);
    assert_eq!(requests[1]["operation"], "status");
}

/// The operations no server runs, by name or `<collection>.`, and why.
const NOT_ON_A_SERVER: &[(&str, &str)] = &[
    (
        "adapter-authorize",
        "reads a provider's response file of the caller's machine",
    ),
    (
        "adapter-validate",
        "reads a provider's response file of the caller's machine",
    ),
    ("completion", "prints a script for the caller's shell"),
    ("context-packs.", "packs the files of a checkout"),
    ("dashboard", "serves a port of the caller's machine"),
    ("demo-init", "makes a folder on the caller's machine"),
    ("demo-review", "plays a demonstration in a scratch folder"),
    ("docs.", "checks design documents of a checkout"),
    ("export", "writes a file on the caller's machine"),
    ("gate.install-hooks", "installs git hooks in a checkout"),
    ("ingest-plans", "reads the plan files of a checkout"),
    ("ingest-records", "reads the record files of a checkout"),
    ("init", "sets up a folder"),
    ("init-check", "checks the folder it is run in"),
    ("login", "keeps a token on the caller's machine"),
    ("logout", "forgets a token of the caller's machine"),
    ("migrate", "changes the layout of a folder"),
    ("migrate-revert", "changes the layout of a folder"),
    ("prompts.", "bundles files of the caller's machine"),
    ("regime-show", "describes the caller's harness"),
    ("report.", "writes a report file into a checkout"),
    ("runs.", "records the runs of the caller's harness"),
    ("schema", "describes the binary of the caller's machine"),
    ("selftest", "tests the binary of the caller's machine"),
    (
        "skills-check",
        "reads the skill files of the caller's machine",
    ),
    (
        "skills-doctor",
        "reads the skill files of the caller's machine",
    ),
    (
        "skills-install",
        "writes skill files on the caller's machine",
    ),
    ("skills.", "prints the skill files of the caller's binary"),
    (
        "works-backup",
        "copies the database of the works, which the server does itself",
    ),
    (
        "works-import",
        "brings in the works of another tool, which whoever runs the server does",
    ),
    (
        "works-index",
        "reads the works into the database, which the server does itself",
    ),
];

/// The operations whose schema example is refused in the story of the examples, and the state each needs. One that
/// succeeds must leave this list.
const REFUSED_IN_THIS_STORY: &[(&str, &str)] = &[
    (
        "briefs.approve",
        "the digest of the brief the person was shown, which its example of a relayed approval does not name; .01 approves",
    ),
    (
        "briefs.check",
        "a finished brief: the scaffolded one has blocker findings",
    ),
    (
        "divergences.accept",
        "a divergent attestation of another actor",
    ),
    (
        "gate.check",
        "a repository that passes: the story's scenario has no evidence",
    ),
    ("plugins.sync", "an installed plugin"),
    (
        "reviews.brief",
        "the digest of the brief as it is, the example's being a stale one; .01 records one",
    ),
    ("reviews.change", "a chore change"),
    (
        "scenarios.supersede",
        "the replacement it names, which is made afterwards",
    ),
    (
        "strategies.approval-payload",
        "a strategy and its evaluation",
    ),
    ("strategies.promote", "a strategy in the store"),
    (
        "strategies.rollback",
        "a person's signed approval, which the server takes from nobody",
    ),
    ("tasks.done", "a plan corpus with the task row"),
    (
        "texts.put",
        "the digest of the text as it is, the example's `none` being for no text",
    ),
    (
        "workflows.retire",
        "a newer locked version of the workflow; .23 retires one",
    ),
    (
        "workflows.close",
        "a change whose governing subjects are already shipped or adopted",
    ),
    (
        "directives.migrate-links",
        "a readable JSON links file on disk (`links.json`)",
    ),
    (
        "items.defer",
        "the design section it is about; the tests of the works put one off",
    ),
    ("items.mark", "the design section it is about"),
    ("items.replace", "the design sections it is about"),
    (
        "works.ask",
        "the work of its number; the tests of the works ask a person",
    ),
    ("works.block", "the work of its number"),
    ("works.check-dispatch", "the work of its number"),
    (
        "works.claim",
        "the work of its number; the tests of the works claim one",
    ),
    (
        "works.close",
        "the work of its number; the tests of the works close one",
    ),
    ("works.describe", "a work that came from another tool"),
    (
        "works.get",
        "the work of its number; the tests of the works show one",
    ),
    (
        "works.hand",
        "the work of its number; the tests of the works hand one over",
    ),
    ("works.look", "the work of its number"),
    ("works.searched", "the work of its number"),
    ("works.align", "the work of its number"),
    (
        "works.open",
        "the design section it is about; the tests of the works open one",
    ),
    (
        "works.release",
        "the work of its number; the tests of the works let one go",
    ),
    (
        "works.save",
        "the work of its number; the tests of the works save a draft",
    ),
    ("works.settle", "the work of its number"),
    ("works.verify", "the closed work of its number"),
    (
        "works.take-over",
        "the work of its number; the tests of the works take one over",
    ),
    ("works.wait", "the work of its number"),
    ("works.withdraw", "the work of its number"),
];

/// Every operation that writes, in an order in which each example finds the state it needs.
const WRITES: &[&str] = &[
    "files.put",
    "briefs.approve",
    "inventory.sync",
    "changes.create",
    "briefs.attribute",
    "subjects.move",
    "subjects.create",
    "features.create",
    "subjects.adopt",
    "subjects.unadopt",
    "changes.link",
    "changes.unlink",
    "findings.create",
    "findings.close",
    "findings.settle",
    "reviews.brief",
    "reviews.change",
    "reviews.scenario",
    "reviews.surface",
    "divergences.accept",
    "evidence.add",
    "evidence.add-all",
    "evidence.audit",
    "ci-runs.add",
    "divergences.add",
    "divergences.defer",
    "divergences.resolve",
    "workflows.lock",
    "workflows.done",
    "workflows.skip",
    "workflows.verify",
    "workflows.waive",
    "workflows.judge",
    "workflows.retire",
    "workflows.close",
    "workflows.unwaive",
    "tasks.done",
    "texts.put",
    "plugins.sync",
    "strategies.promote",
    "strategies.rollback",
    "artifacts.store",
    "artifacts.prune",
    "gate.promote",
    "ledger.compact",
    "purge",
    "scenarios.supersede",
    "scenarios.create",
    "scenarios.retire",
    "scenarios.amend",
    "changes.defer",
    "changes.reopen",
    "changes.drop",
    "policy.approve",
    "items.replace",
    "items.defer",
    "items.mark",
    "directives.register",
    "directives.mark",
    "directives.migrate-links",
    "milestones.reschedule",
    "milestones.health",
    "works.open",
    "works.describe",
    "works.claim",
    "works.save",
    "works.hand",
    "works.take-over",
    "works.ask",
    "works.wait",
    "works.block",
    "works.settle",
    "works.settle-released",
    "works.look",
    "works.searched",
    "works.align",
    "works.close",
    "works.verify",
    "works.withdraw",
    "works.release",
];

/// The records every schema example speaks of, as canon's own test of the examples makes them: subject `demo`, change
/// `add-login`, scenario `auth.login.01`, one finding, and the workflow `delivery@1.0.0` with `build` done.
fn story(work: &Path, _reviewed: &str) {
    story_under(work, "");
}

/// [`story`] with one more line of rules in the policy, which a person approves before the first record: a rule asks nothing
/// of a scenario written before its approval.
fn story_under(work: &Path, rule: &str) {
    let run = |operation: &str, role: &str, actor: &str, input: Value| {
        let (code, answer) = canon(work, &[], operation, role, actor, &input);
        assert_eq!(code, 0, "canon {operation} {input}: {answer}");
    };
    run("init", "planner", "plan", json!({"noHarness": true}));
    let policy = work.join(".canon/policy.yaml");
    let text = fs::read_to_string(&policy).expect("read the policy");
    let rules = "lint:\n  rules:\n";
    assert!(text.contains(rules), "{text}");
    let text = text.replacen(rules, &format!("{rules}{rule}"), 1);
    fs::write(&policy, text).expect("write the policy");
    let approval =
        json!({"approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:9"});
    run("policy.approve", "orchestrator", "lead", approval);
    let settings = work.join("canon.yaml");
    let config = fs::read_to_string(&settings).expect("read canon.yaml");
    let workflows = "workflows:\n  root: workflows\n  scale: workflows-scale/1.0.0.yaml\n  triggers:\n    - id: ui-surface\n      paths: [\"ui/**\"]\n      require_workflows: [\"delivery@1.0.0\"]\n      waive_roles: [\"reviewer\"]\n";
    fs::write(&settings, format!("{workflows}{config}")).expect("write canon.yaml");
    let delivery = "schema: workflow/1\nid: delivery\nversion: 1.0.0\ntitle: Delivery\nsteps:\n  - {id: build, title: Build, requires: [], evidence: {required: true, kind: command}, next: [design]}\n  - {id: design, title: Design, requires: [], skippable: true, evidence: {required: false, kind: path}, next: [ship]}\n  - {id: ship, title: Ship, evidence: {required: false, kind: path}, next: []}\n";
    let scale = "schema: scale/1\nversion: 1.0.0\nlevels:\n  - id: standard\n    title: Standard\n    criteria:\n      - {id: touches-users, text: Does the change touch what users see?, yes: true}\n      - {id: files, text: How many files change?, atLeast: 3}\n    steps: all\n";
    // the milestone the schema example of `milestones get` names
    let roadmap = r#"{"schemaVersion":2,"milestones":[{"id":"first-release","title":"First release","order":1,"links":{"release":{"tagPrefix":"v","version":"1.0.0"}}}]}"#;
    for (path, text) in [
        ("workflows/delivery/1.0.0.yaml", delivery),
        ("workflows-scale/1.0.0.yaml", scale),
        ("spec/roadmap.json", roadmap),
    ] {
        let path = work.join(path);
        fs::create_dir_all(path.parent().expect("a folder")).expect("make the folder");
        fs::write(path, text).expect("write the workflow");
    }
    run("workflows.lock", "orchestrator", "lead", json!({}));
    let subject = json!({"id": "demo", "domain": "dev", "title": "Demo"});
    run("subjects.create", "planner", "plan", subject);
    let change = json!({
        "id": "add-login", "subject": "demo", "title": "Add login", "actor": "test-author",
        "session": "test-author-session",
    });
    run("changes.create", "planner", "plan", change);
    let feature = json!({"id": "auth.login", "title": "Login"});
    run("features.create", "planner", "plan", feature);
    let scenario = json!({
        "id": "auth.login.01", "title": "Sign in", "feature": ".canon/specs/kind=feature/area=auth/login.feature",
    });
    run("scenarios.create", "planner", "plan", scenario);
    run("inventory.sync", "planner", "plan", json!({}));
    let finding = json!({
        "change": "add-login", "round": 1, "seq": 1, "severity": "note", "actor": "bob", "summary": "Naming nit",
        "introducedUnknown": true,
    });
    run("findings.create", "reviewer", "bob", finding);
    let done = json!({
        "change": "add-login", "workflow": "delivery@1.0.0", "step": "build", "evidence": "cargo test",
        "actor": "impl", "session": "s1",
    });
    run("workflows.done", "implementer", "impl", done);
}

/// Whether the operation document `document` takes the argument `name`.
fn takes(document: &Value, name: &str) -> bool {
    document["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .any(|argument| argument == name || argument["name"] == name)
}

/// The schema example of one operation, as a caller of a server sends it.
struct Example {
    input: Map<String, Value>,
    caller: As,
    /// The files it names, with what they hold.
    files: &'static [(&'static str, &'static str)],
}

impl Example {
    /// The example of `operation`; a record about code is about `commit`.
    fn of(served: &Served, operation: &str, commit: &str) -> Example {
        let document = served
            .catalog
            .operation(operation)
            .expect("a served operation");
        let writes = served
            .operation(operation)
            .is_some_and(|facts| facts.writes);
        let mut input = document["examples"][0]
            .as_object()
            .expect("an example")
            .clone();
        // what the server asks beyond canon: an agent's approval is a relayed one, and a record about code names its commit
        if writes && input.contains_key("approver") && takes(document, "relayedVia") {
            input.insert("relayedVia".into(), "chat".into());
            input.insert("relayRef".into(), "chat:1".into());
        }
        let about_code = ["ci-runs.", "evidence.", "findings.", "reviews."]
            .iter()
            .any(|collection| operation.starts_with(collection));
        if writes && about_code && takes(document, "rev") {
            input.insert("rev".into(), commit.into());
        }
        let role = match input.get("role").and_then(Value::as_str) {
            Some("implementer") => "implementer",
            Some("reviewer") => "reviewer",
            _ if operation.starts_with("reviews.") || operation.starts_with("findings.") => {
                "reviewer"
            }
            _ => "orchestrator",
        };
        let files: &[(&str, &str)] = match operation {
            "evidence.add-all" | "ci-runs.add" => &[(
                "test-results.xml",
                "<testsuite><testcase name=\"auth.login.01 signs in\"/></testsuite>",
            )],
            "files.put" => &[("out/receipt.json", "{}\n")],
            "works.hand" => &[("brief.md", "Go on.\n")],
            "works.save" => &[("draft.md", "So far.\n")],
            _ => &[],
        };
        Example {
            input,
            caller: As::agent(role, "lead"),
            files,
        }
    }

    /// Writes the files it names into `folder`.
    fn place_files(&self, folder: &Path) {
        for (name, text) in self.files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().expect("a folder")).expect("make the folder");
            fs::write(path, text).expect("write the file");
        }
    }

    /// Runs it in `folder` as the server does: the exit code and the answer, without the folder's path.
    fn in_folder(
        self,
        folder: &Path,
        operation: &str,
        options: &[&str],
        commit: &str,
    ) -> (i32, Value) {
        let (code, stdout) = canon_in(
            folder,
            operation,
            options,
            commit,
            self.caller,
            &Value::Object(self.input),
            true,
        );
        let place = folder.display().to_string();
        let stdout = stdout
            .replace(&format!("{place}/"), "")
            .replace(&place, ".");
        let answer = serde_json::from_str(&stdout).expect("canon answers JSON");
        (code, answer)
    }
}

/// One call of `operation` with its schema example, over HTTP and as the same call in `folder`: the server's answer, and
/// how the two differ. `query` and `options` carry the same control arguments to each side.
fn example_call(
    moved: &Moved,
    server: &Server,
    served: &Served,
    operation: &str,
    query: &str,
    options: &[&str],
    folder: &Path,
) -> (Value, Option<String>) {
    let facts = served.operation(operation).expect("a served operation");
    let mut example = Example::of(served, operation, &moved.main);
    example.place_files(folder);
    let uploaded: Vec<(String, &str)> = example
        .files
        .iter()
        .map(|(name, text)| (server.upload(text.as_bytes()).0, *name))
        .collect();
    let uploads: Vec<(&str, &str)> = uploaded
        .iter()
        .map(|(sha256, name)| (sha256.as_str(), *name))
        .collect();

    let http = atip::Step::new(operation, example.input.clone())
        .to_http(&served.catalog, "")
        .expect("the example has a route");
    let (_, route) = http
        .path
        .trim_start_matches('/')
        .split_once('/')
        .expect("a route under the surface");
    let key = facts
        .writes
        .then(|| format!("sweep-{operation}-{}", options.len()));
    let answered = server.request(
        http.method,
        &format!("{route}{query}"),
        &http.body.unwrap_or(Value::Null),
        example.caller,
        Form::Envelope,
        key.as_deref(),
        &uploads,
    );
    let status = answered.status;
    let answered = answered.json();
    // canon refuses nobody's signed approval by itself the way the server does, before it runs
    if operation == "strategies.rollback" {
        let refused = status == 403 && answered["error"]["code"] == "ACTOR_DENIED";
        let problem = (!refused).then(|| format!("{operation}: {status} {answered}"));
        return (answered, problem);
    }

    if let (Some(key), true) = (key, facts.takes_key) {
        example.input.insert("idempotencyKey".into(), key.into());
    }
    let (_, local) = example.in_folder(folder, operation, options, &moved.main);
    let same = said_by(operation, &answered) == said_by(operation, &local);
    let problem = (!same).then(|| {
        format!("{operation}{query}: over HTTP {status} {answered}\n  in the folder {local}")
    });
    (answered, problem)
}

/// What is wrong with the outcome of the example of `operation`: it succeeds unless it is listed as needing state.
fn unexpected(operation: &str, answered: &Value) -> Option<String> {
    let needs = REFUSED_IN_THIS_STORY
        .iter()
        .find(|(name, _)| *name == operation);
    match (answered["ok"] == true, needs) {
        (true, None) | (false, Some(_)) => None,
        (true, Some((_, state))) => Some(format!(
            "{operation} works: drop it from the list ({state})"
        )),
        (false, None) => Some(format!("{operation} is refused: {answered}")),
    }
}

/// The ids of canon's operations, from its published list.
fn operations() -> BTreeSet<String> {
    let listed: Value = serde_json::from_str(include_str!("../../../docs/cli/canon.cli.json"))
        .expect("the operation list");
    listed["answers"]
        .as_array()
        .expect("answers")
        .iter()
        .filter(|answer| answer["data"]["kind"] == "operation")
        .filter_map(|answer| answer["data"]["operation"].as_str())
        .map(str::to_string)
        .collect()
}

/// Whether an entry `name` of [`NOT_ON_A_SERVER`], an operation or `<collection>.`, means the operation `id`.
fn is_named(name: &str, id: &str) -> bool {
    id == name || (name.ends_with('.') && id.starts_with(name))
}

fn not_on_a_server(id: &str) -> bool {
    NOT_ON_A_SERVER.iter().any(|(name, _)| is_named(name, id))
}

/// What `call` finds wrong with every operation of `served`, called in an order in which each example finds the state it
/// needs: the write whose file the reads speak of, the reads side by side, then the other writes one by one. An operation that
/// is neither served nor listed as none of a server's, or a write without a place in the order, fails the test.
fn in_story(served: &Served, call: impl Fn(&str) -> Vec<String> + Sync) -> Vec<String> {
    let ids = operations();
    for id in &ids {
        assert_eq!(served.operation(id).is_none(), not_on_a_server(id), "{id}");
    }
    for (name, _) in NOT_ON_A_SERVER {
        assert!(
            ids.iter().any(|id| is_named(name, id)),
            "`{name}` is no operation"
        );
    }
    for (name, _) in REFUSED_IN_THIS_STORY {
        assert!(served.operation(name).is_some(), "`{name}` is not served");
    }
    let (writes, reads): (Vec<&str>, Vec<&str>) = ids
        .iter()
        .map(String::as_str)
        .filter(|id| served.operation(id).is_some())
        .partition(|id| served.operation(id).is_some_and(|facts| facts.writes));
    assert_eq!(
        writes.into_iter().collect::<BTreeSet<_>>(),
        WRITES.iter().copied().collect::<BTreeSet<_>>(),
        "every operation that writes has its place in the order"
    );

    let mut problems = call(WRITES[0]);
    let call = &call;
    // each call starts a canon, here and on the server
    for some in reads.chunks(16) {
        problems.extend(std::thread::scope(|scope| {
            let calls: Vec<_> = some
                .iter()
                .map(|&operation| scope.spawn(move || call(operation)))
                .collect();
            calls
                .into_iter()
                .flat_map(|call| call.join().expect("a read"))
                .collect::<Vec<_>>()
        }));
    }
    problems.extend(WRITES[1..].iter().flat_map(|operation| call(operation)));
    problems
}

#[test]
fn server_front_24_every_operation_answers_its_schema_example_as_the_folder_does() {
    let served = Served::new(canon_server::VERSION);
    let fixture = Fixture::with(story);
    let main = fixture.main.clone();
    let moved = imported(fixture, main);
    let server = serving(&moved);
    let folder = moved.folder();
    let problems = in_story(&served, |operation| {
        let writes = served
            .operation(operation)
            .is_some_and(|facts| facts.writes);
        let place = |name: &str| {
            if writes {
                moved.copy(&format!("{name}-{operation}"))
            } else {
                folder.clone()
            }
        };
        let called = |query: &str, options: &[&str], folder: &Path| {
            example_call(&moved, &server, &served, operation, query, options, folder)
        };
        let (answered, differs) = called("", &[], &place("sweep"));
        let mut problems: Vec<String> = differs.into_iter().collect();
        problems.extend(unexpected(operation, &answered));
        let document = served.catalog.operation(operation).expect("served");
        if writes && takes(document, "planDigest") {
            // a previewed write is committed with its digest, whether or not canon takes the commit
            let zeros = format!("sha256:{}", "0".repeat(64));
            let digest = answered["data"]["planDigest"].as_str().unwrap_or(&zeros);
            let committed = called(
                &format!("?commit=true&planDigest={digest}"),
                &["--commit", &format!("--plan-digest={digest}")],
                &place("sweep-commit"),
            );
            problems.extend(committed.1);
        }
        if !writes && takes(document, "limit") {
            problems.extend(called("?limit=1", &["--limit=1"], &folder).1);
        }
        problems
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The writes that are about one commit and are refused without its name: nobody but the caller knows which it was. A
/// brief review and a finding of one take the default branch's tip.
const NAMES_ITS_COMMIT: [&str; 8] = [
    "ci-runs.add",
    "evidence.add",
    "evidence.add-all",
    "evidence.audit",
    "findings.create",
    "reviews.change",
    "reviews.scenario",
    "reviews.surface",
];

/// The operations no server runs that the client answers on the caller's own machine, folder or not: an answer may name them.
const WORKS_ANYWHERE: [&str; 6] = [
    "completion",
    "login",
    "logout",
    "schema",
    "skills.get",
    "skills.list",
];

/// `canon <operation> <options>` of a client in `dir` as `caller`, nothing on `PATH` and only a token in its home: the exit
/// code, stdout and stderr.
fn client(
    moved: &Moved,
    server: &Server,
    dir: &Path,
    caller: As,
    (operation, options): (&str, &[&str]),
    stdin: &str,
) -> (i32, String, String) {
    let home = moved.fixture.scratch("home");
    let actor = caller.actor.expect("an actor");
    let mut child = Command::new(canon_binary())
        .args(operation.split('.'))
        .args(options)
        .current_dir(dir)
        .env_clear()
        .env("PATH", home.join("no-programs"))
        .env("HOME", &home)
        .env("CANON_SERVER", format!("http://{}", server.address))
        .env("CANON_REPOSITORY", REPOSITORY)
        .env("CANON_ROLE", caller.role.expect("a role"))
        .env("CANON_ACTOR", actor)
        .env("CANON_SESSION", format!("{actor}-1"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the client");
    child
        .stdin
        .take()
        .expect("a pipe")
        .write_all(stdin.as_bytes())
        .expect("send the input");
    let output = child.wait_with_output().expect("wait for the client");
    (
        output.status.code().expect("an exit code"),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8(output.stderr).expect("UTF-8"),
    )
}

/// Whether `text` holds `words` as whole words.
fn holds(text: &str, words: &str) -> bool {
    let inside = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    text.match_indices(words).any(|(at, _)| {
        !text[..at].ends_with(inside) && !text[at + words.len()..].starts_with(inside)
    })
}

/// Every sentence of `value`: its strings of more than one word.
fn sentences(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) if text.contains(' ') => vec![text],
        Value::Array(items) => items.iter().flat_map(sentences).collect(),
        Value::Object(members) => members.values().flat_map(sentences).collect(),
        _ => Vec::new(),
    }
}

/// What `answer` or `stderr` asks of a caller who has no folder: git, a command that is of no use there (one no server runs
/// and that is not among [`WORKS_ANYWHERE`]), or a file of the server without the call that reads or changes it. A refusal
/// is read whole, its message with its hint.
fn asks_for_a_folder(answer: &Value, stderr: &str) -> Vec<String> {
    let mut asked = Vec::new();
    let elsewhere: Vec<String> = operations()
        .into_iter()
        .filter(|id| not_on_a_server(id) && !WORKS_ANYWHERE.contains(&id.as_str()))
        .collect();

    let error = &answer["error"];
    let mut said = vec![sentences(error).join(" "), stderr.to_string()];
    let mut steps = vec![&error["hint"]];
    for member in ["next", "warnings", "advisories", "findings", "violations"] {
        for part in [&answer["meta"], &answer["data"]] {
            for item in part[member].as_array().into_iter().flatten() {
                said.push(sentences(item).join(" "));
                steps.push(item);
            }
        }
    }
    // the list of commands `context` gives an agent
    for command in answer["data"]["commands"].as_array().into_iter().flatten() {
        if let Some(words) = command["command"].as_str() {
            said.push(format!("canon {words}"));
        }
    }

    for step in steps {
        if let Some(id) = step["operation"].as_str()
            && elsewhere.iter().any(|other| other == id)
        {
            asked.push(format!(
                "proposes `{id}`, which is of no use without a folder: {step}"
            ));
        }
    }
    for text in said {
        for id in &elsewhere {
            let words = format!("canon {}", id.replace('.', " "));
            if holds(&text, &words) {
                asked.push(format!(
                    "names `{words}`, which is of no use without a folder: {text}"
                ));
            }
        }
        for word in [
            "git",
            "gitignore",
            "HEAD",
            "work tree",
            "working tree",
            "worktree",
            "checkout",
            "--repo",
        ] {
            if holds(&text, word) {
                asked.push(format!("speaks of `{word}`: {text}"));
            }
        }
        let names_a_file = ["canon.yaml", ".canon/", ".feature", "brief.md"]
            .iter()
            .any(|file| text.contains(file));
        let says_how = [
            "canon texts ",
            "canon files ",
            "canon briefs get ",
            "canon scenarios create",
            "canon policy ",
            "whoever runs the server",
        ]
        .iter()
        .any(|way| text.contains(way));
        if names_a_file && !says_how {
            asked.push(format!("names a file and no call that reaches it: {text}"));
        }
    }
    asked
}

/// Puts the actor and the session of `caller` into `input` where the client does for a write of `document`: an argument
/// that locally reads no variable, or has a value of its own.
fn name_the_caller(input: &mut Map<String, Value>, document: &Value, caller: As) {
    let actor = caller.actor.expect("an actor");
    for argument in document["arguments"].as_array().expect("arguments") {
        let value = match argument["name"].as_str() {
            Some("actor") => actor.to_string(),
            Some("session") => format!("{actor}-1"),
            _ => continue,
        };
        let reads_it = argument["cli"]["env"].is_string()
            && argument["required"] != true
            && argument["default"].is_null();
        let name = argument["name"].as_str().expect("a name");
        if !reads_it && !input.contains_key(name) {
            input.insert(name.to_string(), value.into());
        }
    }
}

/// `operation` with `input` through the client in `dir`: the exit code, the answer, and what it asks that needs a folder.
fn client_call(
    moved: &Moved,
    server: &Server,
    dir: &Path,
    caller: As,
    operation: &str,
    input: &Map<String, Value>,
) -> (i32, Value, Vec<String>) {
    let input = Value::Object(input.clone()).to_string();
    let options: &[&str] = &["--input", "-", "--json"];
    let (code, stdout, stderr) = client(moved, server, dir, caller, (operation, options), &input);
    let answer: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{operation}: {e}: {stdout}{stderr}"));
    let asked = asks_for_a_folder(&answer, &stderr);
    (code, answer, asked)
}

/// A server that holds the repository with `records`, and a client that keeps a token for it.
fn logged_in(records: fn(&Path, &str)) -> (Moved, Server) {
    let fixture = Fixture::with(records);
    let main = fixture.main.clone();
    let moved = imported(fixture, main);
    let server = serving(&moved);
    let login = client(
        &moved,
        &server,
        &moved.fixture.scratch("empty"),
        LEAD,
        ("login", &["--token-stdin"]),
        LEAD.token,
    );
    assert_eq!(login.0, 0, "{login:?}");
    (moved, server)
}

/// The story with a gate violation of several kinds: a building subject's scenario without evidence or a failure case and
/// with an unknown `@proof` tag, a key the policy does not have, and a roadmap outside the repository.
fn violations(work: &Path, _reviewed: &str) {
    story_under(
        work,
        "    proof-level: { level: error, options: { scope: [building] } }\n",
    );
    let edit = |path: &str, from: &str, to: &str| {
        let path = work.join(path);
        let text = fs::read_to_string(&path).expect("read the file");
        assert!(text.contains(from), "{text}");
        fs::write(&path, text.replacen(from, to, 1)).expect("write the file");
    };
    edit(
        ".canon/specs/kind=feature/area=auth/login.feature",
        "  @auth.login.01\n",
        "  @subject:demo\n  @proof:bogus\n  @auth.login.01\n",
    );
    for (operation, input) in [
        ("inventory.sync", json!({})),
        ("subjects.move", json!({"id": "demo", "to": "specced"})),
        ("subjects.move", json!({"id": "demo", "to": "building"})),
    ] {
        let (code, answer) = canon(work, &[], operation, "orchestrator", "lead", &input);
        assert_eq!(code, 0, "canon {operation} {input}: {answer}");
    }
    edit(".canon/policy.yaml", "lint:\n", "bogus: true\nlint:\n");
    edit(
        "canon.yaml",
        "storage:\n",
        "roadmap: {status_self_files: [../roadmap.json]}\nstorage:\n",
    );
}

#[test]
fn server_client_15_every_operation_works_from_an_empty_folder() {
    let served = Served::new(canon_server::VERSION);
    let (moved, server) = logged_in(story);
    let folder = moved.folder();

    let problems = in_story(&served, |operation| {
        let facts = served.operation(operation).expect("a served operation");
        let document = served.catalog.operation(operation).expect("served");
        let mut problems = Vec::new();
        let mut example = Example::of(&served, operation, &moved.main);
        let here = moved.fixture.scratch(&format!("empty/{operation}"));
        example.place_files(&here);
        let before = files(&here, |_| true);
        let local = if facts.writes {
            moved.copy(&format!("client-{operation}"))
        } else {
            folder.clone()
        };
        example.place_files(&local);

        let ask = |input: &Map<String, Value>| {
            client_call(&moved, &server, &here, example.caller, operation, input)
        };

        let commit = example.input.remove("rev");
        if NAMES_ITS_COMMIT.contains(&operation) {
            let (code, answer, asked) = ask(&example.input);
            if code != 2 || answer["error"]["code"] != "COMMIT_REQUIRED" {
                problems.push(format!("needs no commit named: {code} {answer}"));
            }
            problems.extend(asked);
            example.input.extend(commit.map(|sha| ("rev".into(), sha)));
        }
        if facts.takes_key {
            let key = format!("client-{operation}");
            example.input.insert("idempotencyKey".into(), key.into());
        }
        let (code, answer, asked) = ask(&example.input);
        problems.extend(asked);
        problems.extend(unexpected(operation, &answer));
        if answer["error"]["code"] == "COMMIT_REQUIRED" {
            problems.push(format!("asks for a commit: {answer}"));
        }
        if files(&here, |_| true) != before
            || (before.is_empty() && fs::read_dir(&here).expect("list it").next().is_some())
        {
            problems.push("left something in the folder".to_string());
        }

        // a signed approval is refused by the server itself, not by the canon it runs
        if operation == "strategies.rollback" {
            if (code, &answer["error"]["code"]) != (2, &json!("ACTOR_DENIED")) {
                problems.push(format!("{code} {answer}"));
            }
        } else {
            if facts.writes {
                name_the_caller(&mut example.input, document, example.caller);
            }
            let (status, there) = example.in_folder(&local, operation, &[], &moved.main);
            if (code, said_by(operation, &answer)) != (status, said_by(operation, &there)) {
                problems.push(format!(
                    "the client said {code} {answer}\n  the server's folder {status} {there}"
                ));
            }
        }
        problems
            .into_iter()
            .map(|problem| format!("{operation}: {problem}"))
            .collect()
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn server_client_15_gate_violations_ask_for_nothing_an_empty_folder_lacks() {
    let served = Served::new(canon_server::VERSION);
    let (moved, server) = logged_in(violations);
    let here = moved.fixture.scratch("empty/violations");
    let folder = moved.folder();
    for (operation, exit) in [("gate.check", 1), ("status", 0)] {
        let example = Example::of(&served, operation, &moved.main);
        let (code, answer, asked) = client_call(
            &moved,
            &server,
            &here,
            example.caller,
            operation,
            &example.input,
        );
        assert_eq!(code, exit, "{answer}");
        assert_eq!(asked, Vec::<String>::new(), "{operation}");
        if operation == "gate.check" {
            let found = answer["data"]["violations"].to_string();
            for kind in [
                "no evidence record",
                "@case:failure",
                "proof_tag_invalid",
                "`bogus` is not a known",
                "`roadmap:` configuration is invalid",
            ] {
                assert!(found.contains(kind), "no `{kind}` in {found}");
            }
        }
        let (status, there) = example.in_folder(&folder, operation, &[], &moved.main);
        assert_eq!((code, said(&answer)), (status, said(&there)), "{operation}");
    }
    assert!(fs::read_dir(&here).expect("list it").next().is_none());
}

#[test]
fn server_front_26_the_operator_sets_how_large_one_file_may_be() {
    let moved = moved();
    let server = start_with(&moved, canon_binary(), Duration::from_secs(60), 41);
    let dir = moved.fixture.scratch("empty");
    let login = client(
        &moved,
        &server,
        &dir,
        LEAD,
        ("login", &["--token-stdin"]),
        LEAD.token,
    );
    assert_eq!(login.0, 0, "{login:?}");
    let scenario = "auth.sign-in.03";
    fs::write(dir.join("junit.xml"), junit(&[scenario.to_string()])).unwrap();
    let attach = |server: &Server, name: &str, mib: usize| {
        fs::write(dir.join(name), vec![7; mib << 20]).unwrap();
        let options = [
            "--scenario",
            scenario,
            "--rev",
            &moved.fixture.reviewed,
            "--report",
            "junit:junit.xml",
            "--artifact",
            name,
            "--ref",
            "ci:9",
            "--json",
        ];
        client(
            &moved,
            server,
            &dir,
            IMPLEMENTER,
            ("evidence.add", &options),
            "",
        )
    };
    let before = moved.state();
    let refused = attach(&server, "long.mp4", 42);
    let answer: Value = serde_json::from_str(&refused.1).unwrap();
    assert_eq!(answer["error"]["code"], "REMOTE_FILE_TOO_LARGE", "{answer}");
    assert_eq!(answer["error"]["field"], "/artifact", "{answer}");
    let said = answer["error"]["message"].as_str().unwrap();
    assert!(said.contains("up to 42991616"), "{said}");
    assert_eq!(moved.state(), before);
    let uploads = moved.data.join("uploads");
    assert!(!uploads.exists() || files(&uploads, |_| true).is_empty());

    // over what canon itself takes, and what the server reads of a request, when nobody says more
    let taken = attach(&server, "run.mp4", 40);
    assert_eq!(taken.0, 0, "{taken:?}");
    let kept = files(&moved.folder().join(".canon/artifacts"), |_| true);
    assert!(kept.values().any(|bytes| bytes.len() == 40 << 20));

    // a lower limit than the usual one
    let small = start_with(&moved, canon_binary(), Duration::from_secs(60), 2);
    let login = client(
        &moved,
        &small,
        &dir,
        LEAD,
        ("login", &["--token-stdin"]),
        LEAD.token,
    );
    assert_eq!(login.0, 0, "{login:?}");
    let refused = attach(&small, "short.mp4", 3);
    assert!(refused.1.contains("REMOTE_FILE_TOO_LARGE"), "{refused:?}");

    let settings = settings_of(&moved, &canon_binary());
    let text = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, format!("{text}uploads: {{maxMib: 0}}\n")).unwrap();
    let stopped = Command::new(env!("CARGO_BIN_EXE_canon-server"))
        .args(["serve", "--listen", "127.0.0.1:0", "--config"])
        .arg(&settings)
        .output()
        .unwrap();
    assert_eq!(stopped.status.code(), Some(2));
    let said = String::from_utf8_lossy(&stopped.stdout).into_owned();
    assert!(said.contains("uploads.maxMib"), "{said}");
}

/// The answers of two writes that set out at the same moment.
fn at_once(server: &Server, writes: [(&str, &Value, As); 2]) -> [Answered; 2] {
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        writes
            .map(|(route, input, caller)| {
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    server.write(route, input, caller)
                })
            })
            .map(|write| write.join().expect("the write"))
    })
}

/// The records of `kind` the repository holds of the second change.
fn records_of(moved: &Moved, kind: &str) -> Vec<Value> {
    let folder = format!("kind={kind}/");
    moved
        .state()
        .0
        .iter()
        .filter(|(name, _)| name.contains(&folder))
        .flat_map(|(_, bytes)| serde_json::Deserializer::from_slice(bytes).into_iter::<Value>())
        .map(|record| record.expect("a record"))
        .filter(|record| record["change_id"] == SECOND)
        .collect()
}

/// An agent passes on `sam`'s approval of the second change's brief, as said at `reference`.
fn approval_of_second(digest: &str, note: &str, reference: &str) -> Value {
    json!({"changes": [SECOND], "approver": "sam", "note": note, "relayedVia": "chat", "relayRef": reference,
        "digest": [digest]})
}

#[test]
fn remote_any_worktree_09_two_steps_of_one_change_at_once_are_both_kept_under_their_own_numbers() {
    let moved = moved();
    let server = serving(&moved);
    let done = |step: &str, actor: &str| json!({"change": SECOND, "workflow": "smoke@1.0.0", "step": step, "actor": actor});
    let (design, build) = (done("design", "plan"), done("build", "lead"));
    let answers = at_once(
        &server,
        [
            ("workflows/done", &design, PLANNER),
            ("workflows/done", &build, LEAD),
        ],
    );
    let mut answered: Vec<(u64, String)> = answers
        .iter()
        .zip(["design", "build"])
        .map(|(answer, step)| {
            assert_eq!(answer.status, 200, "{step}: {}", answer.json());
            let seq = answer.json()["data"]["event"]["seq"].as_u64();
            (seq.expect("a number"), step.to_string())
        })
        .collect();
    answered.sort();
    assert_eq!(
        answered.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
        [1, 2]
    );
    let mut kept: Vec<(u64, String)> = records_of(&moved, "workflow_event")
        .iter()
        .map(|event| {
            (
                event["seq"].as_u64().expect("a number"),
                event["step"].as_str().expect("a step").to_string(),
            )
        })
        .collect();
    kept.sort();
    assert_eq!(kept, answered);
}

#[test]
fn remote_any_worktree_14_two_approvals_at_once_leave_one_line_of_history() {
    let moved = moved();
    let server = serving(&moved);
    assert!(records_of(&moved, "change_state").is_empty());
    let digest = second_digest(&server);
    let first = approval_of_second(&digest, "yes", "chat:4");
    let second = approval_of_second(&digest, "go ahead", "chat:5");
    let answers = at_once(
        &server,
        [
            ("briefs/approve", &first, LEAD),
            ("briefs/approve", &second, LEAD),
        ],
    );
    for answer in &answers {
        assert_eq!(answer.status, 200, "{}", answer.json());
    }
    let states = records_of(&moved, "change_state");
    assert_eq!(states.len(), 2, "{states:?}");
    let (starts, follows): (Vec<&Value>, Vec<&Value>) = states
        .iter()
        .partition(|state| state["supersedes"].is_null());
    assert_eq!((starts.len(), follows.len()), (1, 1), "{states:?}");
    assert!(starts[0]["digest"].is_string(), "{states:?}");
    assert_eq!(follows[0]["supersedes"], starts[0]["digest"], "{states:?}");
}

#[test]
fn remote_any_worktree_30_a_write_killed_before_it_is_kept_leaves_nothing_and_runs_once() {
    let moved = moved();
    let marks = moved.fixture.scratch("once");
    let (killed, wrote) = (marks.join("killed"), marks.join("wrote"));
    // canon is killed once, when it has written the approval and its own note of the key
    let body = format!(
        "if [ \"$1 $2\" = 'briefs approve' ] && [ ! -e '{killed}' ]; then : > '{killed}'; '{canon}' \"$@\" > '{wrote}'; kill -9 $$; fi\nexec '{canon}' \"$@\"",
        killed = killed.display(),
        wrote = wrote.display(),
        canon = canon_binary().display(),
    );
    let server = start(
        &moved,
        script(&moved, "dies-once", &body),
        Duration::from_secs(60),
    );
    let approval = approval_of_second(&second_digest(&server), "yes", "chat:4");
    let send = || {
        server.request(
            "POST",
            "briefs/approve",
            &approval,
            LEAD,
            Form::Envelope,
            Some("approval-1"),
            &[],
        )
    };
    // the lock files that are never in the history stay where a run made them
    let held = || {
        files(&moved.folder(), |path| {
            !canon_server::store::is_left_out(path)
        })
    };
    let before = (moved.state(), held());

    let lost = send();
    assert_eq!(lost.code(), (500, "INTERNAL".to_string()));
    let said_it = fs::read_to_string(&wrote).expect("canon ran");
    assert!(
        said_it.contains("\"ok\":true"),
        "canon had written: {said_it}"
    );
    assert_eq!(
        (moved.state(), held()),
        before,
        "something of the write was kept"
    );

    let again = send();
    assert_eq!(again.status, 200, "{}", again.json());
    assert_eq!(records_of(&moved, "change_state").len(), 1);
    let kept = moved.state();

    let replayed = send();
    assert_eq!(replayed.status, 200, "{}", replayed.json());
    assert_eq!(said(&replayed.json()), said(&again.json()));
    assert_eq!(moved.state(), kept, "a repeat recorded something");
}

#[test]
fn ci_runs_from_ci_uses_verified_oidc_context_and_refuses_pr_events() {
    let moved = moved();
    let server = serving(&moved);
    let xml = b"<testsuite><testcase classname=\"pkg::m\" name=\"t_ok\"/></testsuite>";
    let (sha256, uploaded) = server.upload(xml);
    assert_eq!(uploaded.status, 201, "upload failed: {}", uploaded.status);

    let file_header = format!("{sha256} junit.xml");
    let body = serde_json::to_vec(&json!({
        "fromCi": true,
        "report": ["junit:junit.xml"],
    }))
    .expect("serialize");
    let path = format!("/repos/{REPOSITORY}/v2/ci-runs/add");

    // 1. Push event with verified CI OIDC claims succeeds without passing `rev`.
    let push_bearer = format!("Bearer ci-oidc:{}:push", moved.main);
    let push_headers = [
        ("Authorization", push_bearer.as_str()),
        ("Canon-Role", "implementer"),
        ("Canon-File", file_header.as_str()),
        ("Idempotency-Key", "\"ci-run-push-1\""),
        ("Content-Type", "application/json"),
    ];
    let ok_ans = send(server.address, "POST", &path, &push_headers, &body, None);
    assert_eq!(ok_ans.status, 200, "{}", ok_ans.json());
    let answer = ok_ans.json();
    assert_eq!(answer["data"]["provider"], "github-actions");
    assert_eq!(answer["data"]["run"], "7701");
    assert_eq!(answer["data"]["attempt"], 2);
    assert_eq!(answer["data"]["commit"], moved.main);
    assert_eq!(answer["data"]["cases"], 1);
    assert_eq!(answer["data"]["passed"], 1);
    let ci_run_files = || {
        moved
            .state()
            .0
            .keys()
            .filter(|name| name.contains("kind=ci_run/"))
            .count()
    };
    assert_eq!(ci_run_files(), 1);

    // 2. Pull-request event from OIDC claims is refused with CI_RUN_PR_CONFLICT.
    let pr_bearer = format!("Bearer ci-oidc:{}:pull_request", moved.main);
    let pr_headers = [
        ("Authorization", pr_bearer.as_str()),
        ("Canon-Role", "implementer"),
        ("Canon-File", file_header.as_str()),
        ("Idempotency-Key", "\"ci-run-pr-1\""),
        ("Content-Type", "application/json"),
    ];
    let pr_ans = send(server.address, "POST", &path, &pr_headers, &body, None);
    assert_ne!(
        pr_ans.status,
        200,
        "PR event must be refused: {}",
        pr_ans.json()
    );
    assert_eq!(pr_ans.json()["error"]["code"], "CI_RUN_PR_CONFLICT");
    assert_eq!(ci_run_files(), 1);
}
