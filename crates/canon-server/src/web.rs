//! Everything under `/web/`, behind the sign-on: the built pages, and their calls, which run the same operations as the
//! CLI. Reads are `GET` and run read operations only. An approval is a `POST` from a page of this server's own address,
//! by a listed person, of the digest that page showed.
//!
//! | method and path | answer |
//! |---|---|
//! | `GET /web/…` | the pages (`web.html`), which read the path |
//! | `GET /web/assets/<name>` | a file of the pages |
//! | `GET /web/api/me` | who is signed in, who may approve, and the repositories |
//! | `GET /web/api/repos/{owner}/{name}/briefs` | `briefs list` |
//! | `GET /web/api/repos/{owner}/{name}/changes/{change}` | `changes get`; of an approved brief, `policy` as `policy get` states it |
//! | `GET /web/api/repos/{owner}/{name}/changes/{change}/files/{id}` | the bytes `files get` answers |
//! | `POST /web/api/repos/{owner}/{name}/changes/{change}/approve` | `briefs approve`, from `{"digest": "sha256:…"}`; the brief alone, never the policy |

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::config::Config;
use crate::errors::error;
use crate::identity::{header, Identities};
use crate::run::{
    Acting, Caller, Identify, Invocation, Kind, Operations, Output, Repository, Web, WebResponse,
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
        ["web", owner, name] if named(owner) && named(name) => {
            format!("Sign in to see the briefs of {owner}/{name}")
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

/// A file of a change, sent so that no browser runs it: what agents upload is not the server's page. Pictures and plain
/// text show in the page; everything else is saved.
fn attached(name: &str, bytes: Vec<u8>) -> WebResponse {
    let extension = name
        .rsplit_once('.')
        .map_or_default(|(_, extension)| extension.to_ascii_lowercase());
    let (content_type, shown) = match extension.as_str() {
        "png" => ("image/png", true),
        "jpg" | "jpeg" => ("image/jpeg", true),
        "gif" => ("image/gif", true),
        "webp" => ("image/webp", true),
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
    let mut answer = response(200, content_type, bytes);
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

    /// One operation as the person, at the tip of the default branch. `Err` is the answer to send.
    fn operation(
        &self,
        repository: &Repository,
        caller: &Caller,
        operation: &str,
        arguments: Value,
    ) -> Result<Value, WebResponse> {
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
            .map_err(|failure| refused(&failure))?;
        let document = answer.document().map_err(|failure| refused(&failure))?;
        if answer.run.exit == 0 {
            return Ok(document);
        }
        let status = status_of(document["error"]["code"].as_str().unwrap_or_default());
        Err(json_response(status, &document))
    }

    fn file_of_change(
        &self,
        repository: &Repository,
        caller: &Caller,
        change: &str,
        id: &str,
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
        Ok(attached(data["name"].as_str().unwrap_or(id), bytes))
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
            ["briefs"] if reads => Ok(json_response(
                200,
                &self.operation(&repository, caller, "briefs.list", json!({"all": true}))?,
            )),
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
                self.file_of_change(&repository, caller, change, id)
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
            ["briefs"]
            | ["changes", _]
            | ["changes", _, "files", _]
            | ["changes", _, "approve"] => Err(wrong_method()),
            _ => Err(not_found()),
        }
    }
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
        let path = target.split(['?', '#']).next().unwrap_or_default();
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
                .call(method, &segments[1..], &caller, headers, body)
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
}
