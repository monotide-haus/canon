//! The server's HTTP front. Every request is answered on a thread of its own:
//!
//! - `/healthz`: the server listens. No credential, no repository, no lock.
//! - `/web/...`: the pages ([`Web`]).
//! - `/repos/<owner>/<name>/uploads/<sha256>`: the bytes of a file ([`Uploads`]); `OPTIONS` says how large one may be.
//! - `/repos/<owner>/<name>/v2/...`: canon's operations as `atip` serves them on HTTP, and their OpenAPI document. A
//!   request that accepts [`RUN_JSON`] is answered with what the binary printed and its exit status, so that the canon
//!   client says what local canon says; any other with canon's envelope, as ATIP-0014 maps it to HTTP.
//!
//! One line of JSON per request goes to stderr: the method, the path without its query, the status, the time, the name of
//! the caller's token, the repository and the operation. No header, body or query is logged.

use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use atip::http::{self, Access, Deployment, Framed, Head, Refusal, Response, Target};
use atip::outcome::{BODY_TIMEOUT, FRAMING_REASONS, condition_status};
use atip::{Catalog, Condition};
use canon_model::server::{
    ACTOR_HEADER, FILE_HEADER, MIB, OUTPUT_HEADER, ROLE_HEADER, RUN_JSON, SESSION_HEADER,
    SESSION_ORIGIN_HEADER, SURFACE, SURFACE_HEADER, UPLOAD_LIMIT_HEADER, VERSION_HEADER,
};
use serde_json::{Map, Value, json};

use crate::VERSION;
use crate::config::DirectivesConfig;
use crate::directives_text;
use crate::errors::error;
use crate::run::{
    Acting, Answer, Body, Caller, Hook, Identify, Invocation, Kind, Operations, Output, Placed,
    Repository, Web, WebResponse, is_about_works,
};
use crate::uploads::{Taken, Uploads, is_sha256};

/// The most requests taken at once; one more is told to come again. Most of them wait, for the lock of their repository or for
/// a place in the [`crate::line::Line`], which says by the processors and the memory how many runs of canon there are at a time.
/// So there is room here for all who come together, such as a few sessions that end and each save and release 20 works. A
/// request that waits holds a thread and its document, mostly a few KiB: some MiB for all of them. A document may have 8 MiB,
/// so they never hold more than 1 GiB; an uploaded file goes to the disk as it arrives.
const MAX_IN_FLIGHT: usize = 128;
/// How many files are on their way to browsers at a time. A video that is paused holds its connection, so they are counted
/// apart from the requests above, which an agent's write is one of.
const MAX_DOWNLOADS: usize = 128;

/// The largest body the web pages take.
const WEB_MAX_BYTES: u64 = 1024 * 1024;

/// How often old uploads are removed.
const SWEEP_EVERY: Duration = Duration::from_hours(1);

/// The path that says the server listens.
const HEALTH: &str = "/healthz";

/// What the front answers with.
pub struct Front {
    operations: Arc<Operations>,
    identify: Arc<dyn Identify>,
    web: Option<Arc<dyn Web>>,
    webhook: Option<Arc<dyn Hook>>,
    uploads: Uploads,
    /// The files on their way out.
    downloads: Arc<AtomicUsize>,
    /// The server's public address, without a trailing `/`.
    url: String,
    directives: Option<DirectivesConfig>,
    openapi: OnceLock<Value>,
}

impl std::fmt::Debug for Front {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Front")
            .field("url", &self.url)
            .field("web", &self.web.is_some())
            .field("webhook", &self.webhook.is_some())
            .finish_non_exhaustive()
    }
}

/// One of the places a count allows, given back when it is dropped.
#[derive(Debug)]
pub(crate) struct Place(Arc<AtomicUsize>);

impl Place {
    /// A place among at most `most`; `None` when all are taken.
    pub(crate) fn take(count: &Arc<AtomicUsize>, most: usize) -> Option<Place> {
        count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |taken| {
                (taken < most).then_some(taken + 1)
            })
            .ok()
            .map(|_| Place(Arc::clone(count)))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Body,
}

impl From<WebResponse> for Reply {
    fn from(response: WebResponse) -> Reply {
        Reply {
            status: response.status,
            headers: response.headers,
            body: response.body,
        }
    }
}

impl From<Response> for Reply {
    fn from(response: Response) -> Reply {
        Reply {
            status: response.status,
            headers: response.headers,
            body: Body::Bytes(response.body.into_bytes()),
        }
    }
}

impl Reply {
    fn json(status: u16, content_type: &str, body: &Value) -> Reply {
        Reply {
            status,
            headers: vec![
                ("Content-Type", content_type.to_string()),
                ("Cache-Control", "no-store".to_string()),
            ],
            body: Body::Bytes(atip::envelope::line(body).into_bytes()),
        }
    }
}

/// What the log line says beside the request and its status.
#[derive(Default)]
struct Noted {
    caller: Option<String>,
    repository: Option<Repository>,
    operation: Option<String>,
    /// Of a read whose answers are kept: whether this one was.
    kept: Option<bool>,
}

fn header<'h>(headers: &'h [(String, String)], name: &str) -> Option<&'h str> {
    headers
        .iter()
        .find(|(held, _)| held.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// A header of percent-encoded UTF-8, as the client sends the actor, the session and the role.
fn decoded(headers: &[(String, String)], name: &str) -> Result<Option<String>, atip::Error> {
    header(headers, name)
        .map(|value| {
            http::percent_decode(value.trim()).ok_or_else(|| {
                error("INPUT_INVALID", format!("{name} is percent-encoded UTF-8"))
                    .reason("SYNTAX")
                    .field("")
            })
        })
        .transpose()
}

/// Reads at most `limit` bytes of the body, and one more to show that it is longer.
fn body_of(request: &mut tiny_http::Request, limit: u64) -> Result<Vec<u8>, atip::Error> {
    let mut body = Vec::new();
    request
        .as_reader()
        .take(limit.saturating_add(1))
        .read_to_end(&mut body)
        .map_err(|problem| {
            crate::run::log_problem("a body cannot be read", &problem);
            error("INPUT_INVALID", "the body did not arrive whole")
                .reason("SYNTAX")
                .field("")
        })?;
    Ok(body)
}

fn declares_more_than(request: &tiny_http::Request, limit: u64) -> bool {
    request
        .body_length()
        .is_some_and(|length| u64::try_from(length).map_or(true, |length| length > limit))
}

fn too_large(limit: u64) -> atip::Error {
    error("INPUT_TOO_LARGE", format!("the body is over {limit} bytes"))
        .reason("TOO_MANY_BYTES")
        .field("")
}

/// The HTTP status of canon's failure `failure` (ATIP-0014 Table T3), read from the envelope's `error`.
fn failure_status(catalog: &Catalog, failure: &Value) -> u16 {
    let code = failure["code"].as_str().unwrap_or_default();
    if code == "AUTHENTICATION_REQUIRED" {
        return 401;
    }
    if code == "INPUT_INVALID" {
        return match failure["reason"].as_str() {
            Some(reason) if FRAMING_REASONS.contains(&reason) => 400,
            Some(BODY_TIMEOUT) => 408,
            _ => 422,
        };
    }
    let verdict = code == "UNVERIFIABLE"
        || catalog
            .error_entry(code)
            .is_some_and(|entry| entry["verdict"] == true);
    if verdict {
        return 422;
    }
    match atip::condition_of(code) {
        Some(Condition::Expired) if failure["field"] == "/id" => 410,
        Some(condition) => condition_status(condition),
        None => 500,
    }
}

/// canon's envelope as the HTTP binding answers it, with the revision and the commit under `meta.x-canon`.
fn envelope_reply(
    catalog: &Catalog,
    base: &str,
    call: &http::Call<'_>,
    dry: bool,
    answer: &Answer,
    directives: Option<&DirectivesConfig>,
) -> Result<Reply, atip::Error> {
    let mut envelope = answer.document()?;
    directives_text::enrich_directive_envelope(directives, call.id(), &mut envelope);
    let meta = &mut envelope["meta"];
    if !meta["x-canon"].is_object() {
        meta["x-canon"] = json!({});
    }
    meta["x-canon"]["revision"] = json!(answer.revision);
    meta["x-canon"]["commit"] = json!(answer.commit);
    let mut reply = if envelope["ok"] == true {
        let mut reply = Reply::json(200, http::JSON, &envelope);
        let (collection, verb) = atip::id::split(call.id());
        if let (false, "create", Some(collection), Some(item)) =
            (dry, verb, collection, envelope["data"]["id"].as_str())
        {
            reply.status = 201;
            reply.headers.push((
                "Location",
                format!(
                    "{base}/{}/{collection}/{}",
                    catalog.surface(),
                    atip::step::encode_segment(item)
                ),
            ));
        }
        reply
    } else {
        let status = failure_status(catalog, &envelope["error"]);
        let code = envelope["error"]["code"].as_str().unwrap_or_default();
        let mut problem = Map::new();
        problem.insert(
            "type".into(),
            json!(format!("{base}/{}/schema/errors/{code}", catalog.surface())),
        );
        problem.insert(
            "title".into(),
            catalog
                .error_entry(code)
                .map_or_else(|| json!(code), |entry| entry["meaning"].clone()),
        );
        problem.insert("status".into(), json!(status));
        problem.insert("detail".into(), envelope["error"]["message"].clone());
        let retry = envelope["error"]["retryAfter"].as_u64();
        if let Value::Object(members) = envelope {
            problem.extend(members);
        }
        let mut reply = Reply::json(status, http::PROBLEM_JSON, &Value::Object(problem));
        if let Some(seconds) = retry.filter(|_| matches!(status, 429 | 503 | 504)) {
            reply.headers.push(("Retry-After", seconds.to_string()));
        }
        reply
    };
    if call.accept_query {
        reply.headers.push(("Accept-Query", http::JSON.to_string()));
    }
    Ok(reply)
}

impl Front {
    /// The front of a server reachable at `url`, whose uploads are kept in `uploads`.
    pub fn new(
        operations: Arc<Operations>,
        identify: Arc<dyn Identify>,
        web: Option<Arc<dyn Web>>,
        uploads: Uploads,
        url: &str,
    ) -> Front {
        Front {
            operations,
            identify,
            web,
            webhook: None,
            uploads,
            downloads: Arc::default(),
            url: url.trim_end_matches('/').to_string(),
            directives: None,
            openapi: OnceLock::new(),
        }
    }

    /// The same, assembling live directive text from `directives` on read responses.
    #[must_use]
    pub fn with_directives(mut self, directives: Option<DirectivesConfig>) -> Front {
        self.directives = directives;
        self
    }

    /// The same, handing the webhook's path to `webhook`.
    #[must_use]
    pub fn with_webhook(mut self, webhook: Arc<dyn Hook>) -> Front {
        self.webhook = Some(webhook);
        self
    }

    fn deployment(base: &str) -> Deployment<'_> {
        Deployment {
            base,
            challenge: "Bearer realm=\"canon\"",
            invalid_challenge: "Bearer realm=\"canon\", error=\"invalid_token\"",
            max_age: 300,
            private: true,
        }
    }

    /// The problem answer of a refusal of the server's own.
    fn refuse(&self, base: &str, operation: Option<&str>, failure: atip::Error) -> Reply {
        let mut refusal = Refusal::of_error(failure);
        if let Some(operation) = operation {
            refusal = refusal.on(operation, false);
        }
        refusal
            .respond(&self.operations.served().catalog, &Self::deployment(base))
            .into()
    }

    fn not_found(&self) -> Reply {
        self.refuse(
            &self.url,
            None,
            error("OPERATION_NOT_FOUND", "no route matches this path"),
        )
    }

    fn web(&self, request: &mut tiny_http::Request, headers: &[(String, String)]) -> Reply {
        let Some(web) = &self.web else {
            return self.not_found();
        };
        if declares_more_than(request, WEB_MAX_BYTES) {
            return self.refuse(&self.url, None, too_large(WEB_MAX_BYTES));
        }
        let body = match body_of(request, WEB_MAX_BYTES) {
            Ok(body) if u64::try_from(body.len()).is_ok_and(|length| length <= WEB_MAX_BYTES) => {
                body
            }
            Ok(_) => return self.refuse(&self.url, None, too_large(WEB_MAX_BYTES)),
            Err(failure) => return self.refuse(&self.url, None, failure),
        };
        web.handle(request.method().as_str(), request.url(), headers, &body)
            .into()
    }

    /// The repository of the path, when the server holds it and the caller reaches it.
    fn repository(
        &self,
        owner: &str,
        name: &str,
        caller: &Caller,
    ) -> Result<Repository, atip::Error> {
        let unknown = || error("REPOSITORY_NOT_FOUND", "the server has no such repository");
        let repository = Repository::parse(&format!("{owner}/{name}")).map_err(|problem| {
            crate::run::log_problem("a path names no repository", &problem);
            unknown()
        })?;
        if !caller.may(&repository) {
            return Err(
                error("OWNER_DENIED", "the caller is not allowed this repository")
                    .reason("NOT_ALLOWED"),
            );
        }
        // before the list: a fill that ends between the two is told to come again, not that there is no such repository
        if let Some(refusal) = self.operations.awaited(&repository) {
            return Err(refusal);
        }
        if self.operations.repositories()?.contains(&repository) {
            Ok(repository)
        } else {
            Err(unknown())
        }
    }

    fn upload(
        &self,
        request: &mut tiny_http::Request,
        base: &str,
        repository: &Repository,
        sha256: &str,
    ) -> Reply {
        let limit = self.uploads.limit();
        if request.method().as_str() == "OPTIONS" {
            return Reply {
                status: 204,
                headers: vec![
                    ("Allow", "PUT, OPTIONS".to_string()),
                    ("Cache-Control", "no-store".to_string()),
                    (UPLOAD_LIMIT_HEADER, limit.to_string()),
                ],
                body: Body::Bytes(Vec::new()),
            };
        }
        if request.method().as_str() != "PUT" {
            let mut reply = self.refuse(
                base,
                None,
                error("INPUT_INVALID", "an upload is sent with PUT")
                    .reason("SYNTAX")
                    .field(""),
            );
            reply.status = 405;
            reply.headers.push(("Allow", "PUT, OPTIONS".to_string()));
            return reply;
        }
        if declares_more_than(request, limit) {
            return self.refuse(base, None, too_large(limit));
        }
        match self.uploads.put(repository, sha256, request.as_reader()) {
            Ok(new) => Reply::json(
                if new { 201 } else { 200 },
                http::JSON,
                &json!({"ok": true, "data": {"sha256": sha256}}),
            ),
            Err(failure) => self.refuse(base, None, failure),
        }
    }

    /// The files the request names, each an upload of this repository. A call that may not leave them gives room to move them to.
    fn files(
        &self,
        repository: &Repository,
        headers: &[(String, String)],
        taken: Option<&Taken>,
    ) -> Result<Vec<Placed>, atip::Error> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(FILE_HEADER))
            // what stands between may join the lines of one name with a comma (RFC 9110 5.3); in a path it is `%2C`
            .flat_map(|(_, value)| value.split(','))
            .map(|value| {
                let (sha256, path) = value
                    .trim()
                    .split_once(' ')
                    .filter(|(sha256, _)| is_sha256(sha256))
                    .and_then(|(sha256, path)| Some((sha256, http::percent_decode(path)?)))
                    .ok_or_else(|| {
                        error(
                            "INPUT_INVALID",
                            "Canon-File is `<sha256> <percent-encoded relative path>`",
                        )
                        .reason("SYNTAX")
                        .field("")
                    })?;
                let held = match taken {
                    Some(taken) => self.uploads.take(repository, sha256, taken),
                    None => self.uploads.find(repository, sha256),
                };
                let source = held.ok_or_else(|| {
                    error(
                        "UPLOAD_NOT_FOUND",
                        format!("no upload {sha256}: send the file again"),
                    )
                })?;
                Ok(Placed { path, source })
            })
            .collect()
    }

    fn discovery(&self, base: &str, target: &Target<'_>, head: &Head<'_>) -> Reply {
        let catalog = &self.operations.served().catalog;
        if *target != Target::OpenApi {
            return http::discovery(catalog, &Self::deployment(base), target, head).into();
        }
        let mut document = self.openapi.get_or_init(|| catalog.openapi()).clone();
        document["servers"] = json!([{"url": base}]);
        Reply::json(200, http::JSON, &document)
    }

    /// One request under `/repos/<owner>/<name>/v2`.
    fn operate(
        &self,
        request: &mut tiny_http::Request,
        headers: &[(String, String)],
        (prefix, base): (&str, &str),
        repository: &Repository,
        caller: &Caller,
        noted: &mut Noted,
    ) -> Reply {
        let catalog = &self.operations.served().catalog;
        let method = request.method().as_str().to_string();
        let target = request.url().to_string();
        let mut head = Head::new(&method, &target);
        head.content_type = header(headers, "Content-Type");
        head.content_length = request
            .body_length()
            .and_then(|length| u64::try_from(length).ok());
        head.transfer_encoding = header(headers, "Transfer-Encoding").is_some();
        head.idempotency_key = header(headers, "Idempotency-Key");
        head.if_none_match = header(headers, "If-None-Match");
        // every route under `/repos/` needs the caller identified above
        let access = Access {
            caller: true,
            open: &|_| false,
        };
        let framed = match http::frame(catalog, prefix, &head, access) {
            Ok(Framed::Call(call)) => call,
            Ok(Framed::Options {
                allow,
                accept_query,
            }) => return http::options(catalog, base, &allow, accept_query).into(),
            Ok(Framed::Discovery(target)) => return self.discovery(base, &target, &head),
            Err(refusal) => return refusal.respond(catalog, &Self::deployment(base)).into(),
        };
        let id = framed.id();
        noted.operation = Some(id.to_string());
        // held until the answer is there; from here on every refusal removes the files as well
        let taken = is_about_works(id).then(|| self.uploads.taken(repository));
        let files = self.files(repository, headers, taken.as_ref());
        let body = if framed.has_body {
            match body_of(request, framed.max_bytes()) {
                Ok(body) => body,
                Err(failure) => return self.refuse(base, Some(id), failure),
            }
        } else {
            Vec::new()
        };
        let mut document = match framed.assemble(catalog, &body) {
            Ok(document) => document,
            Err(refusal) => return refusal.respond(catalog, &Self::deployment(base)).into(),
        };
        let key = match document.remove("idempotencyKey") {
            Some(Value::String(key)) => Some(key),
            _ => None,
        };
        let run_form = header(headers, "Accept").is_some_and(|accept| accept.contains(RUN_JSON));
        let output = if run_form && header(headers, OUTPUT_HEADER) == Some("text") {
            Output::Text
        } else {
            Output::Json
        };
        let dry = document.get("dryRun") == Some(&Value::Bool(true));
        let answered = (|| {
            let actor = decoded(headers, ACTOR_HEADER)?;
            let session = decoded(headers, SESSION_HEADER)?;
            // One of two plain words; any other value is no word of it, and refuses nothing.
            let session_origin = header(headers, SESSION_ORIGIN_HEADER).map(str::trim);
            let role = decoded(headers, ROLE_HEADER)?;
            let files = files?;
            let invocation = Invocation {
                repository,
                operation: id,
                input: document,
                commit: None,
                caller,
                acting: Acting::Agent {
                    actor: actor.as_deref(),
                    session: session.as_deref(),
                    session_origin,
                    role: role.as_deref(),
                },
                key: key.as_deref(),
                files,
                output,
            };
            self.operations.call_noting(invocation, &mut noted.kept)
        })();
        let replied = answered.and_then(|answer| {
            if run_form {
                let run = serde_json::to_value(&answer.run).map_err(|problem| {
                    crate::run::log_problem("an answer does not serialize", &problem);
                    error("INTERNAL", "the answer does not serialize")
                })?;
                Ok(Reply::json(200, RUN_JSON, &run))
            } else {
                envelope_reply(
                    catalog,
                    base,
                    &framed,
                    dry,
                    &answer,
                    self.directives.as_ref(),
                )
            }
        });
        replied.unwrap_or_else(|failure| self.refuse(base, Some(id), failure))
    }

    fn route(
        &self,
        request: &mut tiny_http::Request,
        headers: &[(String, String)],
        noted: &mut Noted,
    ) -> Reply {
        let target = request.url().to_string();
        let path = target
            .split_once('?')
            .map_or(target.as_str(), |(path, _)| path);
        // the webhook reads its own body and checks its own sender
        if let Some(webhook) = self.webhook.as_ref().filter(|hook| hook.path() == path) {
            let length = request
                .body_length()
                .and_then(|length| u64::try_from(length).ok());
            let method = request.method().as_str().to_string();
            return webhook
                .answer(&method, headers, length, request.as_reader())
                .into();
        }
        if path == "/web" || path.starts_with("/web/") {
            return self.web(request, headers);
        }
        let Some((owner, name, rest)) = path.strip_prefix("/repos/").and_then(|rest| {
            let mut parts = rest.splitn(3, '/');
            Some((
                parts.next()?,
                parts.next()?,
                parts.next().unwrap_or_default(),
            ))
        }) else {
            return self.not_found();
        };
        let prefix = format!("/repos/{owner}/{name}");
        let base = format!("{}{prefix}", self.url);
        let caller = match self.identify.identify(path, headers) {
            Ok(caller) => caller,
            Err(failure) => return self.refuse(&base, None, failure),
        };
        noted.caller = Some(caller.name.clone());
        // a sign-on token is for the web pages: under `/repos/` it would act without a role
        if caller.kind == Kind::Person {
            return self.refuse(
                &base,
                None,
                error(
                    "OWNER_DENIED",
                    "a person's sign-on is taken by the web pages only",
                )
                .reason("NOT_ALLOWED"),
            );
        }
        let repository = match self.repository(owner, name, &caller) {
            Ok(repository) => repository,
            Err(failure) => return self.refuse(&base, None, failure),
        };
        noted.repository = Some(repository.clone());
        match rest.strip_prefix("uploads/") {
            Some(_) if !caller.may_write => self.refuse(
                &base,
                None,
                error("OWNER_DENIED", "this token reads only").reason("NOT_ALLOWED"),
            ),
            Some(sha256) => self.upload(request, &base, &repository, sha256),
            None => self.operate(
                request,
                headers,
                (&prefix, &base),
                &repository,
                &caller,
                noted,
            ),
        }
    }

    /// What a request gets while the places for its kind are taken.
    fn busy(&self) -> Reply {
        self.refuse(
            &self.url,
            None,
            error(
                "UPSTREAM_UNAVAILABLE",
                "the server answers as many requests as it can",
            )
            .retry_after(5),
        )
    }

    /// Answers one request, which has `place` among those in flight, and logs it.
    fn handle(&self, mut request: tiny_http::Request, place: Place) {
        let started = Instant::now();
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|header| {
                (
                    header.field.as_str().as_str().to_string(),
                    header.value.as_str().to_string(),
                )
            })
            .collect();
        let mut noted = Noted::default();
        let mut reply = self.route(&mut request, &headers, &mut noted);
        let place = if matches!(reply.body, Body::File(..)) {
            // a file may take as long as its reader likes: the place goes to the next request
            drop(place);
            let place = Place::take(&self.downloads, MAX_DOWNLOADS);
            if place.is_none() {
                reply = self.busy();
            }
            place
        } else {
            Some(place)
        };
        finish(request, reply, started, &noted);
        drop(place);
    }
}

fn finish(request: tiny_http::Request, reply: Reply, started: Instant, noted: &Noted) {
    let path = request.url().split('?').next().unwrap_or_default();
    let mut line = json!({
        "event": "request",
        "method": request.method().as_str(),
        "path": path,
        "status": reply.status,
        "ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "caller": noted.caller,
        "repository": noted.repository.as_ref().map(Repository::to_string),
        "operation": noted.operation,
    });
    if let Some(kept) = noted.kept {
        line["kept"] = kept.into();
    }
    eprintln!("{line}");
    let length = usize::try_from(reply.body.length()).ok();
    let body: Box<dyn Read + Send> = match reply.body {
        Body::Bytes(bytes) => Box::new(Cursor::new(bytes)),
        Body::File(file, length) => Box::new(file.take(length)),
    };
    let mut response =
        tiny_http::Response::new(reply.status.into(), Vec::new(), body, length, None)
            // a player reads the length of a part before it plays it
            .with_chunked_threshold(usize::MAX);
    let about = [(VERSION_HEADER, VERSION), (SURFACE_HEADER, SURFACE)];
    let headers = reply
        .headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .chain(about);
    for (name, value) in headers {
        if let Ok(header) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            response.add_header(header);
        }
    }
    // a client that went away is no reason to stop serving the others
    let _ = request.respond(response);
}

/// Listen on `address`, for requests with a body of up to 32 MiB, or as large as one of `uploads` when that is more.
///
/// # Errors
/// When the address cannot be used.
pub fn listen(address: &str, uploads: &Uploads) -> Result<tiny_http::Server, String> {
    let problem = |why: &dyn std::fmt::Display| format!("cannot listen on {address}: {why}");
    // room for the head and the framing beside the file
    let most = uploads.limit().saturating_add(MIB).max(32 * MIB);
    tiny_http::Server::new(tiny_http::ServerConfig {
        addr: tiny_http::ConfigListenAddr::from_socket_addrs(address).map_err(|e| problem(&e))?,
        ssl: None,
        most_bytes: Some(most),
    })
    .map_err(|e| problem(&e))
}

/// Serves `server` until the process ends.
pub fn serve(front: &Arc<Front>, server: &tiny_http::Server) -> ! {
    front.uploads.clear_taken();
    let sweeping = Arc::clone(front);
    std::thread::spawn(move || {
        loop {
            sweeping.uploads.sweep(SystemTime::now());
            std::thread::sleep(SWEEP_EVERY);
        }
    });
    let in_flight = Arc::new(AtomicUsize::new(0));
    loop {
        let request = match server.recv() {
            Ok(request) => request,
            Err(problem) => {
                crate::run::log_problem("a connection is not taken", &problem);
                continue;
            }
        };
        let health = request.url() == HEALTH;
        let place = if health || request.on_spare_place() {
            None
        } else {
            Place::take(&in_flight, MAX_IN_FLIGHT)
        };
        let Some(place) = place else {
            let reply = if health {
                Reply::json(200, http::JSON, &json!({"ok": true, "version": VERSION}))
            } else {
                front.busy()
            };
            finish(request, reply, Instant::now(), &Noted::default());
            continue;
        };
        let front = Arc::clone(front);
        let spawned = std::thread::Builder::new().spawn(move || front.handle(request, place));
        if let Err(problem) = spawned {
            // the request went with the closure, which answers it 500
            crate::run::log_problem("a thread does not start", &problem);
        }
    }
}
