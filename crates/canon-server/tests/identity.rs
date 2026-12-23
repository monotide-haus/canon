//! Who may do what (the identity table of the design): an agent's host token, a person's sign-on token and a CI job's
//! identity token, each with its refusal, against the real server and canon binaries on loopback, with an issuer of the
//! test's own.

#[path = "support/fixture.rs"]
mod fixture;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use canon_server::code::{Code, Source};
use canon_server::import::{import, Request};
use canon_server::run::Repository;
use canon_server::store::Store;
use fixture::{canon, canon_binary, git, junit, Fixture, REPOSITORY};
use ring::signature::KeyPair as _;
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

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A signing key of the test's issuer.
struct Key {
    pair: ring::signature::EcdsaKeyPair,
    rng: ring::rand::SystemRandom,
    kid: &'static str,
}

impl Key {
    fn new(kid: &'static str) -> Key {
        let rng = ring::rand::SystemRandom::new();
        let algorithm = &ring::signature::ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = ring::signature::EcdsaKeyPair::generate_pkcs8(algorithm, &rng).expect("a key");
        let pair = ring::signature::EcdsaKeyPair::from_pkcs8(algorithm, pkcs8.as_ref(), &rng)
            .expect("the key");
        Key { pair, rng, kid }
    }

    fn jwks(&self) -> Value {
        let point = self.pair.public_key().as_ref();
        json!({"keys": [{"kty": "EC", "crv": "P-256", "kid": self.kid, "alg": "ES256", "use": "sig",
            "x": b64(&point[1..33]), "y": b64(&point[33..])}]})
    }

    fn sign(&self, claims: &Value) -> String {
        let header = json!({"alg": "ES256", "kid": self.kid});
        let signed = format!(
            "{}.{}",
            b64(header.to_string().as_bytes()),
            b64(claims.to_string().as_bytes())
        );
        let signature = self.pair.sign(&self.rng, signed.as_bytes()).expect("sign");
        format!("{signed}.{}", b64(signature.as_ref()))
    }
}

/// The sign-on and GitHub Actions of the test: their key lists on one loopback port.
struct Issuer {
    key: Key,
    url: String,
    /// The key list it publishes now.
    jwks: Arc<Mutex<String>>,
}

impl Issuer {
    fn new() -> Issuer {
        let key = Key::new("k1");
        let server = tiny_http::Server::http("127.0.0.1:0").expect("a loopback port");
        let url = format!("http://{}", server.server_addr());
        let jwks = Arc::new(Mutex::new(key.jwks().to_string()));
        let published = Arc::clone(&jwks);
        let discovery = json!({"jwks_uri": format!("{url}/ci/jwks")}).to_string();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let (status, body) = match request.url() {
                    "/person/jwks" | "/ci/jwks" => {
                        (200, published.lock().expect("the keys").clone())
                    }
                    "/ci/.well-known/openid-configuration" => (200, discovery.clone()),
                    _ => (404, String::new()),
                };
                let _ = request
                    .respond(tiny_http::Response::from_string(body).with_status_code(status));
            }
        });
        Issuer { key, url, jwks }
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
            "url": URL,
            "data": at("data"),
            "canon": canon_binary(),
            "web": at("web"),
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
        let mut child = self
            .command(&["serve", "--listen", "127.0.0.1:0"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the server");
        let stderr = child.stderr.take().expect("a pipe");
        let (send, bound) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let event: Value = serde_json::from_str(&line).unwrap_or_default();
                if event["event"] == "serve" {
                    let _ = send.send(event["listen"].as_str().unwrap_or_default().to_string());
                }
                eprintln!("{line}");
            }
        });
        let address = bound
            .recv_timeout(Duration::from_secs(30))
            .expect("the server listens");
        Server {
            child,
            base: format!("http://{address}"),
            keys: AtomicUsize::new(1),
        }
    }

    /// Move the fixture into the server's data, with one more change whose brief waits.
    fn import(&self) -> Fixture {
        self.import_with(BRIEF)
    }

    /// [`Self::import`] with `brief` as the text of the change that waits.
    fn import_with(&self, brief: &str) -> Fixture {
        let fixture = Fixture::new();
        let planner = |operation: &str, input: Value| {
            let (code, answer) = canon(&work, &[], operation, "planner", "plan", &input);
            assert_eq!(code, 0, "canon {operation}: {answer}");
        };
        planner(
            "changes.create",
            json!({"id": WAITING, "subject": "sign-in", "title": "Signing out", "actor": "plan"}),
        );
        std::fs::write(
            work.join(format!(".canon/changes/{WAITING}/brief.md")),
            brief,
        )
        .expect("write the brief");
        planner("briefs.attribute", json!({"id": WAITING}));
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
    let mut response = if method == "GET" {
        headers
            .iter()
            .fold(agent.get(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .call()
    } else {
        headers
            .iter()
            .fold(agent.post(url), |request, (name, value)| {
                request.header(*name, *value)
            })
            .send(body.map_or_default(Value::to_string))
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
fn a_persons_refused_click_is_told_the_calls_of_a_server_and_no_file() {
    let setup = Setup::new();
    let _fixture =
        setup.import_with(&BRIEF.replace("## Out of scope\n\nSigning out other browsers.\n", ""));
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
    }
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
        "{said}"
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
