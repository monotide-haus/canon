//! What the front needs from the rest of the server, and one canon operation for one repository.
//!
//! The traits here are the seams between the parts of the server: [`Records`] (the folder of a repository, its lock and
//! history), [`Code`] (the product's commits), [`Identify`] (who is asking) and [`Web`] (the pages under `/web/`). The front
//! is written against them, so it is tested without the parts behind them.
//!
//! [`Operations::call`] is the one way an operation runs, for `/repos/` and for the web pages: it decides who may make the
//! call, takes the repository's lock and runs the `canon` binary in its folder with an emptied environment.

mod answer;
mod child;
mod idempotency;
mod kept;
mod operations;
mod permit;
mod refusal;

pub use child::check_canon;
pub(crate) use child::{canon_command, finish, own_environment};
pub(crate) use idempotency::receipt;
pub(crate) use kept::Kept;
pub use operations::Operations;
pub(crate) use permit::is_about_works;

use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use canon_model::server::Run;
use serde_json::{Map, Value};

use crate::errors::error;
use crate::works::Works;
#[cfg(doc)]
use canon_model::paths;

/// The git ref that holds the history of the records: `CANON_RECORDS_REF`.
pub const RECORDS_REF: &str = "refs/canon/records";

/// The time one run of canon gets before it is stopped.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(60);

/// The records canon moved out of the ledger, a sibling of [`paths::LEDGER_DIR`].
pub(crate) const ARCHIVE_DIR: &str = ".canon/archive";

/// The arguments whose value names a file canon reads the bytes of: a client uploads it.
const UPLOAD_ARGUMENTS: [&str; 9] = [
    "approval",
    "artifact",
    "evaluation",
    "file",
    "priorArtReceipt",
    "receipt",
    "report",
    "rows",
    "signatureFile",
];

/// The argument that says how large a file canon binds may be, in MiB.
pub(crate) const FILE_LIMIT: &str = "maxArtifactMib";

const ROLES: [&str; 4] = ["planner", "implementer", "reviewer", "orchestrator"];

/// The collections whose records name the commit they were made on.
const COMMIT_BOUND: [&str; 4] = ["ci-runs", "evidence", "findings", "reviews"];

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

/// The commits of a repository that an answer about its works is computed from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ends {
    /// The last one of its records.
    pub records: String,
    /// The tip of the default branch of its code.
    pub code: String,
    /// A digest of the tips of all its branches.
    pub branches: String,
    /// How often its records moved, as far as this server saw, by no write of its own.
    pub others: u64,
}

/// What differs between the records of two commits, as far as an answer about works stands on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Differs {
    /// The folders of works, below `kind=work_event/`.
    pub works: BTreeSet<String>,
    /// Evidence, reviews, changes or subjects, which say what is built.
    pub evidence: bool,
    /// Settings, specs, the roadmap, or what was said of an item.
    pub grounds: bool,
    /// The revision of the second one, when they are not the same.
    pub revision: u64,
}

/// The folders of the repositories.
pub trait Records: Send + Sync {
    /// The repositories the server holds.
    ///
    /// # Errors
    /// When the data cannot be read.
    fn repositories(&self) -> Result<Vec<Repository>, StoreError>;

    /// The on-disk folder path for `repository` when available to local sub-processes.
    fn folder_path(&self, _repository: &Repository) -> Option<PathBuf> {
        None
    }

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

    /// Where the records and the code of `repository` are now. It is read without the repository's lock.
    ///
    /// # Errors
    /// When the repository is not there or cannot be read.
    fn ends(&self, _repository: &Repository) -> Result<Ends, StoreError> {
        Err(StoreError::Unavailable("it keeps no works".to_string()))
    }

    /// What of the records of `repository` differs between the commits `from` and `to`.
    ///
    /// # Errors
    /// When the repository does not have them both or cannot be read.
    fn differs(
        &self,
        _repository: &Repository,
        _from: &str,
        _to: &str,
    ) -> Result<Differs, StoreError> {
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

    /// Fetches the branches and the name of the default one.
    ///
    /// # Errors
    /// When the code host gives no answer; what was fetched before stays.
    fn refresh(&self, repository: &Repository) -> Result<(), StoreError>;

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

/// Verified CI run context carried by a GitHub Actions OIDC caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiContext {
    pub run_id: String,
    pub run_attempt: String,
    pub server_url: String,
    pub repository: String,
    pub sha: String,
    pub workflow: Option<String>,
    pub event_name: Option<String>,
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
    /// Verified CI run claims when the caller authenticated with a CI OIDC token.
    pub ci: Option<CiContext>,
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

/// One line about a problem a client is told no details of.
pub(crate) fn log_problem(what: &str, problem: &dyn fmt::Display) {
    eprintln!(
        "{}",
        serde_json::json!({"event": "problem", "what": what, "problem": problem.to_string()})
    );
}
