//! GitHub, as the app of this installation reaches it.
//!
//! - **Signing in.** The app proves itself with a token signed by its private key (RS256, valid for minutes) and gets an
//!   installation token per account, which GitHub ends after one hour. Tokens are kept in memory only and renewed before
//!   that hour is over. Id, key and webhook secret are files, read when they are used, so a new one needs no restart.
//! - **Accounts.** Only the owners the settings put on `github-app` have a place here. The app is public on GitHub, so a
//!   stranger can install it: nothing asks about such an account.
//! - **Limits.** GitHub's `Retry-After` and rate limit are kept per account: until they pass, a call fails here and is not
//!   sent (<https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api>).
//! - **Secrets.** No error, log line or `Debug` text holds one, and no address does.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::code::{Credential, Credentials};
use crate::config::{CodeSource, Config, GithubApp};
use crate::run::Repository;

const API: &str = "https://api.github.com";
const API_VERSION: &str = "2022-11-28";
/// How long one call may take.
const ANSWER: Duration = Duration::from_secs(10);
/// The largest answer read: a page of 100 pull requests with long texts.
const LARGEST: u64 = 32 * 1024 * 1024;
/// The app's own token starts this long ago, against a clock that runs behind, and ends this far ahead (GitHub takes at
/// most 10 minutes).
const APP_TOKEN: (i64, i64) = (60, 540);
/// How long before its end an installation token is renewed.
const RENEW_BEFORE: i64 = 600;
/// A token this close to its end is not handed out any more.
const LAST_USE: i64 = 60;
/// How long a failure to get a token is the answer to everyone who asks.
const FAILED_FOR: Duration = Duration::from_secs(5);
/// The pause after a rate limit that names none.
const UNNAMED_PAUSE: i64 = 60;

/// The time in unix seconds.
pub type Clock = fn() -> i64;

/// The system's clock. A debug build adds the seconds in the file `CANON_SERVER_TEST_CLOCK` names, so that a test moves
/// the time of the real server; a release build has no such variable.
pub fn system_clock() -> i64 {
    let now = chrono::Utc::now().timestamp();
    #[cfg(debug_assertions)]
    {
        let ahead = std::env::var_os("CANON_SERVER_TEST_CLOCK")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| text.trim().parse::<i64>().ok());
        if let Some(ahead) = ahead {
            return now + ahead;
        }
    }
    now
}

/// Where GitHub's API is; a debug build takes `CANON_SERVER_TEST_GITHUB_API` instead.
fn api() -> String {
    #[cfg(debug_assertions)]
    {
        if let Ok(test) = std::env::var("CANON_SERVER_TEST_GITHUB_API") {
            return test.trim_end_matches('/').to_string();
        }
    }
    API.to_string()
}

/// Why GitHub gave no answer that can be used. No text here holds a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    /// GitHub says there is no such thing, or hides it from the app.
    #[error("GitHub has no {0}, or the app may not see it")]
    NotThere(String),
    /// Nothing is to be sent for this account before then.
    #[error("GitHub's rate limit holds until {until} (unix seconds)")]
    Limited { until: i64 },
    /// No answer, or one of a server in trouble.
    #[error("GitHub gave no answer: {0}")]
    Unreachable(String),
    #[error("GitHub refused {what} with {status}: {said}")]
    Refused {
        what: String,
        status: u16,
        said: String,
    },
    /// The app's files are missing or wrong.
    #[error("the GitHub App is not set up: {0}")]
    Setup(String),
}

/// A text that must not be shown.
#[derive(Clone)]
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[secret]")
    }
}

#[derive(Debug, Clone)]
struct Token {
    secret: Secret,
    expires: i64,
}

/// What is known of the app's installation on one account.
#[derive(Debug, Default)]
struct Account {
    installation: Option<u64>,
    token: Option<Token>,
    failed: Option<(Instant, Trouble)>,
}

/// An account the app reads. The pause is apart from the token, so that asking for one never waits for the other.
#[derive(Debug, Default)]
struct Place {
    account: Mutex<Account>,
    paused_until: Mutex<i64>,
}

/// The head of an open pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub number: u64,
    pub sha: String,
}

/// A check run of this app as GitHub holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub id: u64,
    /// The mark the run was posted with.
    pub mark: String,
}

#[derive(Deserialize)]
struct PullAnswer {
    number: u64,
    state: String,
    head: HeadAnswer,
}

#[derive(Deserialize)]
struct HeadAnswer {
    sha: String,
}

#[derive(Deserialize)]
struct RunsAnswer {
    check_runs: Vec<RunAnswer>,
}

#[derive(Deserialize)]
struct RunAnswer {
    id: u64,
    external_id: Option<String>,
}

#[derive(Deserialize)]
struct InstallationAnswer {
    id: u64,
}

#[derive(Deserialize)]
struct TokenAnswer {
    token: String,
    expires_at: chrono::DateTime<chrono::Utc>,
}

/// One answer of GitHub with a status of success.
struct Reply {
    body: Vec<u8>,
    /// The address of the next page.
    next: Option<String>,
}

/// The GitHub App of this installation.
#[derive(Debug)]
pub struct App {
    api: String,
    files: GithubApp,
    /// By lowercase owner.
    places: BTreeMap<String, Place>,
    agent: ureq::Agent,
    clock: Clock,
}

impl App {
    /// The app of `config`, `None` when the settings name none. Nothing is read or asked yet, so a wrong key does not
    /// keep the server from starting.
    pub fn new(config: &Config, clock: Clock) -> Option<App> {
        let files = config.github_app.clone()?;
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(ANSWER))
            .http_status_as_error(false)
            .max_redirects(3)
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::SameHost)
            .user_agent(concat!("canon-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Some(App {
            api: api(),
            files,
            places: config
                .owners
                .iter()
                .filter(|owner| owner.code == CodeSource::GithubApp)
                .map(|owner| (owner.name.to_ascii_lowercase(), Place::default()))
                .collect(),
            agent,
            clock,
        })
    }

    /// Whether the settings put `owner` on the app.
    pub fn serves(&self, owner: &str) -> bool {
        self.places.contains_key(&owner.to_ascii_lowercase())
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// The webhook secret.
    ///
    /// # Errors
    /// [`Trouble::Setup`]: the file cannot be read or is empty. An empty secret would let anyone sign.
    pub fn webhook_secret(&self) -> Result<Vec<u8>, Trouble> {
        read(&self.files.webhook_secret_file).map(String::into_bytes)
    }

    fn place(&self, owner: &str) -> Result<&Place, Trouble> {
        self.places
            .get(&owner.to_ascii_lowercase())
            .ok_or_else(|| Trouble::Setup(format!("{owner} is not an owner the app reads")))
    }

    /// GitHub's number of the app, which is also how the app's own check runs are told from another app's.
    fn id(&self) -> Result<u64, Trouble> {
        let path = &self.files.app_id_file;
        read(path)?
            .parse()
            .map_err(|_cause| Trouble::Setup(format!("{} is not the app's number", path.display())))
    }

    /// The token the app proves itself with.
    fn signed(&self, now: i64) -> Result<String, Trouble> {
        let path = &self.files.private_key_file;
        let key = private_key(&read(path)?)
            .ok_or_else(|| Trouble::Setup(format!("{} is not an RSA key", path.display())))?;
        let base64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let head = base64.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = json!({
            "iat": now - APP_TOKEN.0,
            "exp": now + APP_TOKEN.1,
            "iss": self.id()?.to_string(),
        });
        let signed = format!("{head}.{}", base64.encode(claims.to_string()));
        let mut signature = vec![0; key.public().modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            signed.as_bytes(),
            &mut signature,
        )
        .map_err(|_cause| Trouble::Setup("the app's key does not sign".to_string()))?;
        Ok(format!("{signed}.{}", base64.encode(signature)))
    }

    /// An installation token for `owner`'s repositories that still holds for a while.
    fn token(&self, owner: &str) -> Result<Secret, Trouble> {
        let place = self.place(owner)?;
        let asked = Instant::now();
        let mut account = place.account.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.now();
        let held = account
            .token
            .clone()
            .filter(|held| now < held.expires - LAST_USE);
        if let Some(held) = &held {
            if now < held.expires - RENEW_BEFORE {
                return Ok(held.secret.clone());
            }
        }
        let trouble = match &account.failed {
            // whoever waited while GitHub was down, or comes right after, does not wait for it again
            Some((at, trouble)) if *at > asked || at.elapsed() < FAILED_FOR => trouble.clone(),
            _ => match self.renew(owner, place, &mut account, now) {
                Ok(token) => {
                    let secret = token.secret.clone();
                    account.token = Some(token);
                    account.failed = None;
                    return Ok(secret);
                }
                Err(trouble) => {
                    account.failed = Some((Instant::now(), trouble.clone()));
                    trouble
                }
            },
        };
        held.map(|held| held.secret).ok_or(trouble)
    }

    fn renew(
        &self,
        owner: &str,
        place: &Place,
        account: &mut Account,
        now: i64,
    ) -> Result<Token, Trouble> {
        let proof = Secret(self.signed(now)?);
        let make = |installation: u64| {
            let path = format!("/app/installations/{installation}/access_tokens");
            self.send(place, "POST", &path, &proof, Some(&json!({})))
        };
        let known = match account.installation {
            Some(installation) => match make(installation) {
                // the app was taken off the account and installed again
                Err(Trouble::NotThere(_)) => None,
                answer => Some(answer?),
            },
            None => None,
        };
        let reply = if let Some(reply) = known {
            reply
        } else {
            let installation = self.installation(owner, place, &proof)?;
            account.installation = Some(installation);
            make(installation)?
        };
        let made: TokenAnswer = parse(&reply.body, "an installation token")?;
        Ok(Token {
            secret: Secret(made.token),
            expires: made.expires_at.timestamp(),
        })
    }

    /// The app's installation on the organization `owner`, or on the person.
    fn installation(&self, owner: &str, place: &Place, proof: &Secret) -> Result<u64, Trouble> {
        let ask = |kind: &str| {
            let path = format!("/{kind}/{owner}/installation");
            self.send(place, "GET", &path, proof, None)
        };
        let reply = match ask("orgs") {
            Err(Trouble::NotThere(_)) => ask("users")?,
            answer => answer?,
        };
        parse::<InstallationAnswer>(&reply.body, "an installation").map(|found| found.id)
    }

    /// One call with the installation token of `repository`'s owner.
    fn call(
        &self,
        repository: &Repository,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Reply, Trouble> {
        let place = self.place(repository.owner())?;
        let token = self.token(repository.owner())?;
        let answer = self.send(place, method, path, &token, body);
        if matches!(answer, Err(Trouble::Refused { status: 401, .. })) {
            // GitHub ended the token early: the next call gets a new one
            place
                .account
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .token = None;
        }
        answer
    }

    fn send(
        &self,
        place: &Place,
        method: &'static str,
        path: &str,
        token: &Secret,
        body: Option<&Value>,
    ) -> Result<Reply, Trouble> {
        let paused = |until: Option<i64>| {
            let mut held = place
                .paused_until
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *held = until.unwrap_or(*held).max(*held);
            *held
        };
        let now = self.now();
        let until = paused(None);
        if now < until {
            return Err(Trouble::Limited { until });
        }
        let url = format!("{}{path}", self.api);
        let authorization = format!("Bearer {}", token.0);
        let result = match (method, body) {
            ("POST", Some(body)) => headed(self.agent.post(&url), &authorization).send_json(body),
            ("PATCH", Some(body)) => headed(self.agent.patch(&url), &authorization).send_json(body),
            _ => headed(self.agent.get(&url), &authorization).call(),
        };
        // the path without its query is enough to find the call
        let what = format!("{method} {}", path.split('?').next().unwrap_or_default());
        let unreachable = |why: String| Trouble::Unreachable(format!("{what}: {why}"));
        let mut response = result.map_err(|e| unreachable(e.to_string()))?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let number = |name: &str| header(name).and_then(|text| text.trim().parse::<i64>().ok());
        let retry_after = number("retry-after");
        let used_up = (number("x-ratelimit-remaining") == Some(0))
            .then(|| number("x-ratelimit-reset"))
            .flatten();
        let next = header("link").and_then(|links| next_page(&links, &self.api));
        let body = response
            .body_mut()
            .with_config()
            .limit(LARGEST)
            .read_to_vec()
            .map_err(|e| unreachable(e.to_string()))?;
        if (200..300).contains(&status) {
            // this was the last call of the hour
            paused(used_up);
            return Ok(Reply { body, next });
        }
        let said = said(&body);
        if matches!(status, 403 | 429) {
            let limited = retry_after
                .map(|seconds| now.saturating_add(seconds))
                .or(used_up)
                .or_else(|| {
                    (status == 429 || said.to_ascii_lowercase().contains("rate limit"))
                        .then_some(now + UNNAMED_PAUSE)
                });
            if let Some(until) = limited {
                return Err(Trouble::Limited {
                    until: paused(Some(until)),
                });
            }
        }
        Err(match status {
            404 | 410 => Trouble::NotThere(what),
            500.. => unreachable(format!("answered {status}")),
            _ => Trouble::Refused { what, status, said },
        })
    }

    /// The open pull requests of `repository` with their heads, the oldest first.
    ///
    /// # Errors
    /// [`Trouble`]; a list that was read in part is not returned.
    pub fn open_pulls(&self, repository: &Repository) -> Result<Vec<Head>, Trouble> {
        // oldest first: one opened meanwhile goes to the end and moves none to another page
        let mut page = Some(format!(
            "/repos/{repository}/pulls?state=open&sort=created&direction=asc&per_page=100"
        ));
        let mut found = Vec::new();
        while let Some(path) = page {
            let reply = self.call(repository, "GET", &path, None)?;
            for pull in parse::<Vec<PullAnswer>>(&reply.body, "a list of pull requests")? {
                found.push(head(pull)?);
            }
            page = reply.next;
        }
        Ok(found)
    }

    /// The head commit of the pull request `number`; `None` when it is not open any more.
    ///
    /// # Errors
    /// [`Trouble`].
    pub fn pull(&self, repository: &Repository, number: u64) -> Result<Option<Head>, Trouble> {
        let path = format!("/repos/{repository}/pulls/{number}");
        let reply = self.call(repository, "GET", &path, None)?;
        let pull: PullAnswer = parse(&reply.body, "a pull request")?;
        if pull.state == "open" {
            head(pull).map(Some)
        } else {
            Ok(None)
        }
    }

    /// The newest check run `name` this app posted on `sha`.
    ///
    /// # Errors
    /// [`Trouble`].
    pub fn check_run(
        &self,
        repository: &Repository,
        sha: &str,
        name: &str,
    ) -> Result<Option<Posted>, Trouble> {
        let path = format!(
            "/repos/{repository}/commits/{sha}/check-runs?check_name={name}&app_id={}&filter=latest",
            self.id()?
        );
        let reply = self.call(repository, "GET", &path, None)?;
        let runs: RunsAnswer = parse(&reply.body, "a list of check runs")?;
        let newest = runs.check_runs.into_iter().max_by_key(|run| run.id);
        Ok(newest.map(|run| Posted {
            id: run.id,
            mark: run.external_id.unwrap_or_default(),
        }))
    }

    /// Put `run` in the place of the check run `replaces`, or make a new one; the answer is its number.
    ///
    /// # Errors
    /// [`Trouble`]. After [`Trouble::Unreachable`] GitHub may have the run all the same.
    pub fn post_check_run(
        &self,
        repository: &Repository,
        replaces: Option<u64>,
        run: &Value,
    ) -> Result<u64, Trouble> {
        let runs = format!("/repos/{repository}/check-runs");
        let replaced = match replaces {
            Some(id) => {
                let path = format!("{runs}/{id}");
                match self.call(repository, "PATCH", &path, Some(run)) {
                    // GitHub deletes old runs
                    Err(Trouble::NotThere(_)) => None,
                    answer => Some(answer?),
                }
            }
            None => None,
        };
        let reply = match replaced {
            Some(reply) => reply,
            None => self.call(repository, "POST", &runs, Some(run))?,
        };
        parse::<RunAnswer>(&reply.body, "a check run").map(|posted| posted.id)
    }
}

impl Credentials for App {
    fn credential(&self, owner: &str) -> Result<Credential, String> {
        let token = self.token(owner).map_err(|trouble| trouble.to_string())?;
        Ok(Credential {
            username: "x-access-token".to_string(),
            secret: token.0,
        })
    }
}

fn headed<B>(request: ureq::RequestBuilder<B>, authorization: &str) -> ureq::RequestBuilder<B> {
    request
        .header("Authorization", authorization)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
}

/// The form the app is created from on GitHub, with the names of what each server has of its own.
const MANIFEST: &str = include_str!("../github-app.json");
/// GitHub takes no longer name.
const LONGEST_NAME: usize = 34;

/// The manifest of this server's app, called `name`: the address GitHub is to call is made of the settings the server
/// itself listens by, so the two cannot differ.
///
/// # Errors
/// The settings name no app, or GitHub would refuse the name.
pub fn manifest(config: &Config, name: &str) -> Result<Value, String> {
    let app = config
        .github_app
        .as_ref()
        .ok_or("the settings have no `githubApp`")?;
    if name.trim().is_empty() || name.chars().count() > LONGEST_NAME {
        return Err(format!(
            "the app's name needs 1 to {LONGEST_NAME} characters"
        ));
    }
    let webhook = format!("{}{}", config.url, app.webhook_path);
    let mut manifest = serde_json::from_str(MANIFEST).map_err(|e| e.to_string())?;
    fill(
        &mut manifest,
        &[
            ("CANON_APP_NAME", name),
            ("CANON_WEBHOOK_URL", &webhook),
            ("CANON_URL", &config.url),
        ],
    );
    Ok(manifest)
}

fn fill(value: &mut Value, places: &[(&str, &str)]) {
    match value {
        Value::String(text) => {
            if let Some((place, with)) = places.iter().find(|(place, _)| text.starts_with(place)) {
                *text = text.replacen(place, with, 1);
            }
        }
        Value::Object(members) => {
            for member in members.values_mut() {
                fill(member, places);
            }
        }
        _ => {}
    }
}

/// The text of a file of the app, trimmed.
fn read(path: &Path) -> Result<String, Trouble> {
    let text = std::fs::read_to_string(path)
        .map_err(|cause| Trouble::Setup(format!("cannot read {}: {cause}", path.display())))?;
    match text.trim() {
        "" => Err(Trouble::Setup(format!("{} is empty", path.display()))),
        text => Ok(text.to_string()),
    }
}

/// The key of a PEM text: PKCS#1, which GitHub hands out, or PKCS#8.
fn private_key(pem: &str) -> Option<RsaKeyPair> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(body)
        .ok()?;
    if pem.contains("BEGIN RSA PRIVATE KEY") {
        RsaKeyPair::from_der(&der).ok()
    } else {
        RsaKeyPair::from_pkcs8(&der).ok()
    }
}

/// The path of the page `rel="next"` of a `Link` header; an address on another host is none, because the token would go there.
fn next_page(links: &str, api: &str) -> Option<String> {
    links.split(',').find_map(|link| {
        let (address, rest) = link.trim().strip_prefix('<')?.split_once('>')?;
        let path = address.strip_prefix(api)?;
        (rest.contains("rel=\"next\"") && path.starts_with('/')).then(|| path.to_string())
    })
}

/// GitHub's own sentence about a refusal, cut to a line of the log.
fn said(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|answer| Some(answer.get("message")?.as_str()?.chars().take(200).collect()))
        .unwrap_or_default()
}

fn parse<T: DeserializeOwned>(body: &[u8], what: &str) -> Result<T, Trouble> {
    // serde's text can repeat a value of the answer, and one of them is a token
    serde_json::from_slice(body)
        .map_err(|_cause| Trouble::Unreachable(format!("the answer is not {what}")))
}

fn head(pull: PullAnswer) -> Result<Head, Trouble> {
    let sha = pull.head.sha;
    if is_sha(&sha) {
        Ok(Head {
            number: pull.number,
            sha,
        })
    } else {
        Err(Trouble::Unreachable(
            "a pull request's head is not a commit".to_string(),
        ))
    }
}

/// Whether `text` is a full commit id.
pub fn is_sha(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_next_page_on_another_host_is_not_followed() {
        let link = |host: &str| {
            format!("<{host}/x?page=1>; rel=\"prev\", <{host}/x?page=3>; rel=\"next\"")
        };
        assert_eq!(next_page(&link(API), API).as_deref(), Some("/x?page=3"));
        assert_eq!(next_page(&link("https://elsewhere.example"), API), None);
        assert_eq!(
            next_page(&link("https://api.github.com.evil.example"), API),
            None
        );
    }
}
