//! The GitHub App through the real server: its tokens, its webhook and the checks it posts, against a GitHub on loopback
//! that verifies the app's signature, ends its tokens after an hour and lists one pull request per page. Whatever a test
//! does, its server's log and data folder are searched for every secret at the end.

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/git_host.rs"]
mod git_host;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine as _;
use canon_server::checks::{Checks, Gate, Task};
use canon_server::config::Config;
use canon_server::github::{App, Clock};
use canon_server::run::{Code, Folder, Found, Placed, Records, Repository, StoreError, Writer};
use canon_server::works::Works;
use fixture::{CHANGE, Fixture, REPOSITORY, canon, canon_binary, files, finding, git};
use git_host::Host;
use ring::{hmac, signature};
use serde_json::{Map, Value, json};

const SIGNING_KEY: &[u8] = include_bytes!("fixtures/oidc-test-key.pk8");
const WEBHOOK_SECRET: &str = "the-webhook-secret-of-this-test";
/// Not the default, so that the setting is seen to be used.
const WEBHOOK: &str = "/news/from-github";
const APP_ID: &str = "4711";
const TOKEN: &str = "ghs_loopback";
/// The same folder under an owner whose code comes from a mirror.
const MIRRORED: &str = "widgets/page";
/// GitHub's largest body.
const LIMIT: u64 = 25 * 1024 * 1024;

// ── the loopback GitHub ──

#[derive(Debug, Default)]
struct Held {
    /// Open pull requests of `acme/widget`: number and head.
    pulls: Vec<(u64, String)>,
    /// Open pull requests of additional repositories keyed by `owner/name`.
    extra_pulls: BTreeMap<String, Vec<(u64, String)>>,
    /// The base commit of a pull request, by its number; the others name one no code host has.
    bases: BTreeMap<u64, String>,
    /// Every check run made, as last changed; its place is its id.
    runs: Vec<Value>,
    /// `<method> <path>` of each request, in order, and when it came.
    requests: Vec<(Instant, String)>,
    /// When each installation token ends, by its number.
    tokens: Vec<i64>,
    /// Requests that came with an ended or unknown token.
    refused: usize,
    /// How far the clock is ahead.
    ahead: i64,
    /// Answers for the next calls that write a check run: a status and `Retry-After`.
    write_failures: Vec<(u16, Option<u64>)>,
}

struct Github {
    url: String,
    held: Arc<Mutex<Held>>,
    server: Arc<tiny_http::Server>,
}

impl Drop for Github {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Whether `token` is the app's own: signed by its key, valid now and for ten minutes at most.
fn is_the_app(token: &str, now: i64) -> bool {
    let base64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let key = signature::RsaKeyPair::from_pkcs8(SIGNING_KEY).unwrap();
    let Some((signed, signature)) = token.rsplit_once('.') else {
        return false;
    };
    let public = signature::UnparsedPublicKey::new(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        key.public().as_ref().to_vec(),
    );
    let Ok(signature) = base64.decode(signature) else {
        return false;
    };
    let claims = signed.split_once('.').unwrap().1;
    let claims: Value = serde_json::from_slice(&base64.decode(claims).unwrap()).unwrap();
    let (iat, exp) = (claims["iat"].as_i64(), claims["exp"].as_i64());
    public.verify(signed.as_bytes(), &signature).is_ok()
        && claims["iss"] == APP_ID
        && iat.is_some_and(|iat| iat <= now)
        && exp.is_some_and(|exp| exp > now && exp <= now + 600)
}

impl Held {
    /// Whether `token` is one of GitHub's that has not ended.
    fn takes(&mut self, token: &str) -> bool {
        let now = now() + self.ahead;
        let holds = token
            .strip_prefix(&format!("{TOKEN}_"))
            .and_then(|number| self.tokens.get(number.parse::<usize>().ok()? - 1))
            .is_some_and(|ends| now < *ends);
        if !holds {
            self.refused += 1;
        }
        holds
    }

    /// The answer to one request: status, body, and headers.
    fn answer(
        &mut self,
        base: &str,
        call: &str,
        query: &str,
        token: &str,
        body: &Value,
    ) -> (u16, Value, Vec<(&'static str, String)>) {
        let plain = |status: u16, body: Value| (status, body, Vec::new());
        let now = now() + self.ahead;
        if call.ends_with("/installation") || call.ends_with("/access_tokens") {
            if !is_the_app(token, now) {
                self.refused += 1;
                return plain(
                    401,
                    json!({"message": "A JSON web token could not be decoded"}),
                );
            }
            return match call {
                "GET /orgs/acme/installation" => plain(200, json!({"id": 11})),
                "POST /app/installations/11/access_tokens" => {
                    let ends = now + 3600;
                    self.tokens.push(ends);
                    let ends = chrono::DateTime::from_timestamp(ends, 0).unwrap();
                    let token = format!("{TOKEN}_{}", self.tokens.len());
                    plain(
                        201,
                        json!({"token": token, "expires_at": ends.to_rfc3339()}),
                    )
                }
                _ => plain(404, json!({"message": "Not Found"})),
            };
        }
        if !self.takes(token) {
            return plain(401, json!({"message": "Bad credentials"}));
        }
        let (method, path) = call.split_once(' ').unwrap();
        let (repo, rest) = if let Some(rest) = path.strip_prefix(&format!("/repos/{REPOSITORY}/")) {
            (REPOSITORY.to_string(), rest)
        } else if let Some(after) = path.strip_prefix("/repos/") {
            let mut parts = after.splitn(3, '/');
            let Some(((owner, name), rest)) = parts.next().zip(parts.next()).zip(parts.next())
            else {
                return plain(404, json!({"message": "Not Found"}));
            };
            let key = format!("{owner}/{name}");
            if !self.extra_pulls.contains_key(&key) {
                return plain(404, json!({"message": "Not Found"}));
            }
            (key, rest)
        } else {
            return plain(404, json!({"message": "Not Found"}));
        };
        let nowhere = "f".repeat(40);
        let pull = |(number, sha): &(u64, String)| {
            let base = self.bases.get(number).unwrap_or(&nowhere);
            json!({"number": number, "state": "open", "head": {"sha": sha}, "base": {"sha": base}})
        };
        match (method, rest) {
            ("GET", "pulls") => {
                let pulls = if repo == REPOSITORY {
                    &self.pulls
                } else {
                    &self.extra_pulls[&repo]
                };
                let page = query
                    .split('&')
                    .find_map(|part| part.strip_prefix("page="))
                    .map_or(1, |page| page.parse::<usize>().unwrap());
                let mut headers = Vec::new();
                if page < pulls.len() {
                    let next = format!("{base}{path}?state=open&page={}", page + 1);
                    headers.push(("Link", format!("<{next}>; rel=\"next\"")));
                }
                let listed: Vec<Value> = pulls.iter().skip(page - 1).take(1).map(pull).collect();
                (200, json!(listed), headers)
            }
            ("GET", _) if rest.starts_with("pulls/") => {
                let pulls = if repo == REPOSITORY {
                    &self.pulls
                } else {
                    &self.extra_pulls[&repo]
                };
                let number: u64 = rest["pulls/".len()..].parse().unwrap();
                match pulls.iter().find(|(held, _)| *held == number) {
                    Some(held) => plain(200, pull(held)),
                    None => plain(404, json!({"message": "Not Found"})),
                }
            }
            ("GET", _) if rest.ends_with("/check-runs") => {
                assert!(query.contains(&format!("app_id={APP_ID}")), "{query}");
                let sha = rest.split('/').nth(1).unwrap();
                let newest = self.runs.iter().rfind(|run| run["head_sha"] == sha);
                plain(
                    200,
                    json!({"check_runs": newest.into_iter().collect::<Vec<_>>()}),
                )
            }
            ("POST" | "PATCH", _) if rest.starts_with("check-runs") => {
                if !self.write_failures.is_empty() {
                    let (status, wait) = self.write_failures.remove(0);
                    // an answer that is long on the way: the named time starts when it arrives
                    if wait.is_some() {
                        std::thread::sleep(SLOW);
                    }
                    let headers = wait.map(|wait| ("Retry-After", wait.to_string()));
                    let said = json!({"message": "You have exceeded a secondary rate limit"});
                    return (status, said, headers.into_iter().collect());
                }
                let mut run = body.clone();
                if method == "POST" {
                    run["id"] = json!(self.runs.len() + 1);
                    self.runs.push(run.clone());
                    return plain(201, run);
                }
                let id: usize = rest["check-runs/".len()..].parse().unwrap();
                run["id"] = json!(id);
                self.runs[id - 1] = run.clone();
                plain(200, run)
            }
            _ => plain(404, json!({"message": "Not Found"})),
        }
    }
}

impl Github {
    fn start(pulls: Vec<(u64, String)>) -> Github {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
        let url = format!("http://{}", server.server_addr());
        let held = Arc::new(Mutex::new(Held {
            pulls,
            ..Held::default()
        }));
        let (base, state, serving) = (url.clone(), Arc::clone(&held), Arc::clone(&server));
        std::thread::spawn(move || {
            for mut request in serving.incoming_requests() {
                let target = request.url().to_string();
                let (path, query) = target.split_once('?').unwrap_or((&target, ""));
                let call = format!("{} {path}", request.method());
                let token = request
                    .headers()
                    .iter()
                    .find(|header| header.field.equiv("Authorization"))
                    .and_then(|header| header.value.as_str().strip_prefix("Bearer "))
                    .unwrap_or_default()
                    .to_string();
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let body = serde_json::from_str(&body).unwrap_or(Value::Null);
                let (status, answer, headers) = {
                    let mut held = state.lock().unwrap();
                    held.requests.push((Instant::now(), call.clone()));
                    held.answer(&base, &call, query, &token, &body)
                };
                let mut response =
                    tiny_http::Response::from_string(answer.to_string()).with_status_code(status);
                for (name, value) in headers {
                    response.add_header(tiny_http::Header::from_bytes(name, value).unwrap());
                }
                drop(request.respond(response));
            }
        });
        Github { url, held, server }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    /// The conclusion and title of the newest check run on `sha`.
    fn check(&self, sha: &str) -> Option<(String, String)> {
        let held = self.held();
        let run = held.runs.iter().rfind(|run| run["head_sha"] == sha)?;
        let text = |value: &Value| value.as_str().unwrap().to_string();
        Some((text(&run["conclusion"]), text(&run["output"]["title"])))
    }
}

// ── the server under test ──

struct Server {
    fixture: Fixture,
    github: Github,
    _git: Host,
    child: Option<Child>,
    settings: PathBuf,
    url: String,
    token: String,
    log: PathBuf,
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// The app's key as GitHub hands it out: PKCS#1, which is what a PKCS#8 text wraps in its last octet string.
fn github_pem() -> String {
    let at = SIGNING_KEY[8..]
        .windows(2)
        .position(|pair| pair == [0x04, 0x82])
        .unwrap();
    let inner = &SIGNING_KEY[8 + at + 4..];
    let text = base64::engine::general_purpose::STANDARD.encode(inner);
    let lines: Vec<&str> = text
        .as_bytes()
        .chunks(64)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    format!(
        "-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----\n",
        lines.join("\n")
    )
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Have the policy of the fixture ask for reviews, as the repositories a server holds do: without it an open blocker
/// holds nothing up.
fn ask_reviews(fixture: &Fixture) {
    let work = fixture.work();
    let policy = work.join(".canon/policy.yaml");
    let text = fs::read_to_string(&policy).unwrap();
    let cases = "    case-missing: ";
    assert!(text.contains(cases), "{text}");
    let reviews =
        "    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n";
    let asking = text.replacen(cases, &format!("{reviews}{cases}"), 1);
    fs::write(&policy, asking).unwrap();
    let approval =
        json!({"approver": "sam", "note": "yes", "relayedVia": "chat", "relayRef": "chat:9"});
    let (code, answer) = canon(
        &work,
        &[],
        "policy.approve",
        "orchestrator",
        "lead",
        &approval,
    );
    assert_eq!(code, 0, "{answer}");
    git(&work, &["add", "-A"]);
    git(
        &work,
        &["commit", "-q", "-m", "canon: reviews are asked for"],
    );
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
}

/// Have `canon.yaml` of the fixture ask for a workflow of whoever changes a file below `src`.
fn ask_a_workflow(fixture: &Fixture) {
    let work = fixture.work();
    let settings = work.join("canon.yaml");
    let text = fs::read_to_string(&settings).unwrap();
    assert!(!text.contains("\nworkflows:"), "{text}");
    let section = "workflows:\n  root: .canon/workflows\n  triggers:\n    - {id: product-code, paths: [\"src/**\"], require_workflows: [\"delivery@1.0.0\"], waive_roles: [lead]}\n";
    fs::write(&settings, format!("{}\n{section}", text.trim_end())).unwrap();
    let folder = work.join(".canon/workflows/delivery");
    fs::create_dir_all(&folder).unwrap();
    let steps = "schema: workflow/1\nid: delivery\nversion: 1.0.0\ntitle: Delivery\nsteps:\n  - {id: build, title: Build, role: implementer, evidence: {required: false, kind: path}, next: []}\n";
    fs::write(folder.join("1.0.0.yaml"), steps).unwrap();
    let (code, answer) = canon(&work, &[], "workflows.lock", "planner", "plan", &json!({}));
    assert_eq!(code, 0, "{answer}");
    git(&work, &["add", "-A"]);
    git(
        &work,
        &["commit", "-q", "-m", "canon: code asks for a workflow"],
    );
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
}

/// The settings file in `dir`, with the files it names: GitHub is on loopback by its two addresses.
fn settings(dir: &Path, url: &str, api: &str, git: &str) -> PathBuf {
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        path.display().to_string()
    };
    let settings = json!({
        "url": url,
        "data": dir.join("data"),
        "canon": canon_binary(),
        "owners": [{"name": "acme", "code": "github-app"}, {"name": "widgets", "code": "mirror"}],
        "githubApp": {
            "apiUrl": api,
            "gitUrl": git,
            "appIdFile": write("app-id", APP_ID),
            "privateKeyFile": write("key.pem", &github_pem()),
            "webhookSecretFile": write("webhook-secret", WEBHOOK_SECRET),
            "webhookPath": WEBHOOK,
        },
        // nothing listens there: whoever asked it would fail
        "mirror": {
            "url": "http://127.0.0.1:1",
            "usernameFile": write("username", "reader"),
            "tokenFile": write("token", "the-mirror-token-of-this-test"),
        },
    });
    PathBuf::from(write("settings.yaml", &settings.to_string()))
}

impl Server {
    /// The fixture moved into a server that reads `acme` through the app. Pull request 1 is open, and nothing is running.
    fn prepare() -> Server {
        Server::prepare_with(ask_reviews)
    }

    /// [`Server::prepare`], the settings of the fixture first changed by `settle`.
    fn prepare_with(settle: impl FnOnce(&Fixture)) -> Server {
        let fixture = Fixture::new();
        settle(&fixture);
        let github = Github::start(vec![(1, fixture.reviewed.clone())]);
        let dir = fixture.scratch("server");
        let held = Arc::clone(&github.held);
        let git = Host::start(fixture.hosts(), move |user, secret| {
            user == "x-access-token" && held.lock().unwrap().takes(secret)
        });
        let url = format!("http://127.0.0.1:{}", free_port());
        let mut server = Server {
            settings: settings(&dir, &url, &github.url, &git.url),
            log: dir.join("log"),
            fixture,
            github,
            _git: git,
            child: None,
            url,
            token: String::new(),
        };
        server.once(&["import", "--repository", REPOSITORY]);
        copy(
            &dir.join("data/repos").join(REPOSITORY),
            &dir.join("data/repos").join(MIRRORED),
        );
        let made = server.once(&[
            "tokens",
            "create",
            "--name",
            "host-a",
            "--repositories",
            "*",
        ]);
        server.token = made["data"]["token"].as_str().unwrap().to_string();
        server
    }

    fn started() -> Server {
        let mut server = Server::prepare();
        server.start();
        server
    }

    fn command(&self, args: &[&str]) -> Command {
        let log = File::options()
            .create(true)
            .append(true)
            .open(&self.log)
            .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_canon-server"));
        command
            .args(args)
            .arg("--config")
            .arg(&self.settings)
            .stdin(Stdio::null())
            .stderr(log);
        command
    }

    /// A subcommand that ends: its report.
    fn once(&self, args: &[&str]) -> Value {
        let output = self.command(args).stdout(Stdio::piped()).output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{args:?}: {said}\n{}", self.log());
        // the answer of `tokens create` is the one place a token is shown
        serde_json::from_str(&said).unwrap()
    }

    fn start(&mut self) {
        let listen = self.url.strip_prefix("http://").unwrap().to_string();
        let log = File::options().append(true).open(&self.log).unwrap();
        let child = self
            .command(&["serve", "--listen", &listen])
            .stdout(log)
            .spawn();
        self.child = Some(child.unwrap());
        self.wait("the server listens", Duration::from_secs(20), || {
            TcpStream::connect(&listen).is_ok()
        });
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    fn log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn wait(&self, what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(
                started.elapsed() < limit,
                "not within {limit:?}: {what}\nruns: {:#?}\nlog:\n{}",
                self.github.held().runs,
                self.log()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Wait until the newest check run on `sha` has this conclusion and a title that starts with `title`.
    fn wait_for(&self, sha: &str, conclusion: &str, title: &str) {
        let what = format!("{conclusion} ({title}) on {sha}");
        self.wait(&what, Duration::from_mins(1), || {
            self.github
                .check(sha)
                .is_some_and(|(held, said)| held == conclusion && said.starts_with(title))
        });
    }

    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_mins(1)))
            .http_status_as_error(false)
            .build()
            .into()
    }

    /// `operation` over HTTP at `repository`, its route taken from the server's own OpenAPI document: the data of its answer.
    fn act(
        &self,
        repository: &str,
        operation: &str,
        role: &str,
        actor: &str,
        input: Value,
    ) -> Value {
        let base = format!("{}/repos/{repository}", self.url);
        let authorization = format!("Bearer {}", self.token);
        let agent = Server::agent();
        let openapi: Value = agent
            .get(format!("{base}/v2/openapi.json"))
            .header("Authorization", &authorization)
            .call()
            .unwrap()
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_json()
            .unwrap();
        let paths = openapi["paths"].as_object().unwrap();
        let (path, method) = paths
            .iter()
            .flat_map(|(path, methods)| {
                methods
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(move |(method, route)| (path, method, route))
            })
            .find(|(_, _, route)| route["operationId"] == operation)
            .map_or_else(
                || panic!("no route for {operation}: {:?}", paths.keys()),
                |(path, method, _)| (path.clone(), method.clone()),
            );
        let mut input: Map<String, Value> = input.as_object().unwrap().clone();
        let mut path = path;
        input.retain(|name, value| {
            let place = format!("{{{name}}}");
            let in_path = path.contains(&place);
            if in_path {
                path = path.replace(&place, value.as_str().unwrap());
            }
            !in_path
        });
        let url = format!("{base}{path}");
        let session = format!("{actor}-1");
        let sent = if method == "get" {
            let mut request = agent.get(&url);
            for (name, value) in &input {
                let value = value.as_str().map_or_else(|| value.to_string(), str::to_string);
                request = request.query(name, value);
            }
            request
                .header("Authorization", &authorization)
                .header("Canon-Actor", actor)
                .header("Canon-Session", session)
                .header("Canon-Role", role)
                .call()
        } else {
            let request = match method.as_str() {
                "patch" => agent.patch(&url),
                "put" => agent.put(&url),
                _ => agent.post(&url),
            };
            request
                .header("Authorization", &authorization)
                .header("Canon-Actor", actor)
                .header("Canon-Session", session)
                .header("Canon-Role", role)
                .send_json(Value::Object(input))
        };
        let mut response = sent.unwrap();
        let said = response.body_mut().read_to_string().unwrap();
        assert!(
            response.status().is_success(),
            "{operation} at {method} {url}: {} {said}\n{}",
            response.status(),
            self.log()
        );
        let mut answer: Value = serde_json::from_str(&said).unwrap();
        answer["data"].take()
    }

    /// What was logged of merged pull requests and their works, the first first.
    fn merges_logged(&self) -> Vec<Value> {
        let said = self.log();
        let lines = said
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok());
        lines
            .filter(|line| line["event"] == "checks" && !line["what"]["pullMerged"].is_null())
            .map(|line| line["what"].clone())
            .collect()
    }

    /// Send the delivery `id` and wait until the merge it tells of is logged.
    fn merge(&self, id: &str, payload: &Value) -> Value {
        let before = self.merges_logged().len();
        let status = self.deliver(id, "pull_request", payload);
        assert_eq!(status, 202, "{}", self.log());
        self.wait("the merge is noted", Duration::from_secs(30), || {
            self.merges_logged().len() > before
        });
        self.merges_logged().swap_remove(before)
    }

    /// The works of `works`, as another tool kept them, brought into a repository of records alone.
    fn bring_in(&self, works: &[Value]) {
        let mut settings: Value =
            serde_json::from_slice(&fs::read(&self.settings).unwrap()).unwrap();
        settings["repositories"] = json!([{"name": BROUGHT, "code": "none"}]);
        fs::write(&self.settings, settings.to_string()).unwrap();
        let file = self.log.with_file_name("works.ndjson");
        let lines: String = works.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&file, lines).unwrap();
        self.once(&["create", "--repository", BROUGHT, "--closed"]);
        let file = file.display().to_string();
        self.once(&["import-works", "--repository", BROUGHT, "--input", &file]);
        self.once(&["open", "--repository", BROUGHT]);
    }

    fn link(&self, operation: &str, number: u64) {
        self.link_to(operation, REPOSITORY, number);
    }

    fn link_to(&self, operation: &str, repository: &str, number: u64) {
        let url = format!("https://github.com/{repository}/pull/{number}");
        let input = json!({"id": CHANGE, "url": url});
        self.act(REPOSITORY, operation, "implementer", "impl", input);
    }

    /// Send an event as GitHub does, signed with `secret`: the status.
    fn deliver_signed(&self, id: &str, event: &str, body: &[u8], secret: &str) -> u16 {
        let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
        let hex = hmac::sign(&key, body)
            .as_ref()
            .iter()
            .fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
        Server::agent()
            .post(format!("{}{WEBHOOK}", self.url))
            .header("Content-Type", "application/json")
            .header("X-GitHub-Event", event)
            .header("X-GitHub-Delivery", id)
            .header("X-Hub-Signature-256", format!("sha256={hex}"))
            .send(body)
            .unwrap()
            .status()
            .as_u16()
    }

    fn deliver(&self, id: &str, event: &str, payload: &Value) -> u16 {
        self.deliver_signed(id, event, payload.to_string().as_bytes(), WEBHOOK_SECRET)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        if std::thread::panicking() {
            return;
        }
        let pem = github_pem();
        let secrets = [
            ("the webhook secret", WEBHOOK_SECRET),
            ("the installation token", TOKEN),
            ("the mirror token", "the-mirror-token-of-this-test"),
            ("the caller's token", self.token.as_str()),
            ("a line of the private key", pem.lines().nth(1).unwrap()),
            ("the head of a signed token", "eyJhbGciOiJSUzI1NiI"),
        ];
        let log = self.log();
        assert!(
            log.contains("\"event\":\"serve\""),
            "the log was read: {log}"
        );
        for (kind, secret) in secrets {
            assert!(!log.contains(secret), "the log holds {kind}");
        }
        let data = self.log.with_file_name("data");
        for repository in [REPOSITORY, MIRRORED] {
            let config = data.join("repos").join(repository).join(".git/config");
            let text = fs::read_to_string(&config).unwrap();
            for (kind, secret) in secrets {
                assert!(
                    !text.contains(secret),
                    "the settings of {repository} hold {kind}"
                );
            }
        }
        for (name, bytes) in files(&data, |_| true) {
            for (kind, secret) in secrets {
                let found = bytes
                    .windows(secret.len())
                    .any(|part| part == secret.as_bytes());
                assert!(!found, "{name} holds {kind}");
            }
        }
    }
}

fn pull_request(number: u64) -> Value {
    json!({"action": "opened", "repository": {"full_name": "Acme/Widget"}, "pull_request": {"number": number}})
}

fn asked_again(repository: &str, sha: &str) -> Value {
    json!({"action": "rerequested", "repository": {"full_name": repository},
        "check_suite": {"head_sha": sha, "pull_requests": [{"number": 1}]}})
}

const QUIET: Duration = Duration::from_secs(4);
/// How long GitHub takes to answer a call it limits.
const SLOW: Duration = Duration::from_secs(3);

// ── the tests ──

#[test]
fn server_github_02_open_pull_requests_get_their_check_at_the_start_with_no_webhook() {
    let mut server = Server::prepare();
    let other = server.fixture.push_code(
        &server.fixture.main,
        "pub fn sign_out() {}\n",
        "refs/pull/2/head",
    );
    server.github.held().pulls.push((2, other.clone()));
    server.start();
    // each is on a page of its own
    for sha in [&server.fixture.reviewed, &other] {
        server.wait_for(sha, "success", "Nothing judged");
    }
    // a restart finds its own check runs and leaves them
    let posted = server.github.held().runs.len();
    server.stop();
    server.github.held().requests.clear();
    server.start();
    let looked = format!("GET /repos/{REPOSITORY}/commits/{other}/check-runs");
    server.wait("it looked at both again", Duration::from_secs(30), || {
        server
            .github
            .held()
            .requests
            .iter()
            .any(|(_, call)| *call == looked)
    });
    std::thread::sleep(QUIET);
    let held = server.github.held();
    assert_eq!(held.runs.len(), posted);
    let written: Vec<&str> = held
        .requests
        .iter()
        .map(|(_, call)| call.as_str())
        .filter(|call| {
            call.starts_with("PATCH ") || call.starts_with("POST ") && call.ends_with("/check-runs")
        })
        .collect();
    assert!(written.is_empty(), "{written:?}");
}

#[test]
fn server_github_01_the_check_follows_the_link_the_review_and_the_unlink() {
    let server = Server::started();
    let head = server.fixture.reviewed.clone();
    server.wait_for(&head, "success", "Nothing judged");
    server.link("changes.link", 1);
    server.wait_for(&head, "success", "Pass: 1 change");

    let mut found = finding(2, 1, &head);
    found["severity"] = json!("blocker");
    found["introducedUnknown"] = json!(true);
    found["summary"] = json!("words of a private record");
    server.act(REPOSITORY, "findings.create", "reviewer", "rev", found);
    server.wait_for(&head, "failure", "Fail: ");
    let said = server.github.held().runs[0]["output"].to_string();
    assert!(said.contains(CHANGE), "{said}");

    server.link("changes.unlink", 1);
    server.wait_for(&head, "success", "Nothing judged");

    let held = server.github.held();
    // the one run was changed each time, so no older verdict stays beside it
    assert_eq!(held.runs.len(), 1);
    assert!(!held.runs[0].to_string().contains("private record"));
    assert_eq!(
        held.runs[0]["details_url"],
        format!("{}/web/{REPOSITORY}", server.url)
    );
}

#[test]
fn server_github_03_a_delivery_that_is_not_githubs_is_refused() {
    let server = Server::started();
    let body = pull_request(1).to_string();
    assert_eq!(
        server.deliver_signed("a", "pull_request", body.as_bytes(), "another secret"),
        401
    );
    let hook = format!("{}{WEBHOOK}", server.url);
    let unsigned = Server::agent()
        .post(&hook)
        .header("X-GitHub-Event", "pull_request")
        .header("X-GitHub-Delivery", "a")
        .send(body.as_bytes())
        .unwrap();
    assert_eq!(unsigned.status().as_u16(), 401);
    let read = Server::agent().get(&hook).call().unwrap();
    assert_eq!(read.status().as_u16(), 405);

    // too large by its own word: refused before any of it is sent
    let mut stream = TcpStream::connect(server.url.strip_prefix("http://").unwrap()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "POST {WEBHOOK} HTTP/1.1\r\nHost: canon\r\nX-Hub-Signature-256: sha256={}\r\nContent-Length: {}\r\n\r\n",
        "0".repeat(64),
        LIMIT + 1
    )
    .unwrap();
    let mut answer = [0; 12];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1 413");

    // too large without a word
    let mut endless = std::io::repeat(b'x').take(LIMIT + 1);
    let large = Server::agent()
        .post(&hook)
        .header("X-Hub-Signature-256", format!("sha256={}", "0".repeat(64)))
        .send(ureq::SendBody::from_reader(&mut endless))
        .unwrap();
    assert_eq!(large.status().as_u16(), 413);

    // none of them was taken: the same id is new when GitHub sends it
    assert_eq!(server.deliver("a", "pull_request", &pull_request(1)), 202);
    assert_eq!(server.log().matches("\"new\":true").count(), 1);
    assert_eq!(
        server.deliver("b", "ping", &json!({"zen": "Keep it simple."})),
        200
    );
}

#[test]
fn server_github_04_a_delivery_sent_twice_is_handled_once() {
    let server = Server::started();
    let head = server.fixture.reviewed.clone();
    server.wait_for(&head, "success", "Nothing judged");
    let again = asked_again(REPOSITORY, &head);
    assert_eq!(server.deliver("one", "check_suite", &again), 202);
    assert_eq!(server.deliver("one", "check_suite", &again), 202);
    let runs = || server.github.held().runs.len();
    server.wait("the check asked for again", Duration::from_secs(30), || {
        runs() == 2
    });
    std::thread::sleep(QUIET);
    assert_eq!(runs(), 2);
    assert_eq!(server.deliver("two", "check_suite", &again), 202);
    server.wait("another delivery", Duration::from_secs(30), || runs() == 3);
}

#[test]
fn server_github_08_accounts_that_are_not_on_the_app_get_no_check() {
    let server = Server::started();
    let head = server.fixture.reviewed.clone();
    server.wait_for(&head, "success", "Nothing judged");
    std::thread::sleep(QUIET);
    server.github.held().requests.clear();

    // a stranger's account, a repository the server does not hold, and one whose code comes from the mirror
    for (id, repository) in [
        ("s", "stranger/widget"),
        ("h", "acme/unheld"),
        ("m", MIRRORED),
    ] {
        assert_eq!(
            server.deliver(id, "check_suite", &asked_again(repository, &head)),
            202
        );
    }
    // and a write there is answered as anywhere
    let input = finding(2, 1, &head);
    server.act(MIRRORED, "findings.create", "reviewer", "rev", input);
    std::thread::sleep(QUIET);
    let asked: Vec<String> = server
        .github
        .held()
        .requests
        .iter()
        .map(|(_, call)| call.clone())
        .collect();
    assert!(asked.is_empty(), "{asked:?}");
}

#[test]
fn server_github_05_a_pull_request_no_webhook_spoke_of_is_found_by_the_next_request() {
    let server = Server::started();
    server.wait_for(&server.fixture.reviewed, "success", "Nothing judged");
    let head = server.fixture.push_code(
        &server.fixture.main,
        "pub fn sign_out() {}\n",
        "refs/pull/5/head",
    );
    server.github.held().pulls.push((5, head.clone()));
    server.link("changes.link", 5);
    let judged = || {
        server
            .github
            .check(&head)
            .is_some_and(|(_, title)| title.starts_with("Pass: ") || title.starts_with("Fail: "))
    };
    server.wait(
        "a verdict on pull request 5",
        Duration::from_secs(30),
        judged,
    );
}

/// A commit with only a note on top of `parent`, on the code host as pull request `number`: its id.
fn push_note(fixture: &Fixture, number: u64, parent: &str) -> String {
    push_head(fixture, number, parent, |work| {
        fs::write(work.join("notes.txt"), "words\n").unwrap();
        git(work, &["add", "-A"]);
        git(work, &["commit", "-q", "-m", "a note"]);
    })
}

/// `main` merged into `parent`, on the code host as pull request `number`: its id.
fn push_merge(fixture: &Fixture, number: u64, parent: &str) -> String {
    push_head(fixture, number, parent, |work| {
        git(work, &["merge", "-q", "--no-edit", "main"]);
    })
}

fn push_head(fixture: &Fixture, number: u64, parent: &str, make: impl FnOnce(&Path)) -> String {
    let work = fixture.work();
    git(&work, &["switch", "-q", "--detach", parent]);
    make(&work);
    let made = git(&work, &["rev-parse", "HEAD"]);
    git(&work, &["switch", "-q", "main"]);
    let host = fixture.host().display().to_string();
    git(
        &work,
        &[
            "push",
            "-q",
            &host,
            &format!("{made}:refs/pull/{number}/head"),
        ],
    );
    made
}

const UNLINKED: &str = "Fail: no open change is linked for 1 workflow trigger";

/// Pull request 1 changed `src/lib.rs` before its squash came to `main`, so only the merge base shows it.
#[test]
fn gate_unlinked_06_10_the_check_fails_until_a_linked_change_did_the_triggered_workflow() {
    let mut server = Server::prepare_with(ask_a_workflow);
    let head = server.fixture.reviewed.clone();
    let main = server.fixture.main.clone();
    server.github.held().bases.insert(1, main);
    server.start();
    server.wait_for(&head, "failure", UNLINKED);
    let said = server.github.held().runs[0]["output"]["summary"].to_string();
    for named in ["`product-code`", "canon changes link <change> --url"] {
        assert!(said.contains(named), "{said}");
    }
    assert!(!said.contains("src/lib.rs"), "{said}");

    server.link("changes.link", 1);
    server.wait_for(&head, "failure", "Fail: 1 problem in 1 change");
    let done = json!({"change": CHANGE, "workflow": "delivery@1.0.0", "step": "build", "workflowRole": "implementer"});
    server.act(REPOSITORY, "workflows.done", "implementer", "impl", done);
    server.wait_for(&head, "success", "Pass: 1 change");
}

#[test]
fn gate_unlinked_07_a_base_nobody_has_leaves_the_pull_request_unverifiable() {
    let mut server = Server::prepare_with(ask_a_workflow);
    let head = server.fixture.reviewed.clone();
    server.start();
    server.wait_for(&head, "action_required", "Unverifiable");
}

/// The base GitHub names is the first commit, and `src/lib.rs` came to the pull request with `main` alone.
#[test]
fn gate_unlinked_08_a_merge_of_the_default_branch_raises_nothing() {
    let mut server = Server::prepare_with(ask_a_workflow);
    let first = git(
        &server.fixture.work(),
        &["rev-list", "--max-parents=0", "main"],
    );
    let note = push_note(&server.fixture, 2, &first);
    let head = push_merge(&server.fixture, 2, &note);
    let mut held = server.github.held();
    held.pulls = vec![(2, head.clone())];
    held.bases.insert(2, first);
    drop(held);
    server.start();
    server.wait_for(&head, "success", "Nothing judged");
}

/// Its base is a commit the code host does not have, which nothing turns on.
#[test]
fn gate_unlinked_09_without_triggers_the_check_is_the_one_of_before() {
    let server = Server::started();
    let head = server.fixture.reviewed.clone();
    server.wait_for(&head, "success", "Nothing judged");
    assert_eq!(
        server.github.held().runs[0]["output"],
        json!({
            "title": "Nothing judged: no change is linked",
            "summary": "**Pull request #1**: nothing was judged. `canon changes link <change> <address of this pull request>` links a change, and the check runs again.\n\n",
        })
    );
    server.link("changes.link", 1);
    server.wait_for(&head, "success", "Pass: 1 change");
}

/// The pull request lies on another one, which changed `src/lib.rs`. The pause after four failures is 40 seconds, so only the
/// webhook brings the next look within 30.
#[test]
fn gate_unlinked_11_a_pull_request_with_another_base_is_judged_again() {
    let mut server = Server::prepare_with(ask_a_workflow);
    let main = server.fixture.main.clone();
    let below = server
        .fixture
        .push_code(&main, "pub fn sign_out() {}\n", "refs/heads/below");
    let head = push_note(&server.fixture, 4, &below);
    server.github.held().pulls = vec![(4, head.clone())];
    server.start();
    server.wait_for(&head, "action_required", "Unverifiable");
    server.wait("the fourth failure", Duration::from_mins(3), || {
        server.log().contains("\"failures\":4")
    });

    server.github.held().bases.insert(4, below);
    let edited = json!({"action": "edited", "repository": {"full_name": REPOSITORY}, "pull_request": {"number": 4},
        "changes": {"base": {"ref": {"from": "main"}, "sha": {"from": main}}}});
    assert_eq!(server.deliver("base", "pull_request", &edited), 202);
    server.wait("a look at the new base", Duration::from_secs(30), || {
        server
            .github
            .check(&head)
            .is_some_and(|(conclusion, _)| conclusion == "success")
    });
}

/// `main` changed `src/lib.rs` and was merged at once: the server's own reading of the branches comes once a minute.
#[test]
fn gate_unlinked_13_a_merge_of_what_came_to_the_default_branch_a_moment_ago_raises_nothing() {
    let mut server = Server::prepare_with(ask_a_workflow);
    let main = server.fixture.main.clone();
    let note = push_note(&server.fixture, 2, &main);
    let mut held = server.github.held();
    held.pulls = vec![(2, note.clone())];
    held.bases.insert(2, main);
    drop(held);
    server.start();
    server.wait_for(&note, "success", "Nothing judged");

    let work = server.fixture.work();
    fs::write(work.join("src/lib.rs"), "pub fn sign_out() {}\n").unwrap();
    git(
        &work,
        &["commit", "-q", "-a", "-m", "code of another pull request"],
    );
    let host = server.fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
    let head = push_merge(&server.fixture, 2, &note);
    server.github.held().pulls = vec![(2, head.clone())];
    assert_eq!(
        server.deliver("merged", "pull_request", &pull_request(2)),
        202
    );
    server.wait("a check of the merge", Duration::from_mins(1), || {
        server.github.check(&head).is_some()
    });
    let (conclusion, title) = server.github.check(&head).unwrap();
    assert_eq!(conclusion, "success", "{title}");
}

#[test]
fn gate_unlinked_15_one_pr_waiver_on_server_requires_and_scopes_to_pull_request() {
    let mut server = Server::prepare_with(ask_a_workflow);
    let head = server.fixture.reviewed.clone();
    let main = server.fixture.main.clone();
    server.github.held().bases.insert(1, main);
    server.start();
    server.link("changes.link", 1);

    // 1. Server mode refuses `--one-pr` without `--pull-request` (HTTP 422 INPUT_INVALID / MISSING_ARGUMENT).
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut refused = agent
        .post(&format!(
            "{}/repos/{REPOSITORY}/v2/workflows/waive",
            server.url
        ))
        .header("Authorization", &format!("Bearer {}", server.token))
        .header("Canon-Actor", "lead")
        .header("Canon-Session", "lead-1")
        .header("Canon-Role", "orchestrator")
        .send_json(json!({
            "change": CHANGE,
            "trigger": "product-code",
            "workflowRole": "lead",
            "rationale": "moves no screen",
            "onePr": true
        }))
        .unwrap();
    assert_eq!(refused.status(), 422);
    let refused_body: Value =
        serde_json::from_str(&refused.body_mut().read_to_string().unwrap()).unwrap();
    assert_eq!(
        refused_body["error"]["code"], "INPUT_INVALID",
        "{refused_body}"
    );
    assert_eq!(
        refused_body["error"]["reason"], "MISSING_ARGUMENT",
        "{refused_body}"
    );
    assert_eq!(
        refused_body["error"]["field"], "/pullRequest",
        "{refused_body}"
    );

    // 2. A `--one-pr --pull-request` waiver for PR #2 does NOT pass PR #1.
    server.act(
        REPOSITORY,
        "workflows.waive",
        "orchestrator",
        "lead",
        json!({
            "change": CHANGE,
            "trigger": "product-code",
            "workflowRole": "lead",
            "rationale": "moves no screen",
            "onePr": true,
            "pullRequest": format!("{REPOSITORY}#2")
        }),
    );
    server.wait_for(&head, "failure", "Fail: 1 problem in 1 change");

    // 3. A `--one-pr --pull-request` waiver for PR #1 passes PR #1 on the server.
    server.act(
        REPOSITORY,
        "workflows.waive",
        "orchestrator",
        "lead",
        json!({
            "change": CHANGE,
            "trigger": "product-code",
            "workflowRole": "lead",
            "rationale": "moves no screen",
            "onePr": true,
            "pullRequest": format!("{REPOSITORY}#1")
        }),
    );
    server.wait_for(&head, "success", "Pass: 1 change");
}

/// How far [`later`] is ahead of the system's clock.
static AHEAD: AtomicI64 = AtomicI64::new(0);

fn later() -> i64 {
    now() + AHEAD.load(Ordering::SeqCst)
}

/// One repository whose commits are all there and whose gate has nothing to judge: what stands around the checks when
/// only their clock is of interest.
struct Around;

impl Records for Around {
    fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
        Repository::parse(REPOSITORY).map(|repository| vec![repository])
    }

    fn read(
        &self,
        _: &Repository,
        _: &str,
        _: &mut dyn FnMut(&Folder<'_>),
    ) -> Result<u64, StoreError> {
        Err(StoreError::NotFound)
    }

    fn write(
        &self,
        _: &Repository,
        _: &str,
        _: &Writer<'_>,
        _: &str,
        _: &[Placed],
        _: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError> {
        Err(StoreError::NotFound)
    }
}

impl Code for Around {
    fn ensure(&self, _: &Repository, _: &str) -> Result<Found, StoreError> {
        Ok(Found::Found)
    }

    fn refresh(&self, _: &Repository) -> Result<(), StoreError> {
        Ok(())
    }

    fn tip(&self, _: &Repository) -> Result<Option<String>, StoreError> {
        Ok(None)
    }

    fn on_fetch(&self, _: &Arc<Works>) {}
}

impl Gate for Around {
    fn judge(&self, _: &Repository, input: Map<String, Value>) -> Result<Value, String> {
        Ok(json!({"data": {"verdict": "none", "commit": input["rev"]}}))
    }
}

/// Checks of what `github` lists, by `clock` and with `gate`, on a thread of their own; the folder has their settings.
fn checks_around(
    github: &Github,
    clock: Clock,
    gate: impl Gate + 'static,
) -> (tempfile::TempDir, Arc<App>) {
    let dir = tempfile::tempdir().unwrap();
    let nowhere = "http://127.0.0.1:1";
    let file = settings(dir.path(), nowhere, &github.url, nowhere);
    let config = Config::load(&file).unwrap();
    let app = Arc::new(App::new(&config, clock).unwrap());
    let checks = Checks::new(
        Arc::clone(&app),
        Arc::new(Around),
        Arc::new(Around),
        &config.url,
    );
    std::thread::spawn(move || checks.run(&gate));
    (dir, app)
}

/// Lets a pull request pass whose range begins at this commit.
struct Passing(String);

impl Gate for Passing {
    fn judge(&self, _: &Repository, input: Map<String, Value>) -> Result<Value, String> {
        let passes = input["diff"].as_str().unwrap().starts_with(&self.0);
        let verdict = if passes { "none" } else { "fail" };
        Ok(json!({"data": {"verdict": verdict, "commit": input["rev"]}}))
    }
}

/// How far [`half_an_hour_on`] is ahead of the system's clock.
static AHEAD_OF_THE_BASE: AtomicI64 = AtomicI64::new(0);

fn half_an_hour_on() -> i64 {
    now() + AHEAD_OF_THE_BASE.load(Ordering::SeqCst)
}

#[test]
fn gate_unlinked_14_another_base_no_webhook_spoke_of_is_seen_when_the_repository_is_read() {
    let head = "1".repeat(40);
    let (below, main) = ("2".repeat(40), "3".repeat(40));
    let github = Github::start(vec![(1, head.clone())]);
    github.held().bases.insert(1, below.clone());
    let _checks = checks_around(&github, half_an_hour_on, Passing(below));
    let wait_for = |wanted: &str| {
        let started = Instant::now();
        while github.check(&head).is_none_or(|(held, _)| held != wanted) {
            assert!(started.elapsed() < Duration::from_mins(1), "no {wanted}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    wait_for("success");
    github.held().bases.insert(1, main);
    AHEAD_OF_THE_BASE.store(31 * 60, Ordering::SeqCst);
    wait_for("failure");
}

#[test]
fn server_github_09_after_an_hour_the_token_is_new_and_a_silent_repository_is_read_again() {
    let (first, second) = ("1".repeat(40), "2".repeat(40));
    let github = Github::start(vec![(1, first.clone())]);
    let (_settings, app) = checks_around(&github, later, Around);
    let posted = |sha: &str| {
        let started = Instant::now();
        while github.check(sha).is_none() {
            assert!(
                started.elapsed() < Duration::from_mins(1),
                "no check on {sha}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    posted(&first);
    assert_eq!(github.held().tokens.len(), 1);

    // 55 minutes: the token holds for five more, and nothing was heard of the repository
    let mut held = github.held();
    held.pulls.push((6, second.clone()));
    held.ahead = 55 * 60;
    AHEAD.store(held.ahead, Ordering::SeqCst);
    drop(held);
    posted(&second);
    let held = github.held();
    assert_eq!(held.tokens.len(), 2);
    assert_eq!(held.refused, 0, "a token that had ended was sent");
    let shown = format!("{app:?}");
    assert!(
        !shown.contains(TOKEN),
        "the App's debug form shows the token"
    );
}

#[test]
fn server_github_06_a_check_github_does_not_take_is_posted_later_and_the_writer_does_not_wait() {
    let server = Server::started();
    let head = server.fixture.reviewed.clone();
    server.wait_for(&head, "success", "Nothing judged");
    server.github.held().write_failures = vec![(502, None), (403, Some(14))];
    let started = Instant::now();
    server.link("changes.link", 1);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    server.wait_for(&head, "success", "Pass: 1 change");

    // GitHub asked for 14 seconds, longer than the pause the server would make by itself, counted from its answer
    let held = server.github.held();
    let writes: Vec<usize> = (0..held.requests.len())
        .filter(|at| held.requests[*at].1.contains("PATCH "))
        .collect();
    let [.., limited, _] = writes.as_slice() else {
        panic!("{:?}", held.requests);
    };
    let pause = held.requests[limited + 1].0 - held.requests[*limited].0;
    assert!(pause >= SLOW + Duration::from_secs(14), "{pause:?}");
}

#[test]
fn server_github_07_the_manifest_names_the_address_the_server_takes_deliveries_at() {
    let server = Server::started();
    let report = server.once(&["github-app", "--name", "canon of acme"]);
    let manifest = &report["data"];
    assert!(!manifest.to_string().contains('<'), "{manifest}");
    assert_eq!(manifest["name"], "canon of acme");
    // GitHub installs an app on several accounts only when it is public
    assert_eq!(manifest["public"], true);
    let address = manifest["hook_attributes"]["url"].as_str().unwrap();
    // the webhook itself answers there: only it asks for a signature
    let answer = Server::agent().post(address).send_empty().unwrap();
    assert_eq!(answer.status().as_u16(), 401);
}

#[test]
fn server_github_10_a_link_to_another_repository_is_named_and_does_not_count() {
    let server = Server::started();
    let head = server.fixture.reviewed.clone();
    server.wait_for(&head, "success", "Nothing judged: no change");
    server.link_to("changes.link", "acme/former", 1);
    server.wait_for(&head, "success", "Nothing judged: the links are of another");
    let held = server.github.held();
    let summary = held.runs[0]["output"]["summary"].as_str().unwrap();
    let named = format!("{CHANGE}: acme/former#1");
    assert!(summary.contains(&named), "{summary}");
}

/// A second change of the fixture's subject, whose `touches` lists the code. The first change lists no path.
fn list_the_code(fixture: &Fixture) {
    let work = fixture.work();
    let made = json!({"id": "api", "subject": "sign-in", "title": "The API", "actor": "plan"});
    let (code, answer) = canon(&work, &[], "changes.create", "planner", "plan", &made);
    assert_eq!(code, 0, "{answer}");
    let brief = "---\ntouches: [\"src/**\"]\n---\n# The API\n\n## Intent\n\nWords.\n";
    fs::write(work.join(".canon/changes/api/brief.md"), brief).unwrap();
    git(&work, &["add", "-A"]);
    git(
        &work,
        &["commit", "-q", "-m", "canon: a change lists the code"],
    );
    let host = fixture.host().display().to_string();
    git(&work, &["push", "-q", &host, "main"]);
}

#[test]
fn gate_claims_09_the_check_names_who_was_asked_and_fails_until_they_did_the_steps() {
    let mut server = Server::prepare_with(|fixture| {
        ask_a_workflow(fixture);
        list_the_code(fixture);
    });
    let head = server.fixture.reviewed.clone();
    let main = server.fixture.main.clone();
    server.github.held().bases.insert(1, main);
    server.start();
    server.link("changes.link", 1);
    let url = format!("https://github.com/{REPOSITORY}/pull/1");
    let linked = json!({"id": "api", "url": url});
    server.act(REPOSITORY, "changes.link", "implementer", "impl", linked);
    server.wait_for(&head, "failure", "Fail: 1 problem in 2 changes");
    let said = server.github.held().runs.last().unwrap()["output"]["summary"].to_string();
    let claim = "`product-code`: asked of `api`; not of `sign-in-page`, whose `touches` names none";
    assert!(said.contains(claim), "{said}");
    assert!(!said.contains("src/lib.rs"), "{said}");

    let done = json!({"change": "api", "workflow": "delivery@1.0.0", "step": "build", "workflowRole": "implementer"});
    server.act(REPOSITORY, "workflows.done", "implementer", "impl", done);
    server.wait_for(&head, "success", "Pass: 2 changes");

    // The pull request gets code written after that answer: it cannot have seen it, so `api` leaves nobody out.
    let work = server.fixture.work();
    git(&work, &["switch", "-q", "--detach", "main"]);
    fs::write(work.join("src/lib.rs"), "pub fn sign_out() {}\n").unwrap();
    let written = ["--date", "2099-01-01T00:00:00Z"];
    let code = ["commit", "-q", "-a", "-m", "code the answer never saw"];
    git(&work, &[&code[..], &written].concat());
    let later = git(&work, &["rev-parse", "HEAD"]);
    git(&work, &["switch", "-q", "main"]);
    let host = server.fixture.host().display().to_string();
    let pull = format!("{later}:refs/pull/1/head");
    git(&work, &["push", "-q", "-f", &host, &pull]);
    let base = git(&work, &["rev-parse", "main"]);
    let mut held = server.github.held();
    held.pulls = vec![(1, later.clone())];
    held.bases.insert(1, base);
    drop(held);
    let delivered = server.deliver("later", "pull_request", &pull_request(1));
    assert_eq!(delivered, 202);
    server.wait_for(&later, "failure", "Fail: 1 problem in 2 changes");
    let said = server.github.held().runs.last().unwrap()["output"]["summary"].to_string();
    let claim = "asked of `api`, `sign-in-page`; answer older than the files, so `touches` not counted: `api`";
    assert!(said.contains(claim), "{said}");
}

#[derive(Default)]
struct ParallelGateState {
    widget_entered: bool,
    release_widget: bool,
    in_flight: BTreeMap<String, usize>,
    max_in_flight: BTreeMap<String, usize>,
}

struct ParallelGate {
    blocked_sha: String,
    state: Arc<(Mutex<ParallelGateState>, Condvar)>,
}

impl Gate for ParallelGate {
    fn judge(&self, repository: &Repository, input: Map<String, Value>) -> Result<Value, String> {
        let key = repository.to_string();
        let rev = input["rev"].as_str().unwrap_or_default().to_string();
        let (lock, cvar) = &*self.state;
        {
            let mut state = lock.lock().unwrap();
            let active = state.in_flight.entry(key.clone()).or_insert(0);
            *active += 1;
            let count = *active;
            let max = state.max_in_flight.entry(key.clone()).or_insert(0);
            if count > *max {
                *max = count;
            }
            if key == REPOSITORY && rev == self.blocked_sha {
                state.widget_entered = true;
                cvar.notify_all();
                let deadline = Instant::now() + Duration::from_secs(15);
                while !state.release_widget {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    assert!(
                        !remaining.is_zero(),
                        "blocked widget judge was never released"
                    );
                    state = cvar.wait_timeout(state, remaining).unwrap().0;
                }
            }
        }
        {
            let mut state = lock.lock().unwrap();
            if let Some(active) = state.in_flight.get_mut(&key) {
                *active -= 1;
            }
        }
        Ok(json!({"data": {"verdict": "none", "commit": rev}}))
    }
}

#[test]
fn checks_parallel_across_repositories_and_serialized_per_repository() {
    let head_a1 = "a".repeat(40);
    let head_a2 = "c".repeat(40);
    let head_b = "b".repeat(40);
    let other_name = "acme/other";
    let widget_repo = Repository::parse(REPOSITORY).unwrap();
    let other_repo = Repository::parse(other_name).unwrap();

    let github = Github::start(vec![(1, head_a1.clone())]);
    github
        .held()
        .extra_pulls
        .insert(other_name.to_string(), vec![(1, head_b.clone())]);

    let dir = tempfile::tempdir().unwrap();
    let nowhere = "http://127.0.0.1:1";
    let file = settings(dir.path(), nowhere, &github.url, nowhere);
    let config = Config::load(&file).unwrap();
    let app = Arc::new(App::new(&config, now).unwrap());
    let checks =
        Arc::new(Checks::new(app, Arc::new(Around), Arc::new(Around), &config.url).with_workers(2));
    let state = Arc::new((Mutex::new(ParallelGateState::default()), Condvar::new()));
    let gate = ParallelGate {
        blocked_sha: head_a1.clone(),
        state: Arc::clone(&state),
    };
    let runner = Arc::clone(&checks);
    std::thread::spawn(move || runner.run(&gate));

    // Wait until worker 1 is actively blocked inside `Gate::judge` for `acme/widget` PR #1.
    {
        let (lock, cvar) = &*state;
        let mut guard = lock.lock().unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !guard.widget_entered {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "widget PR #1 never entered judge");
            guard = cvar.wait_timeout(guard, remaining).unwrap().0;
        }
    }

    // Enqueue a task for a different repository AND a new PR for the blocked repository.
    github.held().pulls.push((2, head_a2.clone()));
    checks.heard(&other_repo, vec![Task::Pull(other_repo.clone(), 1)], false);
    checks.heard(
        &widget_repo,
        vec![Task::Pull(widget_repo.clone(), 2)],
        false,
    );

    // `acme/other` must complete and post its check run WHILE `acme/widget` is still blocked.
    let started = Instant::now();
    while github.check(&head_b).is_none() {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "other repository was starved by blocked widget repository"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        github.check(&head_a1).is_none(),
        "widget PR #1 should still be blocked in judge"
    );
    assert!(
        github.check(&head_a2).is_none(),
        "widget PR #2 must stay serialized behind widget PR #1"
    );

    // Release `acme/widget` PR #1 and confirm both widget PRs finish cleanly.
    let (lock, cvar) = &*state;
    lock.lock().unwrap().release_widget = true;
    cvar.notify_all();
    for sha in [&head_a1, &head_a2] {
        let started = Instant::now();
        while github.check(sha).is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "widget check never posted for {sha}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    let max_widget = state
        .0
        .lock()
        .unwrap()
        .max_in_flight
        .get(REPOSITORY)
        .copied()
        .unwrap_or(0);
    assert_eq!(
        max_widget, 1,
        "tasks for the same repository must never run concurrently"
    );
}

/// A repository of records alone, whose brought-in works declare their branches.
const BROUGHT: &str = "acme/records";

/// The delivery that tells pull request `number` of [`REPOSITORY`] was merged, its branch in `head`.
fn merged_pull(number: u64, head: &str) -> Value {
    json!({"action": "closed", "repository": {"full_name": "Acme/Widget"}, "pull_request": {
        "number": number, "merged": true, "merge_commit_sha": "0123456789abcdef0123456789abcdef01234567",
        "head": {"ref": "feat/line", "repo": {"full_name": head}}}})
}

/// A brought-in work that declares the branch `feat/line` of [`REPOSITORY`].
fn branched(id: &str) -> Value {
    json!({
        "id": id, "title": format!("The work {id}"), "openedAt": "2026-01-01T00:00:00Z",
        "forRepositories": [REPOSITORY], "branches": [format!("{REPOSITORY}:feat/line")]
    })
}

/// F1 and F2, over the network: the delivery is what tells a work of the merge, once however often
/// it arrives, and only a pull request's own repository can name one of its branches.
/// works.merged.01, works.merged.05, works.merged.11
#[test]
fn a_delivered_merge_is_noted_once_and_shows_on_the_works_of_its_pull_request() {
    let mut server = Server::prepare();
    server.bring_in(&[branched("w-branch")]);
    server.start();
    let work = |server: &Server| {
        let input = json!({"id": "w-branch"});
        server.act(BROUGHT, "works.get", "planner", "mia", input)
    };
    assert!(work(&server)["reconcileHint"].is_null());

    let merged = merged_pull(7, REPOSITORY);
    let logged = server.merge("merge-7", &merged);
    assert_eq!(logged["works"], 1, "{logged}");
    assert_eq!(logged["ids"], json!([format!("{BROUGHT}:w-branch")]), "{logged}");
    // the answer the server had kept is dropped
    let hint = work(&server)["reconcileHint"].clone();
    assert_eq!(hint.as_array().map(Vec::len), Some(1), "{hint}");
    assert_eq!(hint[0]["pullRequest"], format!("{REPOSITORY}#7"));
    assert_eq!(hint[0]["via"], json!(["branch"]));
    let list = server.act(BROUGHT, "works.list", "planner", "mia", json!({}));
    assert_eq!(list["works"][0]["reconcileHint"], hint);

    // GitHub sends the same merge again: nothing new, and the time it was first heard stays
    let again = server.merge("merge-7-again", &merged);
    assert!(again["works"].is_null(), "{again}");
    assert_eq!(work(&server)["reconcileHint"], hint);

    // a fork whose branch has the same name tells nothing of this repository's branch
    let logged = server.merge("merge-8", &merged_pull(8, "stranger/widget"));
    assert_eq!(logged["works"], 0, "{logged}");
    // nor does a delivery that does not say whose the branch is
    let mut unnamed = merged_pull(9, REPOSITORY);
    unnamed["pull_request"]["head"]["repo"] = Value::Null;
    let logged = server.merge("merge-9", &unnamed);
    assert_eq!(logged["works"], 0, "{logged}");
    assert_eq!(work(&server)["reconcileHint"], hint);
}

/// F1: a merge that could not be noted is said and dropped, and gives no hint.
/// works.merged.02
#[test]
fn a_merge_that_cannot_be_noted_is_logged_and_gives_no_hint() {
    let server = Server::started();
    let works = server.log.with_file_name("data").join("works.db");
    if works.is_file() {
        fs::remove_file(&works).unwrap();
    }
    fs::create_dir_all(&works).unwrap();

    let logged = server.merge("merge-7", &merged_pull(7, REPOSITORY));
    assert_eq!(logged["pullMerged"], 7, "{logged}");
    assert!(logged["error"].is_string(), "{logged}");
    assert!(logged["works"].is_null(), "{logged}");
}
