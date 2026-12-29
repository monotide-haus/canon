//! Who may do what (the identity table of the design): an agent's host token, a person's sign-on token and a CI job's
//! identity token, each with its refusal, against the real server and canon binaries on loopback, with an issuer of the
//! test's own.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/issuer.rs"]
mod issuer;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use canon_server::code::{Code, Source};
use canon_server::config::Config;
use canon_server::identity::Identities;
use canon_server::import::{import, Request};
use canon_server::run::{Identify as _, Repository};
use canon_server::store::Store;
use fixture::{canon, canon_binary, git, junit, Fixture, REPOSITORY};
use issuer::{b64, now, pod_claims, Key};
use serde_json::{json, Value};
use tempfile::TempDir;

/// The server's own address in the settings: the `Origin` of an approval and the audience of CI tokens.
const URL: &str = "https://canon.example.com";
const EMAIL: (&str, &str) = ("X-Auth-Email", "ana@example.com");
/// The change whose brief waits for an approval.
const WAITING: &str = "sign-out";

const BRIEF: &str = "\
---
touches: []
---
# Signing out

## Intent

People cannot leave a shared computer signed out.

## Desired outcome

A person signs out and the next one sees no name.

## User flow

1. F1 A person presses sign out → the page forgets them → the page asks for a name again.

## Step detail

### F1 Signing out

- A second press does nothing.

## Acceptance

- F1: After signing out no name shows. Failure: a press without a session changes nothing.

## Questions and assumptions

- Assumption: one session per browser.

## Out of scope

Signing out other browsers.
";

/// What the server sends to read the platform's keys.
const PLATFORM_READER: &str = "platform-reader";

/// The sign-on, GitHub Actions and the platform of the test: their key lists on one loopback port.
struct Issuer {
    key: Key,
    url: String,
    /// The key list it publishes now.
    jwks: Arc<Mutex<String>>,
    /// How often the platform's keys were asked for.
    reads: Arc<AtomicUsize>,
}

impl Issuer {
    fn new() -> Issuer {
        let key = Key::new("k1");
        let server = tiny_http::Server::http("127.0.0.1:0").expect("a loopback port");
        let url = format!("http://{}", server.server_addr());
        let jwks = Arc::new(Mutex::new(key.jwks().to_string()));
        let published = Arc::clone(&jwks);
        let discovery = json!({"jwks_uri": format!("{url}/ci/jwks")}).to_string();
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reads);
        let elsewhere = format!("{url}/ci/jwks");
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let reads_platform = request.headers().iter().any(|header| {
                    header.field.equiv("Authorization")
                        && header.value.as_str() == format!("Bearer {PLATFORM_READER}")
                });
                if request.url() == "/pod/jwks" {
                    counted.fetch_add(1, Ordering::SeqCst);
                    // long enough that callers who ask together find a read under way
                    std::thread::sleep(Duration::from_millis(200));
                }
                if request.url() == "/pod/moved" {
                    let to = tiny_http::Header::from_bytes("Location", elsewhere.as_str())
                        .expect("a header");
                    let _ = request.respond(tiny_http::Response::empty(302).with_header(to));
                    continue;
                }
                let (status, body) = match request.url() {
                    "/pod/jwks" if !reads_platform => (401, String::new()),
                    "/person/jwks" | "/ci/jwks" | "/pod/jwks" => {
                        (200, published.lock().expect("the keys").clone())
                    }
                    "/ci/.well-known/openid-configuration" => (200, discovery.clone()),
                    _ => (404, String::new()),
                };
                let _ = request
                    .respond(tiny_http::Response::from_string(body).with_status_code(status));
            }
        });
        Issuer {
            key,
            url,
            jwks,
            reads,
        }
    }

    /// Replace the published key list with `key` alone.
    fn publish(&self, key: &Key) {
        *self.jwks.lock().expect("the keys") = key.jwks().to_string();
    }

    fn person_claims(&self, sub: &str) -> Value {
        json!({"iss": format!("{}/person", self.url), "aud": "canon", "sub": sub, "exp": now() + 600})
    }

    fn person(&self, sub: &str) -> String {
        self.key.sign(&self.person_claims(sub))
    }

    fn job_claims(&self, repository: &str) -> Value {
        json!({"iss": format!("{}/ci", self.url), "aud": URL, "exp": now() + 600, "repository": repository})
    }

    fn job(&self, repository: &str) -> String {
        self.key.sign(&self.job_claims(repository))
    }

    /// The claims of the pod `worker-1` of `namespace`.
    fn pod_claims(&self, namespace: &str) -> Value {
        pod_claims(&format!("{}/pod", self.url), URL, namespace, "worker-1")
    }

    fn pod(&self, namespace: &str) -> String {
        self.key.sign(&self.pod_claims(namespace))
    }
}

/// A change whose brief waits for approval, with the severity and words of each open finding on it.
struct Waiting<'a> {
    change: &'a str,
    title: &'a str,
    brief: &'a str,
    findings: &'a [(&'a str, &'a str)],
}

/// The change every server here is imported with, with `brief` as its text.
fn signing_out(brief: &str) -> Waiting<'_> {
    Waiting {
        change: WAITING,
        title: "Signing out",
        brief,
        findings: &[],
    }
}

/// The settings and data of one server, with the issuer it trusts.
struct Setup {
    dir: TempDir,
    issuer: Issuer,
}

impl Setup {
    fn new() -> Setup {
        Setup::with_jwks(None)
    }

    /// Settings whose sign-on keys are at `jwks`; the test's issuer when `None`.
    fn with_jwks(jwks: Option<String>) -> Setup {
        Setup::at(URL, None, jwks)
    }

    /// Settings of a server whose own address is `url` and whose pages are `pages`; a stand-in page when `None`.
    fn at(url: &str, pages: Option<&Path>, jwks: Option<String>) -> Setup {
        let dir = tempfile::tempdir().expect("a folder");
        let issuer = Issuer::new();
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir_all(at("web/assets")).expect("the pages");
        std::fs::write(at("web/web.html"), "<div id=\"root\"></div>").expect("the page");
        std::fs::write(at("approvers"), "Ana=sub-ana\n").expect("the approvers");
        std::fs::write(at("username"), "reader").expect("a file");
        std::fs::write(at("token"), "secret").expect("a file");
        // YAML takes JSON
        let settings = json!({
            "url": url,
            "data": at("data"),
            "canon": canon_binary(),
            "web": pages.map_or_else(|| at("web"), Path::to_path_buf),
            "owners": [{"name": "acme", "code": "mirror"}],
            "mirror": {"url": "http://127.0.0.1:9", "usernameFile": at("username"), "tokenFile": at("token")},
            "signOn": {"header": "X-Id-Token", "emailHeader": EMAIL.0, "issuer": format!("{}/person", issuer.url),
                "audience": "canon",
                "jwksUrl": jwks.unwrap_or_else(|| format!("{}/person/jwks", issuer.url))},
            "approversFile": at("approvers"),
            "githubActions": true,
            "githubActionsIssuer": format!("{}/ci", issuer.url),
        });
        std::fs::write(at("settings.yaml"), settings.to_string()).expect("the settings");
        Setup { dir, issuer }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    /// Change the settings before a server starts.
    fn settings(&self, change: impl FnOnce(&mut Value)) {
        let file = self.dir.path().join("settings.yaml");
        let text = std::fs::read_to_string(&file).expect("the settings");
        let mut settings: Value = serde_json::from_str(&text).expect("JSON");
        change(&mut settings);
        std::fs::write(file, settings.to_string()).expect("the settings");
    }

    /// The file of the token the server reads the platform's keys with.
    fn platform_token(&self) -> PathBuf {
        self.dir.path().join("platform-token")
    }

    /// The settings with the platform as an issuer, which takes the pods of `sandboxes`.
    fn with_pods() -> Setup {
        let setup = Setup::new();
        std::fs::write(setup.platform_token(), format!("{PLATFORM_READER}\n")).expect("a file");
        let platform = json!({
            "issuer": format!("{}/pod", setup.issuer.url),
            "jwksUrl": format!("{}/pod/jwks", setup.issuer.url),
            "tokenFile": setup.platform_token(),
            "allow": [{"namespace": "sandboxes", "repositories": [REPOSITORY]}],
        });
        setup.settings(|settings| settings["workloadIssuers"] = json!([platform]));
        setup
    }

    /// `canon-server <arguments> --config <settings>`.
    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_canon-server"));
        command
            .args(arguments)
            .arg("--config")
            .arg(self.dir.path().join("settings.yaml"));
        command
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().expect("run the server")
    }

    /// A new agent token of `name` with the scope `repositories`.
    fn token(&self, name: &str, repositories: &str, more: &[&str]) -> String {
        let mut arguments = vec![
            "tokens",
            "create",
            "--name",
            name,
            "--repositories",
            repositories,
        ];
        arguments.extend(more);
        let output = self.run(&arguments);
        let answer: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        assert!(output.status.success(), "{answer}");
        answer["data"]["token"]
            .as_str()
            .expect("a token")
            .to_string()
    }

    fn start(&self) -> Server {
        self.start_on("127.0.0.1:0")
    }

    fn start_on(&self, listen: &str) -> Server {
        let mut child = self
            .command(&["serve", "--listen", listen])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the server");
        let stderr = child.stderr.take().expect("a pipe");
        let (send, bound) = mpsc::channel();
        let log = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&log);
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let event: Value = serde_json::from_str(&line).unwrap_or_default();
                if event["event"] == "serve" {
                    let _ = send.send(event["listen"].as_str().unwrap_or_default().to_string());
                }
                eprintln!("{line}");
                kept.lock().expect("the log").push(line);
            }
        });
        let address = bound
            .recv_timeout(Duration::from_secs(30))
            .expect("the server listens");
        Server {
            child,
            base: format!("http://{address}"),
            keys: AtomicUsize::new(1),
            log,
        }
    }

    /// Move the fixture into the server's data, with one more change whose brief waits.
    fn import(&self) -> Fixture {
        self.import_with(&[signing_out(BRIEF)])
    }

    /// Import a fresh fixture repository under `repo_name` (`owner/name`) into the server's data.
    fn import_named(&self, repo_name: &str) -> Fixture {
        let fixture = Fixture::new();
        let repository = Repository::parse(repo_name).expect("a repository");
        if repo_name != REPOSITORY {
            let target_host = fixture.hosts().join(format!("{repo_name}.git"));
            std::fs::create_dir_all(&target_host).expect("target bare host");
            git(
                &target_host,
                &["init", "-q", "--bare", "--initial-branch=main", "."],
            );
            git(
                &fixture.work(),
                &[
                    "push",
                    "-q",
                    &target_host.display().to_string(),
                    "main",
                    "refs/pull/1/head",
                ],
            );
        }
        let store = Arc::new(Store::open(&self.data()).expect("the store"));
        let source = Source {
            base: format!("file://{}", fixture.hosts().display()),
            credentials: None,
            proves_absence: false,
        };
        let code = Code::new(
            Arc::clone(&store),
            BTreeMap::from([(repository.owner().to_string(), source)]),
        );
        let request = Request {
            canon: &canon_binary(),
            ..Request::default()
        };
        import(&store, &code, &repository, &request).expect("the import");
        fixture
    }

    /// Move the fixture into the server's data, with one more change for each of `waiting`, whose brief waits.
    fn import_with(&self, waiting: &[Waiting<'_>]) -> Fixture {
        let fixture = Fixture::new();
        let work = fixture.work();
        let run = |operation: &str, role: &str, actor: &str, input: Value| {
            let (code, answer) = canon(&work, &[], operation, role, actor, &input);
            assert_eq!(code, 0, "canon {operation}: {answer}");
        };
        for waiting in waiting {
            let change = waiting.change;
            run(
                "changes.create",
                "planner",
                "plan",
                json!({"id": change, "subject": "sign-in", "title": waiting.title, "actor": "plan"}),
            );
            std::fs::write(
                work.join(format!(".canon/changes/{change}/brief.md")),
                waiting.brief,
            )
            .expect("write the brief");
            run("briefs.attribute", "planner", "plan", json!({"id": change}));
            for (seq, (severity, summary)) in (1..).zip(waiting.findings) {
                let mut finding = json!({"change": change, "round": 1, "seq": seq, "severity": severity,
                    "summary": summary, "rev": fixture.main, "actor": "rev", "session": "rev-1"});
                // canon asks of a finding above a note which commit brought it in, or that it is not known
                if *severity != "note" {
                    finding["introducedUnknown"] = json!(true);
                }
                run("findings.create", "reviewer", "rev", finding);
            }
        }
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", "canon: a brief that waits"]);
        git(
            &work,
            &["push", "-q", &fixture.host().display().to_string(), "main"],
        );

        let store = Arc::new(Store::open(&self.data()).expect("the store"));
        let source = Source {
            base: format!("file://{}", fixture.hosts().display()),
            credentials: None,
            proves_absence: false,
        };
        let code = Code::new(
            Arc::clone(&store),
            BTreeMap::from([("acme".to_string(), source)]),
        );
        let repository = Repository::parse(REPOSITORY).expect("a repository");
        let request = Request {
            canon: &canon_binary(),
            ..Request::default()
        };
        import(&store, &code, &repository, &request).expect("the import");
        fixture
    }

    /// The waiting brief as the server holds it, and the digest an approval binds.
    fn waiting_brief(&self) -> (String, String) {
        let store = Store::open(&self.data()).expect("the store");
        let folder = store
            .folder(&Repository::parse(REPOSITORY).expect("a repository"))
            .expect("the folder");
        let text =
            std::fs::read_to_string(folder.join(format!(".canon/changes/{WAITING}/brief.md")))
                .expect("the brief");
        let (code, answer) = canon(
            &folder,
            &[],
            "briefs.get",
            "planner",
            "plan",
            &json!({"id": WAITING, "body": true}),
        );
        assert_eq!(code, 0, "{answer}");
        let digest = answer["data"]["digest"]
            .as_str()
            .expect("a digest")
            .to_string();
        (text, digest)
    }
}

struct Server {
    child: Child,
    base: String,
    /// The number of the next write's key.
    keys: AtomicUsize,
    /// The lines the server has written to its log.
    log: Arc<Mutex<Vec<String>>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The status and the body of one request.
fn send(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&Value>) -> (u16, Value) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = match method {
        "GET" => headers
            .iter()
            .fold(agent.get(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .call(),
        "HEAD" => headers
            .iter()
            .fold(agent.head(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .call(),
        "DELETE" => headers
            .iter()
            .fold(agent.delete(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .call(),
        "PUT" => headers
            .iter()
            .fold(agent.put(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .send(body.map_or_default(Value::to_string)),
        "PATCH" => headers
            .iter()
            .fold(agent.patch(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .send(body.map_or_default(Value::to_string)),
        _ => headers
            .iter()
            .fold(agent.post(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .send(body.map_or_default(Value::to_string)),
    }
    .unwrap_or_else(|e| panic!("{method} {url}: {e}"));
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

impl Server {
    /// A request of an agent or a job with `token`, in `role`; `body` makes it a `POST`.
    fn repos(&self, token: &str, role: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let bearer = format!("Bearer {token}");
        let mut headers = vec![
            ("Authorization", bearer.as_str()),
            ("Canon-Actor", "lead"),
            ("Canon-Session", "lead-1"),
            ("Content-Type", "application/json"),
        ];
        if !role.is_empty() {
            headers.push(("Canon-Role", role));
        }
        let key = format!("\"write-{}\"", self.keys.fetch_add(1, Ordering::Relaxed));
        if body.is_some() {
            headers.push(("Idempotency-Key", key.as_str()));
        }
        let method = if body.is_some() { "POST" } else { "GET" };
        let url = format!("{}/repos/{REPOSITORY}/v2/{path}", self.base);
        send(method, &url, &headers, body)
    }

    /// A call of a page with the sign-on token `token`.
    fn me(&self, token: &str) -> (u16, Value) {
        let url = format!("{}/web/api/me", self.base);
        send("GET", &url, &[("X-Id-Token", token), EMAIL], None)
    }

    /// The approve click for the waiting brief.
    fn click(&self, token: &str, origin: Option<&str>, digest: &str) -> (u16, Value) {
        let url = format!(
            "{}/web/api/repos/{REPOSITORY}/changes/{WAITING}/approve",
            self.base
        );
        let mut headers = vec![("X-Id-Token", token), ("Content-Type", "application/json")];
        if let Some(origin) = origin {
            headers.push(("Origin", origin));
        }
        send("POST", &url, &headers, Some(&json!({"digest": digest})))
    }
}

fn code(answer: &(u16, Value)) -> (u16, &str) {
    (
        answer.0,
        answer.1["error"]["code"].as_str().unwrap_or_default(),
    )
}

fn reason(answer: &(u16, Value)) -> (u16, &str) {
    (
        answer.0,
        answer.1["error"]["reason"].as_str().unwrap_or_default(),
    )
}

/// The approval of the waiting brief that an agent passes on.
fn relayed(digest: &str) -> Value {
    json!({"changes": [WAITING], "approver": "Ana", "note": "yes", "relayedVia": "chat", "relayRef": "chat:2",
        "digest": [format!("{WAITING}={digest}")]})
}

#[test]
fn server_web_01_a_host_token_made_while_the_server_runs_reads_and_writes_in_its_scope() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();

    let token = setup.token("host-a", "acme/*", &[]);
    let answer = server.repos(&token, "reviewer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);
    let (_, digest) = setup.waiting_brief();
    let answer = server.repos(
        &token,
        "orchestrator",
        "briefs/approve",
        Some(&relayed(&digest)),
    );
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert!(setup.waiting_brief().0.contains("\nApproved: Ana "));
}

#[test]
fn server_web_02_a_missing_unknown_read_only_or_out_of_scope_token_is_refused() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let read = |token: &str| server.repos(token, "reviewer", "status", None);
    let (before, digest) = setup.waiting_brief();

    assert_eq!(reason(&read("canon_unknown")), (401, "INVALID"));
    let url = format!("{}/repos/{REPOSITORY}/v2/status", server.base);
    assert_eq!(reason(&send("GET", &url, &[], None)), (401, "MISSING"));

    let elsewhere = setup.token("host-b", "acme/other", &[]);
    assert_eq!(code(&read(&elsewhere)), (403, "OWNER_DENIED"));

    let reader = setup.token("host-c", REPOSITORY, &["--read-only"]);
    assert_eq!(read(&reader).0, 200);
    let answer = server.repos(
        &reader,
        "orchestrator",
        "briefs/approve",
        Some(&relayed(&digest)),
    );
    assert_eq!(code(&answer), (403, "OWNER_DENIED"), "{}", answer.1);
    assert_eq!(setup.waiting_brief().0, before);
}

#[test]
fn server_web_03_a_listed_person_approves_a_brief_by_one_click() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let (_, digest) = setup.waiting_brief();

    let answer = server.click(&setup.issuer.person("sub-ana"), Some(URL), &digest);
    assert_eq!(answer.0, 200, "{}", answer.1);
    let (after, _) = setup.waiting_brief();
    assert!(after.contains("\nApproved: Ana "), "{after}");
}

#[test]
fn server_web_03_a_click_on_the_web_approves_the_brief_alone() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let folder = Store::open(&setup.data())
        .expect("the store")
        .folder(&Repository::parse(REPOSITORY).expect("a repository"))
        .expect("the folder");
    let policy = folder.join(".canon/policy.yaml");
    let mut text = std::fs::read_to_string(&policy).expect("read the policy");
    text.push_str("# changed since its approval\n");
    std::fs::write(&policy, text).expect("write the policy");
    let record = folder.join(".canon/policy.approval.json");
    let recorded = std::fs::read(&record).expect("the policy's approval");
    let server = setup.start();
    let (_, digest) = setup.waiting_brief();
    let ana = setup.issuer.person("sub-ana");

    let answer = server.click(&ana, Some(URL), &digest);
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert_eq!(answer.1["data"]["policyApproved"], false, "{}", answer.1);
    let (after, _) = setup.waiting_brief();
    assert!(after.contains("\nApproved: Ana "), "{after}");
    assert_eq!(std::fs::read(&record).expect("the record"), recorded);

    let link = format!(
        "{}/web/api/repos/{REPOSITORY}/changes/{WAITING}",
        server.base
    );
    let page = send("GET", &link, &[("X-Id-Token", &ana)], None);
    assert_eq!(page.1["data"]["policy"], "changed", "{}", page.1);
}

#[test]
fn a_persons_refused_click_is_told_the_calls_of_a_server_and_no_file() {
    let setup = Setup::new();
    let _fixture = setup.import_with(&[signing_out(
        &BRIEF.replace("## Out of scope\n\nSigning out other browsers.\n", ""),
    )]);
    let server = setup.start();
    let (_, digest) = setup.waiting_brief();

    let answer = server.click(&setup.issuer.person("sub-ana"), Some(URL), &digest);
    assert_eq!(code(&answer), (422, "BRIEF_INVALID"), "{}", answer.1);
    let hint = answer.1["error"]["hint"].to_string();
    let way = format!("canon texts put .canon~changes~{WAITING}~brief.md --content");
    assert!(hint.contains(&way), "{hint}");
    assert!(!hint.contains(".canon/"), "{hint}");
}

#[test]
fn server_web_04_no_other_click_and_no_agent_approves_in_a_persons_name() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let (before, digest) = setup.waiting_brief();
    let ana = setup.issuer.person("sub-ana");

    let refused = [
        ("no Origin", server.click(&ana, None, &digest), 403),
        (
            "another Origin",
            server.click(&ana, Some("https://evil.example.com"), &digest),
            403,
        ),
        (
            "a person not listed",
            server.click(&setup.issuer.person("sub-bo"), Some(URL), &digest),
            403,
        ),
        (
            "a digest of another text",
            server.click(&ana, Some(URL), &format!("sha256:{}", "0".repeat(64))),
            409,
        ),
    ];
    for (what, answer, status) in refused {
        assert_eq!(answer.0, status, "{what}: {}", answer.1);
    }
    // another address is told apart from a person who may not approve, with both addresses
    let elsewhere = server.click(&ana, Some("https://evil.example.com"), &digest);
    assert_eq!(
        code(&elsewhere),
        (403, "ORIGIN_MISMATCH"),
        "{}",
        elsewhere.1
    );
    let why = elsewhere.1["error"]["message"].as_str().unwrap_or_default();
    assert!(
        why.contains("https://evil.example.com") && why.contains(URL),
        "{why}"
    );
    let link = format!(
        "{}/web/api/repos/{REPOSITORY}/changes/{WAITING}/approve",
        server.base
    );
    let got = send("GET", &link, &[("X-Id-Token", &ana), ("Origin", URL)], None);
    assert_eq!(got.0, 405, "a read approves nothing: {}", got.1);

    // an agent token cannot approve directly
    let agent = setup.token("host-a", "*", &[]);
    let direct = json!({"changes": [WAITING], "approver": "Ana", "note": "go"});
    let answer = server.repos(&agent, "orchestrator", "briefs/approve", Some(&direct));
    assert_eq!(code(&answer), (403, "ACTOR_DENIED"), "{}", answer.1);
    let answer = server.repos(&agent, "", "briefs/approve", Some(&direct));
    assert_eq!(answer.1["error"]["code"], "ROLE_INVALID", "{}", answer.1);
    assert_eq!(setup.waiting_brief().0, before);
}

#[test]
fn server_web_05_a_sign_on_token_is_taken_only_under_web_and_only_when_it_verifies() {
    let setup = Setup::new();
    let server = setup.start();
    let issuer = &setup.issuer;
    let token = issuer.person("sub-ana");

    let me = server.me(&token);
    assert_eq!(me.0, 200, "{}", me.1);
    assert_eq!(me.1["data"]["name"], "Ana");
    assert_eq!(me.1["data"]["email"], EMAIL.1);
    assert_eq!(me.1["data"]["mayApprove"], true);
    assert_eq!(me.1["data"]["approvers"], json!(["Ana"]));
    // a person not on the list reads and may not approve; the e-mail header of an approver changes nothing
    let other = server.me(&issuer.person("sub-bo"));
    assert_eq!(other.1["data"]["mayApprove"], false, "{}", other.1);
    assert_eq!(other.1["data"]["name"], "sub-bo");

    let url = format!("{}/web/api/me", server.base);
    assert_eq!(
        reason(&send("GET", &url, &[EMAIL], None)),
        (401, "MISSING"),
        "the e-mail header alone"
    );

    let changed = |name: &str, value: Value| {
        let mut claims = issuer.person_claims("sub-ana");
        claims[name] = value;
        issuer.key.sign(&claims)
    };
    let unsigned = format!(
        "{}.{}.",
        b64(br#"{"alg":"none","kid":"k1"}"#),
        b64(issuer.person_claims("sub-ana").to_string().as_bytes())
    );
    for (what, sent, expected) in [
        (
            "another audience",
            changed("aud", json!("another")),
            "INVALID",
        ),
        (
            "another issuer",
            changed("iss", json!("https://id.example.com")),
            "INVALID",
        ),
        (
            "past its expiry",
            changed("exp", json!(now() - 1)),
            "EXPIRED",
        ),
        ("unsigned", unsigned, "INVALID"),
        (
            "signed by another key",
            Key::new("k1").sign(&issuer.person_claims("sub-ana")),
            "INVALID",
        ),
        ("a CI job's token", issuer.job(REPOSITORY), "INVALID"),
    ] {
        assert_eq!(reason(&server.me(&sent)), (401, expected), "{what}");
    }
    let agent = setup.token("host-a", "*", &[]);
    assert_eq!(
        reason(&server.me(&agent)),
        (401, "INVALID"),
        "an agent's token"
    );

    // no page without a sign-on either
    let page = format!("{}/web/{REPOSITORY}", server.base);
    assert_eq!(send("GET", &page, &[], None).0, 401);
    let (status, body) = send("GET", &page, &[("Accept", "text/html")], None);
    assert!(
        status == 401
            && body
                .to_string()
                .contains("Sign in to see the briefs of acme/widget"),
        "{status}: {body}"
    );
    let shown = send("GET", &page, &[("X-Id-Token", &token)], None);
    assert_eq!(
        shown,
        (200, Value::String("<div id=\"root\"></div>".to_string()))
    );

    // under /repos/, where no Origin is checked, a person's token is refused however it is sent
    assert_eq!(
        reason(&server.repos(&token, "orchestrator", "status", None)),
        (401, "INVALID")
    );
    let status = format!("{}/repos/{REPOSITORY}/v2/status", server.base);
    assert_eq!(
        reason(&send("GET", &status, &[("X-Id-Token", &token)], None)),
        (401, "MISSING")
    );
}

#[test]
fn server_web_10_a_ci_job_reads_its_own_repository_and_adds_evidence() {
    let setup = Setup::new();
    let fixture = setup.import();
    let server = setup.start();
    let job = setup.issuer.job(REPOSITORY);
    let answer = server.repos(&job, "implementer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);

    let report = junit(&["auth.sign-in.01".to_string()]);
    let sha256 = ring::digest::digest(&ring::digest::SHA256, report.as_bytes())
        .as_ref()
        .iter()
        .fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").expect("a string takes it");
            hex
        });
    let bearer = format!("Bearer {job}");
    let mut uploaded = ureq::put(format!(
        "{}/repos/{REPOSITORY}/uploads/{sha256}",
        server.base
    ))
    .header("Authorization", &bearer)
    .send(report.as_bytes())
    .expect("the upload");
    assert_eq!(
        uploaded.status().as_u16(),
        201,
        "{:?}",
        uploaded.body_mut().read_to_string()
    );
    let file = format!("{sha256} target/junit.xml");
    let evidence = json!({"scenario": "auth.sign-in.01", "rev": fixture.main,
        "report": ["junit:target/junit.xml"], "ref": "ci:1"});
    let answer = send(
        "POST",
        &format!("{}/repos/{REPOSITORY}/v2/evidence/add", server.base),
        &[
            ("Authorization", &bearer),
            ("Canon-Role", "implementer"),
            ("Canon-Actor", "ci"),
            ("Canon-Session", "ci-1"),
            ("Canon-File", &file),
            ("Idempotency-Key", "\"evidence-1\""),
            ("Content-Type", "application/json"),
        ],
        Some(&evidence),
    );
    assert_eq!(answer.0, 200, "{}", answer.1);

    // the call every CI job makes: its own repository's gate judges, a job of another one is refused
    let gate = server.repos(&job, "implementer", "gate/check", None);
    assert!(
        gate.0 == 200 || code(&gate) == (422, "GATE_CHECK_FAILED"),
        "{}: {}",
        gate.0,
        gate.1
    );
    let other = setup.issuer.job("acme/other");
    let gate = server.repos(&other, "implementer", "gate/check", None);
    assert_eq!(code(&gate), (403, "OWNER_DENIED"), "{}", gate.1);
}

#[test]
fn server_web_11_a_ci_job_is_refused_elsewhere_and_writes_nothing_else() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let (before, digest) = setup.waiting_brief();

    let job = setup.issuer.job(REPOSITORY);
    let answer = server.repos(
        &job,
        "orchestrator",
        "briefs/approve",
        Some(&relayed(&digest)),
    );
    assert_eq!(code(&answer), (403, "OWNER_DENIED"), "{}", answer.1);
    assert_eq!(setup.waiting_brief().0, before);
    for repository in ["acme/other", "evil/widget"] {
        let other = server.repos(&setup.issuer.job(repository), "implementer", "status", None);
        assert_eq!(
            code(&other),
            (403, "OWNER_DENIED"),
            "{repository}: {}",
            other.1
        );
    }
}

#[test]
fn server_web_12_the_operator_makes_tokens_kept_hashed_with_their_scope() {
    let setup = Setup::new();
    let names: Vec<String> = (0..8).map(|n| format!("host-{n}")).collect();
    // made at once, and all kept
    let made: Vec<Child> = names
        .iter()
        .map(|name| {
            setup
                .command(&["tokens", "create", "--name", name, "--repositories", "*"])
                .stdout(Stdio::null())
                .spawn()
                .expect("start")
        })
        .collect();
    for mut child in made {
        assert!(child.wait().expect("wait").success());
    }
    setup.token("reader", "acme/*", &["--read-only"]);

    let listed = setup.run(&["tokens", "list"]);
    let answer: Value = serde_json::from_slice(&listed.stdout).expect("JSON");
    let tokens = answer["data"]["tokens"].as_array().expect("tokens");
    let mut held: Vec<&str> = tokens
        .iter()
        .map(|token| token["name"].as_str().expect("a name"))
        .collect();
    held.sort_unstable();
    let mut expected: Vec<&str> = names.iter().map(String::as_str).collect();
    expected.push("reader");
    assert_eq!(held, expected);
    let reader = tokens
        .iter()
        .find(|token| token["name"] == "reader")
        .expect("the reader");
    assert_eq!(reader["repositories"], json!(["acme/*"]));
    assert_eq!(reader["readOnly"], true);
    assert!(
        !String::from_utf8_lossy(&listed.stdout).contains("canon_"),
        "{answer}"
    );
    let stored = std::fs::read_to_string(setup.data().join("tokens.json")).expect("the file");
    assert!(!stored.contains("canon_"), "a token is stored hashed");
}

#[test]
fn server_web_13_a_token_with_no_scope_or_of_an_owner_not_served_is_refused() {
    let setup = Setup::new();
    setup.token("host-a", "*", &[]);
    for arguments in [
        &["--name", "none"][..],
        &["--name", "far", "--repositories", "elsewhere/widget"],
        &["--name", "mixed", "--repositories", "*,acme/widget"],
        &["--name", "host-a", "--repositories", "*"],
    ] {
        let output = setup.run(&[&["tokens", "create"][..], arguments].concat());
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(!said.contains("canon_"), "{arguments:?} answers a token");
    }
    let listed = setup.run(&["tokens", "list"]);
    let answer: Value = serde_json::from_slice(&listed.stdout).expect("JSON");
    let tokens = answer["data"]["tokens"].as_array().expect("tokens");
    assert_eq!(tokens.len(), 1, "{answer}");
    assert_eq!(tokens[0]["name"], "host-a");
}

#[test]
fn server_web_14_an_approvers_file_without_a_name_stops_the_server_naming_the_entry_only() {
    let setup = Setup::new();
    std::fs::write(setup.dir.path().join("approvers"), "Ana=sub-ana,sub-secret").expect("write");
    let output = setup.run(&["serve", "--listen", "127.0.0.1:0"]);
    let said = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains("entry 2") && !said.contains("sub-secret"),
        "the refusal does not name entry 2, or holds the approver's sub"
    );
}

#[test]
fn server_web_15_a_token_of_the_new_key_is_taken_and_one_of_the_removed_key_is_refused() {
    let setup = Setup::new();
    let server = setup.start();
    let old = setup.issuer.person("sub-ana");
    assert_eq!(server.me(&old).0, 200);

    let key = Key::new("k2");
    setup.issuer.publish(&key);
    // keys are read again for an unknown key id at most every ten seconds
    std::thread::sleep(Duration::from_secs(11));
    let new = key.sign(&setup.issuer.person_claims("sub-ana"));
    let answer = server.me(&new);
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert_eq!(reason(&server.me(&old)), (401, "INVALID"));
}

#[test]
fn server_web_16_an_issuer_whose_keys_cannot_be_read_fails_its_own_callers_only() {
    // nobody listens on a port that was just given back
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = closed.local_addr().expect("its address");
    drop(closed);
    let setup = Setup::with_jwks(Some(format!("http://{address}/jwks")));
    let server = setup.start();
    let answer = server.me(&setup.issuer.person("sub-ana"));
    assert_eq!(code(&answer), (503, "UPSTREAM_UNAVAILABLE"), "{}", answer.1);
    drop(server);

    // this one takes the connection and never answers
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = silent.local_addr().expect("its address");
    let setup = Setup::with_jwks(Some(format!("http://{address}/jwks")));
    let _fixture = setup.import();
    let server = setup.start();
    let person = setup.issuer.person("sub-ana");
    let agent = setup.token("host-a", "*", &[]);
    let job = setup.issuer.job(REPOSITORY);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| server.me(&person));
        // the server is asking for the keys once it has connected
        let _held = silent.accept().expect("the server asks for the keys");
        let asked = Instant::now();
        for token in [&agent, &job] {
            let answer = server.repos(token, "reviewer", "status", None);
            assert_eq!(answer.0, 200, "{}", answer.1);
        }
        assert!(
            asked.elapsed() < Duration::from_secs(8),
            "{:?}",
            asked.elapsed()
        );
        let answer = waiting.join().expect("the request");
        assert_eq!(code(&answer), (503, "UPSTREAM_UNAVAILABLE"), "{}", answer.1);
    });
}

#[test]
fn server_web_17_a_ci_token_that_does_not_verify_is_refused_without_echoing_a_claim() {
    let setup = Setup::new();
    let server = setup.start();
    let issuer = &setup.issuer;
    let claims = |name: &str, value: Value| {
        let mut claims = issuer.job_claims("secretclaim/widget");
        claims[name] = value;
        claims
    };
    for (what, sent, expected) in [
        (
            "past its expiry",
            issuer.key.sign(&claims("exp", json!(now() - 1))),
            "EXPIRED",
        ),
        (
            "another audience",
            issuer
                .key
                .sign(&claims("aud", json!("https://secretclaim.example.org"))),
            "INVALID",
        ),
        (
            "an unknown issuer",
            issuer
                .key
                .sign(&claims("iss", json!("https://secretclaim.example.org"))),
            "INVALID",
        ),
        (
            "wrongly signed",
            Key::new("k1").sign(&issuer.job_claims("secretclaim/widget")),
            "INVALID",
        ),
        (
            "unsigned",
            format!(
                "{}.{}.",
                b64(br#"{"alg":"none","kid":"k1"}"#),
                b64(issuer
                    .job_claims("secretclaim/widget")
                    .to_string()
                    .as_bytes())
            ),
            "INVALID",
        ),
        (
            "no expiry",
            issuer.key.sign(&claims("exp", Value::Null)),
            "INVALID",
        ),
    ] {
        let answer = server.repos(&sent, "implementer", "status", None);
        assert_eq!(reason(&answer), (401, expected), "{what}: {}", answer.1);
        assert_eq!(
            answer.1["error"]["code"], "AUTHENTICATION_REQUIRED",
            "{what}"
        );
        assert!(
            !answer.1.to_string().contains("secretclaim"),
            "{what}: {}",
            answer.1
        );
    }
}

#[test]
fn server_web_18_a_revoked_token_is_refused_at_once_with_no_restart() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let read = |token: &str| server.repos(token, "reviewer", "status", None);
    let token = setup.token("host-a", "*", &[]);
    let other = setup.token("host-b", "*", &[]);
    assert_eq!(read(&token).0, 200);

    let revoked = setup.run(&["tokens", "revoke", "--name", "host-a"]);
    assert!(revoked.status.success());
    assert_eq!(reason(&read(&token)), (401, "INVALID"));
    assert_eq!(read(&other).0, 200);
}

#[test]
fn remote_ci_jwt_05_a_ci_token_signed_es256_is_taken_for_the_repository_it_names_only() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let job = setup.issuer.job(REPOSITORY);
    let answer = server.repos(&job, "implementer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);
    // the same header and signature over claims that were changed after signing
    let mut claims = setup.issuer.job_claims(REPOSITORY);
    claims["exp"] = json!(now() + 3600);
    let parts: Vec<&str> = job.split('.').collect();
    let changed = format!(
        "{}.{}.{}",
        parts[0],
        b64(claims.to_string().as_bytes()),
        parts[2]
    );
    let answer = server.repos(&changed, "implementer", "status", None);
    assert_eq!(reason(&answer), (401, "INVALID"), "{}", answer.1);
    // the same job asks for another repository of the same owner
    let url = format!("{}/repos/acme/other/v2/status", server.base);
    let bearer = format!("Bearer {job}");
    let answer = send("GET", &url, &[("Authorization", &bearer)], None);
    assert_eq!(code(&answer), (403, "OWNER_DENIED"), "{}", answer.1);
}

#[test]
fn remote_ci_jwt_09_the_log_line_of_a_ci_jobs_call_names_the_job_and_holds_no_token() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let taken = setup.issuer.job(REPOSITORY);
    let refused = Key::new("k1").sign(&setup.issuer.job_claims(REPOSITORY));
    assert_eq!(
        server.repos(&taken, "implementer", "status", None).0,
        200,
        "the token is taken"
    );
    assert_eq!(
        server.repos(&refused, "implementer", "status", None).0,
        401,
        "a token of another key is refused"
    );

    // a line is written before its answer is sent, and read from the pipe a moment later
    let deadline = Instant::now() + Duration::from_secs(10);
    let requests = loop {
        let requests: Vec<Value> = server
            .log
            .lock()
            .expect("the log")
            .iter()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|event| event["event"] == "request")
            .collect();
        if requests.len() == 2 {
            break requests;
        }
        assert!(Instant::now() < deadline, "{requests:?}");
        std::thread::sleep(Duration::from_millis(10));
    };
    for (member, expected) in [
        ("status", json!(200)),
        ("caller", json!(REPOSITORY)),
        ("repository", json!(REPOSITORY)),
        ("operation", json!("status")),
    ] {
        assert_eq!(requests[0][member], expected, "{}", requests[0]);
    }
    assert_eq!(requests[1]["status"], 401, "{}", requests[1]);
    assert_eq!(requests[1]["caller"], Value::Null, "{}", requests[1]);
    let log = server.log.lock().expect("the log").join("\n");
    for part in taken.split('.').chain(refused.split('.')) {
        assert!(!log.contains(part), "the log holds a part of a token");
    }
}

#[test]
fn remote_ci_jwt_10_a_ci_token_not_valid_yet_or_lacking_a_claim_answers_its_code() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let issuer = &setup.issuer;
    let from = |seconds: i64| {
        let mut claims = issuer.job_claims(REPOSITORY);
        claims["nbf"] = json!(now() + seconds);
        issuer.key.sign(&claims)
    };
    let without = |name: &str| {
        let mut claims = issuer.job_claims(REPOSITORY);
        let held = claims.as_object_mut().expect("claims").remove(name);
        assert!(held.is_some(), "{name}");
        issuer.key.sign(&claims)
    };
    for (what, sent) in [
        ("not valid yet", from(120)),
        ("no repository", without("repository")),
        ("no audience", without("aud")),
        ("no issuer", without("iss")),
    ] {
        let answer = server.repos(&sent, "implementer", "status", None);
        assert_eq!(reason(&answer), (401, "INVALID"), "{what}: {}", answer.1);
        assert_eq!(
            answer.1["error"]["code"], "AUTHENTICATION_REQUIRED",
            "{what}"
        );
    }
    // a minute is left for an issuer whose clock runs ahead of the server's
    let answer = server.repos(&from(30), "implementer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);
}

/// The status of a `GET` of `url` with `headers`, and whether the answer carries `Accept-Query`.
fn accept_query(url: &str, headers: &[(&str, &str)]) -> (u16, bool) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    let response = headers
        .iter()
        .fold(agent.get(url), |request, (name, value)| {
            request.header(*name, *value)
        })
        .call()
        .unwrap_or_else(|e| panic!("GET {url}: {e}"));
    (
        response.status().as_u16(),
        response.headers().contains_key("Accept-Query"),
    )
}

#[test]
fn atip_release052_09_no_401_of_the_server_carries_accept_query() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let mut expired = setup.issuer.job_claims(REPOSITORY);
    expired["exp"] = json!(now() - 1);
    let expired = format!("Bearer {}", setup.issuer.key.sign(&expired));

    let changes = format!("{}/repos/{REPOSITORY}/v2/changes", server.base);
    let me = format!("{}/web/api/me", server.base);
    for (what, url, headers) in [
        ("no credential", &changes, &[][..]),
        (
            "an unknown token",
            &changes,
            &[("Authorization", "Bearer canon_unknown")][..],
        ),
        (
            "a refused CI token",
            &changes,
            &[("Authorization", expired.as_str())][..],
        ),
        ("no sign-on token", &me, &[EMAIL][..]),
        (
            "a refused sign-on token",
            &me,
            &[("X-Id-Token", "not.a.token"), EMAIL][..],
        ),
    ] {
        assert_eq!(accept_query(url, headers), (401, false), "{what}");
    }
    // the route does carry it where the caller is taken
    let bearer = format!("Bearer {}", setup.token("host-a", "*", &[]));
    let headers = [
        ("Authorization", bearer.as_str()),
        ("Canon-Role", "reviewer"),
        ("Canon-Actor", "rev"),
        ("Canon-Session", "rev-1"),
    ];
    assert_eq!(accept_query(&changes, &headers), (200, true));
}

/// A long brief in Korean with a table, for the pictures.
const KOREAN_BRIEF: &str = "\
---
touches: []
---
# 공유 캘린더 초대

## Intent

팀이 같은 일정을 보려면 지금은 화면을 찍어 메신저로 보낸다. 일정이 바뀌면 찍어 보낸 그림은 그대로라 서로 다른 시간을 믿게 된다.

## Desired outcome

==초대를 받은 사람이 링크 하나로 같은 캘린더를 보고, 일정이 바뀌면 바로 바뀐 시간을 본다.==

- 초대한 사람은 누가 들어왔는지 본다.
- 초대를 거두면 그 사람에게는 캘린더가 더는 보이지 않는다.
- 지난 일정은 초대받은 사람에게 보이지 않는다.

## User flow

초대는 캘린더 화면에서 시작한다.

1. F1 캘린더 주인이 초대를 누른다 → 링크가 만들어진다 → 주인이 링크를 보낸다.
2. F2 받은 사람이 링크를 연다 → 이름을 적고 들어온다 → 일정이 보인다.
3. F3 주인이 초대를 거둔다 → 그 사람의 화면에서 일정이 사라진다 → 다시 링크를 열어도 들어올 수 없다.

## Step detail

### F1 초대 만들기

- 링크는 한 사람에게 하나씩 만든다.
- 만든 지 7일이 지나면 새로 만들어야 한다.

| 권한 | 일정 보기 | 일정 고치기 | 초대하기 |
|---|---|---|---|
| 주인 | 예 | 예 | 예 |
| 함께 고치는 사람 | 예 | 예 | 아니오 |
| 보기만 하는 사람 | 예 | 아니오 | 아니오 |

### F2 들어오기

- 이름은 1자 이상 20자 이하입니다. 비우면 들어올 수 없다.
- 휴대폰에서도 같은 링크를 쓴다.

### F3 초대 거두기

- 거둔 초대는 되살리지 않는다. 새 링크를 만든다.

## Acceptance

- F1: 초대를 누르면 링크가 하나 만들어진다. Failure: 주인이 아닌 사람에게는 초대 버튼이 없다.
- F2: 링크를 열고 이름을 적으면 일정이 보인다. Failure: 7일이 지난 링크는 만료됐다고 알려 준다.
- F3: 거두면 1분 안에 그 사람의 화면에서 일정이 사라진다. Failure: 거둔 링크로는 다시 들어올 수 없다.

## Questions and assumptions

- Assumption: 한 캘린더의 초대는 50명까지다.

## Out of scope

외부 캘린더 가져오기와 알림 보내기는 하지 않는다.
";

const EXPORT_BRIEF: &str = "\
---
touches: []
---
# Exporting a report

## Intent

A report can be read on the page only, so it is copied by hand into other documents.

## Desired outcome

A reader takes the report away as a file.

## User flow

1. F1 A reader presses export → a file is made → the browser saves it.

## Step detail

### F1 Exporting

- The file holds the rows the page shows.

## Acceptance

- F1: The file holds what the page shows. Failure: a report that cannot be read makes no file.

## Questions and assumptions

- Assumption: one file format is enough.

## Out of scope

Sending the file by mail.
";

/// The built pages of the real server in a real browser (packages/dashboard/test/web-shots.ts): every state the pages
/// show. With a folder `out`, each is pictured into it. It needs the built pages (`bun run build` in
/// packages/dashboard), bun and Chrome.
fn built_pages(out: Option<&str>) {
    let dashboard = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/dashboard");
    // the pages' own address is their `Origin`, so it is known before the server starts
    let listen = {
        let free = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        free.local_addr().expect("its address").to_string()
    };
    let url = format!("http://{listen}");
    let setup = Setup::at(&url, Some(&dashboard.join("dist-web")), None);
    let _fixture = setup.import_with(&[
        signing_out(BRIEF),
        Waiting {
            change: "shared-calendar",
            title: "공유 캘린더 초대",
            brief: KOREAN_BRIEF,
            findings: &[
                (
                    "should-fix",
                    "링크를 받은 사람이 이름을 적지 않고 닫으면 어떻게 되는지 정해지지 않았다",
                ),
                ("note", "권한 표에 '지난 일정 보기'가 빠져 있다"),
            ],
        },
        Waiting {
            change: "export-report",
            title: "Exporting a report",
            brief: EXPORT_BRIEF,
            findings: &[],
        },
    ]);
    let _server = setup.start_on(&listen);
    let mut expired = setup.issuer.person_claims("sub-ana");
    expired["exp"] = json!(now() - 1);
    let scene = json!({
        "url": url,
        "out": out,
        "approver": setup.issuer.person("sub-ana"),
        "reader": setup.issuer.person("sub-bo"),
        "expired": setup.issuer.key.sign(&expired),
        "agent": setup.token("host-a", "*", &[]),
    });
    let status = Command::new("bun")
        .args(["run", "test/web-shots.ts"])
        .current_dir(&dashboard)
        .env("WEB_SHOTS", scene.to_string())
        .status()
        .expect("run bun");
    assert!(status.success(), "{status}");
}

#[test]
#[ignore = "needs the built pages and a browser; CI's `web pages` job runs it"]
fn server_web_06_the_built_pages_of_the_real_server_reach_ready() {
    built_pages(None);
}

/// The same with pictures and a recording, for a person to look at; it needs ffmpeg too.
#[test]
#[ignore = "writes pictures of the pages for a person to look at"]
fn web_shots() {
    let out =
        std::env::var("WEB_SHOTS_DIR").expect("WEB_SHOTS_DIR names the folder of the pictures");
    built_pages(Some(&out));
}

/// The status, the headers and the bytes a page gets for `path` with `headers`.
fn fetch(
    server: &Server,
    token: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, BTreeMap<String, String>, Vec<u8>) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut request = agent
        .get(format!("{}/web/api/repos/{path}", server.base))
        .header("X-Id-Token", token);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.call().expect("an answer");
    let held = response
        .headers()
        .iter()
        .map(|(name, value)| {
            let value = value.to_str().expect("text").to_string();
            (name.as_str().to_ascii_lowercase(), value)
        })
        .collect();
    let bytes = response.body_mut().with_config().read_to_vec();
    (response.status().as_u16(), held, bytes.expect("the bytes"))
}

/// Put `bytes` where the server keeps the files records name: the hash.
fn keep(setup: &Setup, bytes: &[u8]) -> String {
    let store = Store::open(&setup.data()).expect("the store");
    let repository = Repository::parse(REPOSITORY).expect("a repository");
    let folder = store.folder(&repository).expect("the folder");
    let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
    let name: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let place = folder.join(".canon/artifacts/sha256");
    std::fs::create_dir_all(&place).expect("the folder of the files");
    std::fs::write(place.join(&name), bytes).expect("write the file");
    name
}

#[test]
fn server_web_20_a_part_of_a_file_is_answered_as_a_part() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let video: Vec<u8> = (0..200_000u32).flat_map(u32::to_le_bytes).collect();
    let sha256 = keep(&setup, &video);
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");
    let path = format!("{REPOSITORY}/attachments/{sha256}/run.mp4");
    let get = |headers: &[(&str, &str)]| fetch(&server, &ana, &path, headers);

    let whole = get(&[]);
    assert_eq!(whole.0, 200);
    assert_eq!(whole.1["content-type"], "video/mp4");
    assert_eq!(whole.1["accept-ranges"], "bytes");
    assert_eq!(whole.1["content-length"], "800000");
    assert!(whole.2 == video);
    // what a phone asks first, then the rest, then the end
    for (range, from, to) in [
        ("bytes=0-1", 0, 2),
        ("bytes=70000-", 70_000, 800_000),
        ("bytes=-500", 799_500, 800_000),
    ] {
        let part = get(&[("Range", range)]);
        assert_eq!(part.0, 206, "{range}");
        assert_eq!(
            part.1["content-range"],
            format!("bytes {from}-{}/800000", to - 1)
        );
        assert_eq!(part.1["content-length"], (to - from).to_string());
        assert!(part.2 == video[from..to], "{range}");
    }
    let past = get(&[("Range", "bytes=800000-")]);
    assert_eq!(
        (past.0, past.1["content-range"].as_str()),
        (416, "bytes */800000")
    );
    let tag = whole.1["etag"].as_str();
    assert_eq!(get(&[("Range", "bytes=0-1"), ("If-Range", tag)]).0, 206);
    let other = get(&[("Range", "bytes=0-1"), ("If-Range", "\"another\"")]);
    assert!(other.0 == 200 && other.2 == video);
}

/// A paused video holds its connection for as long as its page is open.
#[test]
fn server_web_22_videos_that_nobody_reads_on_do_not_stop_a_write() {
    let setup = Setup::new();
    let _fixture = setup.import();
    // more than the buffers of a connection take
    let video = keep(&setup, &vec![7u8; 24 << 20]);
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");
    let path = format!("{REPOSITORY}/attachments/{video}/run.mp4");
    let address = server.base.strip_prefix("http://").expect("an address");
    let paused: Vec<std::net::TcpStream> = (0..128)
        .map(|n| {
            let mut held = std::net::TcpStream::connect(address).expect("a connection");
            held.set_read_timeout(Some(Duration::from_secs(30)))
                .expect("a limit");
            let request = format!(
                "GET /web/api/repos/{path} HTTP/1.1\r\nHost: {address}\r\nX-Id-Token: {ana}\r\n\r\n"
            );
            held.write_all(request.as_bytes()).expect("ask");
            let mut begin = [0; 12];
            held.read_exact(&mut begin).expect("the answer begins");
            assert_eq!(&begin, b"HTTP/1.1 200", "video {n}");
            held
        })
        .collect();
    assert_eq!(fetch(&server, &ana, &path, &[]).0, 503);

    let token = setup.token("host-a", "acme/*", &[]);
    let (_, digest) = setup.waiting_brief();
    let approval = relayed(&digest);
    let answer = server.repos(&token, "orchestrator", "briefs/approve", Some(&approval));
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert_eq!(server.me(&ana).0, 200, "a page loads");

    // they are closed, and the next video plays
    drop(paused);
    let begun = Instant::now();
    while fetch(&server, &ana, &path, &[("Range", "bytes=0-1")]).0 != 206 {
        assert!(begun.elapsed() < Duration::from_secs(30), "still taken");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn server_web_21_a_file_no_person_wrote_runs_no_script() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let page = b"<!doctype html><script>alert(1)</script>";
    let sha256 = keep(&setup, page);
    let pointer = keep(
        &setup,
        format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 9\n",
            "4".repeat(64)
        )
        .as_bytes(),
    );
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");
    for (name, kind, shown) in [
        ("page.html", "application/octet-stream", "attachment"),
        ("drawing.svg", "application/octet-stream", "attachment"),
        ("script.js", "application/octet-stream", "attachment"),
        ("no-ending", "application/octet-stream", "attachment"),
        ("page.txt", "text/plain; charset=utf-8", "inline"),
        // the name lies: the browser is told not to look for itself
        ("page.png", "image/png", "inline"),
        ("a%22%0D%0Ab.html", "application/octet-stream", "attachment"),
    ] {
        let path = format!("{REPOSITORY}/attachments/{sha256}/{name}");
        let (status, headers, bytes) = fetch(&server, &ana, &path, &[]);
        assert_eq!((status, bytes.as_slice()), (200, page.as_slice()), "{name}");
        assert_eq!(headers["content-type"], kind, "{name}");
        assert!(headers["content-disposition"].starts_with(shown), "{name}");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(headers["content-security-policy"].starts_with("sandbox; default-src 'none'"));
    }
    for (path, why) in [
        (
            format!("{REPOSITORY}/attachments/{}/a.png", "0".repeat(64)),
            "no such file",
        ),
        (
            format!("{REPOSITORY}/attachments/{pointer}/a.png"),
            "a pointer",
        ),
        (
            format!("{REPOSITORY}/attachments/..%2F..%2Fpolicy.yaml/a.txt"),
            "no hash",
        ),
        (
            format!("acme/other/attachments/{sha256}/a.png"),
            "another repository",
        ),
    ] {
        assert_eq!(fetch(&server, &ana, &path, &[]).0, 404, "{why}");
    }
    // without a sign-on there is nothing at all
    let path = format!("{REPOSITORY}/attachments/{sha256}/page.txt");
    assert_eq!(fetch(&server, "", &path, &[]).0, 401);
}

#[test]
fn server_workload_02_a_pods_token_that_does_not_fit_is_refused_and_writes_nothing() {
    let setup = Setup::with_pods();
    let _fixture = setup.import();
    let server = setup.start();
    let (before, digest) = setup.waiting_brief();
    let good = setup.issuer.pod("sandboxes");
    let answer = server.repos(&good, "reviewer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);
    // the namespace admits, not the service account the pod runs as
    let mut other = setup.issuer.pod_claims("sandboxes");
    other["sub"] = json!("system:serviceaccount:sandboxes:builder");
    let answer = server.repos(&setup.issuer.key.sign(&other), "reviewer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);

    let claims = |change: &dyn Fn(&mut Value)| {
        let mut claims = setup.issuer.pod_claims("sandboxes");
        change(&mut claims);
        setup.issuer.key.sign(&claims)
    };
    let unsigned = format!(
        "{}.{}.",
        b64(br#"{"alg":"none","kid":"k1"}"#),
        b64(setup.issuer.pod_claims("sandboxes").to_string().as_bytes())
    );
    // signed HS256 with what everybody may read: the bytes of the issuer's public key
    let published = setup.issuer.key.jwks();
    let coordinate = |name: &str| {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(published["keys"][0][name].as_str().expect("a coordinate"))
            .expect("base64url")
    };
    let public = [vec![4], coordinate("x"), coordinate("y")].concat();
    let unsigned_part = format!(
        "{}.{}",
        b64(br#"{"alg":"HS256","kid":"k1"}"#),
        b64(setup.issuer.pod_claims("sandboxes").to_string().as_bytes())
    );
    let secret = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &public);
    let shared = format!(
        "{unsigned_part}.{}",
        b64(ring::hmac::sign(&secret, unsigned_part.as_bytes()).as_ref())
    );
    let refused = [
        (
            "another audience",
            claims(&|c| c["aud"] = json!(["https://other.example.com"])),
            401,
            "INVALID",
        ),
        (
            "another issuer",
            claims(&|c| c["iss"] = json!("https://id.example.com/pod")),
            401,
            "INVALID",
        ),
        (
            "expired",
            claims(&|c| c["exp"] = json!(now() - 1)),
            401,
            "EXPIRED",
        ),
        (
            "not valid yet",
            claims(&|c| c["nbf"] = json!(now() + 3600)),
            401,
            "INVALID",
        ),
        (
            "bound to no pod",
            claims(&|c| c["kubernetes.io"] = json!({"namespace": "sandboxes"})),
            401,
            "INVALID",
        ),
        (
            "a pod name no platform gives",
            claims(&|c| c["kubernetes.io"]["pod"]["name"] = json!("a/b")),
            401,
            "INVALID",
        ),
        ("unsigned", unsigned, 401, "INVALID"),
        (
            "signed with the public key as a secret",
            shared,
            401,
            "INVALID",
        ),
        (
            "another key",
            Key::new("k1").sign(&setup.issuer.pod_claims("sandboxes")),
            401,
            "INVALID",
        ),
        (
            "a namespace nobody listed",
            setup.issuer.pod("elsewhere"),
            403,
            "NOT_ALLOWED",
        ),
    ];
    let passed_on = relayed(&digest);
    for (what, token, status, why) in &refused {
        let answer = server.repos(token, "orchestrator", "briefs/approve", Some(&passed_on));
        assert_eq!(reason(&answer), (*status, *why), "{what}: {}", answer.1);
    }
    // a listed pod reaches the repositories of its namespace and no other
    let bearer = format!("Bearer {good}");
    let url = format!("{}/repos/acme/gadget/v2/status", server.base);
    let answer = send("GET", &url, &[("Authorization", &bearer)], None);
    assert_eq!(code(&answer), (403, "OWNER_DENIED"), "{}", answer.1);
    assert_eq!(setup.waiting_brief().0, before);

    let log = server.log.lock().expect("the log").join("\n");
    assert!(log.contains("pod:sandboxes/worker-1"), "{log}");
    for token in refused.iter().map(|(_, token, ..)| token).chain([&good]) {
        let claims = token.split('.').nth(1).expect("claims");
        assert!(!log.contains(claims), "the log holds a token: {log}");
    }
}

#[test]
fn server_workload_03_a_pod_passes_a_persons_answer_on_and_approves_nothing_itself() {
    let setup = Setup::with_pods();
    let _fixture = setup.import();
    let server = setup.start();
    let (before, digest) = setup.waiting_brief();
    let pod = setup.issuer.pod("sandboxes");
    let direct = json!({"changes": [WAITING], "approver": "Ana", "note": "go"});
    let answer = server.repos(&pod, "orchestrator", "briefs/approve", Some(&direct));
    assert_eq!(code(&answer), (403, "ACTOR_DENIED"), "{}", answer.1);
    // a pod's token is not a person's sign-on
    assert_eq!(reason(&server.me(&pod)), (401, "INVALID"));
    assert_eq!(setup.waiting_brief().0, before);

    let answer = server.repos(
        &pod,
        "orchestrator",
        "briefs/approve",
        Some(&relayed(&digest)),
    );
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert_eq!(answer.1["data"]["approvedBy"], "Ana", "{}", answer.1);
}

#[test]
fn server_workload_09_a_pod_is_refused_the_purge_of_run_records_which_an_agent_token_may() {
    let setup = Setup::with_pods();
    let _fixture = setup.import();
    let folder = Store::open(&setup.data())
        .expect("the store")
        .folder(&Repository::parse(REPOSITORY).expect("a repository"))
        .expect("the folder");
    // a run record, which lies in `progress.db` alone
    let run = json!({"role": "implementer", "regime": "implementer/widget/root/0123456789ab"});
    let (status, made) = canon(&folder, &[], "runs.create", "implementer", "impl", &run);
    assert_eq!(status, 0, "{made}");
    let server = setup.start();
    let pod = setup.issuer.pod("sandboxes");
    let agent = setup.token("host-a", "*", &[]);
    let history = || git(&folder, &["rev-parse", canon_server::run::RECORDS_REF]);
    let runs = json!({"kind": "run", "before": "2030-01-01T00:00:00Z"});
    // how many run records a purge would delete now, and the digest of that plan
    let planned = || {
        let answer = server.repos(&agent, "orchestrator", "purge", Some(&runs));
        assert_eq!(answer.0, 200, "{}", answer.1);
        let data = &answer.1["data"];
        (
            data["stores"][0]["matched"].as_u64(),
            data["planDigest"].clone(),
        )
    };
    let (matched, digest) = planned();
    assert_eq!(matched, Some(1));
    let before = history();

    // over HTTP a commit travels in the query
    let digest = digest.as_str().expect("a plan digest");
    let commit = format!("purge?commit=true&planDigest={digest}");
    for path in ["purge", &commit] {
        let answer = server.repos(&pod, "orchestrator", path, Some(&runs));
        assert_eq!(code(&answer), (403, "ACTOR_DENIED"), "{}", answer.1);
        let hint = answer.1["error"]["hint"].to_string();
        assert!(hint.contains("canon-server tokens create"), "{hint}");
    }
    assert_eq!(history(), before, "nothing is written");
    assert_eq!(
        planned().0,
        Some(1),
        "the run record is still in progress.db"
    );

    // the ledger's kind reaches canon, which says that this repository has no learn folder
    let trajectories = json!({"kind": "trajectory", "before": "2030-01-01T00:00:00Z"});
    let answer = server.repos(&pod, "orchestrator", "purge", Some(&trajectories));
    assert_eq!(
        answer.1["error"]["code"], "RETENTION_STORE_INVALID",
        "{}",
        answer.1
    );
    let answer = server.repos(&agent, "orchestrator", &commit, Some(&runs));
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert_eq!(planned().0, Some(0), "an agent token deletes it");
}

/// How many seconds [`later`] is ahead of this process's clock.
static AHEAD: AtomicU64 = AtomicU64::new(0);

/// The clock of the keys' age in this process.
fn later() -> Instant {
    Instant::now() + Duration::from_secs(AHEAD.load(Ordering::SeqCst))
}

/// The callers as the server of `setup` would know them, in this process.
fn identities(setup: &Setup) -> Identities {
    let config = Config::load(&setup.dir.path().join("settings.yaml")).expect("the settings read");
    Identities::new(&config).on_clock(later)
}

/// Who `token` is under `/repos/`: the caller's name, or the code and reason of the refusal.
fn who(identities: &Identities, token: &str) -> String {
    let headers = [("Authorization".to_string(), format!("Bearer {token}"))];
    match identities.identify("/repos/acme/widget/v2/status", &headers) {
        Ok(caller) => caller.name,
        Err(refusal) => {
            let refusal = serde_json::to_value(&refusal).expect("serializes");
            format!(
                "{} {}",
                refusal["code"].as_str().unwrap_or_default(),
                refusal["reason"].as_str().unwrap_or_default()
            )
        }
    }
}

const WORKER: &str = "pod:sandboxes/worker-1";

#[test]
fn server_workload_04_the_platforms_keys_are_read_with_the_token_the_file_holds_then() {
    let setup = Setup::with_pods();
    let identities = identities(&setup);
    let pod = setup.issuer.pod("sandboxes");
    let asked = |token: &str| who(&identities, token);
    let unreadable = "UPSTREAM_UNAVAILABLE ";
    // the clock moves past the pause between two reads
    let wait = |seconds: u64| AHEAD.fetch_add(seconds, Ordering::SeqCst);

    std::fs::write(setup.platform_token(), "stale").expect("a file");
    assert_eq!(asked(&pod), unreadable);
    // no other caller fails with it
    let agent = setup.token("host-a", "*", &[]);
    assert_eq!(asked(&agent), "host-a");
    // a read that failed is not begun again at once
    std::fs::write(setup.platform_token(), PLATFORM_READER).expect("a file");
    assert_eq!(asked(&pod), unreadable);
    assert_eq!(setup.issuer.reads.load(Ordering::SeqCst), 1);
    wait(10);
    assert_eq!(asked(&pod), WORKER);

    // the platform changes its key while the server cannot read it: the keys just read still hold, and no other does
    let next = Key::new("k2");
    setup.issuer.publish(&next);
    let renewed = next.sign(&setup.issuer.pod_claims("sandboxes"));
    std::fs::remove_file(setup.platform_token()).expect("remove");
    wait(10);
    assert_eq!(asked(&renewed), unreadable);
    assert_eq!(asked(&pod), WORKER);
    assert_eq!(asked(&renewed), unreadable);

    std::fs::write(setup.platform_token(), PLATFORM_READER).expect("a file");
    wait(10);
    assert_eq!(asked(&renewed), WORKER);
    assert_eq!(asked(&pod), "AUTHENTICATION_REQUIRED INVALID");

    // keys older than five minutes are not used, though the token names one of them
    std::fs::remove_file(setup.platform_token()).expect("remove");
    assert_eq!(asked(&renewed), WORKER);
    wait(300);
    assert_eq!(asked(&renewed), unreadable);
}

#[test]
fn server_workload_04_callers_that_come_while_the_keys_are_read_share_that_read() {
    let setup = Setup::with_pods();
    let identities = identities(&setup);
    let pod = setup.issuer.pod("sandboxes");
    std::thread::scope(|scope| {
        let asked: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| who(&identities, &pod)))
            .collect();
        for one in asked {
            assert_eq!(one.join().expect("an answer"), WORKER);
        }
    });
    assert_eq!(setup.issuer.reads.load(Ordering::SeqCst), 1);
}

#[test]
fn server_workload_04_an_address_of_keys_that_redirects_is_refused() {
    let setup = Setup::with_pods();
    let moved = format!("{}/pod/moved", setup.issuer.url);
    setup.settings(|settings| settings["workloadIssuers"][0]["jwksUrl"] = json!(moved));
    let pod = setup.issuer.pod("sandboxes");
    assert_eq!(who(&identities(&setup), &pod), "UPSTREAM_UNAVAILABLE ");
}

/// `openssl <arguments>` in `dir`.
fn openssl(dir: &Path, arguments: &str) {
    let output = Command::new("openssl")
        .current_dir(dir)
        .args(arguments.split(' '))
        .output()
        .expect("openssl runs");
    assert!(
        output.status.success(),
        "openssl {arguments}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Stopped(Child);

impl Drop for Stopped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn server_workload_05_keys_behind_the_platforms_own_ca_are_read_with_its_file_alone() {
    let setup = Setup::with_pods();
    let _fixture = setup.import();
    let tls = setup.dir.path().join("tls");
    std::fs::create_dir(&tls).expect("a folder");
    let new = "req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1";
    openssl(
        &tls,
        &format!("{new} -keyout ca.key -out ca.crt -subj /CN=platform-ca"),
    );
    openssl(
        &tls,
        &format!(
            "{new} -CA ca.crt -CAkey ca.key -keyout tls.key -out tls.crt -subj /CN=platform \
             -addext subjectAltName=IP:127.0.0.1 -addext basicConstraints=critical,CA:FALSE"
        ),
    );
    std::fs::write(tls.join("jwks"), setup.issuer.key.jwks().to_string()).expect("the keys");
    let free = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = free.local_addr().expect("its address");
    drop(free);
    // serves the files of its folder over TLS
    let mut publisher = Command::new("openssl")
        .current_dir(&tls)
        .args([
            "s_server", "-quiet", "-WWW", "-cert", "tls.crt", "-key", "tls.key", "-accept",
        ])
        .arg(address.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("openssl s_server");
    let started = Instant::now();
    while std::net::TcpStream::connect(address).is_err() {
        assert!(publisher.try_wait().expect("the publisher").is_none());
        assert!(started.elapsed() < Duration::from_secs(10), "no publisher");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _publisher = Stopped(publisher);
    setup.settings(|settings| {
        settings["workloadIssuers"][0]["jwksUrl"] = json!(format!("https://{address}/jwks"));
    });
    let pod = setup.issuer.pod("sandboxes");

    let server = setup.start();
    let answer = server.repos(&pod, "reviewer", "status", None);
    assert_eq!(code(&answer), (503, "UPSTREAM_UNAVAILABLE"), "{}", answer.1);
    drop(server);

    setup.settings(|settings| settings["workloadIssuers"][0]["caFile"] = json!(tls.join("ca.crt")));
    let server = setup.start();
    let answer = server.repos(&pod, "reviewer", "status", None);
    assert_eq!(answer.0, 200, "{}", answer.1);
}

#[test]
fn server_web_24_and_25_specs_api_lists_features_only_and_rejects_non_feature_ids() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");

    let list_url = format!("{}/web/api/repos/{REPOSITORY}/specs", server.base);
    let (status, list_body) = send("GET", &list_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(status, 200, "{list_body}");
    assert_eq!(list_body["ok"], true);
    assert_eq!(list_body["data"]["complete"], true);
    let specs = list_body["data"]["specs"].as_array().expect("specs array");
    assert!(
        !specs.is_empty(),
        "fixture should have at least one feature spec"
    );
    assert!(
        specs.iter().all(|entry| entry["kind"] == "feature"),
        "non-feature entry leaked: {list_body}"
    );
    let first_id = specs[0]["id"].as_str().expect("first spec id");
    let first_path = specs[0]["path"].as_str().expect("first spec path");

    let spec_url = format!(
        "{}/web/api/repos/{REPOSITORY}/specs/{first_id}",
        server.base
    );
    let (status, spec_body) = send("GET", &spec_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(status, 200, "{spec_body}");
    assert_eq!(spec_body["data"]["kind"], "feature");
    assert_eq!(spec_body["data"]["path"], first_path);
    assert!(
        spec_body["data"]["body"]
            .as_str()
            .is_some_and(|body| body.contains("Feature:")),
        "{spec_body}"
    );

    // Non-feature text (canon.yaml) and unknown id must return 404.
    for bad_id in ["canon.yaml", ".canon~policy.yaml", "no-such-spec"] {
        let bad_url = format!("{}/web/api/repos/{REPOSITORY}/specs/{bad_id}", server.base);
        let (bad_status, bad_body) = send("GET", &bad_url, &[("X-Id-Token", ana.as_str())], None);
        assert_eq!(bad_status, 404, "{bad_id}: {bad_body}");
        assert_eq!(
            bad_body["error"]["code"], "TEXT_NOT_FOUND",
            "{bad_id}: {bad_body}"
        );
    }
}

#[test]
fn server_web_26_and_28_scenarios_api_and_access_guards() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");

    let scenarios_url = format!("{}/web/api/repos/{REPOSITORY}/scenarios", server.base);
    let (status, body) = send("GET", &scenarios_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ok"], true);
    assert!(
        body["data"]["subjects"]
            .as_array()
            .is_some_and(|subjects| !subjects.is_empty()),
        "{body}"
    );
    assert!(
        body["data"]["scenarios"]
            .as_array()
            .is_some_and(|scenarios| !scenarios.is_empty()),
        "{body}"
    );

    // Non-read method -> 405 on specs, spec detail, and scenarios.
    for path in [
        format!("{REPOSITORY}/specs"),
        format!("{REPOSITORY}/specs/any"),
        format!("{REPOSITORY}/scenarios"),
    ] {
        let url = format!("{}/web/api/repos/{path}", server.base);
        let (method_status, method_body) = send(
            "POST",
            &url,
            &[("X-Id-Token", ana.as_str())],
            Some(&json!({})),
        );
        assert_eq!(method_status, 405, "{path}: {method_body}");
    }

    // Out-of-scope / unknown repository -> 404.
    for path in ["acme/other/specs", "acme/other/scenarios"] {
        let url = format!("{}/web/api/repos/{path}", server.base);
        let (other_status, other_body) = send("GET", &url, &[("X-Id-Token", ana.as_str())], None);
        assert_eq!(other_status, 404, "{path}: {other_body}");
    }

    // Unauthenticated API -> 401.
    let (unauth_status, _) = send("GET", &scenarios_url, &[], None);
    assert_eq!(unauth_status, 401);
}

#[test]
fn works_board_03_server_exposes_board_on_v2_and_web_api() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();

    // Authorized agent reads the single-repository board via the v2 operation endpoint.
    let agent = setup.token("host-a", "*", &[]);
    let v2 = server.repos(&agent, "reviewer", "board", None);
    assert_eq!(v2.0, 200, "v2 board: {}", v2.1);
    assert_eq!(v2.1["ok"], true, "v2 board: {}", v2.1);
    assert_eq!(v2.1["data"]["repository"], REPOSITORY, "v2 board: {}", v2.1);
    assert!(v2.1["data"]["asOf"].is_string(), "v2 board: {}", v2.1);
    assert!(v2.1["data"]["works"].is_array(), "v2 board: {}", v2.1);
    assert!(v2.1["data"]["milestones"].is_array(), "v2 board: {}", v2.1);
    assert!(v2.1["data"]["subjects"].is_array(), "v2 board: {}", v2.1);
    assert!(v2.1["data"]["summary"].is_object(), "v2 board: {}", v2.1);
    assert!(v2.1["data"]["health"].is_string(), "v2 board: {}", v2.1);

    // Authorized person reads the same repository board via `/web/api/repos/{owner}/{name}/board`.
    let ana = setup.issuer.person("sub-ana");
    let web_url = format!("{}/web/api/repos/{REPOSITORY}/board", server.base);
    let web = send("GET", &web_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(web.0, 200, "web board: {}", web.1);
    assert_eq!(web.1["ok"], true, "web board: {}", web.1);
    assert_eq!(
        web.1["data"]["repository"], REPOSITORY,
        "web board: {}",
        web.1
    );
    assert!(web.1["data"]["works"].is_array(), "web board: {}", web.1);
    assert!(
        web.1["data"]["milestones"].is_array(),
        "web board: {}",
        web.1
    );
    assert!(web.1["data"]["subjects"].is_array(), "web board: {}", web.1);
}

#[test]
fn works_board_08_web_board_refuses_non_read_methods_with_405() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");
    let web_url = format!("{}/web/api/repos/{REPOSITORY}/board", server.base);

    // HEAD is an allowed read method.
    let head = send("HEAD", &web_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(head.0, 200, "HEAD web board should be 200");

    // Non-read methods are refused with 405.
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let reply = send(
            method,
            &web_url,
            &[("X-Id-Token", ana.as_str())],
            Some(&json!({})),
        );
        assert_eq!(
            reply.0, 405,
            "{method} web board should be 405: {}",
            reply.1
        );
    }

    // Unauthenticated requests are refused with 401.
    let unauth = send("GET", &web_url, &[], None);
    assert_eq!(unauth.0, 401, "unauthenticated web board should be 401");

    // Unknown or out-of-scope repository returns 404.
    let missing_url = format!("{}/web/api/repos/acme/other/board", server.base);
    let missing = send("GET", &missing_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(missing.0, 404, "unknown repo web board should be 404");
}

#[test]
fn portfolio_board_aggregates_readable_repos_and_filters_without_leaking() {
    let setup = Setup::new();
    let _widget = setup.import();
    let _other = setup.import_named("acme/other");
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");

    // Unfiltered GET /web/api/board aggregates all readable repositories in deterministic order.
    let url = format!("{}/web/api/board", server.base);
    let reply = send("GET", &url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(reply.0, 200, "portfolio board: {}", reply.1);
    assert_eq!(reply.1["ok"], true, "portfolio board: {}", reply.1);
    let data = &reply.1["data"];
    assert!(data["asOf"].is_string(), "portfolio asOf: {data}");
    assert!(data["since"].is_null(), "portfolio since absent: {data}");
    assert_eq!(data["omittedRepos"], 0, "omittedRepos: {data}");
    assert_eq!(
        data["errors"].as_array().map(Vec::len),
        Some(0),
        "errors: {data}"
    );
    let repos = data["repos"].as_array().expect("repos array");
    let repo_names: Vec<&str> = repos
        .iter()
        .filter_map(|entry| entry["repo"].as_str())
        .collect();
    assert_eq!(repo_names, vec!["acme/other", REPOSITORY]);
    for entry in repos {
        assert!(entry["health"].is_string(), "repo health: {entry}");
        assert!(entry["summary"].is_object(), "repo summary: {entry}");
        assert!(entry["milestones"].is_array(), "repo milestones: {entry}");
        assert!(entry["blockers"].is_array(), "repo blockers: {entry}");
    }
    assert_eq!(data["summary"]["reposTotal"], 2, "reposTotal: {data}");
    assert!(
        data["waitingOnOperator"].is_array(),
        "waitingOnOperator: {data}"
    );
    let completed = data["hotSheet"]["completed"]
        .as_array()
        .expect("completed array");
    let at_risk = data["hotSheet"]["atRiskOrBlocked"]
        .as_array()
        .expect("atRiskOrBlocked array");
    let needs_decision = data["hotSheet"]["needsDecision"]
        .as_array()
        .expect("needsDecision array");
    assert!(
        !completed.is_empty() && !at_risk.is_empty() && !needs_decision.is_empty(),
        "real canon board hotSheet summaries must fold into portfolio hotSheet: {data}"
    );
    assert!(
        completed.iter().any(|e| e["repo"] == REPOSITORY),
        "expected {REPOSITORY} in hotSheet.completed: {completed:?}"
    );

    // Filtered GET /web/api/board?repos=acme/widget returns only the requested repository.
    let filtered_url = format!("{}/web/api/board?repos={REPOSITORY}", server.base);
    let filtered = send("GET", &filtered_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(filtered.0, 200, "filtered portfolio: {}", filtered.1);
    assert_eq!(filtered.1["data"]["omittedRepos"], 0);
    assert_eq!(filtered.1["data"]["summary"]["reposTotal"], 1);
    assert_eq!(filtered.1["data"]["repos"][0]["repo"], REPOSITORY);

    // Requesting unreadable or nonexistent repositories increments omittedRepos and never leaks names.
    let mixed_url = format!(
        "{}/web/api/board?repos={REPOSITORY},acme/missing,other/secret",
        server.base
    );
    let mixed = send("GET", &mixed_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(mixed.0, 200, "mixed portfolio: {}", mixed.1);
    assert_eq!(
        mixed.1["data"]["omittedRepos"], 2,
        "omittedRepos: {}",
        mixed.1
    );
    assert_eq!(mixed.1["data"]["summary"]["reposTotal"], 1);
    assert_eq!(
        mixed.1["data"]["errors"].as_array().map(Vec::len),
        Some(0),
        "no leaked error rows: {}",
        mixed.1
    );
    let serialized = mixed.1.to_string();
    assert!(
        !serialized.contains("acme/missing") && !serialized.contains("other/secret"),
        "portfolio leaked omitted repo name: {serialized}"
    );

    // Query parameter `since` is preserved on the portfolio snapshot.
    let since_url = format!("{}/web/api/board?repos={REPOSITORY}&since=7d", server.base);
    let since_reply = send("GET", &since_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(since_reply.0, 200, "since portfolio: {}", since_reply.1);
    assert_eq!(since_reply.1["data"]["since"], "7d");
    assert_eq!(since_reply.1["data"]["summary"]["reposTotal"], 1);

    // Invalid percent-encoding in query parameters is refused with 422.
    let bad_query_url = format!("{}/web/api/board?repos=%ZZ", server.base);
    let bad_query = send("GET", &bad_query_url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(bad_query.0, 422, "bad query: {}", bad_query.1);
    assert_eq!(bad_query.1["error"]["code"], "INPUT_INVALID");
}

#[test]
fn portfolio_board_refuses_non_read_methods_and_unauthenticated_requests() {
    let setup = Setup::new();
    let _fixture = setup.import();
    let server = setup.start();
    let ana = setup.issuer.person("sub-ana");
    let url = format!("{}/web/api/board", server.base);

    // HEAD is an allowed read method.
    let head = send("HEAD", &url, &[("X-Id-Token", ana.as_str())], None);
    assert_eq!(head.0, 200, "HEAD portfolio board should be 200");

    // Non-read methods are refused with 405.
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let reply = send(
            method,
            &url,
            &[("X-Id-Token", ana.as_str())],
            Some(&json!({})),
        );
        assert_eq!(
            reply.0, 405,
            "{method} portfolio board should be 405: {}",
            reply.1
        );
    }

    // Unauthenticated requests are refused with 401.
    let unauth = send("GET", &url, &[], None);
    assert_eq!(
        unauth.0, 401,
        "unauthenticated portfolio board should be 401"
    );
}
