//! What the front needs from the rest of the server, and one canon operation for one repository.
//!
//! The traits here are the seams between the parts of the server: [`Records`] (the folder of a repository, its lock and
//! history), [`Code`] (the product's commits), [`Identify`] (who is asking) and [`Web`] (the pages under `/web/`). The front
//! is written against them, so it is tested without the parts behind them.

use std::fmt;
use std::path::{Path, PathBuf};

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
}

/// A file a client uploaded, placed in the folder for one run only.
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
}

/// The folders of the repositories.
pub trait Records: Send + Sync {
    /// The repositories the server holds.
    fn repositories(&self) -> Vec<Repository>;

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

    /// Runs `run` alone in the folder of `repository`, `files` placed for the run. `true` from `run` commits what it
    /// wrote before this returns; `false`, or a panic, takes the folder back to its last commit. The answer is the
    /// repository's revision.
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

/// An answer of the web pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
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
