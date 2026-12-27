//! What the front needs from the rest of the server, and one canon operation for one repository.
//!
//! The traits here are the seams between the parts of the server: [`Records`] (the folder of a repository, its lock and
//! history), [`Code`] (the product's commits), [`Identify`] (who is asking) and [`Web`] (the pages under `/web/`). The front
//! is written against them, so it is tested without the parts behind them.
//!
//! [`Operations::call`] is the one way an operation runs, for `/repos/` and for the web pages: it decides who may make the
//! call, takes the repository's lock and runs the `canon` binary in its folder with an emptied environment.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek as _, SeekFrom, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use canon_model::paths;
use canon_model::server::{keeps_no_record, Run, BYTES_ALONE, SESSION_ORIGIN_ENV, UPLOAD_MAX_MIB};
use canon_model::works_place::{WorksPlace, WORKS_ENV};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::archive::{has_moved, Fetched, NoOriginals, Originals};
use crate::catalog::{self, Operation, Served, DROPPED_ARGUMENTS};
use crate::errors::error;
use crate::line::Line;
use crate::store::{at, records_held};
use crate::works::{Others, Running, Works};

/// The git ref that holds the history of the records: `CANON_RECORDS_REF`.
pub const RECORDS_REF: &str = "refs/canon/records";

/// The time one run of canon gets before it is stopped.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(60);

/// The records canon moved out of the ledger, a sibling of [`paths::LEDGER_DIR`].
pub(crate) const ARCHIVE_DIR: &str = ".canon/archive";

/// The arguments whose value names a file canon reads the bytes of: a client uploads it.
const UPLOAD_ARGUMENTS: [&str; 7] = [
    "approval",
    "artifact",
    "evaluation",
    "file",
    "report",
    "rows",
    "signatureFile",
];

/// The argument that says how large a file canon binds may be, in MiB.
pub(crate) const FILE_LIMIT: &str = "maxArtifactMib";

const ROLES: [&str; 4] = ["planner", "implementer", "reviewer", "orchestrator"];

/// The collections whose records name the commit they were made on.
const COMMIT_BOUND: [&str; 3] = ["evidence", "findings", "reviews"];

/// The operations whose `pullRequest` argument asks about a pull request.
const PULL_REQUEST_OPERATIONS: [&str; 2] = ["gate.check", "changes.list"];

/// One repository the server serves: `<owner>/<name>`, lowercase, safe as two path segments.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Repository {
    owner: String,
    name: String,
}

impl Repository {
    /// The repository `owner/name` in lowercase.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when a part is empty, starts with `.` or `-`, ends in `.git` or `.lock`, or holds a
    /// character outside `a-z 0-9 . _ -`.
    pub fn parse(text: &str) -> Result<Repository, StoreError> {
        let invalid = || StoreError::Invalid {
            what: "repository".to_string(),
            problem: format!("{text:?} is not `<owner>/<name>` in a-z, 0-9, `.`, `_` and `-`"),
        };
        let lower = text.to_ascii_lowercase();
        let (owner, name) = lower.split_once('/').ok_or_else(invalid)?;
        let part = |part: &str| {
            !part.is_empty()
                && !part.starts_with(['.', '-'])
                && !part.ends_with(".git")
                && !part.ends_with(".lock")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        };
        if !part(owner) || !part(name) {
            return Err(invalid());
        }
        Ok(Repository {
            owner: owner.to_string(),
            name: name.to_string(),
        })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for Repository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// Why the records or the code of a repository could not be used. The text is for the server's log: a client is told the
/// kind only, so no path of the server reaches it.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("no such repository")]
    NotFound,
    #[error("the repository is there already")]
    Exists,
    #[error("{what} is not valid: {problem}")]
    Invalid { what: String, problem: String },
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// The records are on their way from the git host, and what the host holds is not known here.
    #[error("the records are not here from the git host yet")]
    Awaited,
    /// The last try to fetch the records from the git host failed; the server tries again.
    #[error("the records could not be fetched from the git host")]
    FetchFailed,
    /// The git host of the records did not take a write, and nothing of it was kept.
    #[error("nothing was written: {0}")]
    Host(String),
    /// Nobody can say whether the git host took a write.
    #[error("not known whether it was written: {0}")]
    Unconfirmed(String),
}

/// What looking for a commit found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// The clone has it, or fetched it now.
    Found,
    /// The code host says there is no such commit.
    NotThere,
    /// Nobody could say: the code host did not answer, or a mirror does not have it (it may lag).
    Unreachable(String),
}

/// The folder of a repository while its lock is held.
#[derive(Debug, Clone, Copy)]
pub struct Folder<'a> {
    pub path: &'a Path,
    /// The product commit the operation judges: `CANON_CODE_COMMIT`.
    pub commit: &'a str,
    /// The ref with the history of the records as they are in the folder: `CANON_RECORDS_REF`.
    pub history: &'a str,
}

/// A file a client uploaded. It is placed in the folder for one run only, or read where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Relative to the folder, as the client named it.
    pub path: String,
    /// The uploaded bytes.
    pub source: PathBuf,
}

/// Who a write is recorded as.
#[derive(Debug, Clone, Copy)]
pub struct Writer<'a> {
    /// The configured name of the caller's token or account.
    pub token: &'a str,
    pub actor: &'a str,
    pub session: &'a str,
    /// The name of the call's idempotency key, empty without one.
    pub call: &'a str,
}

/// The folders of the repositories.
pub trait Records: Send + Sync {
    /// The repositories the server holds.
    ///
    /// # Errors
    /// When the data cannot be read.
    fn repositories(&self) -> Result<Vec<Repository>, StoreError>;

    /// Runs `run` while reads of `repository` share its folder; the answer is the repository's revision.
    ///
    /// # Errors
    /// When the repository is not there or its folder cannot be used; `run` is then not called.
    fn read(
        &self,
        repository: &Repository,
        commit: &str,
        run: &mut dyn FnMut(&Folder<'_>),
    ) -> Result<u64, StoreError>;

    /// Runs `run` alone in the folder of `repository`, `files` placed for the run and never over a file that is there.
    /// `true` from `run` commits what it wrote before this returns; `false`, or a panic, takes the folder back to its
    /// last commit. The answer is the repository's revision.
    ///
    /// # Errors
    /// When the folder cannot be used, a file cannot be placed, or the commit fails; nothing is then kept.
    fn write(
        &self,
        repository: &Repository,
        commit: &str,
        writer: &Writer<'_>,
        operation: &str,
        files: &[Placed],
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError>;

    /// Run alone in the folder like [`Records::write`], and keep nothing of it: a preview, or a read with files.
    ///
    /// # Errors
    /// As [`Records::write`].
    fn try_out(
        &self,
        repository: &Repository,
        commit: &str,
        writer: &Writer<'_>,
        operation: &str,
        files: &[Placed],
        run: &mut dyn FnMut(&Folder<'_>),
    ) -> Result<u64, StoreError> {
        self.write(
            repository,
            commit,
            writer,
            operation,
            files,
            &mut |folder| {
                run(folder);
                false
            },
        )
    }

    /// Whether the records of `repository` live on a git host, which then has to take each write.
    fn on_host(&self, _repository: &Repository) -> bool {
        false
    }

    /// What the last commit of `repository` holds of its works, its scenarios and its settings, as one text that changes when they
    /// do. A review or evidence changes it only where a line settles a directive into an item, whose state rests on both. It is
    /// read without the repository's lock.
    ///
    /// # Errors
    /// When the repository is not there or cannot be read.
    fn works_key(&self, _repository: &Repository) -> Result<String, StoreError> {
        Err(StoreError::Unavailable("it keeps no works".to_string()))
    }

    /// Why `repository`, which the server is about to have, cannot be used yet: [`StoreError::Awaited`] or
    /// [`StoreError::FetchFailed`]. `None` for one that is here, and for one the server does not expect.
    fn awaited(&self, _repository: &Repository) -> Option<StoreError> {
        None
    }

    /// Whether `repository` is closed while its records are brought in: nobody reads it or writes in it.
    ///
    /// # Errors
    /// When its folder cannot be looked at.
    fn is_closed(&self, _repository: &Repository) -> Result<bool, StoreError> {
        Ok(false)
    }

    /// What everybody who works in `repository` has to know of its records.
    fn notice(&self, _repository: &Repository) -> Option<String> {
        None
    }
}

/// The product's commits.
pub trait Code: Send + Sync {
    /// Looks for the commit `sha` (40 hex characters), fetching it when the clone does not have it.
    ///
    /// # Errors
    /// When the repository's clone cannot be used.
    fn ensure(&self, repository: &Repository, sha: &str) -> Result<Found, StoreError>;

    /// The tip of the default branch the clone knows, without asking the code host.
    ///
    /// # Errors
    /// When the repository's clone cannot be used.
    fn tip(&self, repository: &Repository) -> Result<Option<String>, StoreError>;

    /// Has `works` told of each fetch that may have moved the tip of a default branch.
    fn on_fetch(&self, works: &Arc<Works>);

    /// Whether `repository` holds records and no code. Its [`Code::tip`] is then a commit the server made.
    fn is_without(&self, _repository: &Repository) -> bool {
        false
    }
}

/// The kind of a caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An agent's host token.
    Agent,
    /// A person signed on in front of the server; only the web pages take one.
    Person,
    /// A CI job's identity token.
    Ci,
    /// A pod, by the identity token its platform bound to it: an agent's rights, but it removes nothing for good.
    Machine,
}

/// The repositories a caller reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repositories {
    All,
    /// `<owner>/<name>`, or `<owner>/*` for every repository of an owner.
    Named(Vec<String>),
}

/// Who sent a request, once the credential was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub kind: Kind,
    /// The configured name of the token, or the account.
    pub name: String,
    pub repositories: Repositories,
    pub may_approve: bool,
    /// Whether the token may write: a read-only one changes nothing and uploads nothing.
    pub may_write: bool,
}

impl Caller {
    /// Whether the caller reaches `repository`.
    pub fn may(&self, repository: &Repository) -> bool {
        match &self.repositories {
            Repositories::All => true,
            Repositories::Named(named) => named.iter().any(|held| {
                held.split_once('/').is_some_and(|(owner, name)| {
                    owner.eq_ignore_ascii_case(repository.owner())
                        && (name == "*" || name.eq_ignore_ascii_case(repository.name()))
                })
            }),
        }
    }
}

/// Who is asking.
pub trait Identify: Send + Sync {
    /// The caller of a request for `path` with `headers`.
    ///
    /// # Errors
    /// The refusal of a missing, wrong or expired credential (`AUTHENTICATION_REQUIRED`), of one that is not allowed
    /// (`OWNER_DENIED`), or of one that cannot be checked now (`UPSTREAM_UNAVAILABLE`).
    fn identify(&self, path: &str, headers: &[(String, String)]) -> Result<Caller, atip::Error>;
}

/// The bytes of an answer.
#[derive(Debug)]
pub enum Body {
    Bytes(Vec<u8>),
    /// So many bytes of a file from where it stands, read while they are sent.
    File(File, u64),
}

impl Body {
    /// How many bytes it has.
    pub fn length(&self) -> u64 {
        match self {
            Body::Bytes(bytes) => u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            Body::File(_, length) => *length,
        }
    }

    /// `length` of its bytes from `from` on, both inside of it.
    ///
    /// # Errors
    /// When the file cannot be read from there.
    pub fn part(self, from: u64, length: u64) -> std::io::Result<Body> {
        match self {
            Body::Bytes(mut bytes) => {
                let at = |n: u64| usize::try_from(n).unwrap_or(usize::MAX).min(bytes.len());
                let (from, to) = (at(from), at(from.saturating_add(length)));
                bytes.truncate(to);
                Ok(Body::Bytes(bytes.split_off(from)))
            }
            Body::File(mut file, _) => {
                file.seek(SeekFrom::Current(i64::try_from(from).unwrap_or(i64::MAX)))?;
                Ok(Body::File(file, length))
            }
        }
    }
}

/// An answer of the web pages.
#[derive(Debug)]
pub struct WebResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

/// Everything under `/web/`.
pub trait Web: Send + Sync {
    /// The answer to one request; `target` is the path and query.
    fn handle(
        &self,
        method: &str,
        target: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> WebResponse;
}

/// The webhook: one public path that takes what the code host sends.
pub trait Hook: Send + Sync {
    /// The path it is served at, `/webhooks/github`.
    fn path(&self) -> &str;

    /// The answer to one delivery. It reads `body` itself, to its own limit, and checks who sent it.
    fn answer(
        &self,
        method: &str,
        headers: &[(String, String)],
        content_length: Option<u64>,
        body: &mut dyn Read,
    ) -> WebResponse;
}

/// Told of every committed write. It only notes it: no I/O, no blocking, no failure.
pub trait Written: Send + Sync {
    fn wrote(&self, repository: &Repository, operation: &str, input: &Map<String, Value>);
}

/// How a run prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// `--json`: one envelope on stdout.
    Json,
    /// What canon prints for a person.
    Text,
}

/// Whom canon runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acting<'a> {
    /// A person on the web page: canon sees no actor, session or role, so an approval is that person's own.
    Person,
    /// A call under `/repos/`.
    Agent {
        actor: Option<&'a str>,
        session: Option<&'a str>,
        /// What the client said of how it knew `session`, as it said it; canon reads it.
        session_origin: Option<&'a str>,
        role: Option<&'a str>,
    },
}

/// One call of one operation on one repository.
#[derive(Debug)]
pub struct Invocation<'a> {
    pub repository: &'a Repository,
    /// The operation id, `briefs.approve`.
    pub operation: &'a str,
    /// canon's input document.
    pub input: Map<String, Value>,
    /// The commit to judge when the input names none; `None`: the tip of the default branch.
    pub commit: Option<&'a str>,
    pub caller: &'a Caller,
    pub acting: Acting<'a>,
    /// The idempotency key of a write.
    pub key: Option<&'a str>,
    pub files: Vec<Placed>,
    pub output: Output,
}

/// What a run of canon answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// What the binary printed and its exit status, the folder's path taken out.
    pub run: Run,
    /// The revision of the repository.
    pub revision: u64,
    /// The commit that was judged.
    pub commit: String,
}

impl Answer {
    /// The envelope of a run with [`Output::Json`].
    ///
    /// # Errors
    /// `INTERNAL` when stdout is not JSON.
    pub fn document(&self) -> Result<Value, atip::Error> {
        serde_json::from_str(&self.run.stdout).map_err(|problem| {
            log_problem("canon's answer is not JSON", &problem);
            error("INTERNAL", "canon's answer is not JSON")
        })
    }
}

/// The answer of a write kept beside the records, in the same history commit, for a repeat of its key.
#[derive(Debug, Serialize, Deserialize)]
struct Receipt {
    fingerprint: String,
    /// Absent for a write about works: whoever reads the records must not read a private work here. canon gives the answer
    /// again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<Run>,
}

/// Where the receipts of a folder are. Under canon's own receipts, which no check of canon reads.
const RECEIPTS: &str = ".canon/migrate/idempotency/server";

/// Where the answer of the call with the key `name` is kept, from the top of a folder.
pub(crate) fn receipt(name: &str) -> String {
    format!("{RECEIPTS}/{name}.json")
}

impl Receipt {
    fn read(folder: &Path, key: &str) -> Result<Option<Receipt>, atip::Error> {
        let path = folder.join(receipt(key));
        let unreadable = || error("INTERNAL", "the receipt of this key cannot be read");
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|problem| {
                log_problem("a receipt does not parse", &problem);
                unreadable()
            }),
            Err(problem) if problem.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(problem) => {
                log_problem("a receipt cannot be read", &problem);
                Err(unreadable())
            }
        }
    }

    fn write(&self, folder: &Path, key: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(folder.join(RECEIPTS))?;
        let bytes = serde_json::to_vec(self)?;
        std::fs::write(folder.join(receipt(key)), bytes)
    }
}

/// One line about a problem a client is told no details of.
pub(crate) fn log_problem(what: &str, problem: &dyn fmt::Display) {
    eprintln!(
        "{}",
        serde_json::json!({"event": "problem", "what": what, "problem": problem.to_string()})
    );
}

/// What to do about a write the git host did not confirm.
const AGAIN: &str = "run the same command again: a record that did arrive is not written twice";

/// What a client is told of a [`StoreError`]; the details stay in the log.
pub(crate) fn store_refusal(problem: &StoreError) -> atip::Error {
    log_problem("the repository cannot be used", problem);
    match problem {
        StoreError::NotFound => error("REPOSITORY_NOT_FOUND", "the server has no such repository"),
        StoreError::Invalid { what, .. } => {
            error("INPUT_INVALID", format!("{what} is not valid")).field("")
        }
        StoreError::Exists => error("INTERNAL", "the repository is there already"),
        StoreError::Unavailable(_) => error(
            "UPSTREAM_UNAVAILABLE",
            "the server cannot use the repository now; nothing was written",
        )
        .retry_after(5),
        StoreError::Awaited => error(
            "UPSTREAM_UNAVAILABLE",
            "the server is fetching the records of this repository from the git host and ran nothing",
        )
        .reason("RECORDS_FETCHING")
        .hint(atip::Hint::text(AGAIN))
        .retry_after(5),
        StoreError::FetchFailed => error(
            "UPSTREAM_UNAVAILABLE",
            "the server could not fetch the records of this repository from the git host and ran nothing; it tries again by itself",
        )
        .reason("RECORDS_FETCH_FAILED")
        .hint(atip::Hint::text(AGAIN))
        .retry_after(30),
        StoreError::Host(_) => error(
            "UPSTREAM_UNAVAILABLE",
            "the git host that keeps the records did not take this one; nothing was written",
        )
        .hint(atip::Hint::text(AGAIN))
        .retry_after(5),
        StoreError::Unconfirmed(_) => error(
            "WRITE_CONFIRMATION_TIMEOUT",
            "the git host did not say whether it took this record",
        )
        .hint(atip::Hint::text(AGAIN))
        .retry_after(5),
    }
}

/// The refusal of a call that needs a commit of a repository without code.
fn no_code(repository: &Repository) -> atip::Error {
    error(
        "COMMIT_NOT_FOUND",
        format!("{repository} has no code on this server, so it has no commit to name; nothing was recorded"),
    )
    .hint(atip::Hint::text(
        "record it in the repository that has the code; this one holds works",
    ))
}

fn denied(message: impl Into<String>) -> atip::Error {
    error("OWNER_DENIED", message).reason("NOT_ALLOWED")
}

fn invalid(name: &str, message: impl Into<String>) -> atip::Error {
    error("INPUT_INVALID", message)
        .reason("INVALID_VALUE")
        .field(format!("/{name}"))
}

fn given<'v>(input: &'v Map<String, Value>, name: &str) -> Option<&'v Value> {
    input.get(name).filter(|value| !value.is_null())
}

fn text<'v>(input: &'v Map<String, Value>, name: &str) -> Option<&'v str> {
    input.get(name).and_then(Value::as_str)
}

/// The call that finishes a brief review refused because the server has no commit of the default branch.
fn finished_brief_review(input: &Map<String, Value>) -> String {
    let given = |name: &str| match input.get(name) {
        Some(Value::String(value)) => value.clone(),
        Some(value) => value.to_string(),
        None => format!("<{name}>"),
    };
    format!(
        "canon reviews brief {} --round {} --verdict {} --actor {} --rev <commit>",
        given("change"),
        given("round"),
        given("verdict"),
        given("actor"),
    )
}

/// Whether a record below `folder` is the brief review of the id `review`: one whose body names a `plan`.
fn holds_brief_review(folder: &Path, review: &str) -> bool {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                return holds_brief_review(&path, review);
            }
            std::fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .is_some_and(|record| {
                    record["review_id"]
                        .as_str()
                        .is_some_and(|id| id.eq_ignore_ascii_case(review))
                        && !record["plan"].is_null()
                })
        })
}

/// Whether a write that [`Operations::commit`] let through was left to the default branch's tip: a brief review, or a
/// finding of one, that names no commit.
fn left_to_the_tip(call: &Invocation<'_>) -> bool {
    matches!(call.operation, "reviews.brief" | "findings.create")
        && call.commit.is_none()
        && text(&call.input, "rev").is_none()
}

/// Says in canon's answer that the record took `commit`, the default branch's tip, the call naming no commit.
fn name_the_tip(run: &mut Run, commit: &str, output: Output) {
    let short = commit.get(..8).unwrap_or(commit);
    let note = format!("no --rev was given: took {short}, the tip of the default branch");
    match output {
        Output::Text => {
            run.stdout.push_str(&note);
            run.stdout.push('\n');
        }
        Output::Json => note_in(run, &note),
    }
}

/// Says `notice` with canon's answer. A text goes to stderr, so that one written to a file stays as it is.
fn add_notice(run: &mut Run, notice: &str, output: Output) {
    match output {
        Output::Text => {
            run.stderr.push_str(notice);
            run.stderr.push('\n');
        }
        Output::Json => note_in(run, notice),
    }
}

/// Puts `note` into `meta.x-canon.note` of canon's answer, after one that is there.
fn note_in(run: &mut Run, note: &str) {
    if let Ok(Value::Object(mut answer)) = serde_json::from_str(&run.stdout) {
        let meta = answer
            .entry("meta")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(meta) = meta {
            let server = meta
                .entry("x-canon")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(server) = server {
                let note = match server.get("note").and_then(Value::as_str) {
                    Some(held) => format!("{held}\n{note}"),
                    None => note.to_string(),
                };
                server.insert("note".to_string(), Value::from(note));
            }
        }
        run.stdout = format!("{}\n", Value::Object(answer));
    }
}

/// Whether the call may be made by this caller at all, before anything is read.
fn permit(call: &Invocation<'_>, facts: &Operation) -> Result<(), atip::Error> {
    if !call.caller.may(call.repository) {
        return Err(denied("the caller is not allowed this repository"));
    }
    let (actor, role) = match (call.caller.kind, call.acting) {
        (Kind::Person, Acting::Person) => {
            let approval = call.operation == "briefs.approve" && call.caller.may_approve;
            return if facts.writes && !approval {
                Err(denied("a person approves briefs and writes nothing else"))
            } else {
                Ok(())
            };
        }
        (Kind::Person, Acting::Agent { .. }) => {
            return Err(denied("a person's sign-on is taken by the web pages only"))
        }
        (_, Acting::Person) => return Err(denied("only a signed-on person acts as a person")),
        (_, Acting::Agent { actor, role, .. }) => (actor, role),
    };
    if facts.writes && !call.caller.may_write {
        return Err(denied("this token reads only"));
    }
    if call.caller.kind == Kind::Ci
        && facts.writes
        && !matches!(call.operation, "evidence.add" | "evidence.add-all")
    {
        return Err(denied(
            "a CI identity reads, asks the gate and adds evidence",
        ));
    }
    // canon takes a write without a role for a person's own; a read without one shows what every role would see
    if !role.map_or(!facts.writes, |role| ROLES.contains(&role)) {
        return Err(error(
            "ROLE_INVALID",
            "name a role: planner, implementer, reviewer or orchestrator",
        ));
    }
    if facts.writes
        && matches!(call.caller.kind, Kind::Agent | Kind::Machine)
        && actor.is_none_or(|actor| actor.trim().is_empty())
    {
        return Err(error("INPUT_INVALID", "name the actor of the call")
            .reason("MISSING_ARGUMENT")
            .field("/actor"));
    }
    // run records lie in `progress.db`, outside the records' history; a purge of the ledger's kind comes back from it
    if call.caller.kind == Kind::Machine
        && call.operation == "purge"
        && text(&call.input, "kind") != Some("trajectory")
    {
        return Err(error(
            "ACTOR_DENIED",
            "a pod's identity does not delete run records: they cannot be brought back",
        )
        .hint(atip::Hint::text(
            "an agent token may: whoever runs the server makes one with `canon-server tokens create`",
        )));
    }
    // a person's own answer reaches the records only relayed or under delegation
    if facts.writes {
        let signed = given(&call.input, "signatureFile").is_some()
            || given(&call.input, "approval").is_some();
        let answered = given(&call.input, "approver").is_some()
            && given(&call.input, "relayedVia").is_none()
            && call.input.get("delegated") != Some(&Value::Bool(true));
        if signed || answered {
            return Err(error(
                "ACTOR_DENIED",
                "this would record a person's own answer; only a relayed or delegated one is taken here",
            ));
        }
    }
    Ok(())
}

/// The paths a value may name: the value, and what follows the `FORMAT:` of a report or the `<scenario>=` of an artifact.
fn named_paths(value: &str) -> impl Iterator<Item = &str> {
    [
        Some(value),
        value.split_once(':').map(|(_, path)| path),
        value.split_once('=').map(|(_, path)| path),
    ]
    .into_iter()
    .flatten()
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice)
        .iter()
        .filter_map(Value::as_str)
}

fn leaves_the_folder(path: &str) -> bool {
    Path::new(path).components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

/// Whether some value of the document names `path`.
fn is_named(value: &Value, path: &str) -> bool {
    match value {
        Value::String(text) => named_paths(text).any(|named| named == path),
        Value::Array(items) => items.iter().any(|item| is_named(item, path)),
        Value::Object(members) => members.values().any(|item| is_named(item, path)),
        _ => false,
    }
}

/// No path argument leaves the folder, and every file of the request is one the document names, outside the records.
fn check_paths(call: &Invocation<'_>, facts: &Operation) -> Result<(), atip::Error> {
    for name in &facts.paths {
        let Some(value) = call.input.get(name) else {
            continue;
        };
        if strings(value).flat_map(named_paths).any(leaves_the_folder) {
            return Err(invalid(name, "a path stays inside the repository"));
        }
    }
    for (at, file) in call.files.iter().enumerate() {
        let path = Path::new(&file.path);
        let first = path
            .components()
            .find(|part| *part != Component::CurDir)
            .and_then(|part| part.as_os_str().to_str());
        let records = first.is_none_or(|first| {
            [paths::CANON_DIR, ".git", "canon.yaml", paths::PROJECT_FILE]
                .iter()
                .any(|held| first.eq_ignore_ascii_case(held))
        });
        if records || leaves_the_folder(&file.path) {
            return Err(error("INPUT_INVALID", "a file cannot be placed there")
                .reason("INVALID_VALUE")
                .field(""));
        }
        let named = call.input.values().any(|value| is_named(value, &file.path));
        if !named || call.files[..at].iter().any(|held| held.path == file.path) {
            return Err(error(
                "INPUT_INVALID",
                "each file of the request is named once by the input",
            )
            .reason("INVALID_VALUE")
            .field(""));
        }
    }
    Ok(())
}

/// An upload argument names a file of the request, or nothing of the server's folder.
fn check_unread(
    folder: &Path,
    input: &Map<String, Value>,
    files: &[Placed],
) -> Result<(), atip::Error> {
    for name in UPLOAD_ARGUMENTS {
        let Some(value) = input.get(name) else {
            continue;
        };
        let own = strings(value)
            .flat_map(named_paths)
            .filter(|path| !path.is_empty() && !files.iter().any(|file| file.path == *path))
            .any(|path| folder.join(path).symlink_metadata().is_ok());
        if own {
            return Err(invalid(
                name,
                "this names a file of the server; upload the file",
            ));
        }
    }
    // a test file is one of the code: nothing of the server's folder is taken for it, by whatever path
    if let Some(path) = input.get("testFile").and_then(Value::as_str) {
        if leaves_the_folder(path) || folder.join(path).symlink_metadata().is_ok() {
            return Err(invalid(
                "testFile",
                "name a test file of the code, by its path from the repository's root",
            ));
        }
    }
    Ok(())
}

/// `pullRequest` names a pull request of the route's repository: canon is always told both.
fn name_pull_request(
    repository: &Repository,
    input: &mut Map<String, Value>,
) -> Result<(), atip::Error> {
    let Some(value) = input
        .get_mut("pullRequest")
        .filter(|value| !value.is_null())
    else {
        return Ok(());
    };
    let own = repository.to_string();
    let number = match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => pull_request_of(text, &own),
        _ => None,
    };
    let Some(number) = number.filter(|number| *number > 0) else {
        return Err(invalid(
            "pullRequest",
            format!("name a pull request of {own}: a number, `{own}#<number>` or its URL"),
        ));
    };
    *value = Value::from(format!("{own}#{number}"));
    Ok(())
}

/// The number in `text`, unless it names a pull request of another repository than `repository`.
fn pull_request_of(text: &str, repository: &str) -> Option<u64> {
    if let Ok(number) = text.parse() {
        return Some(number);
    }
    let url = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    let (named, number) = match url {
        Some(url) => {
            let (named, number) = url.split_once('/')?.1.split_once("/pull/")?;
            (named, number.trim_end_matches('/'))
        }
        None => text.split_once('#')?,
    };
    if named.eq_ignore_ascii_case(repository) {
        number.parse().ok()
    } else {
        None
    }
}

/// Whether the operation is about works, which canon keeps in the database of all repositories.
pub(crate) fn is_about_works(operation: &str) -> bool {
    operation.starts_with("works.")
}

fn is_full_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `text` without the folder's path, so that no answer says where the server keeps it.
fn without_folder(mut text: String, folder: &Path) -> String {
    let real = folder.canonicalize().ok();
    for path in real.as_deref().into_iter().chain([folder]) {
        let Some(path) = path.to_str().filter(|path| path.len() > 1) else {
            continue;
        };
        if text.contains(path) {
            text = text.replace(&format!("{path}/"), "").replace(path, ".");
        }
    }
    text
}

/// `text` without the paths `works` tells canon.
fn without_places(mut text: String, works: &WorksPlace) -> String {
    let places = [
        Some((&works.db, "works.db")),
        works.private.as_ref().map(|path| (path, "works-private")),
    ];
    for (path, name) in places.into_iter().flatten() {
        if text.contains(path.as_str()) {
            text = text.replace(path.as_str(), name);
        }
    }
    text
}

/// The `<SUBJECT>_INCOMPLETE` code a failed run names, if it names one.
fn incomplete_code(run: &Run) -> Option<&str> {
    [&run.stdout, &run.stderr].into_iter().find_map(|printed| {
        printed
            .split(|c: char| !(c.is_ascii_uppercase() || c == '_'))
            .find(|word| word.ends_with("_INCOMPLETE") && word.len() > "_INCOMPLETE".len())
    })
}

fn read_pipe(
    mut pipe: impl Read + Send + 'static,
    at: usize,
    done: mpsc::Sender<(usize, std::io::Result<Vec<u8>>)>,
) {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = pipe.read_to_end(&mut bytes).map(|_| bytes);
        // the receiver is gone once the run was given up
        let _ = done.send((at, read));
    });
}

/// The stdout, stderr and status of a run that ended.
type Ended = (Vec<u8>, Vec<u8>, ExitStatus);

/// What `child` printed and its status; `None` when it did not end before `deadline`. A child that did not end, or
/// whose output cannot be read, is killed.
pub(crate) fn finish(child: &mut Child, deadline: Instant) -> std::io::Result<Option<Ended>> {
    let finished = collect(child, deadline);
    if !matches!(finished, Ok(Some(_))) {
        // it may have ended meanwhile: then there is nothing to stop
        let _ = child.kill();
        let _ = child.wait();
    }
    finished
}

fn collect(child: &mut Child, deadline: Instant) -> std::io::Result<Option<Ended>> {
    let (done, ended) = mpsc::channel();
    let mut printed = [Vec::new(), Vec::new()];
    if let Some(pipe) = child.stdout.take() {
        read_pipe(pipe, 0, done.clone());
    }
    if let Some(pipe) = child.stderr.take() {
        read_pipe(pipe, 1, done.clone());
    }
    drop(done);
    loop {
        match ended.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((at, bytes)) => printed[at] = bytes?,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
        }
    }
    // both pipes are closed: the process is ending
    loop {
        if let Some(status) = child.try_wait()? {
            let [stdout, stderr] = printed;
            return Ok(Some((stdout, stderr, status)));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What a run of canon takes from the server's own environment.
pub(crate) fn own_environment() -> Vec<(&'static str, OsString)> {
    ["PATH", "HOME", "TMPDIR"]
        .into_iter()
        .filter_map(|name| std::env::var_os(name).map(|value| (name, value)))
        .collect()
}

/// The canon binary at `canon` with `environment` and nothing else of the server's own. Its output is piped.
pub(crate) fn canon_command(canon: &Path, environment: &[(&str, OsString)]) -> Command {
    let mut command = Command::new(canon);
    command
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Checks that the canon binary at `canon` offers the operations this server was built with: a call of one it lacks
/// would fail with an answer that says nothing of the cause. The number of them.
///
/// # Errors
/// The binary does not run or does not answer within `timeout`, gives no operation list, or another list than the
/// server's.
pub fn check_canon(canon: &Path, timeout: Duration) -> Result<usize, String> {
    let path = canon.display();
    let mut child = canon_command(canon, &own_environment())
        .args(["schema", "--json"])
        .stdin(Stdio::null())
        .spawn()
        .map_err(|problem| format!("the canon binary {path} cannot be run: {problem}"))?;
    let (stdout, _, status) = finish(&mut child, Instant::now() + timeout)
        .map_err(|problem| format!("the canon binary {path} cannot be read: {problem}"))?
        .ok_or_else(|| format!("the canon binary {path} did not answer `schema --json` in time"))?;
    let answer = serde_json::from_slice::<Value>(&stdout)
        .ok()
        .filter(|_| status.success())
        .ok_or_else(|| format!("the canon binary {path} gives no operation list ({status})"))?;
    let listed = catalog::listed_tree();
    let ours = catalog::operation_ids(&listed);
    let theirs = catalog::operation_ids(&answer["data"]);
    if ours == theirs {
        return Ok(ours.len());
    }
    let alone = |whose: &str, held: &BTreeSet<&str>, other: &BTreeSet<&str>| {
        let names: Vec<&str> = held.difference(other).copied().take(5).collect();
        (!names.is_empty()).then(|| format!("only {whose} has {}", names.join(", ")))
    };
    let differences: Vec<String> = [
        alone("the server", &ours, &theirs),
        alone("the binary", &theirs, &ours),
    ]
    .into_iter()
    .flatten()
    .collect();
    Err(format!(
        "the canon binary {path} ({}) and this server ({}) do not have the same operations: {}; install both from one release",
        answer["meta"]["toolVersion"].as_str().unwrap_or("version unknown"),
        crate::VERSION,
        differences.join("; ")
    ))
}

/// The operations of the server, run on its repositories.
pub struct Operations {
    served: Served,
    records: Arc<dyn Records>,
    code: Arc<dyn Code>,
    canon: PathBuf,
    timeout: Duration,
    /// How large a file canon may bind to a record, in MiB: as large as a client may send one.
    file_max_mib: u64,
    /// What a run of canon takes from the server's own environment.
    environment: Vec<(&'static str, OsString)>,
    line: Arc<Line>,
    written: Option<Arc<dyn Written>>,
    /// Where the originals of moved evidence come from, when the settings name a lake.
    originals: Option<Originals>,
    works: Option<Arc<Works>>,
}

impl fmt::Debug for Operations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Operations")
            .field("canon", &self.canon)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// The result of a run inside the repository's lock.
type Ran = Result<Run, atip::Error>;

impl Operations {
    /// The operations of a server at `version` that runs the `canon` binary at `canon`.
    pub fn new(
        records: Arc<dyn Records>,
        code: Arc<dyn Code>,
        canon: PathBuf,
        version: &str,
    ) -> Operations {
        Operations {
            served: Served::new(version),
            records,
            code,
            canon,
            timeout: RUN_TIMEOUT,
            file_max_mib: UPLOAD_MAX_MIB,
            environment: own_environment(),
            line: Arc::new(Line::of_this_machine()),
            written: None,
            originals: None,
            works: None,
        }
    }

    /// The same, telling `written` of every committed write.
    #[must_use]
    pub fn on_write(mut self, written: Arc<dyn Written>) -> Operations {
        self.written = Some(written);
        self
    }

    /// The same, with `originals` for a query of the history of evidence.
    #[must_use]
    pub fn with_originals(mut self, originals: Originals) -> Operations {
        self.originals = Some(originals);
        self
    }

    /// The same, with the works of all repositories in the data folder `data`, and private ones when the settings name the backup
    /// folder `backup`. It takes over how the operations run, so it is called last.
    #[must_use]
    pub fn with_works(mut self, data: &Path, backup: Option<&Path>) -> Operations {
        let running = Running {
            records: Arc::clone(&self.records),
            code: Arc::clone(&self.code),
            canon: self.canon.clone(),
            timeout: self.timeout,
            line: Arc::clone(&self.line),
        };
        let works = Arc::new(Works::new(running, data, backup));
        self.code.on_fetch(&works);
        self.works = Some(works);
        self
    }

    /// The works of [`Operations::with_works`].
    pub fn works(&self) -> Option<&Arc<Works>> {
        self.works.as_ref()
    }

    /// What `call` is told of the works; `None` for one that reads nothing of them. The other repositories are read for it here,
    /// before the lock of its own is taken.
    fn works_place(&self, call: &Invocation<'_>) -> Result<Option<WorksPlace>, atip::Error> {
        // what is said of an item names the works about it, and a milestone is judged from both
        let reads_works = is_about_works(call.operation)
            || call.operation.starts_with("items.")
            || call.operation.starts_with("milestones.")
            || call.operation.starts_with("directives.")
            || call.operation == "roadmap.check";
        if !reads_works {
            return Ok(None);
        }
        let works = self
            .works
            .as_ref()
            .ok_or_else(|| error("INTERNAL", "this server keeps no works"))?;
        // what is judged from the works, the lines and the roadmaps of other repositories too. A refusal depends on it for some,
        // so they are waited for; `works get` and `works list` are read too often to be held up
        let others = match call.operation {
            "works.open" | "works.describe" | "works.search" | "directives.list"
            | "directives.get" => Others::Awaited,
            "works.get" | "works.list" => Others::AsHeld,
            _ => Others::Unasked,
        };
        works
            .place(call.repository, call.caller, others)
            .map(Some)
            .map_err(|problem| store_refusal(&problem))
    }

    /// The originals of moved evidence `call` shows; `None` when it shows none. It is fetched before the repository's lock is
    /// taken, so no write waits for the lake. A record moved between the two is missed, and canon then says so.
    fn originals(
        &self,
        call: &Invocation<'_>,
        commit: &str,
    ) -> Result<Option<Fetched>, atip::Error> {
        let asks = call.operation == "query"
            && text(&call.input, "kind") == Some("evidence")
            && call.input.get("history") == Some(&Value::Bool(true));
        let (true, Some(originals)) = (asks, &self.originals) else {
            return Ok(None);
        };
        let mut moved = false;
        self.records
            .read(call.repository, commit, &mut |folder| {
                moved = has_moved(folder.path);
            })
            .map_err(|problem| store_refusal(&problem))?;
        if !moved {
            return Ok(None);
        }
        let since = text(&call.input, "since")
            .and_then(|since| chrono::DateTime::parse_from_rfc3339(since).ok())
            .map(|since| since.to_utc());
        originals
            .fetch(call.repository, since)
            .map(Some)
            .map_err(|problem| {
                log_problem("the originals of old evidence cannot be fetched", &problem);
                let message = match problem {
                    NoOriginals::Taken => "the server is busy: other queries of old evidence have all the places, and this one was not run; without `--history` the query answers",
                    NoOriginals::Store(_) => "the store of old evidence does not answer, so the history would lack records; without `--history` the query answers",
                };
                error("UPSTREAM_UNAVAILABLE", message).retry_after(30)
            })
    }

    /// The gate as the server asks it for itself, for the check it posts: canon's envelope, a failing verdict included.
    ///
    /// # Errors
    /// As [`Operations::call`].
    pub fn gate(
        &self,
        repository: &Repository,
        input: Map<String, Value>,
    ) -> Result<Value, atip::Error> {
        let server = Caller {
            kind: Kind::Person,
            name: "canon-server".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: false,
        };
        self.call(Invocation {
            repository,
            operation: "gate.check",
            input,
            commit: None,
            caller: &server,
            acting: Acting::Person,
            key: None,
            files: Vec::new(),
            output: Output::Json,
        })?
        .document()
    }

    /// The same with another time for one run, for tests.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Operations {
        self.timeout = timeout;
        self
    }

    /// The same, taking files of up to `mib` MiB.
    #[must_use]
    pub fn with_files_of(mut self, mib: u64) -> Operations {
        self.file_max_mib = mib;
        self
    }

    /// The file of `repository` with this SHA-256 that a record names, as it lies in the folder; `None` when it is not there.
    ///
    /// # Errors
    /// When the folder cannot be read.
    pub fn attached(
        &self,
        repository: &Repository,
        sha256: &str,
    ) -> Result<Option<(File, u64)>, atip::Error> {
        if !crate::uploads::is_sha256(sha256) {
            return Ok(None);
        }
        let mut found = Ok(None);
        self.records
            .read(repository, "", &mut |folder| {
                let path = folder.path.join(paths::ARTIFACTS_SHA256_DIR).join(sha256);
                // no link leads out of the folder, and a pointer into git LFS is not the file
                let is_file = path
                    .symlink_metadata()
                    .is_ok_and(|held| held.file_type().is_file());
                if !is_file {
                    return;
                }
                found = crate::lfs::is_pointer(&path).and_then(|pointer| {
                    if pointer {
                        return Ok(None);
                    }
                    let file = at("read", &path, File::open(&path))?;
                    let size = at("read", &path, file.metadata())?.len();
                    Ok(Some((file, size)))
                });
            })
            .map_err(|problem| store_refusal(&problem))?;
        found.map_err(|problem| store_refusal(&problem))
    }

    /// The same with another line for its runs, for tests.
    #[must_use]
    pub fn with_line(mut self, line: Line) -> Operations {
        self.line = Arc::new(line);
        self
    }

    /// The catalog of the served operations.
    pub fn served(&self) -> &Served {
        &self.served
    }

    /// The repositories the server holds.
    pub fn repositories(&self) -> Result<Vec<Repository>, atip::Error> {
        self.records
            .repositories()
            .map_err(|problem| store_refusal(&problem))
    }

    /// The refusal of every call to `repository` while the server still fetches its records; `None` else.
    pub(crate) fn awaited(&self, repository: &Repository) -> Option<atip::Error> {
        let problem = self.records.awaited(repository)?;
        Some(store_refusal(&problem))
    }

    /// Whether the call judges a brief the server holds and no code: a brief review, or a finding that names one. It may
    /// leave the commit to the default branch's tip, if the server has one.
    fn may_take_the_tip(&self, call: &Invocation<'_>) -> Result<bool, atip::Error> {
        let review = match call.operation {
            "reviews.brief" => None,
            // a resolution commit is about code, so such a finding names both
            "findings.create" if text(&call.input, "resolutionRev").is_none() => {
                match text(&call.input, "review") {
                    Some(review) => Some(review),
                    None => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let Some(tip) = self
            .code
            .tip(call.repository)
            .map_err(|problem| store_refusal(&problem))?
        else {
            return Ok(false);
        };
        let Some(review) = review else {
            return Ok(true);
        };
        let mut held = false;
        self.records
            .read(call.repository, &tip, &mut |folder| {
                held = [paths::LEDGER_DIR, ARCHIVE_DIR].iter().any(|records| {
                    holds_brief_review(&folder.path.join(records).join("kind=review"), review)
                });
            })
            .map_err(|problem| store_refusal(&problem))?;
        Ok(held)
    }

    /// The commit the call is judged at, with every commit it names in the clone.
    fn commit(&self, call: &Invocation<'_>, facts: &Operation) -> Result<String, atip::Error> {
        let rev = text(&call.input, "rev");
        let resolution = text(&call.input, "resolutionRev");
        let collection = call.operation.split_once('.').map(|(name, _)| name);
        if facts.writes {
            let bound = collection.is_some_and(|name| COMMIT_BOUND.contains(&name));
            if bound && facts.takes_rev && rev.is_none() && !self.may_take_the_tip(call)? {
                if self.code.is_without(call.repository) {
                    return Err(no_code(call.repository));
                }
                let refused =
                    error("COMMIT_REQUIRED", "name the commit this was made on").field("/rev");
                return Err(if call.operation == "reviews.brief" {
                    refused.hint(atip::Hint::text(finished_brief_review(&call.input)))
                } else {
                    refused
                });
            }
            if call.operation == "findings.close"
                && text(&call.input, "disposition") == Some("fixed")
                && resolution.is_none()
            {
                return Err(error("COMMIT_REQUIRED", "name the commit that fixed it")
                    .field("/resolutionRev"));
            }
        }
        let judged = call.commit.or(rev).or(resolution);
        // the gate answers `unverifiable` itself for a commit nobody has
        let gate = call.operation == "gate.check";
        let named = [
            ("rev", call.commit.or(rev)),
            ("resolutionRev", resolution),
            ("introducedRev", text(&call.input, "introducedRev")),
        ];
        for (name, sha) in named {
            let Some(sha) = sha else {
                continue;
            };
            if !is_full_sha(sha) {
                if gate {
                    continue;
                }
                return Err(invalid(name, "name the commit by its full 40-character id"));
            }
            let found = self
                .code
                .ensure(call.repository, sha)
                .map_err(|problem| store_refusal(&problem))?;
            match found {
                Found::Found => {}
                _ if gate => {}
                Found::NotThere if self.code.is_without(call.repository) => {
                    return Err(no_code(call.repository).field(format!("/{name}")))
                }
                Found::NotThere => {
                    return Err(
                        error("COMMIT_NOT_FOUND", format!("there is no commit {sha}"))
                            .field(format!("/{name}")),
                    )
                }
                Found::Unreachable(why) => {
                    log_problem("a commit cannot be looked for", &why);
                    return Err(error(
                        "UPSTREAM_UNAVAILABLE",
                        format!("the commit {sha} cannot be fetched now; nothing was recorded"),
                    )
                    .retry_after(30));
                }
            }
        }
        if let Some(sha) = judged {
            return Ok(sha.to_string());
        }
        self.code
            .tip(call.repository)
            .map_err(|problem| store_refusal(&problem))?
            .ok_or_else(|| {
                error(
                    "UPSTREAM_UNAVAILABLE",
                    "the repository's code was not fetched yet",
                )
                .retry_after(30)
            })
    }

    /// Runs one operation: the permission, the commit, the lock and the binary.
    ///
    /// # Errors
    /// A refusal or failure of the server's own, without an answer of canon's: nothing was written.
    pub fn call(&self, mut call: Invocation<'_>) -> Result<Answer, atip::Error> {
        let facts = self
            .served
            .operation(call.operation)
            .ok_or_else(|| error("OPERATION_NOT_FOUND", "the server has no such operation"))?;
        if let Some(name) = DROPPED_ARGUMENTS
            .into_iter()
            .find(|name| call.input.contains_key(*name))
        {
            return Err(
                error("INPUT_INVALID", format!("{name} is no argument here"))
                    .reason("UNKNOWN_ARGUMENT")
                    .field(format!("/{name}")),
            );
        }
        permit(&call, facts)?;
        check_paths(&call, facts)?;
        if let (Some(works), Acting::Agent { actor, session, .. }) = (&self.works, call.acting) {
            works.saw(actor, session);
        }
        if let Some(problem) = self.records.awaited(call.repository) {
            return Err(store_refusal(&problem));
        }
        let is_closed = self.records.is_closed(call.repository);
        if is_closed.map_err(|problem| store_refusal(&problem))? {
            return Err(error(
                "UPSTREAM_UNAVAILABLE",
                format!("{} is being moved in and is closed until all of it is there; nothing was read or written", call.repository),
            )
            .reason("MOVING_IN")
            .hint(atip::Hint::text(AGAIN))
            .retry_after(30));
        }
        if PULL_REQUEST_OPERATIONS.contains(&call.operation) {
            name_pull_request(call.repository, &mut call.input)?;
        }
        let commit = self.commit(&call, facts)?;
        if !facts.takes_key {
            call.input.remove("idempotencyKey");
        } else if let Some(key) = call.key {
            call.input
                .insert("idempotencyKey".to_string(), Value::from(key));
        }
        let dry = call.input.get("dryRun") == Some(&Value::Bool(true));
        // who holds a work is in the database: such a call is made like a read, by whoever may write
        let writes = facts.writes && !dry && !keeps_no_record(call.operation);
        let originals = self.originals(&call, &commit)?;
        let place = self.works_place(&call)?;
        let mut ran: Option<Ran> = None;
        // a read with files takes the writer's lock too: the files are placed for it alone. A call that only the database hears
        // of reads them where they were uploaded, so it holds up nobody
        let in_folder = !call.files.is_empty() && !keeps_no_record(call.operation);
        let done = if writes || in_folder {
            self.write(&call, &commit, writes, place.as_ref(), &mut ran)
        } else {
            self.records.read(call.repository, &commit, &mut |folder| {
                ran = Some(
                    check_unread(folder.path, &call.input, &call.files).and_then(|()| {
                        self.spawn(folder, &call, false, originals.as_ref(), place.as_ref())
                    }),
                );
            })
        };
        if let (Some(works), Some(place)) = (&self.works, &place) {
            if matches!(&ran, Some(Ok(run)) if run.exit == 0) {
                works.noted(&place.seen);
            }
            // the run read its own repository, perhaps with records that are not kept or at a commit of the call's choice
            if writes || call.commit.is_some() || call.input.contains_key("rev") {
                works.moved(call.repository);
            }
        }
        let revision = done.map_err(|problem| store_refusal(&problem))?;
        let mut run = ran.unwrap_or_else(|| Err(error("INTERNAL", "canon did not run")))?;
        if writes && run.exit != 0 {
            if let Some(code) = incomplete_code(&run) {
                return Err(error(
                    "WRITE_UNAVAILABLE",
                    format!("canon stopped part-way ({code}); the server kept nothing of it"),
                ));
            }
        }
        if let (true, 0, Some(written)) = (writes, run.exit, &self.written) {
            written.wrote(call.repository, call.operation, &call.input);
        }
        // a write that said nothing of works may still have moved an item a milestone counts, or a line about one
        if let (true, 0, Some(works), None) = (writes, run.exit, &self.works, &place) {
            works.wrote(call.repository);
        }
        if let Some(notice) = self.records.notice(call.repository) {
            add_notice(&mut run, &notice, call.output);
        }
        Ok(Answer {
            run,
            revision,
            commit,
        })
    }

    /// The call in the repository alone. `keep`: whether a successful run is committed.
    fn write(
        &self,
        call: &Invocation<'_>,
        commit: &str,
        keep: bool,
        place: Option<&WorksPlace>,
        ran: &mut Option<Ran>,
    ) -> Result<u64, StoreError> {
        let (actor, session, role) = match call.acting {
            Acting::Agent {
                actor,
                session,
                role,
                ..
            } => (actor, session, role),
            Acting::Person => (Some(call.caller.name.as_str()), None, None),
        };
        // without a key a repeat after a lost answer could not be told from a write of its own
        if keep
            && call.key.is_none()
            && matches!(call.acting, Acting::Agent { .. })
            && self.records.on_host(call.repository)
        {
            *ran = Some(Err(error(
                "INPUT_INVALID",
                "the records of this repository live on a git host: send an idempotency key with each write",
            )
            .reason("MISSING_ARGUMENT")
            .field("/idempotencyKey")));
            return Ok(0);
        }
        let receipt = call
            .key
            .filter(|_| keep)
            .map(|key| receipt_of(call, role, key))
            .transpose();
        let receipt = match receipt {
            Ok(receipt) => receipt,
            Err(refusal) => {
                *ran = Some(Err(refusal));
                return Ok(0);
            }
        };
        // the history names nobody for a work, which may be private
        let (actor, session) = match place {
            Some(_) => (None, None),
            None => (actor, session),
        };
        let writer = Writer {
            token: &call.caller.name,
            actor: actor.unwrap_or_default(),
            session: session.unwrap_or_default(),
            call: receipt.as_ref().map_or("", |(key, _)| key.as_str()),
        };
        let mut run = |folder: &Folder<'_>| {
            if let Some((key, fingerprint)) = &receipt {
                match Receipt::read(folder.path, key) {
                    Ok(None) => {}
                    Ok(Some(held)) => {
                        *ran = Some(if held.fingerprint != *fingerprint {
                            Err(error(
                                "IDEMPOTENCY_KEY_CONFLICT",
                                "this key was used for another request, or for this one answered in another form",
                            )
                            .field("/idempotencyKey"))
                        } else if let Some(run) = held.run {
                            Ok(run)
                        } else {
                            let place = place.map(|place| WorksPlace {
                                repeat: true,
                                ..place.clone()
                            });
                            self.spawn(folder, call, false, None, place.as_ref())
                        });
                        return false;
                    }
                    Err(refusal) => {
                        *ran = Some(Err(refusal));
                        return false;
                    }
                }
            }
            let mut answered = check_unread(folder.path, &call.input, &call.files)
                .and_then(|()| self.spawn(folder, call, keep, None, place));
            if let Ok(run) = &mut answered {
                if run.exit == 0 && left_to_the_tip(call) {
                    name_the_tip(run, folder.commit, call.output);
                }
            }
            let mut commit = keep && answered.as_ref().is_ok_and(|run| run.exit == 0);
            if let (true, Some((key, fingerprint)), Ok(run)) = (commit, &receipt, &answered) {
                let held = Receipt {
                    fingerprint: fingerprint.clone(),
                    run: place.is_none().then(|| run.clone()),
                };
                if let Err(problem) = held.write(folder.path, key) {
                    log_problem("a receipt cannot be written", &problem);
                    answered = Err(error("INTERNAL", "the write cannot be kept"));
                    commit = false;
                }
            }
            *ran = Some(answered);
            commit
        };
        let (repository, operation, files) = (call.repository, call.operation, &call.files);
        if keep {
            self.records
                .write(repository, commit, &writer, operation, files, &mut run)
        } else {
            self.records.try_out(
                repository,
                commit,
                &writer,
                operation,
                files,
                &mut |folder| {
                    run(folder);
                },
            )
        }
    }

    /// Runs `canon <operation words> <options> --repo . --input -` in the folder, when its turn comes. The time of the run
    /// counts from its start. `writes`: the call takes the lock to commit what it writes. `originals`: the file with the
    /// originals of moved evidence, for a query that shows them; the wait for them counts as waiting for the turn. `works`: what
    /// a call about works is told.
    fn spawn(
        &self,
        folder: &Folder<'_>,
        call: &Invocation<'_>,
        writes: bool,
        originals: Option<&Fetched>,
        works: Option<&WorksPlace>,
    ) -> Ran {
        let broken = |what: &str, problem: &dyn fmt::Display| {
            log_problem(what, problem);
            error("INTERNAL", "canon could not run; nothing was written")
        };
        // canon takes a control argument as an option alone and refuses it in a document
        let mut controls = Map::new();
        let mut document = BTreeMap::new();
        for (name, value) in &call.input {
            if atip::step::is_control(name) {
                controls.insert(name.clone(), value.clone());
            } else {
                document.insert(name.as_str(), value);
            }
        }
        // canon's own limit is for a checkout; here what a client may send is what counts
        let largest = Value::from(self.file_max_mib);
        let takes_files = self
            .served
            .operation(call.operation)
            .is_some_and(|facts| facts.takes_files);
        if takes_files && given(&call.input, FILE_LIMIT).is_none() {
            document.insert(FILE_LIMIT, &largest);
        }
        // the words and the options, each value in one `--name=value`, without the `--json` that ends them
        let mut words = atip::Step::new(call.operation, controls).to_argv();
        words.pop();
        let mut command = canon_command(&self.canon, &self.environment);
        command
            .args(words)
            .args(["--repo", ".", "--input", "-"])
            .current_dir(folder.path)
            .env("CANON_CODE_COMMIT", folder.commit)
            .env("CANON_RECORDS_REF", folder.history)
            .env("CANON_SERVED", "1")
            .stdin(Stdio::piped());
        if let Some(originals) = originals {
            command.env("CANON_MOVED_EVIDENCE", originals.path());
        }
        if let Some(works) = works {
            let told = serde_json::to_string(works)
                .map_err(|problem| broken("the works do not serialize", &problem))?;
            command.env(WORKS_ENV, told);
        }
        if call.output == Output::Json {
            command.arg("--json");
        }
        if let Acting::Agent {
            actor,
            session,
            session_origin,
            role,
        } = call.acting
        {
            for (name, value) in [
                ("CANON_ACTOR", actor),
                ("CANON_SESSION", session),
                (SESSION_ORIGIN_ENV, session_origin),
                ("CANON_ROLE", role),
                ("CANON_TOKEN_NAME", Some(call.caller.name.as_str())),
            ] {
                if let Some(value) = value {
                    command.env(name, value);
                }
            }
        }
        if !call.files.is_empty() {
            let apart = keeps_no_record(call.operation);
            let sent: BTreeMap<&str, PathBuf> = call
                .files
                .iter()
                .map(|file| {
                    let lies = if apart {
                        std::path::absolute(&file.source)?
                    } else {
                        PathBuf::from(&file.path)
                    };
                    Ok((file.path.as_str(), lies))
                })
                .collect::<std::io::Result<_>>()
                .map_err(|problem| broken("a file of the call has no path", &problem))?;
            command.env("CANON_REQUEST_FILES", serde_json::json!(sent).to_string());
        }
        let since = originals.map_or_else(Instant::now, Fetched::asked);
        let _place = self
            .line
            .enter(records_held(folder.path), since)
            .map_err(|waited| {
                let message = format!(
                    "the server is busy: this call waited {} seconds for its turn and was not run",
                    waited.as_secs()
                );
                error("UPSTREAM_UNAVAILABLE", message)
                    .hint(atip::Hint::text("run the same command again"))
                    .retry_after(5)
            })?;
        // written out only now: a call that waits holds its document once
        let document = serde_json::to_vec(&document)
            .map_err(|problem| broken("the input does not serialize", &problem))?;
        let deadline = Instant::now() + self.timeout;
        let mut child = command
            .spawn()
            .map_err(|problem| broken("canon does not start", &problem))?;
        if let Some(mut pipe) = child.stdin.take() {
            // a child that ends without reading its input says why on its output
            std::thread::spawn(move || {
                let _ = pipe.write_all(&document);
            });
        }
        let (stdout, stderr, status) = finish(&mut child, deadline)
            .map_err(|problem| broken("canon's output cannot be read", &problem))?
            .ok_or_else(|| {
                error(
                    "CANON_TIMEOUT",
                    "canon did not answer in time and was stopped; nothing was written",
                )
            })?;
        let exit = status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .filter(|code| *code <= atip::EXIT_REFUSED)
            .ok_or_else(|| broken("canon broke", &status))?;
        // a write says what it did; a read in text prints what it found, which may be nothing (an empty list, file or text)
        if writes && exit == 0 && stdout.is_empty() && stderr.is_empty() {
            log_problem("canon printed nothing", &status);
            return Err(error(
                "INTERNAL",
                "canon printed nothing; nothing was written",
            ));
        }
        if call.output == Output::Json {
            let answered = serde_json::from_slice::<Value>(&stdout)
                .ok()
                .and_then(|envelope| envelope["ok"].as_bool());
            if answered != Some(exit == 0) {
                return Err(broken("canon printed no answer", &status));
            }
        }
        let printed = |bytes: Vec<u8>| {
            let text = without_folder(String::from_utf8_lossy(&bytes).into_owned(), folder.path);
            match works {
                Some(works) => without_places(text, works),
                None => text,
            }
        };
        Ok(Run {
            exit,
            stdout: printed(stdout),
            stderr: printed(stderr),
        })
    }
}

/// The name of a key's receipt and what the key is bound to: the caller and the operation; the input and the files.
fn receipt_of(
    call: &Invocation<'_>,
    role: Option<&str>,
    key: &str,
) -> Result<(String, String), atip::Error> {
    let unusable = || invalid("idempotencyKey", "the input cannot be bound to a key");
    let mut context = Map::new();
    context.insert("repository".into(), call.repository.to_string().into());
    context.insert("as".into(), role.into());
    let actor = match call.acting {
        Acting::Agent { actor, .. } => actor,
        Acting::Person => None,
    };
    let caller = format!("{}\n{}", call.caller.name, actor.unwrap_or_default());
    let name =
        atip::idempotency::Key::new("canon-server", call.operation, &context, Some(&caller), key)
            .map_err(|problem| {
            log_problem("a key cannot name a receipt", &problem);
            unusable()
        })?;
    let mut bound = call.input.clone();
    // the bytes of a file are part of the request; its name is only where a record keeps it
    let files: Vec<Value> = call
        .files
        .iter()
        .map(|file| {
            let uploaded = file.source.file_name().map(|name| name.to_string_lossy());
            let mut named = Some(&file.path);
            for argument in BYTES_ALONE {
                if bound.get(argument).and_then(Value::as_str) == Some(file.path.as_str()) {
                    bound.insert(argument.to_string(), uploaded.as_deref().into());
                    named = None;
                }
            }
            serde_json::json!([named, uploaded])
        })
        .collect();
    bound.insert("x-files".into(), files.into());
    // what is kept of a write is what one run printed, so a text answer is another request than a JSON one
    if call.output == Output::Text {
        bound.insert("x-output".into(), "text".into());
    }
    let fingerprint = atip::idempotency::fingerprint(&bound).map_err(|problem| {
        log_problem("an input cannot be bound to a key", &problem);
        unusable()
    })?;
    Ok((name.as_str().to_string(), fingerprint))
}
