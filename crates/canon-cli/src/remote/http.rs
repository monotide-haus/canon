//! The HTTP side of a canon server: one request, its answer, and whether what answered is a canon server this canon speaks
//! with. What an operation says is [`super::client`]'s.

use std::time::Duration;

use atip::Hint;
use canon_model::server;
use serde_json::Value;

use super::address::Address;
use super::credentials::{Credential, TOKEN_FILE_ENV};
use crate::cli_error::{CliError, refused};

/// How long an answer is waited for, a read's too: the server may take 45 seconds to fetch a commit and 60 to run canon, and a
/// call also stands behind the ones before it. A client that leaves earlier calls a working server dead; one that is down is
/// noticed while connecting, within 5 seconds.
pub const WAIT: Duration = Duration::from_secs(150);

/// The wait of a command: [`WAIT`], or the milliseconds of `CANON_TEST_SERVER_WAIT_MS` in a debug build (the tests' way to reach
/// the end of it without waiting that long).
pub fn wait() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("CANON_TEST_SERVER_WAIT_MS")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
    {
        return Duration::from_millis(millis);
    }
    WAIT
}
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The pauses before a request that got no answer is sent again. A write carries a key, so a repeat adds nothing.
const PAUSES: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(1200)];
/// The largest answer that is read: the gate of a large repository is some hundred kilobytes.
const MAX_ANSWER: u64 = 256 * 1024 * 1024;

/// One request under the server's URL.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: &'static str,
    /// The path and query, from the first `/`.
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
}

impl Request {
    /// Whether it only sends a file, or asks how large one may be: no record comes of it.
    fn is_upload(&self) -> bool {
        matches!(self.method, "PUT" | "OPTIONS")
    }

    fn is_large_file(&self) -> bool {
        self.method == "PUT"
            && self.body.as_ref().is_some_and(|body| {
                u64::try_from(body.len()).is_ok_and(|size| size > server::UPLOAD_ALWAYS_BYTES)
            })
    }
}

/// An answer of a canon server of this surface.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    /// The server's version, when it said one.
    pub version: Option<String>,
    /// The most bytes one file may hold, when it was asked for that.
    pub upload_limit: Option<u64>,
    /// Wait requested by HTTP `Retry-After` (delta-seconds, clamped), when present.
    pub retry_after: Option<Duration>,
    pub body: Vec<u8>,
}

/// Parse HTTP `Retry-After` delta-seconds (clamped to `[1, 60]` seconds).
fn parse_retry_after(raw: Option<&str>) -> Option<Duration> {
    let secs = raw?.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.clamp(1, 60)))
}

/// A repository of a canon server, and the credential kept for that server.
#[derive(Debug)]
pub struct Server<'a> {
    address: &'a Address,
    credential: Credential,
    agent: ureq::Agent,
    wait: Duration,
}

/// Why there is no answer to go on with.
#[derive(Debug)]
pub enum NoAnswer {
    /// The server is not there, or could not do its work now. `sent` when it may have recorded a write all the same.
    Away {
        error: CliError,
        sent: bool,
        retry_after: Option<Duration>,
        /// True when the server or a proxy returned HTTP 429/5xx (warranting read-level patience).
        /// False for client-side timeouts (`Timeout::Global`), refused connections, or DNS errors.
        transient_http: bool,
    },
    /// What answered refused.
    Refused(CliError),
}

impl NoAnswer {
    /// `answer` as the refusal it is; one that says that the server could not do its work leaves open what it did.
    pub fn of(answer: &Answer, address: &Address, sent: bool) -> NoAnswer {
        let error = refusal(answer, address);
        if answer.status >= 500 || answer.status == 429 {
            NoAnswer::Away {
                error,
                sent: sent && answer.status != 429,
                retry_after: answer.retry_after,
                transient_http: true,
            }
        } else {
            NoAnswer::Refused(error)
        }
    }

    pub fn into_error(self) -> CliError {
        match self {
            NoAnswer::Away { error, .. } | NoAnswer::Refused(error) => error,
        }
    }
}

impl From<CliError> for NoAnswer {
    fn from(error: CliError) -> NoAnswer {
        NoAnswer::Refused(error)
    }
}

/// Why a request has no answer: `sent` when the server may have worked on it.
struct Lost {
    why: String,
    sent: bool,
    again: bool,
    retry_after: Option<Duration>,
    transient_http: bool,
}

impl<'a> Server<'a> {
    /// The server at `address`, each of whose answers is waited for as long as `wait`.
    pub fn new(address: &'a Address, credential: Credential, wait: Duration) -> Server<'a> {
        let mut config = ureq::Agent::config_builder()
            .timeout_global(Some(wait))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // a redirect is a login page or a wrong address, never a canon server
            .max_redirects(0)
            .allow_non_standard_methods(true);
        // a proxy the environment names would be handed, in the clear, what is meant for this machine alone
        if address.server.starts_with("http://") && server::is_private_address(&address.server) {
            config = config.proxy(None);
        }
        let agent: ureq::Agent = config.build().into();
        Server {
            address,
            credential,
            agent,
            wait,
        }
    }

    /// `/repos/<owner>/<name>`: what every path of the repository starts with.
    pub fn base(&self) -> String {
        format!("/repos/{}", self.address.repository)
    }

    /// Sends `request` with the credential of the server, once more when the server refused a token of a file that holds
    /// another one by then.
    ///
    /// # Errors
    /// `REMOTE_CREDENTIALS_INVALID` for a token file that holds no token of the server, and those of an answer that did
    /// not come: `REMOTE_UNAVAILABLE`, and `REMOTE_SERVER_UNSUPPORTED` when what answered is no canon server of this
    /// surface.
    pub fn send(&self, request: &Request) -> Result<Answer, NoAnswer> {
        let server = &self.address.server;
        let token = self.credential.token(server)?;
        let answer = self.answered(request, token.as_deref())?;
        // a request refused for its token did nothing, so sending it again repeats nothing
        if answer.status == 401 && matches!(self.credential, Credential::File(_)) {
            // a file that no longer reads holds nothing newer: the server's refusal is the answer
            if let Ok(renewed) = self.credential.token(server)
                && renewed != token
            {
                return self.answered(request, renewed.as_deref());
            }
        }
        Ok(answer)
    }

    /// Sends `request` until it is answered, three times at most.
    fn answered(&self, request: &Request, token: Option<&str>) -> Result<Answer, NoAnswer> {
        let mut sent = false;
        for pause in PAUSES.into_iter().map(Some).chain([None]) {
            let lost = match self.once(request, token) {
                Ok(answer) => return answer.map_err(NoAnswer::Refused),
                Err(lost) => lost,
            };
            sent |= lost.sent;
            match pause.filter(|_| lost.again) {
                Some(pause) => std::thread::sleep(lost.retry_after.unwrap_or(pause)),
                None => {
                    return Err(NoAnswer::Away {
                        error: self.unavailable(&lost.why, sent, request.is_upload()),
                        sent: sent && !request.is_upload(),
                        retry_after: lost.retry_after,
                        transient_http: lost.transient_http,
                    });
                }
            }
        }
        unreachable!("the last pause is none, which returns")
    }

    fn once(
        &self,
        request: &Request,
        token: Option<&str>,
    ) -> Result<Result<Answer, CliError>, Lost> {
        let mut built = ureq::http::Request::builder()
            .method(request.method)
            .uri(format!("{}{}", self.address.server, request.path))
            .header(server::VERSION_HEADER, env!("CARGO_PKG_VERSION"));
        if let Some(token) = token {
            built = built.header("Authorization", format!("Bearer {token}"));
        }
        for (name, value) in &request.headers {
            built = built.header(*name, value);
        }
        // one that is refused says so before the file is on its way; no answer within a second counts as a yes
        if request.is_large_file() {
            built = built.header("Expect", "100-continue");
        }
        let result = match &request.body {
            Some(body) => built.body(body.as_slice()).map(|r| self.agent.run(r)),
            None => built.body(()).map(|r| self.agent.run(r)),
        };
        let mut response = match result {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => return Err(lost(&error, self.wait)),
            // a token or an address that is no header or URL: the text of the error does not repeat it
            Err(error) => {
                return Err(Lost {
                    why: format!("the request cannot be written: {error}"),
                    sent: false,
                    again: false,
                    retry_after: None,
                    transient_http: false,
                });
            }
        };
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let status = response.status().as_u16();
        let version = header(server::VERSION_HEADER);
        let upload_limit =
            header(server::UPLOAD_LIMIT_HEADER).and_then(|limit| limit.trim().parse().ok());
        let retry_after = parse_retry_after(header("Retry-After").as_deref());
        match header(server::SURFACE_HEADER) {
            Some(surface) if surface == server::SURFACE => {}
            None if status == 413 => return Ok(Err(stopped_before(request))),
            // something in front of the server says that the server is not there or rate-limited
            None if status >= 500 || status == 429 => {
                return Err(Lost {
                    why: format!("HTTP {status} from what stands in front of it"),
                    sent: status != 429,
                    again: true,
                    retry_after,
                    transient_http: true,
                });
            }
            other => return Ok(Err(unsupported(other.as_deref(), version.as_deref()))),
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_vec()
            .map_err(|error| lost(&error, self.wait))?;
        Ok(Ok(Answer {
            status,
            version,
            upload_limit,
            retry_after,
            body,
        }))
    }

    /// The one refusal of a server that does not answer.
    fn unavailable(&self, why: &str, sent: bool, upload: bool) -> CliError {
        let recorded = if sent && upload {
            "it was being sent a file, and nothing was recorded"
        } else if sent {
            "the request was sent, so a write may or may not be recorded"
        } else {
            "nothing was sent"
        };
        refused(
            "REMOTE_UNAVAILABLE",
            format!(
                "the canon server {} did not answer ({why}); {recorded}",
                self.address.server
            ),
        )
        .hint(Hint::text(if sent {
            "run the same command again once the server answers: a write it already recorded is answered, not repeated"
        } else {
            "check the address and that the server runs, then run the same command again"
        }))
    }
}

/// `error` as a lost answer. Its text names no header, and the server's URL holds no secret ([`super::address`]).
fn lost(error: &ureq::Error, wait: Duration) -> Lost {
    use ureq::{Error, Timeout};
    let refused_connection =
        matches!(error, Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused);
    let unsent = refused_connection
        || matches!(
            error,
            Error::HostNotFound
                | Error::ConnectionFailed
                | Error::BadUri(_)
                | Error::Tls(_)
                | Error::InvalidProxyUrl
                | Error::Timeout(Timeout::Resolve | Timeout::Connect)
        );
    Lost {
        why: match error {
            Error::Timeout(Timeout::Global) => format!("no answer within {wait:?}"),
            _ => error.to_string(),
        },
        sent: !unsent,
        // a call that used up its whole time is not begun again
        again: !matches!(
            error,
            Error::BadUri(_)
                | Error::HostNotFound
                | Error::InvalidProxyUrl
                | Error::Timeout(Timeout::Global)
        ),
        retry_after: None,
        transient_http: false,
    }
}

/// The refusal of a proxy that takes no request as large as this one.
fn stopped_before(request: &Request) -> CliError {
    let size = request.body.as_ref().map_or(0, Vec::len);
    refused(
        "REMOTE_FILE_TOO_LARGE",
        format!("what stands in front of the canon server takes no request of {size} bytes (HTTP 413); nothing was recorded"),
    )
    .hint(Hint::text(
        "name a smaller file, or have whoever runs the server let requests of this size through its proxy",
    ))
}

fn unsupported(surface: Option<&str>, version: Option<&str>) -> CliError {
    let ours = server::SURFACE;
    let (message, hint) = match surface {
        Some(surface) => (
            format!("the canon server speaks surface {surface} and this canon speaks {ours}"),
            version.map_or_else(
                || "install the canon version the server runs".to_string(),
                |version| format!("install the canon version the server runs: {version}"),
            ),
        ),
        None => (
            format!(
                "what answered is no canon server of surface {ours}: another program, a login page, or a canon server older than 0.63"
            ),
            "check the server address; a server older than 0.63 has to be replaced".to_string(),
        ),
    };
    refused("REMOTE_SERVER_UNSUPPORTED", message).hint(Hint::text(hint))
}

/// The codes with which a canon server refuses a request before its canon runs. What that canon answers comes as it printed it.
pub const SERVER_CODES: &[&str] = &[
    "ACTOR_DENIED",
    "AUTHENTICATION_REQUIRED",
    "CANON_TIMEOUT",
    "COMMIT_NOT_FOUND",
    "COMMIT_REQUIRED",
    "IDEMPOTENCY_KEY_CONFLICT",
    "INPUT_INVALID",
    "INPUT_TOO_LARGE",
    "INTERNAL",
    "OWNER_DENIED",
    "REPOSITORY_NOT_FOUND",
    "ROLE_INVALID",
    "UPLOAD_NOT_FOUND",
    "UPSTREAM_UNAVAILABLE",
    "WRITE_CONFIRMATION_TIMEOUT",
    "WRITE_UNAVAILABLE",
];

/// The error of the envelope `body` of a refusal the server made itself, said by its own code.
pub fn refusal(answer: &Answer, address: &Address) -> CliError {
    let envelope: Value = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    let body = &envelope["error"];
    let code = body["code"].as_str().unwrap_or_default();
    if !SERVER_CODES.contains(&code) {
        let Some(message) = body["message"].as_str().filter(|_| !code.is_empty()) else {
            return refused(
                "REMOTE_SERVER_UNSUPPORTED",
                format!(
                    "what answered HTTP {} names no reason a canon server would",
                    answer.status
                ),
            )
            .hint(Hint::text(
                "check the server address, then run the command again",
            ));
        };
        // its own words: a relay in front of the server refuses for reasons canon has no names for
        return refused(
            "REMOTE_CALL_DENIED",
            format!("refused with HTTP {}: {code}: {message}", answer.status),
        )
        .hint(Hint::text(body["hint"].as_str().unwrap_or(
            "ask whoever runs the server what this refusal wants; if the canon server itself is newer than this canon, install its version",
        )));
    }
    let error = crate::input::error_from(body);
    let server = &address.server;
    let hint = match code {
        "AUTHENTICATION_REQUIRED" => match std::env::var_os(TOKEN_FILE_ENV).filter(|file| !file.is_empty()) {
            Some(file) => format!(
                "the token sent is that of {} (`{TOKEN_FILE_ENV}`); see why the server did not take it, then run the command again",
                std::path::Path::new(&file).display()
            ),
            None => format!(
                "keep a token for this server with `canon login --server {server} --token-stdin`, then run the command again"
            ),
        },
        "REPOSITORY_NOT_FOUND" => format!(
            "check the repository name, `{}`; whoever runs the server adds one with `canon-server import`, and brings one back that a lost volume took with `canon-server restore`",
            address.repository
        ),
        "ROLE_INVALID" => "set CANON_ROLE to planner, implementer, reviewer or orchestrator, or pass it to this command with `--as <role>`".to_string(),
        // a write by nobody: an operation without an `actor` argument is refused by the server alone
        _ if body["field"] == "/actor" && body["reason"] == "MISSING_ARGUMENT" => {
            super::client::NAME_THE_ACTOR.to_string()
        }
        _ => return error,
    };
    error.hint(Hint::text(hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused_with(status: u16, body: &str) -> CliError {
        let answer = Answer {
            status,
            version: None,
            upload_limit: None,
            retry_after: None,
            body: body.as_bytes().to_vec(),
        };
        let address = Address {
            server: "https://canon.example.com".to_string(),
            repository: "acme/widget".to_string(),
        };
        refusal(&answer, &address)
    }

    /// A relay in front of the server has reasons canon has no names for: they reach the reader as the relay wrote them, not as
    /// the advice to install another canon.
    #[test]
    fn a_refusal_canon_has_no_name_for_is_told_in_its_own_words() {
        let error = refused_with(
            403,
            r#"{"error":{"code":"KEY_LOCKED","message":"the key of this team is locked","hint":"unlock it in the settings"}}"#,
        );
        assert_eq!(error.code(), "REMOTE_CALL_DENIED");
        let said = format!("{error:?}");
        for part in [
            "HTTP 403",
            "KEY_LOCKED",
            "the key of this team is locked",
            "unlock it in the settings",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(!said.contains("install"), "{said}");

        let bare = refused_with(403, r#"{"error":{"code":"KEY_LOCKED","message":"locked"}}"#);
        assert!(format!("{bare:?}").contains("ask whoever runs the server"));
        assert_eq!(
            refused_with(403, r#"{"error":{"code":"OWNER_DENIED","message":"no"}}"#).code(),
            "OWNER_DENIED",
            "a code of the server keeps its meaning"
        );
        for none in ["<html>", r#"{"error":{"code":"KEY_LOCKED"}}"#, "{}"] {
            assert_eq!(refused_with(403, none).code(), "REMOTE_SERVER_UNSUPPORTED");
        }
    }

    /// What sending a file of 8 MiB ends in when `answer` comes after the request's head.
    fn sent_to(answer: &'static str) -> CliError {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = Address {
            server: format!("http://{}", listener.local_addr().expect("an address")),
            repository: "acme/widget".to_string(),
        };
        // it ends with the test's process
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a connection");
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).expect("the head");
                    head.push(byte[0]);
                }
                stream.write_all(answer.as_bytes()).expect("answer");
            }
        });
        Server::new(&address, Credential::Kept(None), Duration::from_secs(20))
            .send(&Request {
                method: "PUT",
                path: "/repos/acme/widget/uploads/0".to_string(),
                headers: Vec::new(),
                body: Some(vec![7; 8 << 20]),
            })
            .expect_err("it is not taken")
            .into_error()
    }

    #[test]
    fn server_front_26_a_file_that_is_refused_on_its_way_says_why_and_that_nothing_was_recorded() {
        let proxy =
            sent_to("HTTP/1.1 413 Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        assert_eq!(proxy.code(), "REMOTE_FILE_TOO_LARGE");
        let said = proxy.message();
        assert!(said.contains("8388608"), "{said}");
        assert!(said.contains("nothing was recorded"), "{said}");
        let cut_off = sent_to("HTTP/1.1 100 Continue\r\n\r\n");
        assert_eq!(cut_off.code(), "REMOTE_UNAVAILABLE");
        let said = cut_off.message();
        assert!(said.contains("nothing was recorded"), "{said}");
        assert!(!said.contains("may or may not"), "{said}");
    }

    #[test]
    fn server_client_18_a_server_that_never_answers_is_given_up_after_the_stated_time() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = Address {
            server: format!("http://{}", listener.local_addr().expect("an address")),
            repository: "acme/widget".to_string(),
        };
        let server = Server::new(&address, Credential::Kept(None), Duration::from_millis(300));
        let error = server
            .send(&Request {
                method: "GET",
                path: format!("{}/{}/status", server.base(), server::SURFACE),
                headers: Vec::new(),
                body: None,
            })
            .expect_err("nobody answers")
            .into_error();
        assert_eq!(error.code(), "REMOTE_UNAVAILABLE");
        assert!(
            error.message().contains("no answer within 300ms"),
            "{}",
            error.message()
        );
        listener.set_nonblocking(true).expect("a listener");
        assert!(listener.accept().is_ok(), "the call arrived");
        assert!(listener.accept().is_err(), "and was not sent again");
        assert_eq!(WAIT.as_secs(), 150, "what docs/remote/040-clients.md says");
        assert_eq!(wait(), WAIT, "a command waits that long");
        // canon does not depend on the server's crate, so its limits are read from its source
        let limit = |file: &str, name: &str| {
            let sources =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../canon-server/src");
            let source = std::fs::read_to_string(sources.join(file)).expect("the server's source");
            let (_, value) = source
                .split_once(&format!("const {name}: Duration = Duration::from_secs("))
                .expect(name);
            let (seconds, _) = value.split_once(')').expect(name);
            Duration::from_secs(seconds.parse().expect(name))
        };
        let (run, turn) = (
            limit("run/mod.rs", "RUN_TIMEOUT"),
            limit("line.rs", "PATIENCE"),
        );
        assert!(
            WAIT > run + turn,
            "{run:?} for a run and {turn:?} for its turn"
        );
    }

    #[test]
    fn retry_after_and_transient_status_codes_are_retryable() {
        assert_eq!(parse_retry_after(Some("5")), Some(Duration::from_secs(5)));
        assert_eq!(
            parse_retry_after(Some(" 12 ")),
            Some(Duration::from_secs(12))
        );
        assert_eq!(
            parse_retry_after(Some("999")),
            Some(Duration::from_secs(60))
        );
        assert_eq!(parse_retry_after(Some("0")), Some(Duration::from_secs(1)));
        assert_eq!(parse_retry_after(Some("not-a-number")), None);
        assert_eq!(parse_retry_after(None), None);

        let address = Address {
            server: "https://canon.example.com".to_string(),
            repository: "acme/widget".to_string(),
        };
        for status in [429u16, 503, 504] {
            let answer = Answer {
                status,
                version: None,
                upload_limit: None,
                retry_after: Some(Duration::from_secs(3)),
                body: br#"{"error":{"code":"REMOTE_UNAVAILABLE","message":"busy"}}"#.to_vec(),
            };
            match NoAnswer::of(&answer, &address, false) {
                NoAnswer::Away { retry_after, .. } => {
                    assert_eq!(retry_after, Some(Duration::from_secs(3)));
                }
                NoAnswer::Refused(e) => panic!("expected Away for HTTP {status}, got {e:?}"),
            }
        }
    }
}
