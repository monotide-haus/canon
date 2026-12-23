//! `canon remote get | check | login | logout | exchange`: what remote mode holds, whether it works, and the
//! credentials. `get`, `login` and `logout` send nothing; `check` and `exchange` call the server.

use std::io::Read as _;
use std::path::Path;
use std::time::Duration;

use canon_model::remote;
use canon_store::storage::RemoteConfig;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::copy::Copy;
use super::credentials::{self, Entry};
use super::server::{Auth, Server};
use super::Product;
use crate::cli_error::{refused, CliError};
use crate::json_out::Report;

/// The state of the local copy.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CopyState {
    /// The commit the copy has checked out; absent before the copy is made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// When the copy was last fetched, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    /// How many commits of its records branch the server had, at the last fetch, that the copy has not checked out.
    pub behind: usize,
    /// Whether the copy holds drafts (files changed by hand and not yet published).
    pub dirty: bool,
}

/// `remote.get`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteGetReport {
    /// Always `remote`.
    pub id: &'static str,
    /// `local` or `remote`.
    pub mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<String>,
    /// The product repository, `github.com/<owner>/<name>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// The records branch the copy has checked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_branch: Option<String>,
    /// The layout the copy's `canon-layout.json` names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<CopyState>,
    /// `none`, `valid` or `expired`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<&'static str>,
}

impl Report for RemoteGetReport {}

/// The state of the copy of `root`, `None` before it is made.
pub fn copy_state(root: &Path) -> Option<(CopyState, Option<String>, Option<u64>)> {
    if !Copy::exists(root) {
        return None;
    }
    let copy = Copy::new(root, None);
    let branch = copy.branch();
    let behind = branch
        .as_deref()
        .and_then(|branch| {
            copy.text(&[
                "rev-list",
                "--count",
                &format!("HEAD..refs/remotes/origin/{branch}"),
            ])
            .ok()
        })
        .and_then(|count| count.parse().ok())
        .unwrap_or(0);
    let layout = std::fs::read_to_string(copy.dir.join(remote::LAYOUT_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value["layout"].as_u64());
    let dirty = copy.drafts().is_ok_and(|drafts| !drafts.is_empty());
    Some((
        CopyState {
            head: copy.head(),
            fetched_at: copy.fetched_at(),
            behind,
            dirty,
        },
        branch,
        layout,
    ))
}

/// `canon remote get`: what remote mode holds, from canon.yaml, the copy and the credentials file; nothing is sent.
///
/// # Errors
/// What reading canon.yaml refuses with.
pub fn get(root: &Path) -> Result<RemoteGetReport, CliError> {
    let Some(settings) = super::settings(root)? else {
        return Ok(RemoteGetReport {
            id: "remote",
            mode: "local",
            url: None,
            git: None,
            product: None,
            records_branch: None,
            layout: None,
            copy: None,
            credential: None,
        });
    };
    let state = copy_state(root);
    let (copy, records_branch, layout) = match state {
        Some((copy, branch, layout)) => (Some(copy), branch, layout),
        None => (None, None, None),
    };
    let product = settings.product.clone().or_else(|| {
        super::product(root, None)
            .ok()
            .map(|product| format!("github.com/{}", product.path()))
    });
    Ok(RemoteGetReport {
        id: "remote",
        mode: "remote",
        credential: Some(credentials::state(&settings.url, chrono::Utc::now()).name()),
        url: Some(settings.url),
        git: settings.git,
        product,
        records_branch,
        layout,
        copy,
    })
}

/// One check of `remote check`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// `remote.check`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RemoteCheckReport {
    /// Always `remote`.
    pub id: &'static str,
    pub ok: bool,
    pub checks: Vec<Check>,
}

impl Report for RemoteCheckReport {}

fn check(name: &'static str, result: Result<String, String>) -> Check {
    match result {
        Ok(detail) => Check {
            name,
            ok: true,
            detail,
        },
        Err(detail) => Check {
            name,
            ok: false,
            detail,
        },
    }
}

/// `canon remote check`: the server and this canon read the same layout and surface, the records repository exists, the
/// credential can push to it, and its protection rules are in place.
///
/// # Errors
/// `REMOTE_MODE_REQUIRED`, `REMOTE_CREDENTIAL_REQUIRED`, `REMOTE_CREDENTIAL_EXPIRED`, `REMOTE_FORGE_UNSUPPORTED`.
/// Whether git's push service of the records repository at `url` takes `credential`: the request a `git push` starts with
/// (`info/refs?service=git-receive-pack`), which Forgejo refuses for a token that may not push. Needs no copy.
fn push_probe(url: &str, credential: &Entry) -> Result<String, CliError> {
    use base64::Engine as _;
    let basic = base64::engine::general_purpose::STANDARD
        .encode(format!("{}:x-oauth-basic", credential.token));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let probe = format!(
        "{}/info/refs?service=git-receive-pack",
        url.trim_end_matches('/')
    );
    match agent
        .get(&probe)
        .header("Authorization", &format!("Basic {basic}"))
        .call()
    {
        Ok(response) if response.status().as_u16() == 200 => {
            Ok(format!("{url} takes pushes with the credential"))
        }
        Ok(response) => Err(refused(
            "REMOTE_DENIED",
            format!(
                "{url} answered {} to a push with the credential",
                response.status().as_u16()
            ),
        )),
        Err(error) => Err(refused(
            "REMOTE_UNAVAILABLE",
            format!("{url} did not answer: {error}"),
        )),
    }
}

pub fn check_remote(root: &Path) -> Result<RemoteCheckReport, CliError> {
    let settings = super::require(root)?;
    let product = super::product(root, settings.product.as_deref())?;
    let credential = credentials::require(&settings.url)?;
    let server = Server::new(&settings.url, Duration::from_secs(10));
    let info = server.info();
    let mut checks = vec![check(
        "server",
        info.as_ref()
            .map(|info| {
                format!(
                    "canon-server {} on Forgejo {}",
                    info.version, info.forgejo_version
                )
            })
            .map_err(|e| e.message().to_string()),
    )];
    let copy_layout = copy_state(root).and_then(|(_, _, layout)| layout);
    checks.push(check(
        "layout",
        match (&info, copy_layout) {
            (Err(error), _) => Err(error.message().to_string()),
            (Ok(_), Some(layout)) if layout != u64::from(remote::LAYOUT) => Err(format!(
                "the copy is layout {layout}, this canon reads {}",
                remote::LAYOUT
            )),
            (Ok(info), _) => Ok(format!(
                "surface {}, layouts {:?}; this canon reads surface {} layout {}",
                info.surface,
                info.layouts,
                remote::SURFACE,
                remote::LAYOUT
            )),
        },
    ));
    let repository = server.repository(&product.id(), &credential.token);
    checks.push(check(
        "repository",
        repository
            .as_ref()
            .map(|repo| {
                format!(
                    "{} on {}, default branch {}",
                    product.path(),
                    repo["gitUrl"].as_str().unwrap_or_default(),
                    repo["defaultBranch"].as_str().unwrap_or_default()
                )
            })
            .map_err(|e| e.message().to_string()),
    ));
    let url = super::access::git_url(&settings, &product, &credential);
    checks.push(check(
        "push",
        url.and_then(|url| push_probe(&url, &credential))
            .map_err(|e| e.message().to_string()),
    ));
    checks.push(check(
        "protections",
        match &repository {
            Ok(repo) => {
                let missing: Vec<&str> = [
                    ("default", "the default branch takes pushes from the land account only"),
                    ("progress", "the progress branches take appends only"),
                    ("records", "every records branch takes appends only (the rule `**`)"),
                ]
                .into_iter()
                .filter(|(key, _)| repo["protections"][*key] != true)
                .map(|(_, rule)| rule)
                .collect();
                if missing.is_empty() {
                    Ok("the default branch takes pushes from the land account only, and every other records branch takes appends only".to_string())
                } else {
                    Err(format!("a protection rule is missing or changed: {}; an administrator of the records repository sets it in Forgejo (install.md, \"The protection rules\")", missing.join("; ")))
                }
            }
            Err(error) => Err(error.message().to_string()),
        },
    ));
    Ok(RemoteCheckReport {
        id: "remote",
        ok: checks.iter().all(|check| check.ok),
        checks,
    })
}

/// `remote.login`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RemoteLoginReport {
    /// The server URL.
    pub id: String,
    pub url: String,
    /// Always `token`.
    pub kind: &'static str,
}

impl Report for RemoteLoginReport {}

/// `canon remote login --url <server> --token-stdin`: keep the Forgejo token read from stdin for the server. Stdin is read
/// through atip's host, the one reader of canon's input; a terminal there is refused, never prompted.
///
/// # Errors
/// `INPUT_INVALID` for a terminal or an empty stdin, `WRITE_DENIED` when the credentials file cannot be written.
pub fn login(url: &str) -> Result<RemoteLoginReport, CliError> {
    use atip::input::Host as _;
    let key = credentials::server_url(url)?;
    let host = atip::input::Process;
    if host.stdin_is_terminal() {
        return Err(refused(
            "INPUT_INVALID",
            "`remote login` reads the token from stdin, and stdin is a terminal: pipe the token in",
        )
        .reason("INVALID_VALUE")
        .field("/tokenStdin"));
    }
    let mut token = String::new();
    host.stdin().read_to_string(&mut token).map_err(|e| {
        refused(
            "INPUT_INVALID",
            format!("cannot read the token from stdin: {e}"),
        )
        .reason("INVALID_VALUE")
        .field("/tokenStdin")
    })?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err(refused("INPUT_INVALID", "stdin held no token")
            .reason("INVALID_VALUE")
            .field("/tokenStdin"));
    }
    let entry = Entry {
        kind: "token".into(),
        token,
        account: None,
        repository: None,
        expires_at: None,
    };
    if credentials::get(&key).as_ref() == Some(&entry) {
        crate::json_out::mark_unchanged();
    } else {
        credentials::put(&key, entry).map_err(|e| credentials::write_error(&e))?;
    }
    Ok(RemoteLoginReport {
        id: key.clone(),
        url: key,
        kind: "token",
    })
}

/// `remote.logout`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RemoteLogoutReport {
    /// The server URL.
    pub id: String,
    /// Whether a credential was kept and is now removed.
    pub removed: bool,
}

impl Report for RemoteLogoutReport {}

/// `canon remote logout --url <server>`.
///
/// # Errors
/// `WRITE_DENIED` when the credentials file cannot be written.
pub fn logout(url: &str) -> Result<RemoteLogoutReport, CliError> {
    let key = credentials::server_url(url)?;
    let removed = credentials::remove(&key).map_err(|e| credentials::write_error(&e))?;
    if !removed {
        crate::json_out::mark_unchanged();
    }
    Ok(RemoteLogoutReport { id: key, removed })
}

/// `remote.exchange`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteExchangeReport {
    /// The server URL.
    pub id: String,
    /// Always `ci`.
    pub kind: &'static str,
    /// The Forgejo account the token belongs to.
    pub account: String,
    /// The records repository it is narrowed to, `<owner>:<name>`.
    pub repository: String,
    pub expires_at: String,
}

impl Report for RemoteExchangeReport {}

/// The GitHub Actions identity token for `audience`, from the two variables a job with `id-token: write` has.
///
/// # Errors
/// `REMOTE_CREDENTIAL_REQUIRED` outside such a job, `REMOTE_UNAVAILABLE` when GitHub does not answer.
fn github_identity(audience: &str) -> Result<String, CliError> {
    let (Some(url), Some(token)) = (
        std::env::var("ACTIONS_ID_TOKEN_REQUEST_URL")
            .ok()
            .filter(|v| !v.is_empty()),
        std::env::var("ACTIONS_ID_TOKEN_REQUEST_TOKEN")
            .ok()
            .filter(|v| !v.is_empty()),
    ) else {
        return Err(refused("REMOTE_CREDENTIAL_REQUIRED", "`--from-ci` reads a GitHub Actions identity token, and this job has none: ACTIONS_ID_TOKEN_REQUEST_URL and ACTIONS_ID_TOKEN_REQUEST_TOKEN are unset (the workflow needs `permissions: id-token: write`)"));
    };
    let separator = if url.contains('?') { '&' } else { '?' };
    let encoded: String = audience
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    let unavailable = |why: String| {
        refused(
            "REMOTE_UNAVAILABLE",
            format!("GitHub Actions did not give an identity token: {why}"),
        )
    };
    let mut response = agent
        .get(&format!("{url}{separator}audience={encoded}"))
        .header("Authorization", &format!("bearer {token}"))
        .call()
        .map_err(|e| unavailable(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| unavailable(e.to_string()))?;
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| value["value"].as_str().map(str::to_string))
        .filter(|_| status == 200)
        .ok_or_else(|| unavailable(format!("HTTP {status}")))
}

/// Exchange this job's identity token for a token narrowed to the records repository of `product`, and keep it.
///
/// # Errors
/// The server's refusal, `REMOTE_CREDENTIAL_REQUIRED`, `REMOTE_UNAVAILABLE`, `WRITE_DENIED`.
pub fn exchange_from_ci(settings: &RemoteConfig, product: &Product) -> Result<Entry, CliError> {
    let identity = github_identity(&settings.url)?;
    let server = Server::new(&settings.url, Duration::from_secs(30));
    server.info()?;
    let token = server.token(&product.id(), None, Auth::Bearer(&identity))?;
    let text = |name: &str| token[name].as_str().unwrap_or_default().to_string();
    let entry = Entry {
        kind: "ci".into(),
        token: text("token"),
        account: Some(text("account")),
        repository: Some(text("repository")),
        expires_at: Some(text("expiresAt")),
    };
    credentials::put(&settings.url, entry.clone()).map_err(|e| credentials::write_error(&e))?;
    Ok(entry)
}

/// `canon remote exchange --from-ci [--url <server>]`: needs no copy, so a fresh CI job runs it first.
///
/// # Errors
/// As [`exchange_from_ci`]; `REMOTE_MODE_REQUIRED` without `--url` in a local-mode repository.
pub fn exchange(root: &Path, url: Option<&str>) -> Result<RemoteExchangeReport, CliError> {
    let settings = match (url, super::settings(root)?) {
        (Some(url), Some(settings)) => RemoteConfig {
            url: credentials::server_url(url)?,
            ..settings
        },
        (Some(url), None) => RemoteConfig {
            url: credentials::server_url(url)?,
            git: None,
            product: None,
        },
        (None, Some(settings)) => settings,
        (None, None) => {
            return Err(refused(
                "REMOTE_MODE_REQUIRED",
                "this repository is in local mode and no --url names a canon server",
            ))
        }
    };
    let product = super::product(root, settings.product.as_deref())?;
    let entry = exchange_from_ci(&settings, &product)?;
    Ok(RemoteExchangeReport {
        id: credentials::key(&settings.url),
        kind: "ci",
        account: entry.account.unwrap_or_default(),
        repository: entry.repository.unwrap_or_default(),
        expires_at: entry.expires_at.unwrap_or_default(),
    })
}
