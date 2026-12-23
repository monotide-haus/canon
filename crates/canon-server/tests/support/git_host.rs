//! A code host on loopback: git's own HTTP server (`git http-backend`) behind a user name and a secret.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use base64::Engine as _;

/// The server; it stops when this is dropped.
pub struct Host {
    /// `http://127.0.0.1:<port>`; a repository is at `<url>/<owner>/<name>.git`.
    pub url: String,
    server: Arc<tiny_http::Server>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Host {
    /// Serve the repositories below `root` to whom `accepts` takes, by user name and secret; it is asked about a request that
    /// carries a credential, and any other request is answered 401.
    pub fn start(root: PathBuf, accepts: impl Fn(&str, &str) -> bool + Send + 'static) -> Host {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let serving = Arc::clone(&server);
        let thread = std::thread::spawn(move || {
            for request in serving.incoming_requests() {
                Host::answer(&root, &accepts, request);
            }
        });
        Host {
            server,
            thread: Some(thread),
            url,
        }
    }

    fn answer(root: &Path, accepts: &impl Fn(&str, &str) -> bool, mut request: tiny_http::Request) {
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|header| header.field.equiv(name))
                .map(|header| header.value.to_string())
        };
        let user = header("Authorization").and_then(|signed| {
            let encoded = signed.strip_prefix("Basic ")?;
            let plain = base64::engine::general_purpose::STANDARD.decode(encoded);
            let plain = String::from_utf8(plain.ok()?).ok()?;
            let (user, secret) = plain.split_once(':')?;
            accepts(user, secret).then(|| user.to_string())
        });
        let Some(user) = user else {
            let challenge =
                tiny_http::Header::from_bytes("WWW-Authenticate", "Basic realm=\"git\"").unwrap();
            let response = tiny_http::Response::empty(401).with_header(challenge);
            drop(request.respond(response));
            return;
        };
        let url = request.url().to_string();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        let mut cgi = Command::new("git");
        cgi.arg("http-backend")
            .env("GIT_PROJECT_ROOT", root)
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("REMOTE_USER", user)
            .env("REQUEST_METHOD", request.method().as_str())
            .env("PATH_INFO", path)
            .env("QUERY_STRING", query)
            .env("CONTENT_TYPE", header("Content-Type").unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        for (name, variable) in [
            ("Git-Protocol", "GIT_PROTOCOL"),
            ("Content-Encoding", "HTTP_CONTENT_ENCODING"),
        ] {
            if let Some(value) = header(name) {
                cgi.env(variable, value);
            }
        }
        let mut body = Vec::new();
        request.as_reader().read_to_end(&mut body).unwrap();
        cgi.env("CONTENT_LENGTH", body.len().to_string());
        let mut child = cgi.spawn().unwrap();
        child.stdin.take().unwrap().write_all(&body).unwrap();
        let out = child.wait_with_output().unwrap().stdout;
        let end = out.windows(4).position(|at| at == b"\r\n\r\n").unwrap();
        let (mut status, mut headers) = (200, Vec::new());
        for line in String::from_utf8_lossy(&out[..end]).lines() {
            let (name, value) = line.split_once(": ").unwrap();
            if name == "Status" {
                status = value[..3].parse().unwrap();
            } else {
                headers.push(tiny_http::Header::from_bytes(name, value).unwrap());
            }
        }
        let mut response = tiny_http::Response::from_data(&out[end + 4..]).with_status_code(status);
        for header in headers {
            response.add_header(header);
        }
        // git may have closed the connection
        drop(request.respond(response));
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}
