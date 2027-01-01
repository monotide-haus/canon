//! The server's settings file (YAML), one file for the chart and the compose setup:
//!
//! ```yaml
//! url: https://canon.example.com   # the server's own address: the `Origin` of an approval, the audience of CI tokens
//! data: /var/lib/canon             # repository folders, uploads, agent tokens
//! uploads: {maxMib: 25}            # how large one file a client sends may be (this is the default)
//! canon: canon                     # the canon binary (default `canon`, found on PATH)
//! web: /usr/share/canon/web        # the built web pages (this is the default)
//! backup: {dir: /var/backup/canon} # hourly bundles; absent: none
//! repositories:                    # optional: those that are not as their owner's others
//!   - {name: acme/work, code: none}
//! owners:                          # the owners served, each with its code source
//!   - {name: acme, code: github-app}
//!   - {name: widgets, code: mirror}
//! githubApp:                       # with an owner on `github-app`
//!   appIdFile: /etc/canon/github/app-id
//!   privateKeyFile: /etc/canon/github/private-key.pem
//!   webhookSecretFile: /etc/canon/github/webhook-secret
//!   webhookPath: /webhooks/github   # the default
//!   apiUrl: https://api.github.com  # the default; GitHub Enterprise has its own
//!   gitUrl: https://github.com      # the default
//! mirror:                          # with an owner on `mirror`
//!   url: https://git.example.com
//!   usernameFile: /etc/canon/mirror/username
//!   tokenFile: /etc/canon/mirror/token
//! records:                         # a git host that keeps the records of these repositories; absent: this server does
//!   url: https://git.example.com/canon/{owner}-{name}.git   # an address of its own for each, not the product's
//!   usernameFile: /etc/canon/records/username
//!   tokenFile: /etc/canon/records/token
//!   repositories: [acme/widget]    # every other repository keeps its records in `data` alone
//! archive:                         # a DuckLake that takes superseded evidence; absent: it stays in the records
//!   catalogFile: /etc/canon/archive/catalog       # the address of its Postgres, `host=... dbname=... user=... password=...`
//!   dataPath: s3://records-archive/
//!   accessKeyIdFile: /etc/canon/archive/access-key-id
//!   secretAccessKeyFile: /etc/canon/archive/secret-access-key
//!   endpoint: https://s3.example.com             # default: AWS
//!   region: us-east-1                            # the default
//!   keepDays: 30                                 # how long superseded evidence stays (this is the default)
//!   duckdb: /usr/lib/canon/duckdb                # the folder of DuckDB and its extensions (this is the default)
//! signOn:                          # the single sign-on in front of `/web/`; absent: no web pages
//!   header: X-Id-Token             # the request header that carries the ID token
//!   emailHeader: X-Auth-Email      # shown on the page, never trusted
//!   issuer: https://id.example.com
//!   audience: canon
//!   jwksUrl: https://id.example.com/jwks.json   # default: found from the issuer's discovery document
//! approversFile: /etc/canon/approvers           # who may approve: `name=sub`, comma or newline separated
//! vault:                           # read-only Vault catalog index for `/web/api/vault/research`; absent: disabled
//!   indexUrl: http://vault.example.internal:8790/v1/vault/catalog-index
//!   timeoutMs: 3000                # default 3000 (1..=30000)
//! actuals:                         # read-only ClickHouse actuals reader for `works.close`; absent: disabled
//!   clickhouseUrl: http://clickhouse.example.internal:8123
//!   username: canon_actuals
//!   passwordFile: /etc/canon/actuals/password
//!   table: llm_usage.gateway_requests   # default
//!   timeoutMs: 5000                # default 5000 (1..=20000)
//! githubActions: true              # accept GitHub Actions' identity token for the job's own repository
//! githubActionsIssuer: https://token.actions.githubusercontent.com   # the default; GitHub Enterprise has its own
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_model::server::{UPLOAD_MAX_MIB, is_private_address};
use serde::Deserialize;

use crate::identity;
use crate::run::Repository;

/// Why the settings file cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read the settings file {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not a settings file: {source}")]
    Parse {
        path: String,
        source: serde_yaml::Error,
    },
    #[error("{path}: `{field}` {problem}")]
    Invalid {
        path: String,
        field: String,
        problem: String,
    },
}

/// Where an owner's code comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodeSource {
    GithubApp,
    Mirror,
}

/// A repository that is set up on its own, and not as its owner's others.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenRepository {
    name: String,
    /// The one thing there is to say of it.
    #[serde(rename = "code")]
    _code: WithoutCode,
}

#[derive(Debug, Deserialize)]
enum WithoutCode {
    #[serde(rename = "none")]
    None,
}

/// The repositories without code, or what is wrong with the entry of that number.
fn without_code(
    written: &[WrittenRepository],
    owners: &[Owner],
) -> Result<Vec<Repository>, (usize, &'static str)> {
    let mut named = Vec::new();
    for (index, entry) in written.iter().enumerate() {
        let repository = Repository::parse(&entry.name)
            .map_err(|_problem| (index, "has a name that is not `<owner>/<name>`"))?;
        if !owners.iter().any(|owner| owner.name == repository.owner()) {
            return Err((
                index,
                "names a repository whose owner is not under `owners`",
            ));
        }
        if named.contains(&repository) {
            return Err((index, "names a repository a second time"));
        }
        named.push(repository);
    }
    Ok(named)
}

/// One owner the server serves. The name is lowercase.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub name: String,
    pub code: CodeSource,
}

/// The GitHub App of this installation.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GithubApp {
    pub app_id_file: PathBuf,
    pub private_key_file: PathBuf,
    pub webhook_secret_file: PathBuf,
    #[serde(default = "webhook_path")]
    pub webhook_path: String,
    /// The REST API of the GitHub the app is installed on, without a trailing `/`.
    #[serde(default = "api_url")]
    pub api_url: String,
    /// Where its repositories are fetched from, without a trailing `/`.
    #[serde(default = "git_url")]
    pub git_url: String,
}

fn webhook_path() -> String {
    "/webhooks/github".to_string()
}

fn api_url() -> String {
    "https://api.github.com".to_string()
}

fn git_url() -> String {
    "https://github.com".to_string()
}

/// The git mirror code is fetched from.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mirror {
    pub url: String,
    pub username_file: PathBuf,
    pub token_file: PathBuf,
}

/// The git host that keeps records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordsHost {
    /// With `{owner}` and `{name}`.
    pub url: String,
    pub username_file: PathBuf,
    pub token_file: PathBuf,
    /// The repositories whose records it keeps.
    pub repositories: Vec<Repository>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WrittenRecords {
    url: String,
    username_file: PathBuf,
    token_file: PathBuf,
    repositories: Vec<String>,
}

/// The settings of the records' host; the key of them that is wrong, and what is wrong with it.
fn records_host(
    written: WrittenRecords,
    owners: &[Owner],
) -> Result<RecordsHost, (String, String)> {
    let wrong = |field: &str, problem: &str| (format!("records.{field}"), problem.to_string());
    if !is_http_url(&written.url) || written.url.contains(['?', '#']) {
        return Err(wrong(
            "url",
            "is not an http(s) URL without user information or query",
        ));
    }
    if ["{owner}", "{name}"]
        .iter()
        .any(|part| !written.url.contains(part))
    {
        return Err(wrong(
            "url",
            "needs `{owner}` and `{name}`: each repository has an address of its own",
        ));
    }
    let mut repositories = Vec::new();
    for name in &written.repositories {
        let repository = Repository::parse(name).map_err(|_problem| {
            wrong(
                "repositories",
                &format!("names {name}, which is not `<owner>/<name>`"),
            )
        })?;
        if !owners.iter().any(|owner| owner.name == repository.owner()) {
            return Err(wrong(
                "repositories",
                &format!("names {name}, whose owner is not under `owners`"),
            ));
        }
        repositories.push(repository);
    }
    if repositories.is_empty() {
        return Err(wrong("repositories", "names no repository"));
    }
    Ok(RecordsHost {
        url: written.url,
        username_file: written.username_file,
        token_file: written.token_file,
        repositories,
    })
}

/// The DuckLake that takes old evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    /// Holds the address of the catalogue, a Postgres database, as `libpq` takes it.
    pub catalog_file: PathBuf,
    /// `s3://<bucket>/` or a folder in it, with the `/` at its end.
    pub data_path: String,
    pub access_key_id_file: PathBuf,
    pub secret_access_key_file: PathBuf,
    /// The S3 store, `None` for AWS.
    pub endpoint: Option<String>,
    pub region: String,
    /// How many days a file stays after its last record was superseded.
    pub keep_days: u32,
    /// Where `duckdb` and its extensions are.
    pub duckdb: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WrittenArchive {
    catalog_file: PathBuf,
    data_path: String,
    access_key_id_file: PathBuf,
    secret_access_key_file: PathBuf,
    #[serde(default)]
    endpoint: Option<String>,
    #[serde(default)]
    region: Option<String>,
    #[serde(default)]
    keep_days: Option<u32>,
    #[serde(default)]
    duckdb: Option<PathBuf>,
}

/// The settings of the lake; the key of them that is wrong, and what is wrong with it.
fn archive(written: WrittenArchive) -> Result<Archive, (&'static str, &'static str)> {
    let mut data_path = written.data_path;
    let is_plain = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b))
    };
    if !data_path
        .strip_prefix("s3://")
        .is_some_and(|rest| !rest.starts_with('/') && is_plain(rest))
    {
        return Err((
            "archive.dataPath",
            "is not an address such as `s3://records-archive/`",
        ));
    }
    if !data_path.ends_with('/') {
        data_path.push('/');
    }
    let mut endpoint = written.endpoint;
    if let Some(url) = &mut endpoint {
        url.truncate(url.trim_end_matches('/').len());
        let has_path = url
            .split_once("://")
            .is_some_and(|(_, rest)| rest.contains(['/', '?', '#']));
        if !is_http_url(url) || has_path {
            return Err((
                "archive.endpoint",
                "is not an http(s) address without user information or path",
            ));
        }
    }
    let region = written.region.unwrap_or_else(|| "us-east-1".to_string());
    if !is_plain(&region) {
        return Err(("archive.region", "is not a region"));
    }
    Ok(Archive {
        catalog_file: written.catalog_file,
        data_path,
        access_key_id_file: written.access_key_id_file,
        secret_access_key_file: written.secret_access_key_file,
        endpoint,
        region,
        keep_days: written.keep_days.unwrap_or(30),
        duckdb: written.duckdb.unwrap_or_else(|| PathBuf::from(DUCKDB)),
    })
}

/// The single sign-on in front of the web pages.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignOn {
    /// The request header that carries the ID token.
    pub header: String,
    /// The request header with the person's e-mail address, shown and never trusted.
    #[serde(default)]
    pub email_header: Option<String>,
    pub issuer: String,
    pub audience: String,
    #[serde(default)]
    pub jwks_url: Option<String>,
}

/// An issuer whose machines' identity tokens are taken, and which of its machines.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkloadIssuer {
    /// The tokens' `iss`, exactly.
    pub issuer: String,
    /// Where its keys are.
    pub jwks_url: String,
    /// A file with the bearer token the keys are read with.
    #[serde(default)]
    pub token_file: Option<PathBuf>,
    /// A file with the certificate authorities trusted for `jwks_url`, in PEM.
    #[serde(default)]
    pub ca_file: Option<PathBuf>,
    pub allow: Vec<Allowed>,
}

/// The repositories the pods of one namespace reach.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowed {
    pub namespace: String,
    /// `<owner>/<name>`, lowercase.
    pub repositories: Vec<String>,
}

/// One person who may approve: the name an approval records, and the `sub` of the sign-on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approver {
    pub name: String,
    pub sub: String,
}

/// Read-only Vault catalog index endpoint queried live by `/web/api/vault/research` (0.79).
/// Nothing is copied into canon's own store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultConfig {
    pub index_url: String,
    pub timeout_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WrittenVault {
    index_url: String,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

const VAULT_DEFAULT_TIMEOUT_MS: u64 = 3_000;
const VAULT_MAX_TIMEOUT_MS: u64 = 30_000;

/// Read-only ClickHouse endpoint queried on `works.close` to populate measured active duration and
/// token counts automatically. Absent: disabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActualsConfig {
    pub clickhouse_url: String,
    pub username: String,
    pub password_file: PathBuf,
    pub table: String,
    pub timeout_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WrittenActuals {
    clickhouse_url: String,
    username: String,
    password_file: PathBuf,
    #[serde(default)]
    table: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

const ACTUALS_DEFAULT_TABLE: &str = "llm_usage.gateway_requests";
const ACTUALS_DEFAULT_TIMEOUT_MS: u64 = 5_000;
const ACTUALS_MAX_TIMEOUT_MS: u64 = 20_000;

fn is_sql_table_identifier(name: &str) -> bool {
    let mut parts = name.split('.');
    let valid_ident = |seg: &str| {
        let mut bytes = seg.bytes();
        bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
            && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    match (parts.next(), parts.next(), parts.next()) {
        (Some(a), None, None) => valid_ident(a),
        (Some(a), Some(b), None) => valid_ident(a) && valid_ident(b),
        _ => false,
    }
}

fn actuals_config(written: WrittenActuals) -> Result<ActualsConfig, (&'static str, &'static str)> {
    let mut url = written.clickhouse_url.trim().to_string();
    url.truncate(url.trim_end_matches('/').len());
    if !is_http_url(&url) || url.contains(['?', '#']) {
        return Err((
            "actuals.clickhouseUrl",
            "is not an http(s) URL without user information or query",
        ));
    }
    let username = written.username.trim().to_string();
    if username.is_empty() || username.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err((
            "actuals.username",
            "must be non-empty and contain no control characters",
        ));
    }
    if written.password_file.as_os_str().is_empty() {
        return Err(("actuals.passwordFile", "is empty"));
    }
    let table = written
        .table
        .as_deref()
        .map_or(ACTUALS_DEFAULT_TABLE, str::trim)
        .to_string();
    if !is_sql_table_identifier(&table) {
        return Err((
            "actuals.table",
            "must be a SQL table identifier (`table` or `database.table`)",
        ));
    }
    let timeout_ms = written.timeout_ms.unwrap_or(ACTUALS_DEFAULT_TIMEOUT_MS);
    if timeout_ms == 0 || timeout_ms > ACTUALS_MAX_TIMEOUT_MS {
        return Err((
            "actuals.timeoutMs",
            "must be between 1 and 20000 milliseconds",
        ));
    }
    Ok(ActualsConfig {
        clickhouse_url: url,
        username,
        password_file: written.password_file,
        table,
        timeout_ms,
    })
}

fn vault_config(written: WrittenVault) -> Result<VaultConfig, (&'static str, &'static str)> {
    let url = written.index_url.trim().to_string();
    if !is_http_url(&url) {
        return Err((
            "vault.indexUrl",
            "is not an http(s) URL without user information",
        ));
    }
    let timeout_ms = written.timeout_ms.unwrap_or(VAULT_DEFAULT_TIMEOUT_MS);
    if timeout_ms == 0 || timeout_ms > VAULT_MAX_TIMEOUT_MS {
        return Err((
            "vault.timeoutMs",
            "must be between 1 and 30000 milliseconds",
        ));
    }
    Ok(VaultConfig {
        index_url: url,
        timeout_ms,
    })
}

/// Live directive text assembly and webhook automation settings (0.82.1).
/// Verbatim directive text is never stored locally; when `text_source_url` is set, read endpoints
/// fetch text live in batches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectivesConfig {
    pub text_source_url: Option<String>,
    pub token_header: String,
    pub token_prefix: String,
    pub token_file: Option<PathBuf>,
    pub headers: BTreeMap<String, String>,
    pub timeout_ms: u64,
    pub repository: Option<Repository>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WrittenDirectives {
    #[serde(default)]
    text_source_url: Option<String>,
    #[serde(default)]
    token_header: Option<String>,
    #[serde(default)]
    token_prefix: Option<String>,
    #[serde(default)]
    token_file: Option<PathBuf>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    repository: Option<String>,
}

const DIRECTIVES_DEFAULT_TIMEOUT_MS: u64 = 3_000;
const DIRECTIVES_MAX_TIMEOUT_MS: u64 = 30_000;

fn directives_config(
    written: WrittenDirectives,
    owners: &[Owner],
) -> Result<DirectivesConfig, (String, String)> {
    let wrong = |field: &str, problem: &str| (format!("directives.{field}"), problem.to_string());
    let text_source_url = match written.text_source_url {
        Some(raw) => {
            let url = raw.trim().to_string();
            if !is_http_url(&url) {
                return Err(wrong(
                    "textSourceUrl",
                    "is not an http(s) URL without user information",
                ));
            }
            Some(url)
        }
        None => None,
    };
    let token_header = written
        .token_header
        .unwrap_or_else(|| "Authorization".to_string());
    if !is_header_name(&token_header) {
        return Err(wrong("tokenHeader", "is not a header name"));
    }
    let token_prefix = written.token_prefix.unwrap_or_else(|| {
        if token_header.eq_ignore_ascii_case("Authorization") {
            "Bearer ".to_string()
        } else {
            String::new()
        }
    });
    if token_prefix.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(wrong(
            "tokenPrefix",
            "must not contain control characters or newlines",
        ));
    }
    for (name, value) in &written.headers {
        if !is_header_name(name) {
            return Err(wrong(
                "headers",
                &format!("contains invalid header name `{name}`"),
            ));
        }
        if value.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(wrong(
                "headers",
                &format!("header `{name}` must not contain control characters or newlines"),
            ));
        }
    }
    let timeout_ms = written.timeout_ms.unwrap_or(DIRECTIVES_DEFAULT_TIMEOUT_MS);
    if timeout_ms == 0 || timeout_ms > DIRECTIVES_MAX_TIMEOUT_MS {
        return Err(wrong(
            "timeoutMs",
            "must be between 1 and 30000 milliseconds",
        ));
    }
    let repository = match written.repository {
        Some(name) => {
            let repo = Repository::parse(&name)
                .map_err(|_parse| wrong("repository", "is not `<owner>/<name>`"))?;
            if !owners.iter().any(|owner| owner.name == repo.owner()) {
                return Err(wrong(
                    "repository",
                    "names a repository whose owner is not under `owners`",
                ));
            }
            Some(repo)
        }
        None => None,
    };
    Ok(DirectivesConfig {
        text_source_url,
        token_header,
        token_prefix,
        token_file: written.token_file,
        headers: written.headers,
        timeout_ms,
        repository,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    dir: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WrittenUploads {
    max_mib: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Written {
    url: String,
    data: PathBuf,
    #[serde(default)]
    canon: Option<PathBuf>,
    #[serde(default)]
    web: Option<PathBuf>,
    #[serde(default)]
    backup: Option<Backup>,
    #[serde(default)]
    uploads: Option<WrittenUploads>,
    owners: Vec<Owner>,
    #[serde(default)]
    repositories: Vec<WrittenRepository>,
    #[serde(default)]
    github_app: Option<GithubApp>,
    #[serde(default)]
    mirror: Option<Mirror>,
    #[serde(default)]
    records: Option<WrittenRecords>,
    #[serde(default)]
    archive: Option<WrittenArchive>,
    #[serde(default)]
    sign_on: Option<SignOn>,
    #[serde(default)]
    approvers_file: Option<PathBuf>,
    #[serde(default)]
    vault: Option<WrittenVault>,
    #[serde(default)]
    actuals: Option<WrittenActuals>,
    #[serde(default)]
    directives: Option<WrittenDirectives>,
    #[serde(default)]
    github_actions: bool,
    #[serde(default)]
    github_actions_issuer: Option<String>,
    #[serde(default)]
    workload_issuers: Vec<WorkloadIssuer>,
}

/// The server's settings, resolved.
#[derive(Debug, Clone)]
pub struct Config {
    /// The outside address, without a trailing `/`.
    pub url: String,
    pub data: PathBuf,
    /// The canon binary.
    pub canon: PathBuf,
    /// The directory of the built web pages.
    pub web: PathBuf,
    pub backup: Option<PathBuf>,
    /// How large one uploaded file may be, in MiB.
    pub upload_max_mib: u64,
    pub owners: Vec<Owner>,
    /// The repositories that hold records and no code.
    pub without_code: Vec<Repository>,
    pub github_app: Option<GithubApp>,
    pub mirror: Option<Mirror>,
    /// Where records live that this server does not keep alone.
    pub records: Option<RecordsHost>,
    /// Where superseded evidence goes; `None`: it stays in the records.
    pub archive: Option<Archive>,
    pub sign_on: Option<SignOn>,
    /// Who may approve on the web; empty without a sign-on.
    pub approvers: Vec<Approver>,
    /// Read-only Vault research catalog index endpoint; `None` disables `/web/api/vault/research`.
    pub vault: Option<VaultConfig>,
    /// Optional read-only ClickHouse actuals reader for enriching `works.close`.
    pub actuals: Option<ActualsConfig>,
    /// Optional directive text assembly and webhook automation settings.
    pub directives: Option<DirectivesConfig>,
    /// The issuer whose CI identity tokens are taken; `None`: none are.
    pub github_actions: Option<String>,
    /// The issuers whose machines' identity tokens are taken.
    pub workload_issuers: Vec<WorkloadIssuer>,
}

/// Where the image puts the web pages.
const WEB: &str = "/usr/share/canon/web";

/// Where the image puts DuckDB.
const DUCKDB: &str = "/usr/lib/canon/duckdb";

/// GitHub Actions' issuer.
const GITHUB_ACTIONS: &str = "https://token.actions.githubusercontent.com";

/// Whether `name` is an owner or repository name as GitHub allows it.
pub(crate) fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// An `http(s)` URL with a host and no user information, so it can be shown and logged.
fn is_http_url(text: &str) -> bool {
    text.strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .is_some_and(|rest| {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            !authority.is_empty() && !authority.contains('@') && !rest.contains(char::is_whitespace)
        })
}

fn is_header_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The entries of an approvers file, `name=sub`, comma or newline separated. A problem names the entry by its position
/// and never shows it: the file is a secret of the deployment.
fn approvers(text: &str) -> Result<Vec<Approver>, String> {
    let mut out: Vec<Approver> = Vec::new();
    let entries = text
        .split([',', '\n'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty());
    for (index, entry) in entries.enumerate() {
        let position = index + 1;
        let Some((name, sub)) = entry
            .split_once('=')
            .map(|(name, sub)| (name.trim(), sub.trim()))
            .filter(|(name, sub)| !name.is_empty() && !sub.is_empty())
        else {
            return Err(format!("entry {position} is not `name=sub`"));
        };
        if name.chars().any(char::is_control) {
            return Err(format!(
                "entry {position} has a control character in its name"
            ));
        }
        if out.iter().any(|held| held.sub == sub) {
            return Err(format!(
                "entry {position} repeats the sub of an earlier entry"
            ));
        }
        out.push(Approver {
            name: name.to_string(),
            sub: sub.to_string(),
        });
    }
    if out.is_empty() {
        return Err("names no one".to_string());
    }
    Ok(out)
}

/// Cuts the trailing `/` of GitHub's addresses; the first key of them or of the app's that is wrong, and what is wrong
/// with it.
fn check_github(
    app: Option<&mut GithubApp>,
    actions_issuer: &mut String,
) -> Result<(), (&'static str, &'static str)> {
    let mut addresses = vec![("githubActionsIssuer", actions_issuer)];
    if let Some(app) = app {
        let path = app.webhook_path.as_str();
        // the front would hand the pages, the operations or the health answer to the webhook
        if !path.starts_with('/')
            || identity::is_web(path)
            || path == "/repos"
            || path.starts_with("/repos/")
            || path == "/healthz"
        {
            return Err((
                "githubApp.webhookPath",
                "is not a path of its own, apart from `/web`, `/repos/` and `/healthz`",
            ));
        }
        addresses.push(("githubApp.apiUrl", &mut app.api_url));
        addresses.push(("githubApp.gitUrl", &mut app.git_url));
    }
    for (field, address) in addresses {
        if !is_http_url(address) || address.contains(['?', '#']) {
            return Err((
                field,
                "is not an http(s) URL without user information or query",
            ));
        }
        address.truncate(address.trim_end_matches('/').len());
    }
    Ok(())
}

/// The first key of the sign-on settings that is wrong, and what is wrong with it.
fn check_sign_on(
    sign_on: &SignOn,
    actions_issuer: &str,
) -> Result<(), (&'static str, &'static str)> {
    if !is_header_name(&sign_on.header) {
        return Err(("signOn.header", "is not a header name"));
    }
    if sign_on
        .email_header
        .as_deref()
        .is_some_and(|name| !is_header_name(name))
    {
        return Err(("signOn.emailHeader", "is not a header name"));
    }
    if sign_on.issuer.trim().is_empty() {
        return Err(("signOn.issuer", "is empty"));
    }
    // a token of GitHub Actions must never pass for a person's, nor a person's for a job's
    if sign_on.issuer.trim_end_matches('/') == actions_issuer {
        return Err(("signOn.issuer", "is GitHub Actions' issuer"));
    }
    if sign_on.audience.trim().is_empty() {
        return Err(("signOn.audience", "is empty"));
    }
    if sign_on
        .jwks_url
        .as_deref()
        .is_some_and(|url| !is_http_url(url))
    {
        return Err((
            "signOn.jwksUrl",
            "is not an http(s) URL without user information",
        ));
    }
    Ok(())
}

/// Checks the issuers of machines and writes their repositories lowercase; the first key that is wrong, and what is wrong
/// with it. No issuer stands twice, so that a token proves one kind of caller.
fn check_workload_issuers(
    issuers: &mut [WorkloadIssuer],
    owners: &[Owner],
    sign_on: Option<&SignOn>,
    actions_issuer: &str,
) -> Result<(), (String, &'static str)> {
    let bare = |issuer: &str| issuer.trim_end_matches('/').to_string();
    let mut taken = vec![bare(actions_issuer)];
    taken.extend(sign_on.map(|sign_on| bare(&sign_on.issuer)));
    for (index, held) in issuers.iter_mut().enumerate() {
        let key = |field: &str| format!("workloadIssuers[{index}].{field}");
        if held.issuer.trim().is_empty() {
            return Err((key("issuer"), "is empty"));
        }
        if taken.contains(&bare(&held.issuer)) {
            return Err((
                key("issuer"),
                "is named a second time, or is that of `signOn` or of GitHub Actions",
            ));
        }
        taken.push(bare(&held.issuer));
        // whoever changes the keys on the way signs as any pod
        if !is_http_url(&held.jwks_url) || !is_private_address(&held.jwks_url) {
            return Err((
                key("jwksUrl"),
                "is not an https URL, or an http URL of this machine, without user information",
            ));
        }
        if held.allow.is_empty() {
            return Err((key("allow"), "names no namespace"));
        }
        for at in 0..held.allow.len() {
            let (earlier, rest) = held.allow.split_at_mut(at);
            let allowed = &mut rest[0];
            let key = |field: &str| format!("workloadIssuers[{index}].allow[{at}].{field}");
            if !is_name(&allowed.namespace) {
                return Err((key("namespace"), "is not a namespace's name"));
            }
            if earlier.iter().any(|one| one.namespace == allowed.namespace) {
                return Err((key("namespace"), "is named a second time"));
            }
            if allowed.repositories.is_empty() {
                return Err((key("repositories"), "names no repository"));
            }
            for name in &mut allowed.repositories {
                let repository = Repository::parse(name)
                    .ok()
                    .filter(|one| owners.iter().any(|owner| owner.name == one.owner()))
                    .ok_or_else(|| {
                        (
                            key("repositories"),
                            "names one that is not `<owner>/<name>` of an owner under `owners`",
                        )
                    })?;
                *name = repository.to_string();
            }
        }
    }
    Ok(())
}

impl Config {
    /// Read the settings file at `path`.
    ///
    /// # Errors
    /// The file, or the approvers file it names, cannot be read or is wrong.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: shown.clone(),
            source,
        })?;
        Config::parse(&text, &shown)
    }

    /// Read a settings text; `path` names it in an error.
    ///
    /// # Errors
    /// The text, or the approvers file it names, cannot be read or is wrong.
    pub fn parse(text: &str, path: &str) -> Result<Config, ConfigError> {
        let file: Written = serde_yaml::from_str(text).map_err(|source| ConfigError::Parse {
            path: path.to_string(),
            source,
        })?;
        let invalid = |field: &str, problem: &str| ConfigError::Invalid {
            path: path.to_string(),
            field: field.to_string(),
            problem: problem.to_string(),
        };
        if !is_http_url(&file.url) {
            return Err(invalid("url", "is not an http(s) URL"));
        }
        if file.data.as_os_str().is_empty() {
            return Err(invalid("data", "is empty"));
        }
        let upload_max_mib = file
            .uploads
            .map_or(UPLOAD_MAX_MIB, |uploads| uploads.max_mib);
        if upload_max_mib == 0 {
            return Err(invalid("uploads.maxMib", "is not a whole number from 1 on"));
        }
        let mut owners = file.owners;
        if owners.is_empty() {
            return Err(invalid("owners", "names no owner"));
        }
        for owner in &mut owners {
            owner.name.make_ascii_lowercase();
        }
        for (index, owner) in owners.iter().enumerate() {
            let field = format!("owners[{index}]");
            if !is_name(&owner.name) {
                return Err(invalid(&field, "has a name that is not an owner's name"));
            }
            if owners[..index].iter().any(|held| held.name == owner.name) {
                return Err(invalid(&field, "names an owner a second time"));
            }
            match owner.code {
                CodeSource::GithubApp if file.github_app.is_none() => {
                    return Err(invalid(
                        &field,
                        "takes code from the app, and `githubApp` is missing",
                    ));
                }
                CodeSource::Mirror if file.mirror.is_none() => {
                    return Err(invalid(
                        &field,
                        "takes code from the mirror, and `mirror` is missing",
                    ));
                }
                CodeSource::GithubApp | CodeSource::Mirror => {}
            }
        }
        let without_code = without_code(&file.repositories, &owners)
            .map_err(|(index, problem)| invalid(&format!("repositories[{index}]"), problem))?;
        let mut actions_issuer = file
            .github_actions_issuer
            .unwrap_or_else(|| GITHUB_ACTIONS.to_string());
        let mut github_app = file.github_app;
        check_github(github_app.as_mut(), &mut actions_issuer)
            .map_err(|(field, problem)| invalid(field, problem))?;
        if let Some(mirror) = &file.mirror
            && !is_http_url(&mirror.url)
        {
            return Err(invalid(
                "mirror.url",
                "is not an http(s) URL without user information",
            ));
        }
        let records = file
            .records
            .map(|written| records_host(written, &owners))
            .transpose()
            .map_err(|(field, problem)| invalid(&field, &problem))?;
        let archive = file
            .archive
            .map(archive)
            .transpose()
            .map_err(|(field, problem)| invalid(field, problem))?;
        let approvers = match (&file.sign_on, &file.approvers_file) {
            (None, None) => Vec::new(),
            (None, Some(_)) => return Err(invalid("approversFile", "needs `signOn`")),
            (Some(_), None) => return Err(invalid("approversFile", "is missing")),
            (Some(sign_on), Some(file)) => {
                check_sign_on(sign_on, &actions_issuer)
                    .map_err(|(field, problem)| invalid(field, problem))?;
                let text = std::fs::read_to_string(file).map_err(|source| ConfigError::Read {
                    path: file.display().to_string(),
                    source,
                })?;
                approvers(&text).map_err(|problem| invalid("approversFile", &problem))?
            }
        };
        let vault = file
            .vault
            .map(vault_config)
            .transpose()
            .map_err(|(field, problem)| invalid(field, problem))?;
        let actuals = file
            .actuals
            .map(actuals_config)
            .transpose()
            .map_err(|(field, problem)| invalid(field, problem))?;
        let directives = file
            .directives
            .map(|written| directives_config(written, &owners))
            .transpose()
            .map_err(|(field, problem)| invalid(&field, &problem))?;
        let mut workload_issuers = file.workload_issuers;
        check_workload_issuers(
            &mut workload_issuers,
            &owners,
            file.sign_on.as_ref(),
            &actions_issuer,
        )
        .map_err(|(field, problem)| invalid(&field, problem))?;
        let mut url = file.url;
        url.truncate(url.trim_end_matches('/').len());
        Ok(Config {
            url,
            data: file.data,
            canon: file.canon.unwrap_or_else(|| PathBuf::from("canon")),
            web: file.web.unwrap_or_else(|| PathBuf::from(WEB)),
            backup: file.backup.map(|backup| backup.dir),
            upload_max_mib,
            owners,
            without_code,
            github_app,
            mirror: file.mirror,
            records,
            archive,
            sign_on: file.sign_on,
            approvers,
            vault,
            actuals,
            directives,
            github_actions: file.github_actions.then_some(actions_issuer),
            workload_issuers,
        })
    }

    /// The settings of `owner`, when the server serves it.
    pub fn owner(&self, owner: &str) -> Option<&Owner> {
        self.owners
            .iter()
            .find(|held| held.name.eq_ignore_ascii_case(owner))
    }

    /// Whether the server serves `owner`.
    pub fn serves(&self, owner: &str) -> bool {
        self.owner(owner).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "url: https://canon.example.com/\ndata: /d\nmirror: {url: https://git.example.com, usernameFile: /u, tokenFile: /t}\nowners: [{name: Acme, code: mirror}]\n";

    fn field(text: &str) -> String {
        match Config::parse(text, "c.yaml") {
            Err(ConfigError::Invalid { field, .. }) => field,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn owners_are_lowercase_and_the_address_has_no_trailing_slash() {
        let config = Config::parse(GOOD, "c.yaml").unwrap();
        assert_eq!(config.url, "https://canon.example.com");
        assert!(config.serves("acme"));
        assert_eq!(config.canon, PathBuf::from("canon"));
    }

    #[test]
    fn a_file_may_be_25_mib_unless_the_settings_say_more_or_less() {
        let with = |uploads: &str| Config::parse(&format!("{GOOD}{uploads}"), "c.yaml");
        assert_eq!(with("").unwrap().upload_max_mib, 25);
        assert_eq!(
            with("uploads: {maxMib: 200}\n").unwrap().upload_max_mib,
            200
        );
        assert_eq!(
            field(&format!("{GOOD}uploads: {{maxMib: 0}}\n")),
            "uploads.maxMib"
        );
        for wrong in ["{maxMib: -1}", "{maxMib: 2.5}", "{maxMb: 30}", "{}"] {
            with(&format!("uploads: {wrong}\n")).unwrap_err();
        }
    }

    #[test]
    fn an_owner_needs_the_settings_of_its_code_source() {
        assert_eq!(
            field(&GOOD.replace("code: mirror", "code: github-app")),
            "owners[0]"
        );
        assert_eq!(
            field(&GOOD.replace(
                "mirror: {url: https://git.example.com, usernameFile: /u, tokenFile: /t}\n",
                ""
            )),
            "owners[0]"
        );
    }

    #[test]
    fn an_approvers_file_names_every_entry_and_never_shows_one() {
        let read = |text: &str| approvers(text).map(|list| list.len());
        assert_eq!(read("Ana=sub-1\nBo Lee=sub=2,\n"), Ok(2));
        for (text, expected) in [
            ("", "names no one"),
            ("Ana=secret-1,secret-2", "entry 2 is not `name=sub`"),
            ("=secret-1", "entry 1 is not `name=sub`"),
            (
                "Ana=secret-1\nBo=secret-1",
                "entry 2 repeats the sub of an earlier entry",
            ),
        ] {
            assert_eq!(read(text), Err(expected.to_string()), "{text}");
        }
    }

    #[test]
    fn server_workload_06_an_issuer_of_machines_is_refused_by_the_key_that_is_wrong() {
        let issuer = "{issuer: https://platform.example.com, jwksUrl: https://platform.example.com/jwks, allow: [{namespace: sandboxes, repositories: [Acme/Widget]}]}";
        let with = |list: &str| format!("{GOOD}workloadIssuers: [{list}]\n");
        let held = Config::parse(&with(issuer), "c.yaml")
            .expect("it reads")
            .workload_issuers;
        assert_eq!(held[0].allow[0].repositories, ["acme/widget"]);
        let local = issuer.replace(
            "https://platform.example.com/jwks",
            "http://127.0.0.1:1/jwks",
        );
        Config::parse(&with(&local), "c.yaml").expect("a loopback address may be plain");

        let wrong = [
            (
                issuer.replace("https://platform.example.com, ", "' ', "),
                "workloadIssuers[0].issuer",
            ),
            (
                issuer.replace(
                    "https://platform.example.com, ",
                    "https://token.actions.githubusercontent.com/, ",
                ),
                "workloadIssuers[0].issuer",
            ),
            (format!("{issuer}, {issuer}"), "workloadIssuers[1].issuer"),
            (
                issuer.replace(
                    "https://platform.example.com/jwks",
                    "http://platform.example.com/jwks",
                ),
                "workloadIssuers[0].jwksUrl",
            ),
            (
                issuer.replace(
                    "[{namespace: sandboxes, repositories: [Acme/Widget]}]",
                    "[]",
                ),
                "workloadIssuers[0].allow",
            ),
            (
                issuer.replace("sandboxes", "'*'"),
                "workloadIssuers[0].allow[0].namespace",
            ),
            (
                issuer.replace("[Acme/Widget]", "['acme/*']"),
                "workloadIssuers[0].allow[0].repositories",
            ),
            (
                issuer.replace("[Acme/Widget]", "[]"),
                "workloadIssuers[0].allow[0].repositories",
            ),
            (
                issuer.replace("[Acme/Widget]", "[other/widget]"),
                "workloadIssuers[0].allow[0].repositories",
            ),
            (
                issuer.replace(
                    "]}]}",
                    "]}, {namespace: sandboxes, repositories: [acme/gear]}]}",
                ),
                "workloadIssuers[0].allow[1].namespace",
            ),
        ];
        for (list, key) in wrong {
            assert_eq!(field(&with(&list)), key, "{list}");
        }

        // nor is it the issuer whose tokens sign a person on
        let dir = tempfile::tempdir().expect("a folder");
        let approvers = dir.path().join("approvers");
        std::fs::write(&approvers, "Ana=sub-ana").expect("the approvers");
        let sign_on = format!(
            "signOn: {{header: X-Id-Token, issuer: \"https://platform.example.com/\", audience: canon}}\napproversFile: {}\n",
            approvers.display()
        );
        assert_eq!(
            field(&format!("{}{sign_on}", with(issuer))),
            "workloadIssuers[0].issuer"
        );
    }

    #[test]
    fn vault_config_parses_cluster_http_url_and_rejects_invalid_values() {
        let ok = Config::parse(
            &format!(
                "{GOOD}vault:\n  indexUrl: http://vault.example.internal:8790/v1/vault/catalog-index\n"
            ),
            "c.yaml",
        )
        .expect("vault config parses");
        assert_eq!(
            ok.vault,
            Some(VaultConfig {
                index_url: "http://vault.example.internal:8790/v1/vault/catalog-index".to_string(),
                timeout_ms: 3_000,
            })
        );
        let custom = Config::parse(
            &format!(
                "{GOOD}vault:\n  indexUrl: https://vault.example.com/index\n  timeoutMs: 5000\n"
            ),
            "c.yaml",
        )
        .expect("custom timeout parses");
        assert_eq!(custom.vault.as_ref().map(|v| v.timeout_ms), Some(5_000));
        assert_eq!(
            field(&format!(
                "{GOOD}vault:\n  indexUrl: ftp://bad.example/index\n"
            )),
            "vault.indexUrl"
        );
        assert_eq!(
            field(&format!(
                "{GOOD}vault:\n  indexUrl: http://user:pass@vault.local/index\n"
            )),
            "vault.indexUrl"
        );
        assert_eq!(
            field(&format!("{GOOD}vault:\n  indexUrl: http://?x\n")),
            "vault.indexUrl"
        );
        assert_eq!(
            field(&format!("{GOOD}vault:\n  indexUrl: http://#frag\n")),
            "vault.indexUrl"
        );
        assert_eq!(
            field(&format!(
                "{GOOD}vault:\n  indexUrl: http://vault.local/index\n  timeoutMs: 0\n"
            )),
            "vault.timeoutMs"
        );
        assert_eq!(
            field(&format!(
                "{GOOD}vault:\n  indexUrl: http://vault.local/index\n  timeoutMs: 60000\n"
            )),
            "vault.timeoutMs"
        );
    }

    #[test]
    fn directives_config_parses_and_validates() {
        let ok = Config::parse(
            &format!(
                "{GOOD}directives:\n  textSourceUrl: https://ledger.example.internal/v1/directives\n  tokenHeader: X-Service-Token\n  tokenFile: /etc/canon/directives/token\n  repository: Acme/Work\n"
            ),
            "c.yaml",
        )
        .expect("directives config parses");
        let dir = ok.directives.expect("directives set");
        assert_eq!(
            dir.text_source_url.as_deref(),
            Some("https://ledger.example.internal/v1/directives")
        );
        assert_eq!(dir.token_header, "X-Service-Token");
        assert_eq!(dir.token_prefix, "");
        assert_eq!(
            dir.repository.as_ref().map(ToString::to_string).as_deref(),
            Some("acme/work")
        );
        assert_eq!(
            field(&format!(
                "{GOOD}directives:\n  textSourceUrl: ftp://bad.example/texts\n"
            )),
            "directives.textSourceUrl"
        );
        assert_eq!(
            field(&format!("{GOOD}directives:\n  repository: other/work\n")),
            "directives.repository"
        );
    }

    #[test]
    fn actuals_config_parses_and_rejects_invalid_values() {
        let ok = Config::parse(
            &format!(
                "{GOOD}actuals:\n  clickhouseUrl: http://clickhouse.example.internal:8123/\n  username: canon_actuals\n  passwordFile: /etc/canon/actuals/password\n"
            ),
            "c.yaml",
        )
        .expect("actuals config parses");
        assert_eq!(
            ok.actuals,
            Some(ActualsConfig {
                clickhouse_url: "http://clickhouse.example.internal:8123".to_string(),
                username: "canon_actuals".to_string(),
                password_file: PathBuf::from("/etc/canon/actuals/password"),
                table: "llm_usage.gateway_requests".to_string(),
                timeout_ms: 5_000,
            })
        );
        assert_eq!(
            field(&format!(
                "{GOOD}actuals:\n  clickhouseUrl: http://clickhouse.example.internal:8123\n  username: canon_actuals\n  passwordFile: /etc/canon/actuals/password\n  table: \"llm_usage.requests; DROP TABLE x\"\n"
            )),
            "actuals.table"
        );
        assert_eq!(
            field(&format!(
                "{GOOD}actuals:\n  clickhouseUrl: http://clickhouse.example.internal:8123\n  username: canon_actuals\n  passwordFile: /etc/canon/actuals/password\n  timeoutMs: 25000\n"
            )),
            "actuals.timeoutMs"
        );
    }
}
