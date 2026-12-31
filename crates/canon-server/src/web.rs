//! Everything under `/web/`, behind the sign-on: the built pages, and their calls, which run the same operations as the
//! CLI. Reads are `GET` and run read operations only. An approval is a `POST` from a page of this server's own address,
//! by a listed person, of the digest that page showed.
//!
//! | method and path | answer |
//! |---|---|
//! | `GET /web/…` | the pages (`web.html`), which read the path |
//! | `GET /web/assets/<name>` | a file of the pages |
//! | `GET /web/api/me` | who is signed in, who may approve, and the repositories |
//! | `GET /web/api/board` | portfolio `board` across readable repositories (`?repos=…&since=…`) |
//! | `GET /web/api/vault/research` | read-only Vault catalog index pass-through (`?q=…&limit=…`), never stored locally |
//! | `GET /web/api/repos/{owner}/{name}/board` | `board` (`?since=…`) |
//! | `GET /web/api/repos/{owner}/{name}/briefs` | `briefs list` |
//! | `GET /web/api/repos/{owner}/{name}/specs` | `texts list`, feature files only (`{complete, specs}`) |
//! | `GET /web/api/repos/{owner}/{name}/specs/{id}` | `texts get`, feature files only (`404` for other kinds) |
//! | `GET /web/api/repos/{owner}/{name}/scenarios` | `status` subjects and `query --kind scenario --all` |
//! | `GET /web/api/repos/{owner}/{name}/changes/{change}` | `changes get`; of an approved brief, `policy` as `policy get` states it |
//! | `GET /web/api/repos/{owner}/{name}/changes/{change}/files/{id}` | the bytes `files get` answers |
//! | `GET /web/api/repos/{owner}/{name}/attachments/{sha256}/{name}` | the file a record names by this hash |
//! | `POST /web/api/repos/{owner}/{name}/changes/{change}/approve` | `briefs approve`, from `{"digest": "sha256:…"}`; the brief alone, never the policy |
//!
//! Both kinds of files answer a `Range`, without which no phone plays a video.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[path = "web_portfolio.rs"]
mod web_portfolio;

use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::config::{Config, DirectivesConfig, VaultConfig};
use crate::directives_text;
use crate::errors::error;
use crate::identity::{Identities, header};
use crate::run::{
    Acting, Body, Caller, Identify, Invocation, Kind, Operations, Output, Repository, Web,
    WebResponse, log_problem,
};

/// The words a click records beside the approver's name: `briefs approve` takes no approval without words.
const CLICK_NOTE: &str = "Approved on the web";

/// What the pages load: everything from this server, and no page of another may frame them.
const CONTENT_POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

/// What a browser shows for a page asked without a good sign-on, `{waiting}` saying what stands behind it. The pages'
/// own stylesheet is behind the sign-on too, so it carries the few rules it needs: the colours, face and button of the
/// theme, light and dark.
const SIGNED_OUT: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' rx='4' fill='%23115b6e'/%3E%3Cpath d='M10.8 5.7a3.6 3.6 0 1 0 0 4.6' fill='none' stroke='white' stroke-width='2' stroke-linecap='round'/%3E%3C/svg%3E">
<title>canon</title>
<style>
/* crosses with the page before it and after, as the app's own pages do */
@view-transition { navigation: auto; }
:root { --background: oklch(0.972 0.003 247.9); --foreground: oklch(0.18 0.004 285);
  --primary: oklch(0.4348 0.0776 222.85); --on-primary: oklch(1 0 0); }
@media (prefers-color-scheme: dark) {
  :root { --background: oklch(0.19 0.009 255.6); --foreground: oklch(0.967 0.003 285);
    --primary: oklch(0.8243 0.0814 217.01); --on-primary: oklch(0.19 0.009 255.6); }
}
body { margin: 0; background: var(--background); color: var(--foreground); font-family: -apple-system,
  BlinkMacSystemFont, "Segoe UI", "Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans KR", Helvetica, Arial, sans-serif;
  -webkit-font-smoothing: antialiased; }
main { min-height: 100dvh; display: flex; flex-direction: column; align-items: center; justify-content: center;
  gap: 1.25rem; padding: 1rem; box-sizing: border-box; text-align: center; }
h1 { margin: 0; font-size: 1.125rem; line-height: 1.75rem; font-weight: 600; text-wrap: balance; }
p { margin: 0; font-size: 0.875rem; font-weight: 600; }
a { display: inline-flex; align-items: center; justify-content: center; min-height: 44px; min-width: 8rem;
  padding: 0 1rem; border-radius: 999px; background: var(--primary); color: var(--on-primary); font-size: 0.875rem;
  font-weight: 500; text-decoration: none; }
</style></head>
<body><main><p>canon</p><h1>{waiting}</h1><a href="">Sign in</a></main></body></html>
"#;

/// [`SIGNED_OUT`] for the page at `target`.
fn signed_out(target: &str) -> String {
    // only a name a repository can have is written into the page
    let named = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    let path = target.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let waiting = match parts.as_slice() {
        ["web", "board"] => "Sign in to see the board".to_string(),
        ["web", owner, name] if named(owner) && named(name) => {
            format!("Sign in to see the briefs of {owner}/{name}")
        }
        ["web", owner, name, "board"] if named(owner) && named(name) => {
            format!("Sign in to see the board of {owner}/{name}")
        }
        ["web", owner, name, "specs"] if named(owner) && named(name) => {
            format!("Sign in to see the specs of {owner}/{name}")
        }
        ["web", owner, name, "specs", _] if named(owner) && named(name) => {
            format!("Sign in to read this spec in {owner}/{name}")
        }
        ["web", owner, name, "scenarios"] if named(owner) && named(name) => {
            format!("Sign in to see the scenarios of {owner}/{name}")
        }
        ["web", owner, name, "changes", _] if named(owner) && named(name) => {
            format!("Sign in to read this brief in {owner}/{name}")
        }
        _ => "Sign in to go on".to_string(),
    };
    SIGNED_OUT.replace("{waiting}", &waiting)
}

/// [`CONTENT_POLICY`] for a page, which may also run its own inline scripts, named by their hashes: the theme is set
/// before the first paint.
fn page_policy(html: &str) -> String {
    let mut policy = format!("{CONTENT_POLICY}; script-src 'self'");
    let scripts = html.split("<script>").skip(1);
    for (script, _) in scripts.filter_map(|rest| rest.split_once("</script>")) {
        let hash = ring::digest::digest(&ring::digest::SHA256, script.as_bytes());
        policy.push_str(" 'sha256-");
        policy.push_str(&base64::engine::general_purpose::STANDARD.encode(hash));
        policy.push('\'');
    }
    policy
}

/// The pages and their calls.
#[derive(Debug)]
pub struct Pages {
    /// The server's own `Origin`.
    origin: String,
    /// The directory of the built pages.
    files: PathBuf,
    email_header: Option<String>,
    vault: Option<VaultConfig>,
    directives: Option<DirectivesConfig>,
    identities: Arc<Identities>,
    operations: Arc<Operations>,
}

/// The `Origin` a browser sends from a page of `url`: its scheme and host, and the port when it is not the scheme's own.
fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let authority = rest.split('/').next().unwrap_or_default();
    let default = if scheme.eq_ignore_ascii_case("http") {
        ":80"
    } else {
        ":443"
    };
    let authority = authority.strip_suffix(default).unwrap_or(authority);
    format!("{scheme}://{authority}").to_ascii_lowercase()
}

/// `%XX` decoded; `None` for a broken escape or bytes that are not UTF-8.
fn decoded(segment: &str) -> Option<String> {
    let mut bytes = segment.bytes();
    let mut out = Vec::with_capacity(segment.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            let hex = std::str::from_utf8(&hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

fn response(status: u16, content_type: &str, body: Vec<u8>) -> WebResponse {
    response_of(status, content_type, Body::Bytes(body))
}

fn response_of(status: u16, content_type: &str, body: Body) -> WebResponse {
    WebResponse {
        status,
        headers: vec![
            ("Content-Type", content_type.to_string()),
            ("Cache-Control", "no-store".to_string()),
            ("Content-Security-Policy", CONTENT_POLICY.to_string()),
            ("Referrer-Policy", "no-referrer".to_string()),
            ("X-Content-Type-Options", "nosniff".to_string()),
        ],
        body,
    }
}

fn set(response: &mut WebResponse, name: &'static str, value: String) {
    match response.headers.iter_mut().find(|(held, _)| *held == name) {
        Some(held) => held.1 = value,
        None => response.headers.push((name, value)),
    }
}

fn json_response(status: u16, value: &Value) -> WebResponse {
    response(
        status,
        "application/json; charset=utf-8",
        value.to_string().into_bytes(),
    )
}

fn refusal(status: u16, code: &str, message: &str) -> WebResponse {
    json_response(
        status,
        &json!({"ok": false, "error": {"code": code, "message": message}}),
    )
}

fn refused(failure: &atip::Error) -> WebResponse {
    json_response(
        atip::outcome::failure_status(failure),
        &json!({"ok": false, "error": {
            "code": failure.code(),
            "reason": failure.reason_name(),
            "message": failure.message(),
        }}),
    )
}

fn not_found() -> WebResponse {
    refusal(404, "OPERATION_NOT_FOUND", "there is no such page")
}

/// The HTTP status of canon's refusal, by its code.
fn status_of(code: &str) -> u16 {
    if code.ends_with("_NOT_FOUND") {
        404
    } else if code.ends_with("_CONFLICT") || code.ends_with("_STALE") {
        409
    } else {
        422
    }
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map_or("", |(_, extension)| extension) {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// What a `Range` asks of a file.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Whole,
    /// So many bytes from there on.
    Part(u64, u64),
    /// It begins after the end.
    Past,
}

/// What the range `asked` means for a file of `size` bytes. One this server does not read, or of several parts, is answered
/// with the whole file, as RFC 9110 (14.2) lets it.
fn asked(range: Option<&str>, size: u64) -> Asked {
    let number = |text: &str| -> Option<u64> {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().unwrap_or(u64::MAX))
    };
    let Some((first, last)) = range
        .and_then(|range| range.trim().strip_prefix("bytes="))
        .and_then(|range| range.split_once('-'))
    else {
        return Asked::Whole;
    };
    let (from, to) = match (first.trim(), last.trim()) {
        // the last so many bytes
        ("", last) => match number(last) {
            Some(0) => return Asked::Past,
            Some(last) => (size.saturating_sub(last), u64::MAX),
            None => return Asked::Whole,
        },
        (first, "") => match number(first) {
            Some(first) => (first, u64::MAX),
            None => return Asked::Whole,
        },
        (first, last) => match (number(first), number(last)) {
            (Some(first), Some(last)) if first <= last => (first, last),
            _ => return Asked::Whole,
        },
    };
    if from >= size {
        return Asked::Past;
    }
    Asked::Part(from, to.min(size - 1) - from + 1)
}

/// The answer `whole`, or the part of it that the request asks for.
fn part_of(mut whole: WebResponse, headers: &[(String, String)]) -> WebResponse {
    let size = whole.body.length();
    whole.headers.push(("Accept-Ranges", "bytes".to_string()));
    // `If-Range` asks for the part only of the file it has seen: the hash in the address names that, and nothing else does
    let tag = whole
        .headers
        .iter()
        .find(|(name, _)| *name == "ETag")
        .map(|(_, tag)| tag.as_str());
    let same = header(headers, "If-Range").is_none_or(|seen| Some(seen.trim()) == tag);
    match asked(header(headers, "Range").filter(|_| same), size) {
        Asked::Whole => whole,
        Asked::Past => {
            let mut answer = refusal(416, "INPUT_INVALID", "the range begins after the file ends");
            answer
                .headers
                .push(("Content-Range", format!("bytes */{size}")));
            answer
        }
        Asked::Part(from, length) => match whole.body.part(from, length) {
            Ok(body) => {
                let range = format!("bytes {from}-{}/{size}", from + length - 1);
                whole.headers.push(("Content-Range", range));
                WebResponse {
                    status: 206,
                    headers: whole.headers,
                    body,
                }
            }
            Err(problem) => {
                log_problem("an attached file cannot be read", &problem);
                refusal(500, "INTERNAL", "the file cannot be read")
            }
        },
    }
}

/// A file a person did not write, sent so that no browser runs it: what agents upload is not the server's page. Pictures,
/// videos and plain text show in the page; everything else is saved.
fn attached(name: &str, body: Body) -> WebResponse {
    let extension = name
        .rsplit_once('.')
        .map_or_default(|(_, extension)| extension.to_ascii_lowercase());
    let (content_type, shown) = match extension.as_str() {
        "png" => ("image/png", true),
        "jpg" | "jpeg" => ("image/jpeg", true),
        "gif" => ("image/gif", true),
        "webp" => ("image/webp", true),
        "avif" => ("image/avif", true),
        "mp4" | "m4v" => ("video/mp4", true),
        "webm" => ("video/webm", true),
        "mov" => ("video/quicktime", true),
        "md" | "txt" | "log" | "json" | "yaml" | "yml" | "csv" | "xml" => {
            ("text/plain; charset=utf-8", true)
        }
        _ => ("application/octet-stream", false),
    };
    let base = name.rsplit('/').next().unwrap_or_default();
    let base: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut answer = response_of(200, content_type, body);
    set(
        &mut answer,
        "Content-Security-Policy",
        "sandbox; default-src 'none'".to_string(),
    );
    set(
        &mut answer,
        "Content-Disposition",
        format!(
            "{}; filename=\"{base}\"",
            if shown { "inline" } else { "attachment" }
        ),
    );
    answer
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    digest: String,
}

fn is_digest(text: &str) -> bool {
    text.strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

enum OperationError {
    Refused(atip::Error),
    Document(u16, Value),
}

impl OperationError {
    fn into_response(self) -> WebResponse {
        match self {
            OperationError::Refused(failure) => refused(&failure),
            OperationError::Document(status, document) => json_response(status, &document),
        }
    }

    fn message(&self) -> String {
        match self {
            OperationError::Refused(failure) => failure.message().to_string(),
            OperationError::Document(_, document) => document["error"]["message"]
                .as_str()
                .or_else(|| document["error"]["code"].as_str())
                .unwrap_or("board operation failed")
                .to_string(),
        }
    }
}

fn input(pairs: Value) -> Map<String, Value> {
    match pairs {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl Pages {
    pub fn new(config: &Config, identities: Arc<Identities>, operations: Arc<Operations>) -> Pages {
        Pages {
            origin: origin(&config.url),
            files: config.web.clone(),
            email_header: config
                .sign_on
                .as_ref()
                .and_then(|sign_on| sign_on.email_header.clone()),
            vault: config.vault.clone(),
            directives: config.directives.clone(),
            identities,
            operations,
        }
    }

    /// A file of the built pages: the pages themselves, or one of `assets/`.
    fn file(&self, asset: Option<&str>) -> WebResponse {
        let (path, name) = match asset {
            Some(name) => (self.files.join("assets").join(name), name),
            None => (self.files.join("web.html"), "web.html"),
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let policy = asset
                    .is_none()
                    .then(|| page_policy(&String::from_utf8_lossy(&bytes)));
                let mut answer = response(200, content_type(name), bytes);
                if let Some(policy) = policy {
                    set(&mut answer, "Content-Security-Policy", policy);
                }
                if asset.is_some() {
                    // the name holds a hash of the content
                    set(
                        &mut answer,
                        "Cache-Control",
                        "private, max-age=31536000, immutable".to_string(),
                    );
                }
                answer
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && asset.is_some() => not_found(),
            Err(e) => {
                eprintln!(
                    "{}",
                    json!({"event": "web", "file": path.display().to_string(), "error": e.to_string()})
                );
                refusal(
                    500,
                    "INTERNAL",
                    "the pages are not installed on this server",
                )
            }
        }
    }

    /// One operation as the person, at the tip of the default branch.
    fn raw_operation(
        &self,
        repository: &Repository,
        caller: &Caller,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, OperationError> {
        let answer = self
            .operations
            .call(Invocation {
                repository,
                operation,
                input: input(arguments),
                commit: None,
                caller,
                acting: Acting::Person,
                key: None,
                files: Vec::new(),
                output: Output::Json,
            })
            .map_err(OperationError::Refused)?;
        let document = answer.document().map_err(OperationError::Refused)?;
        if answer.run.exit == 0 {
            return Ok(document);
        }
        let status = status_of(document["error"]["code"].as_str().unwrap_or_default());
        Err(OperationError::Document(status, document))
    }

    /// One operation as the person, at the tip of the default branch. `Err` is the answer to send.
    fn operation(
        &self,
        repository: &Repository,
        caller: &Caller,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, WebResponse> {
        self.raw_operation(repository, caller, operation, arguments)
            .map_err(OperationError::into_response)
    }

    /// Multi-repository portfolio board across every selected repository the caller may read.
    fn portfolio_board(&self, query: &str, caller: &Caller) -> Result<WebResponse, WebResponse> {
        let parsed = web_portfolio::parse_query(query)?;
        let readable: Vec<Repository> = self
            .operations
            .repositories()
            .map_err(|failure| refused(&failure))?
            .into_iter()
            .filter(|repository| caller.may(repository))
            .collect();
        let selection = web_portfolio::select_repositories(&readable, parsed.repos.as_deref());
        let arguments = web_portfolio::board_arguments(parsed.since.as_deref());
        let mut builder = web_portfolio::PortfolioBuilder::new(parsed.since, selection.omitted);
        for repository in &selection.selected {
            let repo_name = repository.to_string();
            match self.raw_operation(repository, caller, "board", arguments.clone()) {
                Ok(document) => builder.push_repo(&repo_name, &document["data"]),
                Err(failure) => builder.push_error(&repo_name, failure.message()),
            }
        }
        let portfolio = builder.finish();
        Ok(json_response(200, &json!({"ok": true, "data": portfolio})))
    }

    /// Read-only Vault research catalog lookup (`GET /web/api/vault/research?q=…&limit=…`).
    /// Reads directly from the configured Vault catalog index endpoint without local storage.
    fn vault_research(&self, query: &str) -> Result<WebResponse, WebResponse> {
        let mut filter_q: Option<String> = None;
        let mut limit: usize = 25;
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(k) = decoded(raw_k) else {
                return Err(refusal(
                    422,
                    "INPUT_INVALID",
                    "invalid query parameter encoding",
                ));
            };
            let Some(v) = decoded(raw_v) else {
                return Err(refusal(
                    422,
                    "INPUT_INVALID",
                    "invalid query parameter encoding",
                ));
            };
            match k.as_str() {
                "q" => {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        filter_q = Some(trimmed.to_ascii_lowercase());
                    }
                }
                "limit" => {
                    let parsed: usize = v.trim().parse().map_err(|err| {
                        refusal(
                            422,
                            "INPUT_INVALID",
                            &format!("`limit` must be a positive integer: {err}"),
                        )
                    })?;
                    if parsed == 0 {
                        return Err(refusal(
                            422,
                            "INPUT_INVALID",
                            "`limit` must be a positive integer",
                        ));
                    }
                    limit = parsed.min(100);
                }
                _ => {}
            }
        }
        let Some(vault) = &self.vault else {
            return Ok(json_response(
                200,
                &json!({"ok": true, "data": {"configured": false, "total": 0, "items": []}}),
            ));
        };
        const VAULT_MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(vault.timeout_ms)))
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent(concat!("canon-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let body = match agent.get(&vault.index_url).call() {
            Ok(mut resp) => {
                let status = resp.status().as_u16();
                if !(200..=299).contains(&status) {
                    return Ok(json_response(
                        200,
                        &json!({"ok": true, "data": {
                            "configured": true,
                            "total": 0,
                            "items": [],
                            "error": format!("vault index returned HTTP {status}"),
                        }}),
                    ));
                }
                match resp
                    .body_mut()
                    .with_config()
                    .limit(VAULT_MAX_BODY_BYTES)
                    .read_to_string()
                {
                    Ok(text) => text,
                    Err(_) => {
                        return Ok(json_response(
                            200,
                            &json!({"ok": true, "data": {
                                "configured": true,
                                "total": 0,
                                "items": [],
                                "error": "failed to read vault index response",
                            }}),
                        ));
                    }
                }
            }
            Err(_) => {
                return Ok(json_response(
                    200,
                    &json!({"ok": true, "data": {
                        "configured": true,
                        "total": 0,
                        "items": [],
                        "error": "vault index unreachable",
                    }}),
                ));
            }
        };
        let Some(parsed) = parse_vault_index_body(&body) else {
            return Ok(json_response(
                200,
                &json!({"ok": true, "data": {
                    "configured": true,
                    "total": 0,
                    "items": [],
                    "error": "vault index returned invalid JSON",
                }}),
            ));
        };
        let mut items = normalize_vault_items(&parsed);
        if let Some(needle) = &filter_q {
            items.retain(|item| vault_item_matches(item, needle));
        }
        items.sort_by(|a, b| {
            let da = a.get("updatedAt").and_then(Value::as_str).unwrap_or("");
            let db = b.get("updatedAt").and_then(Value::as_str).unwrap_or("");
            let ia = a.get("id").and_then(Value::as_str).unwrap_or("");
            let ib = b.get("id").and_then(Value::as_str).unwrap_or("");
            db.cmp(da).then_with(|| ia.cmp(ib))
        });
        let total = items.len();
        items.truncate(limit);
        Ok(json_response(
            200,
            &json!({"ok": true, "data": {
                "configured": true,
                "total": total,
                "items": items,
            }}),
        ))
    }

    /// Keyless or filtered directive listing (`GET /web/api/directives`), assembling live verbatim
    /// text when `settings.directives.textSourceUrl` is configured.
    fn directives_list(&self, query: &str, caller: &Caller) -> Result<WebResponse, WebResponse> {
        let mut repo_param: Option<String> = None;
        let mut args = Map::new();
        let mut ids: Vec<String> = Vec::new();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(k) = decoded(raw_k) else {
                return Err(refusal(
                    422,
                    "INPUT_INVALID",
                    "invalid query parameter encoding",
                ));
            };
            let Some(v) = decoded(raw_v) else {
                return Err(refusal(
                    422,
                    "INPUT_INVALID",
                    "invalid query parameter encoding",
                ));
            };
            match k.as_str() {
                "repo" => {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        repo_param = Some(trimmed.to_string());
                    }
                }
                "ids" => {
                    for part in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        ids.push(part.to_string());
                    }
                }
                "directiveState" | "state" => {
                    if !v.trim().is_empty() {
                        args.insert("directiveState".to_string(), Value::String(v));
                    }
                }
                "directiveKind" | "kind" => {
                    if !v.trim().is_empty() {
                        args.insert("directiveKind".to_string(), Value::String(v));
                    }
                }
                "left" if matches!(v.as_str(), "1" | "true") => {
                    args.insert("left".to_string(), Value::Bool(true));
                }
                "all" if matches!(v.as_str(), "1" | "true") => {
                    args.insert("all".to_string(), Value::Bool(true));
                }
                "cursor" if !v.trim().is_empty() => {
                    args.insert("cursor".to_string(), Value::String(v));
                }
                "limit" => {
                    let parsed: u64 = v.trim().parse().map_err(|err| {
                        refusal(
                            422,
                            "INPUT_INVALID",
                            &format!("`limit` must be a positive integer: {err}"),
                        )
                    })?;
                    if parsed == 0 {
                        return Err(refusal(
                            422,
                            "INPUT_INVALID",
                            "`limit` must be a positive integer",
                        ));
                    }
                    args.insert("limit".to_string(), Value::Number(parsed.into()));
                }
                _ => {}
            }
        }
        if !ids.is_empty() {
            args.insert(
                "directives".to_string(),
                Value::Array(ids.into_iter().map(Value::String).collect()),
            );
        }
        let repository = self.resolve_directives_repo(repo_param.as_deref(), caller)?;
        let mut document =
            self.operation(&repository, caller, "directives.list", Value::Object(args))?;
        directives_text::enrich_directive_envelope(
            self.directives.as_ref(),
            "directives.list",
            &mut document,
        );
        Ok(json_response(200, &document))
    }

    fn resolve_directives_repo(
        &self,
        repo_param: Option<&str>,
        caller: &Caller,
    ) -> Result<Repository, WebResponse> {
        let repository = match repo_param {
            Some(name) => Repository::parse(name).map_err(|_parse| {
                refusal(422, "INPUT_INVALID", "`repo` must be `<owner>/<name>`")
            })?,
            None => match self
                .directives
                .as_ref()
                .and_then(|cfg| cfg.repository.clone())
            {
                Some(repo) => repo,
                None => self
                    .operations
                    .repositories()
                    .map_err(|failure| refused(&failure))?
                    .into_iter()
                    .find(|repo| caller.may(repo))
                    .ok_or_else(not_found)?,
            },
        };
        if !caller.may(&repository) {
            return Err(not_found());
        }
        Ok(repository)
    }

    /// Live batch text assembly (`GET /web/api/directives/texts?ids=...`), never persisted locally.
    fn directives_texts(&self, query: &str, caller: &Caller) -> Result<WebResponse, WebResponse> {
        let mut ids: Vec<String> = Vec::new();
        let mut repo_param: Option<String> = None;
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(k) = decoded(raw_k) else {
                return Err(refusal(
                    422,
                    "INPUT_INVALID",
                    "invalid query parameter encoding",
                ));
            };
            let Some(v) = decoded(raw_v) else {
                return Err(refusal(
                    422,
                    "INPUT_INVALID",
                    "invalid query parameter encoding",
                ));
            };
            match k.as_str() {
                "ids" => {
                    for part in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        ids.push(part.to_string());
                    }
                }
                "repo" if !v.trim().is_empty() => {
                    repo_param = Some(v);
                }
                _ => {}
            }
        }
        // When a single directives repository is configured, always authorize against it;
        // never let `?repo=` substitute an unrelated repository the caller happens to access.
        let effective_repo = if self
            .directives
            .as_ref()
            .and_then(|cfg| cfg.repository.as_ref())
            .is_some()
        {
            None
        } else {
            repo_param.as_deref()
        };
        let _authorized_repo = self.resolve_directives_repo(effective_repo, caller)?;
        if ids.len() > directives_text::DIRECTIVE_TEXT_BATCH_MAX {
            return Err(refusal(
                422,
                "INPUT_INVALID",
                "at most 200 directive ids may be requested at once",
            ));
        }
        let Some(cfg) = self
            .directives
            .as_ref()
            .filter(|c| c.text_source_url.is_some())
        else {
            return Ok(json_response(
                200,
                &json!({"ok": true, "data": {
                    "configured": false,
                    "texts": {},
                    "unavailable": ids,
                }}),
            ));
        };
        let lookup = directives_text::fetch_texts(cfg, &ids);
        let unavailable: Vec<&String> = ids
            .iter()
            .filter(|id| !lookup.texts.contains_key(id.as_str()))
            .collect();
        let mut data = json!({
            "configured": true,
            "texts": lookup.texts,
            "unavailable": unavailable,
        });
        if let Some(err) = lookup.upstream_error {
            data["error"] = Value::String(err);
        }
        Ok(json_response(200, &json!({"ok": true, "data": data})))
    }

    fn specs_of(
        &self,
        repository: &Repository,
        caller: &Caller,
    ) -> Result<WebResponse, WebResponse> {
        let document = self.operation(repository, caller, "texts.list", json!({"all": true}))?;
        let specs: Vec<Value> = document["data"]["texts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| entry["kind"] == "feature")
            .cloned()
            .collect();
        let complete = specs.iter().all(|entry| entry["state"] != "unreadable");
        Ok(json_response(
            200,
            &json!({"ok": true, "data": {"complete": complete, "specs": specs}}),
        ))
    }

    fn spec_of(
        &self,
        repository: &Repository,
        caller: &Caller,
        id: &str,
    ) -> Result<WebResponse, WebResponse> {
        let document = self.operation(repository, caller, "texts.get", json!({"id": id}))?;
        if document["data"]["kind"] != "feature" {
            return Err(refusal(404, "TEXT_NOT_FOUND", "there is no such spec"));
        }
        Ok(json_response(200, &document))
    }

    fn scenarios_of(
        &self,
        repository: &Repository,
        caller: &Caller,
    ) -> Result<WebResponse, WebResponse> {
        let status = self.operation(repository, caller, "status", json!({}))?;
        let query = self.operation(
            repository,
            caller,
            "query",
            json!({"kind": "scenario", "all": true}),
        )?;
        Ok(json_response(
            200,
            &json!({"ok": true, "data": {
                "subjects": status["data"]["subjects"],
                "unowned": status["data"]["unowned"],
                "scenarios": query["data"]["records"],
            }}),
        ))
    }

    fn file_of_change(
        &self,
        repository: &Repository,
        caller: &Caller,
        change: &str,
        id: &str,
        headers: &[(String, String)],
    ) -> Result<WebResponse, WebResponse> {
        let document = self.operation(
            repository,
            caller,
            "files.get",
            json!({"id": id, "parent": change}),
        )?;
        let data = &document["data"];
        let bytes = data["content"]
            .as_str()
            .and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok())
            .ok_or_else(|| refusal(500, "INTERNAL", "the file cannot be read"))?;
        let answer = attached(data["name"].as_str().unwrap_or(id), Body::Bytes(bytes));
        Ok(part_of(answer, headers))
    }

    /// The file a record names by `sha256`. Its kind comes from `name`, and no name makes a browser run it.
    fn file_of_record(
        &self,
        repository: &Repository,
        sha256: &str,
        name: &str,
        headers: &[(String, String)],
    ) -> Result<WebResponse, WebResponse> {
        let (file, size) = self
            .operations
            .attached(repository, sha256)
            .map_err(|failure| refused(&failure))?
            .ok_or_else(|| refusal(404, "ARTIFACT_NOT_FOUND", "the file is not on this server"))?;
        let mut answer = attached(name, Body::File(file, size));
        // the address holds the hash of the bytes
        set(
            &mut answer,
            "Cache-Control",
            "private, max-age=86400, immutable".to_string(),
        );
        answer.headers.push(("ETag", format!("\"{sha256}\"")));
        Ok(part_of(answer, headers))
    }

    /// The one approval a click makes: `operation` with the input `arguments` builds from the digest the page showed,
    /// refused unless the request comes from a page of this server and the person may approve. A brief's approval now;
    /// another text with a digest is one more route calling this.
    fn approve(
        &self,
        repository: &Repository,
        caller: &Caller,
        headers: &[(String, String)],
        body: &[u8],
        operation: &str,
        arguments: impl FnOnce(&str) -> Value,
    ) -> Result<WebResponse, WebResponse> {
        // answered apart from who may approve: a wrong `url` in the settings is not the person's doing
        let sent = header(headers, "Origin");
        if !sent.is_some_and(|sent| sent.eq_ignore_ascii_case(&self.origin)) {
            return Err(refusal(
                403,
                "ORIGIN_MISMATCH",
                &format!(
                    "the approval came from {}, and this server is set up for {}",
                    sent.unwrap_or("no page"),
                    self.origin
                ),
            ));
        }
        if !header(headers, "Content-Type").is_some_and(|sent| {
            sent.split(';')
                .next()
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(refusal(415, "INPUT_INVALID", "the body is not JSON"));
        }
        if caller.kind != Kind::Person || !caller.may_approve {
            return Err(refusal(403, "OWNER_DENIED", "you are not an approver"));
        }
        let approval: Approval = serde_json::from_slice(body)
            .ok()
            .filter(|approval: &Approval| is_digest(&approval.digest))
            .ok_or_else(|| {
                refusal(
                    422,
                    "INPUT_INVALID",
                    "the body is not `{\"digest\": \"sha256:…\"}`",
                )
            })?;
        let document =
            self.operation(repository, caller, operation, arguments(&approval.digest))?;
        Ok(json_response(200, &document))
    }

    /// The call of `segments`, the path after `/web/api/`.
    fn call(
        &self,
        method: &str,
        segments: &[String],
        query: &str,
        caller: &Caller,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<WebResponse, WebResponse> {
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        let reads = method == "GET" || method == "HEAD";
        let wrong_method = || {
            refusal(
                405,
                "OPERATION_NOT_FOUND",
                "the path does not take this method",
            )
        };
        if let ["board"] = segments.as_slice() {
            if !reads {
                return Err(wrong_method());
            }
            return self.portfolio_board(query, caller);
        }
        if let ["vault", "research"] = segments.as_slice() {
            if !reads {
                return Err(wrong_method());
            }
            return self.vault_research(query);
        }
        if let ["directives"] = segments.as_slice() {
            if !reads {
                return Err(wrong_method());
            }
            return self.directives_list(query, caller);
        }
        if let ["directives", "texts"] = segments.as_slice() {
            if !reads {
                return Err(wrong_method());
            }
            return self.directives_texts(query, caller);
        }
        if let ["me"] = segments.as_slice() {
            if !reads {
                return Err(wrong_method());
            }
            let email = self
                .email_header
                .as_deref()
                .and_then(|name| header(headers, name));
            let repositories: Vec<String> = self
                .operations
                .repositories()
                .map_err(|failure| refused(&failure))?
                .iter()
                .filter(|repository| caller.may(repository))
                .map(ToString::to_string)
                .collect();
            let approvers: Vec<&str> = self.identities.approver_names().collect();
            return Ok(json_response(
                200,
                &json!({"ok": true, "data": {
                    "name": caller.name,
                    "email": email,
                    "mayApprove": caller.may_approve,
                    "approvers": approvers,
                    "repositories": repositories,
                }}),
            ));
        }
        let ["repos", owner, name, rest @ ..] = segments.as_slice() else {
            return Err(not_found());
        };
        let repository = Repository::parse(&format!("{owner}/{name}"))
            .ok()
            .filter(|repository| caller.may(repository))
            .ok_or_else(not_found)?;
        match rest {
            ["board"] if reads => {
                let parsed = web_portfolio::parse_query(query)?;
                let arguments = web_portfolio::board_arguments(parsed.since.as_deref());
                Ok(json_response(
                    200,
                    &self.operation(&repository, caller, "board", arguments)?,
                ))
            }
            ["briefs"] if reads => Ok(json_response(
                200,
                &self.operation(&repository, caller, "briefs.list", json!({"all": true}))?,
            )),
            ["specs"] if reads => self.specs_of(&repository, caller),
            ["specs", id] if reads => self.spec_of(&repository, caller, id),
            ["scenarios"] if reads => self.scenarios_of(&repository, caller),
            ["changes", change] if reads => {
                let mut document =
                    self.operation(&repository, caller, "changes.get", json!({"id": change}))?;
                // an approved brief lets work start; what the gate says of it hangs on the policy too
                if document["data"]["status"] == "approved" {
                    let policy = self.operation(&repository, caller, "policy.get", json!({}))?;
                    document["data"]["policy"] = policy["data"]["state"].clone();
                }
                Ok(json_response(200, &document))
            }
            ["changes", change, "files", id] if reads => {
                self.file_of_change(&repository, caller, change, id, headers)
            }
            ["attachments", sha256, name] if reads => {
                self.file_of_record(&repository, sha256, name, headers)
            }
            ["changes", change, "approve"] if method == "POST" => self.approve(
                &repository,
                caller,
                headers,
                body,
                "briefs.approve",
                |digest| {
                    json!({
                        "changes": [change],
                        "approver": caller.name,
                        "note": CLICK_NOTE,
                        "digest": [format!("{change}={digest}")],
                    })
                },
            ),
            ["board" | "briefs" | "specs" | "scenarios"]
            | ["specs" | "changes", _]
            | ["changes", _, "files", _]
            | ["changes", _, "approve"]
            | ["attachments", _, _] => Err(wrong_method()),
            _ => Err(not_found()),
        }
    }
}

fn first_str<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| obj.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Parses a Vault catalog index body in either single JSON document form (array or object
/// containing `items`/`documents`/`entries`/`works`/`records`) or NDJSON/JSONL form (one JSON
/// object per non-empty line).
fn parse_vault_index_body(body: &str) -> Option<Value> {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        return Some(value);
    }
    let mut rows: Vec<Value> = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let row: Value = serde_json::from_str(trimmed).ok()?;
        rows.push(row);
    }
    if rows.is_empty() {
        None
    } else {
        Some(Value::Array(rows))
    }
}

fn normalize_vault_items(root: &Value) -> Vec<Value> {
    let raw_slice = root
        .as_array()
        .or_else(|| {
            ["items", "documents", "entries", "works", "records"]
                .iter()
                .find_map(|key| root.get(*key).and_then(Value::as_array))
        })
        .map_or_default(Vec::as_slice);
    let mut out = Vec::with_capacity(raw_slice.len());
    for entry in raw_slice {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let id = first_str(
            obj,
            &["id", "docId", "doc_id", "callNumber", "call_number", "slug"],
        )
        .unwrap_or_default();
        let title = first_str(obj, &["title", "name", "summary"]).unwrap_or(id);
        if id.is_empty() && title.is_empty() {
            continue;
        }
        let mut norm = Map::new();
        norm.insert("id".to_string(), Value::String(id.to_string()));
        norm.insert("title".to_string(), Value::String(title.to_string()));
        if let Some(kind) = first_str(obj, &["kind", "type", "category"]) {
            norm.insert("kind".to_string(), Value::String(kind.to_string()));
        }
        if let Some(status) = first_str(obj, &["status", "state", "intake"]) {
            norm.insert("status".to_string(), Value::String(status.to_string()));
        }
        if let Some(updated) = first_str(
            obj,
            &[
                "updatedAt",
                "updated_at",
                "body_verified_at",
                "date",
                "created",
                "createdAt",
                "created_at",
            ],
        ) {
            norm.insert("updatedAt".to_string(), Value::String(updated.to_string()));
        }
        if let Some(path) = first_str(obj, &["path", "source", "uri", "url"]) {
            norm.insert("path".to_string(), Value::String(path.to_string()));
        }
        let mut tags_vec: Vec<Value> = obj
            .get("tags")
            .or_else(|| obj.get("keywords"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|s| Value::String(s.to_string()))
            .collect();
        if let Some(area) = first_str(obj, &["area"])
            && !tags_vec.iter().any(|v| v.as_str() == Some(area))
        {
            tags_vec.push(Value::String(area.to_string()));
        }
        if !tags_vec.is_empty() {
            norm.insert("tags".to_string(), Value::Array(tags_vec));
        }
        out.push(Value::Object(norm));
    }
    out
}

fn vault_item_matches(item: &Value, needle: &str) -> bool {
    for key in ["id", "title", "kind", "status", "path"] {
        if item
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| s.to_ascii_lowercase().contains(needle))
        {
            return true;
        }
    }
    item.get("tags")
        .and_then(Value::as_array)
        .is_some_and(|tags| {
            tags.iter()
                .filter_map(Value::as_str)
                .any(|t| t.to_ascii_lowercase().contains(needle))
        })
}

impl Web for Pages {
    fn handle(
        &self,
        method: &str,
        target: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> WebResponse {
        let caller = match self.identities.identify(target, headers) {
            Ok(caller) => caller,
            Err(failure) => {
                let wants_page =
                    header(headers, "Accept").is_some_and(|accept| accept.contains("text/html"));
                if wants_page && failure.code() == "AUTHENTICATION_REQUIRED" {
                    let page = signed_out(target).into_bytes();
                    return response(401, "text/html; charset=utf-8", page);
                }
                return refused(&failure);
            }
        };
        let before_fragment = target.split('#').next().unwrap_or_default();
        let (path, query) = before_fragment
            .split_once('?')
            .unwrap_or((before_fragment, ""));
        let Some(rest) = path.strip_prefix("/web") else {
            return refused(&error("OPERATION_NOT_FOUND", "the path is not under /web/"));
        };
        let Some(segments) = rest
            .split('/')
            .filter(|segment| !segment.is_empty())
            .map(decoded)
            .collect::<Option<Vec<String>>>()
        else {
            return not_found();
        };
        match segments.first().map(String::as_str) {
            Some("api") => self
                .call(method, &segments[1..], query, &caller, headers, body)
                .unwrap_or_else(|answer| answer),
            _ if method != "GET" && method != "HEAD" => refusal(
                405,
                "OPERATION_NOT_FOUND",
                "the path does not take this method",
            ),
            Some("assets") => match &segments[1..] {
                [name]
                    if !name.starts_with('.')
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) =>
                {
                    self.file(Some(name))
                }
                _ => not_found(),
            },
            _ => self.file(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_may_run_its_own_inline_script_and_no_other() {
        let policy = page_policy("<html><script>a</script></html>");
        assert!(
            policy.ends_with(
                "; script-src 'self' 'sha256-ypeBEsobvcr6wjGzmiPcTaeG7/gUfE5yuYB3ha/uSLs='"
            ),
            "{policy}"
        );
    }

    #[test]
    fn the_signed_out_page_names_the_repository_of_its_address_and_writes_nothing_else_into_itself()
    {
        for (target, heading) in [
            (
                "/web/acme/widget/changes/x",
                "Sign in to read this brief in acme/widget",
            ),
            (
                "/web/acme/widget?page=2",
                "Sign in to see the briefs of acme/widget",
            ),
            (
                "/web/acme/widget/specs",
                "Sign in to see the specs of acme/widget",
            ),
            (
                "/web/acme/widget/specs/spec-id",
                "Sign in to read this spec in acme/widget",
            ),
            ("/web/board", "Sign in to see the board"),
            (
                "/web/acme/widget/board",
                "Sign in to see the board of acme/widget",
            ),
            (
                "/web/acme/widget/scenarios",
                "Sign in to see the scenarios of acme/widget",
            ),
            ("/web/acme/<b>", "Sign in to go on"),
        ] {
            let page = signed_out(target);
            assert!(
                page.contains(&format!("<main><p>canon</p><h1>{heading}</h1>")),
                "{target}: {page}"
            );
        }
    }

    #[test]
    fn a_range_is_a_part_of_the_file_or_past_its_end_or_not_read() {
        for (range, expected) in [
            ("bytes=0-1", Asked::Part(0, 2)),
            ("bytes=0-", Asked::Part(0, 10)),
            ("bytes=4-99999999999999999999999", Asked::Part(4, 6)),
            ("bytes=9-9", Asked::Part(9, 1)),
            ("bytes=-3", Asked::Part(7, 3)),
            ("bytes=-30", Asked::Part(0, 10)),
            ("bytes=10-", Asked::Past),
            ("bytes=-0", Asked::Past),
            ("bytes=3-2", Asked::Whole),
            ("bytes=0-1,4-5", Asked::Whole),
            ("bytes=-", Asked::Whole),
            ("bytes=+1-2", Asked::Whole),
            ("items=0-1", Asked::Whole),
        ] {
            assert_eq!(asked(Some(range), 10), expected, "{range}");
        }
        assert_eq!(asked(None, 10), Asked::Whole);
        assert_eq!(asked(Some("bytes=0-"), 0), Asked::Past);
    }

    #[test]
    fn the_origin_has_no_path_and_no_default_port() {
        for (url, expected) in [
            ("https://Canon.example.com/x", "https://canon.example.com"),
            ("https://canon.example.com:443", "https://canon.example.com"),
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
            ("http://canon.local:80", "http://canon.local"),
        ] {
            assert_eq!(origin(url), expected, "{url}");
        }
    }

    #[test]
    fn normalize_vault_items_handles_catalog_shapes_and_filtering() {
        let root = json!({
            "documents": [
                {
                    "callNumber": "DOC-2026-0001",
                    "title": "Alpha Sync Architecture",
                    "kind": "architecture",
                    "status": "in_force",
                    "updated_at": "2026-12-30T08:00:00Z",
                    "tags": ["alpha", "sync"]
                },
                {
                    "id": "DOC-2026-0002",
                    "title": "Canon Board Notes",
                    "type": "research",
                    "state": "draft",
                    "date": "2026-12-31"
                }
            ]
        });
        let items = normalize_vault_items(&root);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], "DOC-2026-0001");
        assert_eq!(items[0]["updatedAt"], "2026-12-30T08:00:00Z");
        assert!(vault_item_matches(&items[0], "alpha"));
        assert!(!vault_item_matches(&items[0], "canon"));
        assert!(vault_item_matches(&items[1], "canon"));

        // NDJSON / JSONL catalog index format (one JSON object per line)
        let ndjson = concat!(
            "{\"id\":\"DOC-2026-0003\",\"title\":\"Rate Control Draft\",\"kind\":\"design\",\"intake\":\"confirmed\",\"area\":\"alpha\",\"created\":\"2026-12-30\",\"source\":\"projects/alpha/rate\"}\n",
            "\n",
            "{\"id\":\"DOC-2026-0004\",\"title\":\"Beta Spec\",\"kind\":\"research\",\"body_verified_at\":\"2026-12-31\"}\n",
        );
        let parsed_ndjson = parse_vault_index_body(ndjson).expect("ndjson parses");
        let ndjson_items = normalize_vault_items(&parsed_ndjson);
        assert_eq!(ndjson_items.len(), 2);
        assert_eq!(ndjson_items[0]["id"], "DOC-2026-0003");
        assert_eq!(ndjson_items[0]["status"], "confirmed");
        assert_eq!(ndjson_items[0]["updatedAt"], "2026-12-30");
        assert_eq!(ndjson_items[0]["path"], "projects/alpha/rate");
        assert!(vault_item_matches(&ndjson_items[0], "alpha"));
        assert_eq!(ndjson_items[1]["updatedAt"], "2026-12-31");
        assert!(parse_vault_index_body("not json\n").is_none());
    }
}
