//! The HTTP front with the real `canon` binary on loopback: each daily operation answers as the same call run in the
//! repository's folder, a repeated write adds nothing, and every refusal the server makes of its own.

#[path = "support/fixture.rs"]
mod fixture;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use canon_server::code::{Code, Source, Sources};
use canon_server::http::Front;
use canon_server::import::{import, Request};
use canon_server::run::{
    Caller, Identify, Kind, Operations, Repositories, Repository, RECORDS_REF,
};
use canon_server::store::Store;
use canon_server::uploads::Uploads;
use fixture::{canon, canon_binary, files, git, junit, Fixture, CHANGE, FINDINGS, REPOSITORY};
use serde_json::{json, Value};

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
                .reason("MISSING"))
            }
        };
        Ok(Caller {
            kind,
            name: name.to_string(),
            repositories,
            may_approve: kind == Kind::Person,
            may_write,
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
        let asked = "  require_cases: [failure]\n";
        assert!(text.contains(asked), "{text}");
        let text = text.replacen(asked, &format!("{asked}  require_review: {{}}\n"), 1);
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
    let data = fixture.scratch("data");
    let store = Arc::new(Store::open(&data).expect("open the store"));
    let source = Source {
        base: format!("file://{}", fixture.hosts().display()),
        credentials: None,
        proves_absence: true,
    };
    let sources: Sources = BTreeMap::from([("acme".to_string(), source)]);
    let code = Arc::new(Code::new(Arc::clone(&store), sources));
    import(&store, &code, &widget(), &Request::default()).expect("import the fixture");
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
    let server = tiny_http::Server::http("127.0.0.1:0").expect("listen on loopback");
    let address = server.server_addr().to_ip().expect("an address");
    let operations = Arc::new(
        Operations::new(
            Arc::<Store>::clone(&moved.store),
            Arc::<Code>::clone(&moved.code),
            binary,
            canon_server::VERSION,
        )
        .with_timeout(timeout),
    );
    let front = Arc::new(Front::new(
        operations,
        Arc::new(Tokens),
        None,
        Uploads::new(&moved.data),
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
        .env("CANON_ROLE", caller.role.expect("a role"))
        .env("CANON_ACTOR", caller.actor.expect("an actor"))
        .env(
            "CANON_SESSION",
            format!("{}-1", caller.actor.expect("an actor")),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if json {
        command.arg("--json");
    }
    let mut child = command.spawn().expect("start canon");
    serde_json::to_writer(child.stdin.take().expect("a pipe"), input).expect("send the input");
    let output = child.wait_with_output().expect("wait for canon");
    (
        output.status.code().expect("an exit code"),
        String::from_utf8(output.stdout).expect("UTF-8"),
    )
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
            .is_some_and(|made| made.len() == 8 && made.bytes().all(|b| b.is_ascii_hexdigit()));
        time || ulid || digest || record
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

#[test]
fn server_front_02_the_run_form_holds_what_canon_prints_byte_for_byte() {
    let moved = moved();
    let server = serving(&moved);
    for (operation, route, input, local_input) in [
        ("status", "status".to_string(), json!({}), json!({})),
        (
            "briefs.get",
            format!("briefs/{CHANGE}"),
            json!({"body": true}),
            json!({"id": CHANGE, "body": true}),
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
            let (exit, stdout) = canon_in(
                &moved.folder(),
                operation,
                &[],
                &moved.main,
                PLANNER,
                &local_input,
                as_json,
            );
            assert_eq!(answered.json()["exit"], exit, "{operation} {output}");
            assert_eq!(
                masked_text(answered.json()["stdout"].as_str().unwrap_or_default()),
                masked_text(&stdout),
                "{operation} {output}"
            );
        }
    }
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
    let other = send(&with(found, "seq", json!(2)));
    assert_eq!(other.code(), (409, "IDEMPOTENCY_KEY_CONFLICT".to_string()));
    assert_eq!(moved.state(), kept);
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
    for dropped in ["repo", "as", "branch"] {
        assert!(body[dropped].is_null(), "{dropped}");
    }
    assert!(scenario["parameters"]
        .as_array()
        .is_some_and(|all| all.iter().any(|held| held["name"] == "Idempotency-Key")));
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

#[test]
fn server_front_07_an_upload_is_kept_by_its_hash_for_a_day() {
    let moved = moved();
    let server = serving(&moved);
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
    assert_eq!(moved.state(), kept);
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
    // a read needs a role as well, and no sign-on is taken for one
    for (as_who, code) in [
        (caller("agent-secret", None), "ROLE_INVALID"),
        (caller("person-secret", Some("reviewer")), "OWNER_DENIED"),
    ] {
        assert_eq!(server.read("status", &json!({}), as_who).code().1, code);
    }
    let dropped = server.write("findings", &with(found, "as", json!("planner")), REVIEWER);
    assert_eq!(dropped.code(), (422, "INPUT_INVALID".to_string()));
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
    assert_eq!(committed["data"]["events"][0]["event"], "retire");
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
    let settle = json!({"change": ["gone-page"], "reason": "gone"});
    let accept = json!({
        "scenarios": [scenario], "reason": "a gap", "tracking": "issue:1", "actor": "lead",
    });
    // complete calls, refused as `ACTOR_DENIED`: by the server before canon runs when they carry a person's name,
    // signature or approval, else by canon at its identity check
    let answers: Vec<(String, Value)> = vec![
        (settle_route.clone(), settle.clone()),
        (retire_route.clone(), retire.clone()),
        (settle_route, with(settle, "approver", json!("sam"))),
        (retire_route, with(retire, "approver", json!("sam"))),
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
    // calls canon or the schema of the operation refuses by itself: whatever the answer, nothing is recorded
    let unnamed: Vec<(String, Value)> = vec![
        (
            "divergences/accept".into(),
            with(accept.clone(), "approver", json!("sam")),
        ),
        ("briefs/approve".into(), json!({"changes": [SECOND]})),
        ("policy/approve".into(), json!({})),
        ("divergences/accept".into(), accept),
        (format!("strategies/{strategy}/promote"), json!({})),
    ];
    let kept = moved.state();
    for (route, input) in &answers {
        let answered = server.write(route, input, LEAD);
        assert_eq!(
            answered.code(),
            (403, "ACTOR_DENIED".to_string()),
            "{route} {input}"
        );
        assert_eq!(moved.state(), kept, "{route} {input} wrote something");
    }
    for (route, input) in &unnamed {
        let answered = server.write(route, input, LEAD);
        assert!(
            answered.status < 500,
            "{route} {input}: {}",
            answered.json()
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
        "change": SECOND, "trigger": "ui", "workflowRole": "lead", "rationale": "there is no screen", "actor": "lead",
    });
    let answered = server.write("workflows/waive", &waiver, LEAD);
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
        assert!(record.contains("\"lead\""), "{record}");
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
        ("slow", "exec sleep 5", 504, "CANON_TIMEOUT"),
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
    }
}

#[test]
fn server_front_17_canon_runs_with_an_emptied_environment_and_no_answer_names_the_folder() {
    let moved = moved();
    std::env::set_var("CANON_TOKEN_NAME", "from-the-server");
    std::env::set_var("PI_SESSION_ID", "from-the-server");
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
    ];
    for name in named.keys() {
        assert!(allowed.contains(name), "{name} reached canon");
    }
    assert_eq!(named["CANON_TOKEN_NAME"], "agent");
    assert_eq!(named["CANON_ROLE"], "planner");
    assert_eq!(named["CANON_ACTOR"], "plan");
    assert_eq!(named["CANON_CODE_COMMIT"], moved.main);
    assert_eq!(named["CANON_RECORDS_REF"], RECORDS_REF);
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

/// The running `canon-server`, stopped when the test ends.
struct Served(Child);

impl Drop for Served {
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
    answer["data"]["operations"]
        .as_array_mut()
        .expect("the operations")
        .retain(|entry| entry["operation"] != "status");
    let list = moved.fixture.scratch("older").join("list.json");
    fs::write(&list, answer.to_string()).expect("write the list");
    let older = script(&moved, "canon", &format!("cat {}", list.display()));
    let server = env!("CARGO_BIN_EXE_canon-server");
    let refused = |ended: std::process::Output| {
        assert_eq!(ended.status.code(), Some(2));
        let report: Value = serde_json::from_slice(&ended.stdout).expect("one JSON line");
        assert!(
            report["error"]
                .as_str()
                .is_some_and(|error| error.contains("only the server has status")),
            "{report}"
        );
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
    let _served = Served(child);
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
        assert!(!line.contains(&token), "{line}");
        assert!(!line.contains("query-secret"), "{line}");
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
