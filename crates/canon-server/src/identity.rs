//! Who is asking.
//!
//! | caller | proof | where | may |
//! |---|---|---|---|
//! | agent | a token of its host, stored hashed | `/repos/` | what its scope says, never a direct approval |
//! | person | the sign-on's ID token, in the header the settings name | `/web/` | read; approve when listed |
//! | CI | GitHub Actions' identity token | `/repos/` | read, add evidence and ask the gate, for its repository |
//!
//! A path takes only its own proof: a person's token sent to `/repos/`, where no `Origin` is checked, is refused.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use ring::rand::SecureRandom as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::{is_name, Approver, Config, SignOn};
use crate::errors::error;
use crate::oidc::{self, Expected, Keys, Rejected};
use crate::run::{Caller, Identify, Kind, Repositories, Repository};

/// How an agent token begins, which no JWT does.
const TOKEN_PREFIX: &str = "canon_";

/// Whether `path` is one of the web pages and their calls.
pub fn is_web(path: &str) -> bool {
    path.strip_prefix("/web")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
}

/// The value of the header `name`.
pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(held, _)| held.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

fn unauthenticated(reason: &'static str, message: impl Into<String>) -> atip::Error {
    error("AUTHENTICATION_REQUIRED", message).reason(reason)
}

fn refused(what: &str, rejected: Rejected) -> atip::Error {
    match rejected {
        Rejected::Expired => unauthenticated("EXPIRED", format!("{what} has expired")),
        Rejected::Invalid(why) => {
            unauthenticated("INVALID", format!("{what} does not verify: {why}"))
        }
        Rejected::Unavailable(why) => error("UPSTREAM_UNAVAILABLE", why),
    }
}

/// The callers this server knows. One per process: it keeps the issuers' keys.
#[derive(Debug)]
pub struct Identities {
    url: String,
    data: PathBuf,
    owners: Vec<String>,
    sign_on: Option<SignOn>,
    approvers: Vec<Approver>,
    github_actions: Option<String>,
    keys: Keys,
}

impl Identities {
    pub fn new(config: &Config) -> Identities {
        Identities {
            url: config.url.clone(),
            data: config.data.clone(),
            owners: config
                .owners
                .iter()
                .map(|owner| owner.name.clone())
                .collect(),
            sign_on: config.sign_on.clone(),
            approvers: config.approvers.clone(),
            github_actions: config.github_actions.clone(),
            keys: Keys::default(),
        }
    }

    /// The listed names of those who may approve, in the file's order.
    pub fn approver_names(&self) -> impl Iterator<Item = &str> {
        self.approvers.iter().map(|approver| approver.name.as_str())
    }

    /// The person of the sign-on header. The name is the listed one of their `sub`, else the `sub`; the e-mail header
    /// plays no part.
    fn person(&self, headers: &[(String, String)], now: i64) -> Result<Caller, atip::Error> {
        let Some(sign_on) = &self.sign_on else {
            return Err(unauthenticated("MISSING", "this server has no sign-on"));
        };
        let Some(value) = header(headers, &sign_on.header) else {
            return Err(unauthenticated(
                "MISSING",
                "the request has no sign-on token",
            ));
        };
        let token = value.strip_prefix("Bearer ").map_or(value, str::trim);
        let expected = Expected {
            issuer: &sign_on.issuer,
            audience: &sign_on.audience,
            jwks_url: sign_on.jwks_url.as_deref(),
        };
        let claims = oidc::verify(token, &expected, &self.keys, now)
            .map_err(|rejected| refused("the sign-on token", rejected))?;
        let sub = claims["sub"]
            .as_str()
            .filter(|sub| !sub.is_empty())
            .ok_or_else(|| unauthenticated("INVALID", "the sign-on token names no `sub`"))?;
        let listed = self.approvers.iter().find(|approver| approver.sub == sub);
        Ok(Caller {
            kind: Kind::Person,
            name: listed.map_or_else(|| sub.to_string(), |approver| approver.name.clone()),
            repositories: Repositories::All,
            may_approve: listed.is_some(),
            // the one thing a person writes
            may_write: listed.is_some(),
        })
    }

    /// An agent's token, or the identity token of a GitHub Actions job.
    fn machine(&self, headers: &[(String, String)], now: i64) -> Result<Caller, atip::Error> {
        let Some(token) = header(headers, "Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
        else {
            return Err(unauthenticated(
                "MISSING",
                "the request has no bearer token",
            ));
        };
        if token.starts_with(TOKEN_PREFIX) {
            return self.agent(token);
        }
        let Some(issuer) = &self.github_actions else {
            return Err(unauthenticated(
                "INVALID",
                "the token is not one of this server",
            ));
        };
        let expected = Expected {
            issuer,
            audience: &self.url,
            jwks_url: None,
        };
        let claims = oidc::verify(token, &expected, &self.keys, now)
            .map_err(|rejected| refused("the CI identity token", rejected))?;
        let repository = claims["repository"]
            .as_str()
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| unauthenticated("INVALID", "the token names no `repository`"))?;
        let owner = repository.split('/').next().unwrap_or_default();
        if !self.owners.iter().any(|served| served == owner) {
            return Err(error(
                "OWNER_DENIED",
                format!("this server does not serve the owner of {repository}"),
            )
            .reason("NOT_ALLOWED"));
        }
        Ok(Caller {
            kind: Kind::Ci,
            name: repository.clone(),
            repositories: Repositories::Named(vec![repository]),
            may_approve: false,
            // its evidence; the front refuses every other write of a CI identity
            may_write: true,
        })
    }

    fn agent(&self, token: &str) -> Result<Caller, atip::Error> {
        let digest = hashed(token);
        let held = read_tokens(&self.data).map_err(|why| {
            eprintln!("{}", json!({"event": "tokens", "error": why}));
            error("UPSTREAM_UNAVAILABLE", "the agent tokens cannot be read")
        })?;
        let Some(found) = held.into_iter().find(|held| held.sha256 == digest) else {
            return Err(unauthenticated(
                "INVALID",
                "the token is not one of this server",
            ));
        };
        Ok(Caller {
            kind: Kind::Agent,
            name: found.name,
            repositories: if found.repositories == [EVERY] {
                Repositories::All
            } else {
                Repositories::Named(found.repositories)
            },
            may_approve: false,
            may_write: !found.read_only,
        })
    }
}

impl Identify for Identities {
    /// The caller of a request for `path`, from the proof that path takes.
    fn identify(&self, path: &str, headers: &[(String, String)]) -> Result<Caller, atip::Error> {
        let now = chrono::Utc::now().timestamp();
        if is_web(path) {
            self.person(headers, now)
        } else {
            self.machine(headers, now)
        }
    }
}

/// One agent token as stored: never the token itself.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Token {
    name: String,
    sha256: String,
    /// `owner/name` and `owner/*`, or `*` alone.
    repositories: Vec<String>,
    read_only: bool,
    created_at: String,
}

/// The scope of a token that reaches every repository.
const EVERY: &str = "*";

/// The scope `list` names, comma separated: `owner/name`, `owner/*`, or `*` alone, of owners the server serves.
fn scope(config: &Config, list: &str) -> Result<Vec<String>, String> {
    let entries: Vec<String> = list
        .split(',')
        .map(|entry| entry.trim().to_ascii_lowercase())
        .filter(|entry| !entry.is_empty())
        .collect();
    if entries.is_empty() {
        return Err("--repositories names none".to_string());
    }
    if entries == [EVERY] {
        return Ok(entries);
    }
    for entry in &entries {
        let Some((owner, name)) = entry
            .split_once('/')
            .filter(|(_, name)| *name == EVERY || Repository::parse(entry).is_ok())
        else {
            return Err(format!(
                "`{entry}` is not `owner/name` or `owner/*`; `*` stands alone"
            ));
        };
        if !config.serves(owner) {
            return Err(format!(
                "`{owner}` of `{owner}/{name}` is not an owner in the server's settings"
            ));
        }
    }
    Ok(entries)
}

fn hashed(token: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, token.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

const TOKENS: &str = "tokens.json";

fn read_tokens(data: &Path) -> Result<Vec<Token>, String> {
    let path = data.join(TOKENS);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("{} does not read: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Held while the tokens are read and written back, so that of two commands neither undoes the other.
fn lock_tokens(data: &Path) -> Result<File, String> {
    std::fs::create_dir_all(data).map_err(|e| format!("cannot create {}: {e}", data.display()))?;
    let path = data.join("tokens.lock");
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    file.lock()
        .map_err(|e| format!("cannot lock {}: {e}", path.display()))?;
    Ok(file)
}

/// Replace the file in one step: a request reads the old list or the new one.
fn write_tokens(data: &Path, tokens: &[Token]) -> Result<(), String> {
    let path = data.join(TOKENS);
    let next = data.join("tokens.json.next");
    let bytes = serde_json::to_vec_pretty(tokens).map_err(|e| e.to_string())?;
    std::fs::write(&next, bytes).map_err(|e| format!("cannot write {}: {e}", next.display()))?;
    std::fs::rename(&next, &path).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// `canon-server tokens <create|list|revoke> [--name <host>] [--repositories <list>] [--read-only]`. `create` needs a
/// name and a scope, and answers the token, this once.
///
/// # Errors
/// An unknown action, a missing or wrong name or scope, or a file that cannot be read or written.
pub fn tokens_command(
    config: &Config,
    action: &str,
    name: Option<&str>,
    repositories: Option<&str>,
    read_only: bool,
) -> Result<Value, String> {
    let named = || match name {
        Some(name) if is_name(name) => Ok(name),
        Some(name) => Err(format!(
            "`{name}` is not a token name: use letters, digits, `-`, `_` and `.`"
        )),
        None => Err(format!("tokens {action} needs --name <host>")),
    };
    match action {
        "list" => {
            let tokens: Vec<Value> = read_tokens(&config.data)?
                .into_iter()
                .map(|token| {
                    json!({
                        "name": token.name,
                        "repositories": token.repositories,
                        "readOnly": token.read_only,
                        "createdAt": token.created_at,
                    })
                })
                .collect();
            Ok(json!({"tokens": tokens}))
        }
        "create" => {
            let name = named()?;
            let repositories = scope(
                config,
                repositories.ok_or(
                    "tokens create needs --repositories <list>: `owner/name` and `owner/*`, comma separated, or `*`",
                )?,
            )?;
            let _lock = lock_tokens(&config.data)?;
            let mut tokens = read_tokens(&config.data)?;
            if tokens.iter().any(|held| held.name == name) {
                return Err(format!(
                    "`{name}` already has a token: run `tokens revoke --name {name}` first"
                ));
            }
            let mut secret = [0_u8; 32];
            ring::rand::SystemRandom::new()
                .fill(&mut secret)
                .map_err(|_unspecified| "the system gives no random bytes".to_string())?;
            let token = format!(
                "{TOKEN_PREFIX}{}",
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret)
            );
            tokens.push(Token {
                name: name.to_string(),
                sha256: hashed(&token),
                repositories: repositories.clone(),
                read_only,
                created_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            });
            write_tokens(&config.data, &tokens)?;
            Ok(
                json!({"name": name, "repositories": repositories, "readOnly": read_only, "token": token}),
            )
        }
        "revoke" => {
            let name = named()?;
            let _lock = lock_tokens(&config.data)?;
            let mut tokens = read_tokens(&config.data)?;
            let before = tokens.len();
            tokens.retain(|held| held.name != name);
            if tokens.len() == before {
                return Err(format!("`{name}` has no token"));
            }
            write_tokens(&config.data, &tokens)?;
            Ok(json!({"revoked": name}))
        }
        other => Err(format!("`{other}` is not create, list or revoke")),
    }
}
