//! A code host on loopback: git's own HTTP server (`git http-backend`) behind a user name and a secret.

#![allow(dead_code, reason = "each test binary uses a part of this module")]

use std::collections::VecDeque;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

/// What becomes of one push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    /// Taken.
    Taken,
    /// Taken once the test calls [`Manner::release`].
    Held,
    /// The host's own rule says no.
    Refused,
    /// The same, and the host answers nothing from then on.
    RefusedThenDown,
    /// Taken, and the answer is lost. `true`: the host answers nothing from then on.
    AnswerLost(bool),
    /// Taken at once, and the answer comes once the test calls [`Manner::release`].
    AnswerHeld,
    /// Never applied, and there is no answer.
    Lost(bool),
}

/// How the host's file store takes a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Files {
    #[default]
    Taken,
    /// The store's own rule says no.
    Refused,
    /// The store answers nothing.
    Down,
}

/// Where the file `sha256` of a bare repository lies, as git LFS keeps it.
pub fn file_at(bare: &Path, sha256: &str) -> PathBuf {
    bare.join("lfs/objects")
        .join(&sha256[..2])
        .join(&sha256[2..4])
        .join(sha256)
}

/// How the host behaves; as a good one until a test says more.
#[derive(Debug, Default)]
pub struct Manner {
    /// The next pushes, first to last; those after them are taken.
    pub next: Mutex<VecDeque<Push>>,
    /// Whether every request fails.
    pub down: AtomicBool,
    /// Whether a request waits for its answer until this is false again.
    pub stalled: AtomicBool,
    /// Whether the answer that brings objects waits until this is false again; what only says which refs there are does not.
    pub held_fetch: AtomicBool,
    /// How many such answers have waited.
    pub held: AtomicUsize,
    /// Whether the host goes down when the next push begins, before it has said which refs it has.
    pub shuts: AtomicBool,
    /// The pushes that arrived.
    pub pushes: AtomicUsize,
    /// How often a git process came to fetch something or to ask which refs there are.
    pub visits: AtomicUsize,
    /// Whether the refusal of a commit the host lacks leaves out which one it is.
    pub names_none: AtomicBool,
    /// What the file store of git LFS does.
    pub files: Mutex<Files>,
    /// The files that do not come when they are fetched, although the store says it has them.
    pub stuck: Mutex<Vec<String>>,
    released: AtomicBool,
}

impl Manner {
    /// Let the push go on that is held, or the next one that would be.
    pub fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }

    fn until_released(&self) {
        while !self.released.swap(false, Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The server; it stops when this is dropped.
pub struct Host {
    /// `http://127.0.0.1:<port>`; a repository is at `<url>/<owner>/<name>.git`.
    pub url: String,
    pub manner: Arc<Manner>,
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
        let manner = Arc::new(Manner::default());
        let behaving = Arc::clone(&manner);
        let thread = std::thread::spawn(move || {
            for request in serving.incoming_requests() {
                Host::answer(&root, &accepts, &behaving, request);
            }
        });
        Host {
            server,
            thread: Some(thread),
            url,
            manner,
        }
    }

    fn answer(
        root: &Path,
        accepts: &impl Fn(&str, &str) -> bool,
        manner: &Manner,
        mut request: tiny_http::Request,
    ) {
        let broken = |request: tiny_http::Request, status: u16| {
            drop(request.respond(tiny_http::Response::empty(status)));
        };
        while manner.stalled.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        if manner.down.load(Ordering::SeqCst) {
            return broken(request, 503);
        }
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
        if query.contains("service=git-receive-pack") && manner.shuts.swap(false, Ordering::SeqCst)
        {
            manner.down.store(true, Ordering::SeqCst);
            return broken(request, 503);
        }
        if query.contains("service=git-upload-pack") {
            manner.visits.fetch_add(1, Ordering::SeqCst);
        }
        if let Some((repository, call)) = path.split_once("/info/lfs/") {
            let (repository, call) = (repository.to_string(), call.to_string());
            let bare = root.join(repository.trim_start_matches('/'));
            return Host::file(&bare, &repository, &call, manner, request);
        }
        let mut push = None;
        if path.ends_with("/git-receive-pack") {
            manner.pushes.fetch_add(1, Ordering::SeqCst);
            push = manner.next.lock().unwrap().pop_front();
        }
        if push == Some(Push::Held) {
            manner.until_released();
        }
        if let Some(Push::Lost(down)) = push {
            manner.down.store(down, Ordering::SeqCst);
            return broken(request, 500);
        }
        let refuses = matches!(push, Some(Push::Refused | Push::RefusedThenDown));
        let hook = root
            .join(
                path.trim_start_matches('/')
                    .trim_end_matches("/git-receive-pack"),
            )
            .join("hooks/pre-receive");
        if refuses {
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            std::fs::write(&hook, "#!/bin/sh\necho no >&2\nexit 1\n").unwrap();
            let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&hook, runs).unwrap();
        }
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
        let mut out = child.wait_with_output().unwrap().stdout;
        if manner.names_none.load(Ordering::SeqCst) {
            const LACKS: &[u8] = b"not our ref ";
            if let Some(at) = out.windows(LACKS.len()).position(|some| some == LACKS) {
                // as long as before, since the line begins with its length
                out[at + LACKS.len()..][..40].fill(b'-');
            }
        }
        if manner.held_fetch.load(Ordering::SeqCst) && out.windows(4).any(|at| at == b"PACK") {
            manner.held.fetch_add(1, Ordering::SeqCst);
            while manner.held_fetch.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if refuses {
            std::fs::remove_file(&hook).unwrap();
        }
        if push == Some(Push::AnswerHeld) {
            manner.until_released();
        }
        if push == Some(Push::RefusedThenDown) {
            manner.down.store(true, Ordering::SeqCst);
        }
        if let Some(Push::AnswerLost(down)) = push {
            manner.down.store(down, Ordering::SeqCst);
            return broken(request, 500);
        }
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

impl Host {
    /// One call of git LFS for the repository `bare`: its batch call, and a file sent or fetched as it says.
    fn file(
        bare: &Path,
        repository: &str,
        call: &str,
        manner: &Manner,
        mut request: tiny_http::Request,
    ) {
        let files = *manner.files.lock().unwrap();
        let mut body = Vec::new();
        request.as_reader().read_to_end(&mut body).unwrap();
        let header = |name: &'static str| {
            let mut held = request.headers().iter();
            held.find(|header| header.field.equiv(name))
                .map(|header| header.value.to_string())
        };
        let (status, said) = match call.strip_prefix("objects/") {
            _ if files == Files::Down => (503, Vec::new()),
            Some("batch") => {
                let asked: Value = serde_json::from_slice(&body).unwrap();
                let sends = asked["operation"] == "upload";
                let base = format!("http://{}{repository}/info/lfs", header("Host").unwrap());
                let signed = json!({"Authorization": header("Authorization")});
                let mut objects = Vec::new();
                for object in asked["objects"].as_array().unwrap() {
                    let sha256 = object["oid"].as_str().unwrap();
                    let held = file_at(bare, sha256).is_file();
                    let step =
                        json!({"href": format!("{base}/objects/{sha256}"), "header": signed});
                    let mut answer = object.clone();
                    match (sends, held) {
                        (true, false) if files == Files::Refused => {
                            answer["error"] = json!({"code": 422, "message": "over the quota"});
                        }
                        (true, false) => answer["actions"] = json!({"upload": step}),
                        (true, true) => {}
                        (false, true) => answer["actions"] = json!({"download": step}),
                        (false, false) => {
                            answer["error"] =
                                json!({"code": 404, "message": "Object does not exist"});
                        }
                    }
                    objects.push(answer);
                }
                let answer = json!({"transfer": "basic", "objects": objects});
                (200, answer.to_string().into_bytes())
            }
            Some(sha256) if request.method() == &tiny_http::Method::Put => {
                let place = file_at(bare, sha256);
                std::fs::create_dir_all(place.parent().unwrap()).unwrap();
                std::fs::write(place, body).unwrap();
                (200, Vec::new())
            }
            Some(sha256)
                if manner
                    .stuck
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|held| held == sha256) =>
            {
                (500, Vec::new())
            }
            Some(sha256) => match std::fs::read(file_at(bare, sha256)) {
                Ok(bytes) => (200, bytes),
                Err(_) => (404, Vec::new()),
            },
            None => (404, Vec::new()),
        };
        let kind = tiny_http::Header::from_bytes("Content-Type", "application/vnd.git-lfs+json");
        let response = tiny_http::Response::from_data(said)
            .with_status_code(status)
            .with_header(kind.unwrap());
        drop(request.respond(response));
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // a test that failed while a push, stall, or fetch was held: the server's thread waits for this
        self.manner.stalled.store(false, Ordering::SeqCst);
        self.manner.held_fetch.store(false, Ordering::SeqCst);
        self.manner.release();
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}
