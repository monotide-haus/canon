//! The HTTP side of a canon server: one request, its answer, and whether what answered is a canon server this canon speaks
//! with. What an operation says is [`super::client`]'s.

use std::time::Duration;

use atip::Hint;
use canon_model::server;
use serde_json::Value;

use super::address::Address;
use crate::cli_error::{refused, CliError};

/// How long an answer is waited for, a read's too: the server may take 45 seconds to fetch a commit and 60 to run canon, and a
/// call also stands behind the ones before it. A client that leaves earlier calls a working server dead; one that is down is
/// noticed while connecting, within 5 seconds.
pub const WAIT: Duration = Duration::from_secs(150);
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

/// An answer of a canon server of this surface.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    /// The server's version, when it said one.
    pub version: Option<String>,
    pub body: Vec<u8>,
}

/// A repository of a canon server, and the credential kept for that server.
#[derive(Debug)]
pub struct Server<'a> {
    address: &'a Address,
    token: Option<String>,
    agent: ureq::Agent,
    wait: Duration,
}

/// Why a request has no answer: `sent` when the server may have worked on it.
struct Lost {
    why: String,
    sent: bool,
    again: bool,
}

impl<'a> Server<'a> {
    /// The server at `address`, each of whose answers is waited for as long as `wait`.
    pub fn new(address: &'a Address, token: Option<String>, wait: Duration) -> Server<'a> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(wait))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // a redirect is a login page or a wrong address, never a canon server
            .max_redirects(0)
            .allow_non_standard_methods(true)
            .build()
            .into();
        Server {
            address,
            token,
            agent,
            wait,
        }
    }

    /// `/repos/<owner>/<name>`: what every path of the repository starts with.
    pub fn base(&self) -> String {
        format!("/repos/{}", self.address.repository)
    }

    /// Sends `request` until it is answered, three times at most.
    ///
    /// # Errors
    /// `REMOTE_UNAVAILABLE` without an answer, `REMOTE_SERVER_UNSUPPORTED` when what answered is no canon server of this
    /// surface.
    pub fn send(&self, request: &Request) -> Result<Answer, CliError> {
        let mut sent = false;
        for pause in PAUSES.into_iter().map(Some).chain([None]) {
            let lost = match self.once(request) {
                Ok(answer) => return answer,
                Err(lost) => lost,
            };
            sent |= lost.sent;
            match pause.filter(|_| lost.again) {
                Some(pause) => std::thread::sleep(pause),
                None => return Err(self.unavailable(&lost.why, sent)),
            }
        }
        unreachable!("the last pause is none, which returns")
    }

    fn once(&self, request: &Request) -> Result<Result<Answer, CliError>, Lost> {
        let mut built = ureq::http::Request::builder()
            .method(request.method)
            .uri(format!("{}{}", self.address.server, request.path))
            .header(server::VERSION_HEADER, env!("CARGO_PKG_VERSION"));
        if let Some(token) = &self.token {
            built = built.header("Authorization", format!("Bearer {token}"));
        }
        for (name, value) in &request.headers {
            built = built.header(*name, value);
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
                })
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
        match header(server::SURFACE_HEADER) {
            Some(surface) if surface == server::SURFACE => {}
            // something in front of the server says that the server is not there
            None if status >= 500 => {
                return Err(Lost {
                    why: format!("HTTP {status} from what stands in front of it"),
                    sent: true,
                    again: true,
                })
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
            body,
        }))
    }

    /// The one refusal of a server that does not answer.
    fn unavailable(&self, why: &str, sent: bool) -> CliError {
        let recorded = if sent {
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
    }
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
            format!("what answered is no canon server of surface {ours}: another program, a login page, or a canon server older than 0.63"),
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
        let message = body["message"].as_str().unwrap_or("no message");
        return refused(
            "REMOTE_SERVER_UNSUPPORTED",
            format!(
                "the canon server answered HTTP {} with a refusal this canon does not know: {code}: {message}",
                answer.status
            ),
        )
        .hint(Hint::text(
            "install the canon version the server runs, then run the command again",
        ));
    }
    let error = crate::input::error_from(body);
    let server = &address.server;
    let hint = match code {
        "AUTHENTICATION_REQUIRED" => format!(
            "keep a token for this server with `canon login --server {server} --token-stdin`, then run the command again"
        ),
        "REPOSITORY_NOT_FOUND" => format!(
            "check the repository name, `{}`; whoever runs the server adds one with `canon-server import`",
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

    #[test]
    fn server_client_18_a_server_that_never_answers_is_given_up_after_the_stated_time() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = Address {
            server: format!("http://{}", listener.local_addr().expect("an address")),
            repository: "acme/widget".to_string(),
        };
        let server = Server::new(&address, None, Duration::from_millis(300));
        let error = server
            .send(&Request {
                method: "GET",
                path: format!("{}/{}/status", server.base(), server::SURFACE),
                headers: Vec::new(),
                body: None,
            })
            .expect_err("nobody answers");
        assert_eq!(error.code(), "REMOTE_UNAVAILABLE");
        assert!(
            error.message().contains("no answer within 300ms"),
            "{}",
            error.message()
        );
        listener.set_nonblocking(true).expect("a listener");
        assert!(listener.accept().is_ok(), "the call arrived");
        assert!(listener.accept().is_err(), "and was not sent again");
        assert_eq!(WAIT.as_secs(), 150, "what docs/remote/clients.md says");
    }
}
