//! canon as a client of a canon server: a command whose [`super::address`] names one is one HTTP call with the input
//! document the command line makes, and its answer is what the server's canon printed.
//!
//! - The document is what the caller gave; the files it names are uploaded first. The actor, the session and the role of
//!   the environment travel beside it, as they stand beside a command run here.
//! - The server runs the same `canon` and returns its output, its messages and its exit status, in the form this command
//!   was asked for; they are printed as they came. So text and JSON are those of local mode, by one path.
//! - Nothing is read from or written to the folder here, and git does not run.
//!
//! The commands of [`LOCAL`] work on this machine in both modes.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use atip::Hint;
use atip::doc::{Argument, ValueType};
use atip::input::{Host, Received, Spec};
use canon_model::server::{self, Run};
use serde_json::{Map, Value, json};

use super::address::{self, Address};
use super::http::{self, NoAnswer, Request, Server};
use super::kept::{Shelf, Who};
use super::patience;
use super::pending::Key;
use crate::authors::SESSION_ENV;
use crate::cli_error::{CliError, CliErrorExt as _, failed, refused};
use crate::relay::ACTOR_ENV;

/// The operations that work on this machine and never ask a server.
pub const LOCAL: &[&str] = &[
    "completion",
    "docs.check",
    "docs.number",
    "init",
    "init-check",
    "login",
    "logout",
    "schema",
    "skills-check",
    "skills-doctor",
    "skills-install",
    "skills.get",
    "skills.list",
];

/// Whether `operation`, of [`LOCAL`], answers the same from any folder: the others of it act on the folder they run in.
pub(crate) fn answers_anywhere(operation: &str) -> bool {
    LOCAL.contains(&operation)
        && !operation.starts_with("docs.")
        && !operation.starts_with("init")
        && !operation.starts_with("skills-")
}

/// The codes a call of a canon server is refused with by this side.
const CODES: &[&str] = &[
    "CONFIG_INVALID",
    "REMOTE_CALL_DENIED",
    "REMOTE_COPY_CONFLICT",
    "REMOTE_CREDENTIALS_INVALID",
    "REMOTE_FILE_TOO_LARGE",
    "REMOTE_OPERATION_UNSUPPORTED",
    "REMOTE_SERVER_UNSUPPORTED",
    "REMOTE_SETTINGS_REQUIRED",
    "REMOTE_UNAVAILABLE",
];

/// What the leaf `path` can answer because it may work on a canon server: nothing for one that never does.
pub fn codes_of(path: &str) -> Vec<&'static str> {
    match crate::spec::op_id(path).as_str() {
        // the one of them that writes into the folder
        "init" => vec!["REMOTE_COPY_CONFLICT"],
        id if LOCAL.contains(&id) => Vec::new(),
        _ => [CODES, http::SERVER_CODES].concat(),
    }
}

/// The arguments that name a place in the server's folder, not a file here.
const SERVER_PATHS: &[(&str, &str)] = &[
    ("export", "output"),
    ("format", "dir"),
    ("report.snapshot", "dir"),
    ("scenarios.create", "feature"),
];

/// The repository's folder of the call `parsed`: `--repo`, else the nearest one with a `canon.yaml`.
fn root_of(parsed: &clap::ArgMatches) -> PathBuf {
    let mut leaf = parsed;
    while let Some((_, sub)) = leaf.subcommand() {
        leaf = sub;
    }
    let repo = leaf.try_get_one::<PathBuf>("repo").ok().flatten();
    repo.map_or_else(crate::context::discover_repo_root, |dir| {
        crate::context::resolve_repo_root(dir)
    })
}

/// The repository on a canon server the call `parsed` works on; `None` for the files here. Of an operation of [`LOCAL`] this
/// is not asked.
///
/// # Errors
/// As [`address::resolve`].
pub fn address_of(parsed: &clap::ArgMatches) -> Result<Option<Address>, CliError> {
    address::resolve(&root_of(parsed))
}

/// Who writes, for a write on a canon server: the environment says it once for every operation that takes an `actor` or a
/// `session`, also for those that locally read no variable or have a default of their own.
#[derive(Debug)]
pub struct Caller {
    /// The arguments of the operation, those of [`Caller::filled`] with the variable that fills them.
    arguments: Vec<Argument>,
    /// The arguments that go into the document. One that is optional, has no default and reads its variable already is not
    /// among them: the server's canon reads it from the header, and a constraint judges only what the caller gave.
    filled: Vec<String>,
}

impl Caller {
    /// The caller of the operation of `spec` that `parsed` asks for; `None` for a read and for the files here.
    pub fn of(spec: &Spec<'_>, parsed: &clap::ArgMatches) -> Option<Caller> {
        if LOCAL.contains(&spec.operation) || !writes(spec.operation) {
            return None;
        }
        // what is wrong with the address is said where the call is sent
        address::resolve(&root_of(parsed)).ok().flatten()?;
        let mut arguments = spec.arguments.to_vec();
        let mut filled = Vec::new();
        for argument in &mut arguments {
            let variable = match argument.name.as_str() {
                "actor" => ACTOR_ENV,
                "session" => SESSION_ENV,
                _ => continue,
            };
            let cli = argument.cli.get_or_insert_default();
            if cli.env.is_some() && !argument.required && argument.default.is_none() {
                continue;
            }
            cli.env = Some(variable.to_string());
            filled.push(argument.name.clone());
        }
        Some(Caller { arguments, filled })
    }

    /// `atip::input::read` for this caller: what the environment says counts as given, in each element of a batch too.
    ///
    /// # Errors
    /// As `atip::input::read`; a missing actor names its variable.
    pub fn read(
        &self,
        spec: &Spec<'_>,
        command: &clap::Command,
        matches: &clap::ArgMatches,
    ) -> Result<Received, CliError> {
        let spec = Spec {
            arguments: &self.arguments,
            ..*spec
        };
        let mut received =
            atip::input::read(&spec, command, matches, &Environment).map_err(|error| {
                let of_actor = error
                    .field_pointer()
                    .is_some_and(|at| at.ends_with("/actor"));
                if of_actor && error.reason_name() == Some("MISSING_ARGUMENT") {
                    error.hint(Hint::text(NAME_THE_ACTOR))
                } else {
                    error
                }
            })?;
        let requests = match &mut received {
            Received::One(request) => std::slice::from_mut(request),
            Received::Batch(requests) => requests.as_mut_slice(),
        };
        for request in requests {
            let carried = request.carried();
            for name in &self.filled {
                if let Some(value) = carried.get(name) {
                    request.given.insert(name.clone(), value.clone());
                }
            }
        }
        Ok(received)
    }
}

/// What to do about a write whose actor nobody named.
pub(crate) const NAME_THE_ACTOR: &str = "set CANON_ACTOR to who writes, one word, for every command; `--actor` names another one for a single command that takes it";

/// The process around a request, with the actor and the session as the headers of the request have them.
struct Environment;

impl Host for Environment {
    fn env(&self, name: &str) -> Option<String> {
        match name {
            ACTOR_ENV => actor_of_environment(),
            SESSION_ENV => crate::authors::session_of_environment(),
            _ => atip::Process.env(name),
        }
    }

    fn stdin_is_terminal(&self) -> bool {
        atip::Process.stdin_is_terminal()
    }

    fn stdin(&self) -> Box<dyn std::io::Read> {
        atip::Process.stdin()
    }

    fn open(&self, path: &str) -> std::io::Result<Box<dyn std::io::Read>> {
        atip::Process.open(path)
    }
}

/// Answers the request of this run from its canon server; `None` when it works on the files here.
pub fn answer(parsed: &clap::ArgMatches) -> Option<ExitCode> {
    let call = crate::call::get()?;
    let root = root_of(parsed);
    if call.operation == "board" && has_portfolio_repos(&call) {
        return answer_portfolio_board(&root, &call);
    }
    let resolved = if LOCAL.contains(&call.operation.as_str()) {
        // the one of them that writes into the folder
        if call.operation != "init" {
            return None;
        }
        address::refuse_old_mode(&root).map(|()| None)
    } else {
        address::resolve(&root)
    };
    let run = match resolved {
        Ok(None) => return None,
        Ok(Some(address)) => ask(&address, &root, &call),
        Err(error) => Err(error),
    };
    Some(match run {
        Ok(code) => code,
        Err(error) => {
            // no folder was worked in: the answer names none
            crate::json_out::set_repo_unused();
            let command = format!("canon {}", crate::spec::path_of(&call.operation));
            ExitCode::from(error.emit(&command, atip::json_mode()))
        }
    })
}

fn has_portfolio_repos(call: &crate::call::Call) -> bool {
    match call.given.get("repos") {
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::String(_)) => true,
        _ => false,
    }
}

fn portfolio_repos_list(call: &crate::call::Call) -> Vec<String> {
    let mut out = Vec::new();
    match call.given.get("repos") {
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                        out.push(part.to_string());
                    }
                }
            }
        }
        Some(Value::String(s)) => {
            for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                out.push(part.to_string());
            }
        }
        _ => {}
    }
    out
}

fn fields_raw_from_call(call: &crate::call::Call) -> Option<String> {
    match call.given.get("fields") {
        Some(Value::Array(items)) => {
            let parts: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            (!parts.is_empty()).then(|| parts.join(","))
        }
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn directives_from_call(call: &crate::call::Call) -> Vec<String> {
    match call.given.get("directives") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(ToString::to_string)
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn answer_portfolio_board(root: &Path, call: &crate::call::Call) -> Option<ExitCode> {
    let server = match address::resolve_server(root) {
        Ok(None) => return None,
        Ok(Some(server)) => server,
        Err(error) => {
            crate::json_out::set_repo_unused();
            return Some(ExitCode::from(error.emit("canon board", atip::json_mode())));
        }
    };
    let result = (|| -> Result<ExitCode, CliError> {
        let fields_raw = fields_raw_from_call(call);
        if let Some(chosen) = crate::fields::choose_output(
            "board",
            Some("PortfolioBoardReport"),
            fields_raw.as_deref(),
            None,
        )? {
            chosen.activate();
        }
        let directives = directives_from_call(call);
        crate::directives::check_numbers("/directives", &directives)?;
        let since = call
            .given
            .get("since")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if let Some(raw_since) = since.as_deref() {
            crate::board::parse_since(raw_since)
                .map_err(|msg| refused("INPUT_INVALID", msg).field("/since"))?;
        }
        let raw_repos = portfolio_repos_list(call);
        if raw_repos.is_empty() {
            return Err(refused(
                "INPUT_INVALID",
                "at least one repository is required with --repos",
            )
            .field("/repos"));
        }
        let mut repos = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (idx, raw) in raw_repos.iter().enumerate() {
            let Some(valid) = address::repository_name(raw) else {
                return Err(refused(
                    "INPUT_INVALID",
                    format!("`{raw}` is not a repository name, <owner>/<name>"),
                )
                .field(format!("/repos/{idx}")));
            };
            if seen.insert(valid.to_ascii_lowercase()) {
                repos.push(valid);
            }
        }

        let mut base_doc = call.given.clone();
        for key in ["repo", "as", "repos", "fields"] {
            base_doc.remove(key);
        }
        let is_hasty = base_doc.remove(patience::NO_WAIT) == Some(Value::Bool(true));
        let who = Who {
            actor: actor(&base_doc),
            session: session(&base_doc),
            role: crate::role::declared().map(|role| role.as_str().to_string()),
        };
        let empty_files = BTreeMap::new();
        let mut builder = crate::board::PortfolioBuilder::new(since, 0);

        for repo in repos {
            let address = Address {
                server: server.clone(),
                repository: repo.clone(),
            };
            let sending = Sending {
                address: &address,
                operation: "board",
                document: base_doc.clone(),
                files: &empty_files,
                who: &who,
                output: "json",
                is_hasty,
                wait: http::wait(),
            };
            match once(&sending, None) {
                Ok(run) if run.exit == 0 => match serde_json::from_str::<Value>(&run.stdout) {
                    Ok(envelope) => {
                        if let Some(data) = envelope.get("data").filter(|v| v.is_object()) {
                            builder.push_repo(&repo, data);
                        } else {
                            builder.push_error(
                                &repo,
                                "board response did not contain an object `data` payload"
                                    .to_string(),
                            );
                        }
                    }
                    Err(e) => {
                        builder.push_error(&repo, format!("cannot parse board JSON: {e}"));
                    }
                },
                Ok(run) => {
                    let parsed = serde_json::from_str::<Value>(&run.stdout).ok();
                    let code = parsed
                        .as_ref()
                        .and_then(|v| v["error"]["code"].as_str())
                        .unwrap_or_default();
                    if matches!(
                        code,
                        "REPOSITORY_NOT_FOUND" | "OWNER_DENIED" | "REMOTE_CALL_DENIED"
                    ) {
                        builder.push_omitted();
                    } else {
                        let msg = parsed
                            .as_ref()
                            .and_then(|v| v["error"]["message"].as_str())
                            .map_or_else(
                                || {
                                    let text = run.stderr.trim();
                                    if text.is_empty() {
                                        format!("remote board exited with status {}", run.exit)
                                    } else {
                                        text.to_string()
                                    }
                                },
                                ToString::to_string,
                            );
                        if code == "AUTHENTICATION_REQUIRED" {
                            return Err(refused("AUTHENTICATION_REQUIRED", msg));
                        }
                        builder.push_error(&repo, msg);
                    }
                }
                Err(NoAnswer::Refused(err)) => {
                    if matches!(
                        err.code(),
                        "AUTHENTICATION_REQUIRED"
                            | "REMOTE_CREDENTIALS_INVALID"
                            | "REMOTE_SERVER_UNSUPPORTED"
                    ) {
                        return Err(err);
                    }
                    if matches!(
                        err.code(),
                        "REPOSITORY_NOT_FOUND" | "OWNER_DENIED" | "REMOTE_CALL_DENIED"
                    ) {
                        builder.push_omitted();
                    } else {
                        builder.push_error(&repo, err.message().to_string());
                    }
                }
                Err(NoAnswer::Away { error, .. }) => {
                    return Err(error);
                }
            }
        }

        let report = builder.finish();
        crate::json_out::set_repo_unused();
        if atip::json_mode() {
            crate::json_out::data("board", &report);
        } else {
            crate::board::print_portfolio_human(&report);
        }
        Ok(ExitCode::SUCCESS)
    })();

    Some(match result {
        Ok(code) => code,
        Err(error) => {
            crate::json_out::set_repo_unused();
            ExitCode::from(error.emit("canon board", atip::json_mode()))
        }
    })
}

/// Says what the server's canon said.
pub(crate) fn print(run: &Run) -> Result<ExitCode, CliError> {
    let mut out = std::io::stdout().lock();
    std::io::stderr()
        .write_all(run.stderr.as_bytes())
        .and_then(|()| out.write_all(run.stdout.as_bytes()))
        .and_then(|()| out.flush())
        .map_err(|e| failed("INTERNAL", format!("cannot print the answer: {e}")))?;
    Ok(ExitCode::from(run.exit))
}

/// One call as it is sent: the input document without its key, the files by what the server calls them, who makes it, and
/// the form of the answer.
pub(crate) struct Sending<'a> {
    pub(crate) address: &'a Address,
    pub(crate) operation: &'a str,
    pub(crate) document: Map<String, Value>,
    pub(crate) files: &'a BTreeMap<String, Upload>,
    pub(crate) who: &'a Who,
    pub(crate) output: &'a str,
    /// Whether it fails at once when the server is away for a moment.
    pub(crate) is_hasty: bool,
    /// How long the answer is waited for.
    pub(crate) wait: Duration,
}

/// One call of the operation of `call`, and what it answered printed.
fn ask(address: &Address, root: &Path, call: &crate::call::Call) -> Result<ExitCode, CliError> {
    let mut document = call.given.clone();
    for name in ["repo", "as"] {
        document.remove(name);
    }
    let is_hasty = document.remove(patience::NO_WAIT) == Some(Value::Bool(true));
    let files = files_of(&call.operation, &mut document, root)?;
    let who = Who {
        actor: actor(&document),
        session: session(&document),
        role: crate::role::declared().map(|role| role.as_str().to_string()),
    };
    let sending = Sending {
        address,
        operation: &call.operation,
        document,
        files: &files,
        who: &who,
        output: if atip::json_mode() { "json" } else { "text" },
        is_hasty,
        wait: http::wait(),
    };
    if call.operation.starts_with("works.")
        && let Some(shelf) = Shelf::of(address)
    {
        return super::away::ask(&shelf, sending);
    }
    if !writes(&call.operation)
        && let Some(mut patience) = patience::Patience::for_read(&sending)
    {
        loop {
            match once(&sending, None) {
                Ok(run) => return print(&run),
                Err(NoAnswer::Away {
                    error,
                    retry_after,
                    transient_http: true,
                    ..
                }) if patience::is_passing_read(&error) => {
                    if !patience.wait_with(error.message(), retry_after) {
                        return Err(error);
                    }
                }
                Err(other) => return Err(other.into_error()),
            }
        }
    }
    let key = key_of(&sending);
    let run = once(&sending, key.as_ref()).map_err(NoAnswer::into_error)?;
    let exit = print(&run)?;
    if let Some(key) = key {
        super::pending::finish(key);
    }
    Ok(exit)
}

/// The key `call` is sent with; `None` for a read.
pub(crate) fn key_of(call: &Sending<'_>) -> Option<Key> {
    writes(call.operation).then(|| {
        text(&call.document, "idempotencyKey")
            .map_or_else(|| Key::of(&fingerprint(call)), |given| Key::given(&given))
    })
}

/// Sends a call nothing is kept of but its `key`.
///
/// On `Ok(run)` the caller keeps `key` until the output is printed ([`super::pending::finish`]), so
/// a failed stdout write or a partial batch run preserves the key for retry.
pub(crate) fn once(call: &Sending<'_>, key: Option<&Key>) -> Result<Run, NoAnswer> {
    let run = post(call, key);
    if let Err(NoAnswer::Refused(error)) = &run
        && error.code() != "REMOTE_SERVER_UNSUPPORTED"
        && let Some(key) = key
    {
        key.answered();
    }
    run
}

/// Sends `call` with `key`.
pub(crate) fn post(call: &Sending<'_>, key: Option<&Key>) -> Result<Run, NoAnswer> {
    let Sending {
        address,
        files,
        who,
        ..
    } = *call;
    let mut document = call.document.clone();
    if let Some(key) = key {
        document.insert("idempotencyKey".into(), Value::from(key.text.as_str()));
    }
    let server = Server::new(
        address,
        super::credentials::Credential::of(&address.server)?,
        call.wait,
    );
    let http = atip::Step::new(call.operation.to_string(), document)
        .to_http(crate::spec::structure().for_crate(), "")
        .map_err(|problem| match problem {
            atip::step::RenderError::PathArgument(name) => refused(
                "INPUT_INVALID",
                format!("the value of `{name}` names no item: it is a word of letters, digits and `.`, `_`, `~`, `:`, `@`, `-`"),
            )
            .reason("INVALID_VALUE")
            .field(format!("/{name}")),
            atip::step::RenderError::BodyArgument(name) => refused(
                "INPUT_INVALID",
                format!("`{name}` cannot be sent on a DELETE request, which has no body"),
            )
            .reason("INVALID_VALUE")
            .field(format!("/{name}")),
            atip::step::RenderError::UnknownOperation(id) => failed(
                "INTERNAL",
                format!("canon hit a bug: `{id}` is no operation of its catalog"),
            ),
        })?;
    // the catalog's paths begin with the surface of the command line; the server's has its own
    let route = http
        .path
        .trim_start_matches('/')
        .split_once('/')
        .map_or("", |(_, rest)| rest);
    let mut headers: Vec<(&'static str, String)> = [
        (server::ACTOR_HEADER, &who.actor),
        (server::SESSION_HEADER, &who.session),
        (server::ROLE_HEADER, &who.role),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, atip::step::encode_component(value.as_deref()?))))
    .collect();
    if let Some(session) = &who.session {
        headers.push((
            server::SESSION_ORIGIN_HEADER,
            crate::authors::caller_origin(session).as_str().to_string(),
        ));
    }
    headers.push(("Accept", server::RUN_JSON.to_string()));
    headers.push((server::OUTPUT_HEADER, call.output.to_string()));
    if let Some(key) = http.idempotency_key {
        headers.push(("Idempotency-Key", key));
    }
    if http.body.is_some() {
        headers.push(("Content-Type", "application/json".to_string()));
    }
    headers.extend(files.iter().map(|(name, file)| {
        (
            server::FILE_HEADER,
            format!("{} {}", file.sha256, atip::step::encode_component(name)),
        )
    }));
    let request = Request {
        method: http.method,
        path: format!("{}/{}/{route}", server.base(), server::SURFACE),
        headers,
        body: http
            .body
            .map(|body| serde_json::to_vec(&body).expect("a JSON value serializes")),
    };

    check_sizes(&server, address, files)?;
    upload(&server, address, files)?;
    let send = || {
        server.send(&request).map_err(|no| match no {
            NoAnswer::Away {
                error,
                sent,
                retry_after,
                transient_http,
            } if key.is_some_and(|key| !key.is_kept()) => NoAnswer::Away {
                error: error.hint(Hint::text(
                    "canon could not keep the key of this write in its state directory, so the same command run again is a new write: read what the server holds first",
                )),
                sent,
                retry_after,
                transient_http,
            },
            no => no,
        })
    };
    let mut answer = send()?;
    if !files.is_empty() && code_of(&answer) == "UPLOAD_NOT_FOUND" {
        // the server dropped a file between the two calls
        upload(&server, address, files)?;
        answer = send()?;
    }
    if let Some(theirs) = answer
        .version
        .as_deref()
        .filter(|theirs| *theirs != env!("CARGO_PKG_VERSION"))
    {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| eprintln!("canon {}, server {theirs}", env!("CARGO_PKG_VERSION")));
    }
    if answer.status != 200 {
        return Err(if code_of(&answer) == "OPERATION_NOT_FOUND" {
            not_served(call.operation).into()
        } else {
            // of a server error nobody knows whether the write was recorded
            NoAnswer::of(&answer, address, true)
        });
    }
    serde_json::from_slice(&answer.body).map_err(|e| {
        refused(
            "REMOTE_SERVER_UNSUPPORTED",
            format!("the canon server's answer is not the output of a run: {e}"),
        )
        .into()
    })
}

fn not_served(operation: &str) -> CliError {
    let command = crate::spec::path_of(operation);
    refused(
        "REMOTE_OPERATION_UNSUPPORTED",
        format!("the canon server does not run `canon {command}`: it works on the files or the store of one machine"),
    )
    .hint(Hint::text(
        "run it where those files are, in a folder in local mode; `canon status` shows what the server holds",
    ))
}

fn code_of(answer: &http::Answer) -> String {
    if answer.status == 200 {
        return String::new();
    }
    serde_json::from_slice::<Value>(&answer.body)
        .ok()
        .and_then(|envelope| envelope["error"]["code"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Whether the operation `id` writes, so that its request carries a key.
fn writes(id: &str) -> bool {
    crate::spec::structure()
        .for_crate()
        .operation(id)
        .is_some_and(|operation| operation["effect"] != "read")
}

pub(crate) fn text(document: &Map<String, Value>, name: &str) -> Option<String> {
    document.get(name)?.as_str().map(str::to_string)
}

fn actor_of_environment() -> Option<String> {
    std::env::var(ACTOR_ENV)
        .ok()
        .map(|actor| actor.trim().to_string())
        .filter(|actor| !actor.is_empty())
}

/// The actor the request names, else the one of the environment.
fn actor(document: &Map<String, Value>) -> Option<String> {
    text(document, "actor").or_else(actor_of_environment)
}

/// The session the request names, else the one of the environment (canon's variable, else the harness's).
fn session(document: &Map<String, Value>) -> Option<String> {
    text(document, "session").or_else(crate::authors::session_of_environment)
}

/// The digest of everything the request says, for the key of a repeat.
pub(crate) fn fingerprint(call: &Sending<'_>) -> String {
    let Sending {
        address,
        files,
        who,
        ..
    } = *call;
    let mut document = call.document.clone();
    let mut unnamed = Vec::new();
    for argument in server::BYTES_ALONE {
        if let Some(Value::String(name)) = document.get_mut(argument)
            && let Some(file) = files.get(name)
        {
            unnamed.push(std::mem::replace(name, file.sha256.clone()));
        }
    }
    let files: Vec<[&str; 2]> = files
        .iter()
        .filter(|(name, _)| !unnamed.contains(name))
        .map(|(name, file)| [name.as_str(), file.sha256.as_str()])
        .collect();
    let whole = json!([
        address.server,
        address.repository,
        call.operation,
        document,
        files,
        [&who.actor, &who.session, &who.role],
        call.output
    ]);
    sha256(whole.to_string().as_bytes())
}

fn sha256(bytes: &[u8]) -> String {
    crate::brief_approve::sha256_hex(bytes)
}

// ---------------------------------------------------------------- files

/// A file the request names.
#[derive(Debug)]
pub(crate) struct Upload {
    /// As the command names it.
    path: String,
    /// The argument that names it.
    argument: String,
    sha256: String,
    bytes: Vec<u8>,
}

impl Upload {
    pub(crate) fn new(path: String, argument: String, bytes: Vec<u8>) -> Upload {
        Upload {
            path,
            argument,
            sha256: sha256(&bytes),
            bytes,
        }
    }

    pub(crate) fn argument(&self) -> &str {
        &self.argument
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// The files the arguments of `operation` in `document` name, by the name the server puts them under for the run. That is
/// the path as it was given where the server's folder can hold it; another path is renamed in `document` too. A path
/// that names no readable file here stays as it is: the server's canon answers for it, as it does for a missing file.
fn files_of(
    operation: &str,
    document: &mut Map<String, Value>,
    root: &Path,
) -> Result<BTreeMap<String, Upload>, CliError> {
    let mut files = BTreeMap::new();
    let Some(spec) = crate::spec::input_spec(operation) else {
        return Ok(files);
    };
    for argument in spec.arguments {
        let name = argument.name.as_str();
        // `<format>:<path>`, `<scenario>=<path>`, or the path alone
        let separator = match (operation, name) {
            (_, "report") => Some(':'),
            ("evidence.add-all", "artifact") => Some('='),
            _ if argument.value_type != ValueType::Path => continue,
            place if SERVER_PATHS.contains(&place) => continue,
            _ => None,
        };
        let values: Vec<&mut Value> = match document.get_mut(name) {
            Some(Value::Array(values)) => values.iter_mut().collect(),
            Some(value) => vec![value],
            None => continue,
        };
        for value in values {
            let Some(given) = value.as_str() else {
                continue;
            };
            let path = match separator {
                None => given,
                Some(separator) => match given.split_once(separator) {
                    Some((_, path)) => path,
                    None => continue,
                },
            };
            let Some(bytes) = read(path, root) else {
                continue;
            };
            let file = Upload::new(path.to_string(), name.to_string(), bytes);
            let sent = name_there(path, &file.sha256);
            if sent != path {
                *value = Value::from(format!("{}{sent}", &given[..given.len() - path.len()]));
            }
            files.insert(sent, file);
        }
    }
    Ok(files)
}

/// The bytes of the file `path` names from the current directory, else from the repository's; `None` for none.
fn read(path: &str, root: &Path) -> Option<Vec<u8>> {
    [PathBuf::from(path), root.join(path)]
        .into_iter()
        .find(|file| file.is_file())
        .and_then(|file| std::fs::read(file).ok())
}

/// Refuses a file that is larger than the server takes, before anything is sent. The server is asked only about one that
/// some server may refuse.
fn check_sizes(
    server: &Server<'_>,
    address: &Address,
    files: &BTreeMap<String, Upload>,
) -> Result<(), NoAnswer> {
    let size = |file: &Upload| u64::try_from(file.bytes.len()).unwrap_or(u64::MAX);
    let Some(largest) = files
        .values()
        .max_by_key(|file| file.bytes.len())
        .filter(|file| size(file) > server::UPLOAD_ALWAYS_BYTES)
    else {
        return Ok(());
    };
    let answer = server.send(&Request {
        method: "OPTIONS",
        path: format!("{}/uploads/{}", server.base(), largest.sha256),
        headers: Vec::new(),
        body: None,
    })?;
    let limit = match answer.upload_limit {
        Some(limit) => limit,
        // a server of 0.63.0 knows `PUT` alone and has one limit
        None if answer.status == 405 => server::UPLOAD_MAX_MIB * server::MIB,
        None => return Err(NoAnswer::of(&answer, address, false)),
    };
    if size(largest) <= limit {
        return Ok(());
    }
    Err(refused(
        "REMOTE_FILE_TOO_LARGE",
        format!(
            "`{}` is {} bytes and this canon server takes files up to {limit}; nothing was sent",
            largest.path,
            size(largest),
        ),
    )
    .field(format!("/{}", largest.argument))
    .into())
}

/// What the server calls the file given as `path`: the same relative path, or `uploads/<8 of its digest>/<name>` for one
/// outside the current directory or in a place that is the server's own.
fn name_there(path: &str, sha256: &str) -> String {
    let given = Path::new(path);
    let inside = if given.is_absolute() {
        std::env::current_dir()
            .ok()
            .and_then(|cwd| given.strip_prefix(cwd).ok().map(Path::to_path_buf))
    } else {
        Some(given.to_path_buf())
    };
    let kept: Option<Vec<&str>> = inside.as_deref().and_then(|inside| {
        inside
            .components()
            .filter(|part| !matches!(part, Component::CurDir))
            .map(|part| match part {
                Component::Normal(word) => word.to_str(),
                _ => None,
            })
            .collect()
    });
    match kept.as_deref() {
        Some([first, ..])
            if ![".canon", ".git", "canon.yaml"]
                .iter()
                .any(|held| first.eq_ignore_ascii_case(held)) =>
        {
            kept.unwrap_or_default().join("/")
        }
        _ => {
            let name = given
                .file_name()
                .map_or_else(|| "file".into(), |name| name.to_string_lossy());
            format!("uploads/{}/{name}", &sha256[..8])
        }
    }
}

/// Sends the bytes of `files`, each once.
fn upload(
    server: &Server<'_>,
    address: &Address,
    files: &BTreeMap<String, Upload>,
) -> Result<(), NoAnswer> {
    let distinct: BTreeMap<&str, &Upload> = files
        .values()
        .map(|file| (file.sha256.as_str(), file))
        .collect();
    for (sha256, file) in distinct {
        let answer = server.send(&Request {
            method: "PUT",
            path: format!("{}/uploads/{sha256}", server.base()),
            headers: vec![("Content-Type", "application/octet-stream".to_string())],
            body: Some(file.bytes.clone()),
        })?;
        if !(200..300).contains(&answer.status) {
            return Err(NoAnswer::of(&answer, address, false));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_relative_name_and_no_other_place_of_the_server_is_named() {
        let sha = "0123456789abcdef";
        for (path, there) in [
            ("out/junit.xml", "out/junit.xml"),
            ("./out/junit.xml", "out/junit.xml"),
            ("../junit.xml", "uploads/01234567/junit.xml"),
            ("a/../../junit.xml", "uploads/01234567/junit.xml"),
            ("/var/tmp/shot.png", "uploads/01234567/shot.png"),
            (".canon/changes/x/brief.md", "uploads/01234567/brief.md"),
            (".Canon/brief.md", "uploads/01234567/brief.md"),
            ("canon.yaml", "uploads/01234567/canon.yaml"),
        ] {
            assert_eq!(name_there(path, sha), there, "{path}");
        }
    }

    #[test]
    fn a_repeat_with_another_temporary_file_is_the_same_write_and_with_other_bytes_is_not() {
        let address = Address {
            server: "https://canon.example.com".to_string(),
            repository: "acme/widget".to_string(),
        };
        let key = |argument: &str, path: &str, sha256: &str| {
            let document = Map::from_iter([(argument.to_string(), Value::from(path))]);
            let file = Upload {
                path: path.to_string(),
                argument: argument.to_string(),
                sha256: sha256.to_string(),
                bytes: Vec::new(),
            };
            let files = BTreeMap::from([(path.to_string(), file)]);
            fingerprint(&Sending {
                address: &address,
                operation: "files.put",
                document,
                files: &files,
                who: &Who::default(),
                output: "json",
                is_hasty: false,
                wait: http::WAIT,
            })
        };
        assert_eq!(
            key("file", "uploads/01/a.1", "01"),
            key("file", "uploads/01/b.2", "01")
        );
        assert_ne!(key("file", "a", "01"), key("file", "a", "02"));
        // a record keeps this name
        assert_ne!(key("testFile", "a", "01"), key("testFile", "b", "01"));
    }

    #[test]
    fn every_local_operation_is_one_of_the_catalog() {
        for id in LOCAL {
            assert!(
                crate::spec::structure().is_operation(id),
                "`{id}` is no operation"
            );
        }
    }
}
