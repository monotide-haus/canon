//! The git host the records live on (`records:` in the settings). The host holds the truth and the folder is its copy:
//! [`RECORDS_REF`] never names a commit the host did not confirm.
//!
//! - **A write** runs alone in the folder; its commit is put aside as [`ASIDE`] and the folder goes back to the confirmed
//!   state. Only then it is pushed, so reads go on meanwhile. Confirmed, the folder is put on it.
//! - **The push** names the commit it expects on the host, so the host refuses it when it holds another one. It is never a
//!   push over somebody's commit.
//! - **A push without an answer** is settled by reading the host's branch. When the commit is not there it may still
//!   arrive, so the server first puts an empty commit in its place, which the late push then does not expect. When the host
//!   cannot be asked, the commit stays aside, over a restart too, and nothing more is written until it can.
//! - **The host wins** when it holds another state of the records. The server's own commits are kept as
//!   `refs/canon/replaced/<commit>`, a tag that says how many writes they are, until a person confirms it.
//!
//! - **Writers share a push.** Those that wait when a write has run go next, each on top of the one before, and the last of
//!   them pushes all the commits at once ([`Line`]). They have one outcome: none of them is put back without the others.
//!
//! - **A file in git LFS goes first.** The files of a commit are on the host before the commit is, so no record names a file
//!   the host does not have. A write whose files do not arrive is taken out alone.
//!
//! One writer's turn for each repository covers all of this. It is taken before the folder's lock and never by a read.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File, TryLockError};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use canon_model::paths;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};

use crate::code::{self, ask, Code, CredentialFiles, Credentials, Failed, Remote, FIRST_FETCH};
use crate::config::Config;
use crate::git::Git;
use crate::import::{check, records_elsewhere, unchanged};
use crate::lfs;
use crate::run::{
    log_problem, receipt, Acting, Caller, Folder, Invocation, Kind, Operations, Output, Placed,
    Repositories, Repository, StoreError, Writer, RECORDS_REF,
};
use crate::store::{
    at, commit_object, entries, history, init, is_closed, record_places, records_tip, refill,
    revision, set_aside, set_closed, settle, unavailable, unlock, Note, Store, CANON_YAML,
    REVISION,
};

/// The branch of the records on the host.
pub const BRANCH: &str = "refs/heads/main";
/// The commit of a write the host has not confirmed yet.
pub(crate) const ASIDE: &str = "refs/canon/unsettled";
const TAKEN: &str = "refs/canon/taken";
const REPLACED: &str = "refs/canon/replaced/";
const CONFIRMED: &str = "refs/canon/confirmed/";
/// The code commits the records name, each under its own id.
const CODE: &str = "refs/canon/code/";
/// The branch that holds them on the host, one for all: a chain of empty commits, each with the one before as its first
/// parent and the commits it holds as the others. A mirror of the host carries branches and tags alone, and a ref for each
/// commit made the first push of 3,000 of them take minutes.
pub const PINS_BRANCH: &str = "refs/heads/pins";
/// [`PINS_BRANCH`] as the host was last known to have it.
const PINS: &str = "refs/canon/pins";
/// How many commits one commit of the chain holds at most.
const HELD_BY_ONE: usize = 500;
/// The tags for what a move of the host left behind: here, and on the host.
const TAGS: [(&str, &str); 2] = [
    (REPLACED, "refs/tags/replaced/"),
    (CONFIRMED, "refs/tags/confirmed/"),
];
/// There once the host had this repository's records.
const HOSTED: &str = ".git/canon-hosted";
/// Held by the one process that talks to the host about this repository.
const TURN: &str = ".git/canon-host.lock";
/// The trailer with the key of the call that wrote a commit.
const CALL: &str = "Canon-Call";
/// The trailer every write has, and an empty commit of [`Store::settle_aside`] has not.
const OPERATION: &str = "Canon-Operation";

/// How long one push may take. With the time to run canon and [`ASK`] a client waits for less than it gives a call.
const PUSH: Duration = Duration::from_secs(20);
/// How long the files of one write may take to the host, before its push. With the rest a client still waits for less than
/// it gives a call.
const FILES: Duration = Duration::from_secs(45);
/// How many writes one push takes at most.
const TOGETHER: usize = 10;
/// How long after the first of them another write may still start.
const GATHER: Duration = Duration::from_secs(2);
/// How long the host may take to say where its branch is.
const ASK: Duration = Duration::from_secs(10);
/// How long the host may take to send a state the server does not have.
const FETCH: Duration = Duration::from_mins(1);
/// How often the server looks at the host on its own.
const LOOK: Duration = Duration::from_mins(1);
/// How often the log repeats what nobody has confirmed.
const REPEAT: Duration = Duration::from_hours(1);

/// Where the records of the named repositories live.
#[derive(Debug, Clone)]
pub struct Host {
    /// With `{owner}` and `{name}`.
    url: String,
    /// `None`: without signing in.
    credentials: Option<Arc<dyn Credentials>>,
    named: BTreeSet<Repository>,
    /// [`GATHER`], unless [`Host::gathering`] says otherwise.
    gather: Duration,
}

impl Host {
    pub fn new(
        url: &str,
        credentials: Option<Arc<dyn Credentials>>,
        named: impl IntoIterator<Item = Repository>,
    ) -> Host {
        Host {
            url: url.to_string(),
            credentials,
            named: named.into_iter().collect(),
            gather: GATHER,
        }
    }

    /// The same host, whose shared push takes writes for `gather` after the first of them instead of two seconds.
    #[must_use]
    pub fn gathering(mut self, gather: Duration) -> Host {
        self.gather = gather;
        self
    }

    /// The host the settings name.
    pub fn of(config: &Config) -> Option<Host> {
        let records = config.records.as_ref()?;
        let files = CredentialFiles {
            username: records.username_file.clone(),
            secret: records.token_file.clone(),
        };
        Some(Host::new(
            &records.url,
            Some(Arc::new(files)),
            records.repositories.iter().cloned(),
        ))
    }

    /// The repositories whose records live here.
    pub fn named(&self) -> impl Iterator<Item = &Repository> {
        self.named.iter()
    }

    fn remote(&self, repository: &Repository) -> Result<Remote, Trouble> {
        let credential = self
            .credentials
            .as_ref()
            .map(|known| known.credential(repository.owner()))
            .transpose()
            .map_err(Trouble::Silent)?;
        Ok(Remote {
            url: self
                .url
                .replace("{owner}", repository.owner())
                .replace("{name}", repository.name()),
            credential,
        })
    }
}

/// Why the server and the host do not agree.
#[derive(Debug)]
enum Trouble {
    /// The host gave no useful answer.
    Silent(String),
    /// The host holds something the server does not take.
    Odd(String),
    /// The server's own folder.
    Own(StoreError),
}

impl From<StoreError> for Trouble {
    fn from(failure: StoreError) -> Trouble {
        Trouble::Own(failure)
    }
}

impl From<crate::git::GitError> for Trouble {
    fn from(failure: crate::git::GitError) -> Trouble {
        Trouble::Own(failure.into())
    }
}

impl From<Failed> for Trouble {
    fn from(failed: Failed) -> Trouble {
        Trouble::Silent(match failed {
            Failed::Absent => "it does not have what was asked for".to_string(),
            Failed::Unreachable(why) => why,
        })
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Silent(why) => write!(f, "the git host gave no answer: {why}"),
            Trouble::Odd(why) => write!(f, "the git host's records are not taken: {why}"),
            Trouble::Own(failure) => failure.fmt(f),
        }
    }
}

/// What the server knows of the host for one repository.
#[derive(Debug, Clone, Default)]
struct Contact {
    /// Whether the folder is on the host's state, as far as the last contact said.
    agreed: bool,
    /// Whether the host said that it has no records of a repository the server does not have either.
    absent: bool,
    /// Whether a first push or a fill runs, which may take long.
    busy: bool,
    trouble: Option<Since>,
    /// Whether the host lost the branch it had.
    gone: bool,
    /// When a writer last gave up because another process had the host.
    occupied: Option<Instant>,
    /// The [`TAGS`] the host has, each as `<local name> <object>`.
    tags: BTreeSet<String>,
    /// The commits [`PINS_BRANCH`] holds; `None` until the host was asked.
    held: Option<Arc<BTreeSet<String>>>,
    /// When the log last named what nobody has confirmed.
    told: Option<Instant>,
}

#[derive(Debug, Clone)]
struct Since {
    began: DateTime<Utc>,
    /// When it was last met.
    met: Instant,
    /// What a reader is told, without the time.
    what: &'static str,
    why: String,
}

/// The state of a [`Store`] whose records live on a host.
#[derive(Debug, Default)]
pub(crate) struct Hosting {
    host: Option<Host>,
    lines: Mutex<HashMap<Repository, Arc<Line>>>,
    contacts: Mutex<HashMap<Repository, Contact>>,
}

impl Hosting {
    fn line(&self, repository: &Repository) -> Arc<Line> {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(lines.entry(repository.clone()).or_default())
    }

    fn contact<T>(&self, repository: &Repository, change: impl FnOnce(&mut Contact) -> T) -> T {
        let mut contacts = self.contacts.lock().unwrap_or_else(PoisonError::into_inner);
        change(contacts.entry(repository.clone()).or_default())
    }

    /// Why the server does not have `repository` yet, when it is about to have it. `None` when it is not: the settings do not
    /// name it, or the host said that it has no records of it.
    pub(crate) fn awaited(&self, repository: &Repository) -> Option<StoreError> {
        self.host
            .as_ref()
            .filter(|host| host.named.contains(repository))?;
        self.contact(repository, |contact| {
            if contact.absent {
                None
            } else if contact.trouble.is_some() && !contact.busy {
                Some(StoreError::FetchFailed)
            } else {
                Some(StoreError::Awaited)
            }
        })
    }

    fn learned(&self, repository: &Repository, outcome: &Result<(), Trouble>) {
        let changed = self.contact(repository, |contact| {
            contact.agreed = outcome.is_ok();
            let had = contact.trouble.take();
            let Err(trouble) = outcome else {
                return had.is_some().then_some(None);
            };
            let what = match trouble {
                Trouble::Silent(_) => "the git host has not answered",
                Trouble::Odd(_) => "the git host holds records that the server does not take",
                Trouble::Own(_) => "the server cannot compare its records with the git host",
            };
            let new = had.as_ref().is_none_or(|had| had.what != what);
            contact.trouble = Some(Since {
                began: had
                    .filter(|had| had.what == what)
                    .map_or_else(Utc::now, |had| had.began),
                met: Instant::now(),
                what,
                why: trouble.to_string(),
            });
            new.then(|| Some(trouble.to_string()))
        });
        if let Some(error) = changed {
            log(
                "records-host",
                repository,
                &json!({"ok": error.is_none(), "error": error}),
            );
        }
    }
}

/// How a push ended for every write in it.
#[derive(Debug, Clone)]
enum End {
    Done,
    Nothing(String),
    Unknown(String),
}

/// The writes whose commits lie aside for the next push.
#[derive(Debug)]
struct Batch {
    opened: Instant,
    writes: usize,
    end: Arc<OnceLock<End>>,
}

/// The writers of one repository. While a batch is open and nobody has the turn, a writer waits for it, who then pushes the
/// batch or leaves it to the next one.
#[derive(Debug, Default)]
struct Line {
    queue: Mutex<Queue>,
    moved: Condvar,
}

#[derive(Debug, Default)]
struct Queue {
    taken: bool,
    waiting: usize,
    batch: Option<Batch>,
    /// [`TURN`], held from a turn's begin until no batch is open.
    across: Option<File>,
}

/// The turn of one thread, over when this is dropped.
#[derive(Debug)]
struct Turn<'a>(&'a Line);

impl Line {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(
        &self,
        queue: MutexGuard<'a, Queue>,
        blocked: impl Fn(&Queue) -> bool,
    ) -> MutexGuard<'a, Queue> {
        self.moved
            .wait_while(queue, |queue| blocked(queue))
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn of a writer, who may join the open batch.
    fn writer(&self) -> Turn<'_> {
        let mut queue = self.queue();
        queue.waiting += 1;
        let mut queue = self.wait(queue, |queue| queue.taken);
        queue.waiting -= 1;
        queue.taken = true;
        Turn(self)
    }

    /// The turn of one who needs that no write is on its way.
    fn alone(&self) -> Turn<'_> {
        let queue = self.queue();
        let mut queue = self.wait(queue, |queue| queue.taken || queue.batch.is_some());
        queue.taken = true;
        Turn(self)
    }
}

impl Turn<'_> {
    /// Keep other processes out as well: `canon-server publish` runs beside the live server.
    fn across(&self, folder: &Path, limit: Duration) -> Result<(), StoreError> {
        if self.0.queue().across.is_some() {
            return Ok(());
        }
        let path = folder.join(TURN);
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path);
        let file = at("open", &path, file)?;
        let begun = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::Error(cause)) => return at("lock", &path, Err(cause)),
                Err(TryLockError::WouldBlock) if begun.elapsed() < limit => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(StoreError::Host(
                        "another canon-server process works with the git host".to_string(),
                    ))
                }
            }
        }
        self.0.queue().across = Some(file);
        Ok(())
    }

    fn is_first(&self) -> bool {
        self.0.queue().batch.is_none()
    }

    /// Count a write that made a commit, or judged on top of one: the end of the batch it is in, `None` when there is none.
    fn join(&self, made: bool) -> Option<Arc<OnceLock<End>>> {
        let mut queue = self.0.queue();
        if made {
            let batch = queue.batch.get_or_insert_with(|| Batch {
                opened: Instant::now(),
                writes: 0,
                end: Arc::default(),
            });
            batch.writes += 1;
        }
        queue.batch.as_ref().map(|batch| Arc::clone(&batch.end))
    }

    /// Whether the batch is to be pushed now, which takes writes for `gather`. When not, a writer waits who takes the next turn:
    /// only a turn ends its waiting.
    fn is_last(&self, gather: Duration) -> bool {
        let queue = self.0.queue();
        queue.waiting == 0
            || queue
                .batch
                .as_ref()
                .is_none_or(|batch| batch.writes >= TOGETHER || batch.opened.elapsed() >= gather)
    }

    fn close(&self, end: End) {
        if let Some(batch) = self.0.queue().batch.take() {
            // set once: the batch is taken with it
            drop(batch.end.set(end));
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // its commits still lie aside, and the next write settles them first
            self.close(End::Unknown("the server failed in the write".to_string()));
        }
        let mut queue = self.0.queue();
        queue.taken = false;
        if queue.batch.is_none() {
            queue.across = None;
        }
        drop(queue);
        self.0.moved.notify_all();
    }
}

fn log(event: &str, repository: &Repository, facts: &Value) {
    let mut line = json!({"event": event, "repository": repository.to_string()});
    if let (Some(line), Some(facts)) = (line.as_object_mut(), facts.as_object()) {
        line.extend(facts.clone());
    }
    eprintln!("{line}");
}

// ── git ──

/// How a push ended.
#[derive(Debug, PartialEq, Eq)]
enum Pushed {
    Taken,
    /// The host holds another commit than the push expected.
    Moved,
    /// The host said no.
    Refused(String),
    /// Nobody said what became of it.
    Silent(String),
}

/// What git's own words about a push that failed mean. Words this does not know count as [`Pushed::Silent`]: the server then
/// asks, and says less.
fn judge(said: &str) -> Pushed {
    let any = |said: &str, words: &[&str]| words.iter().any(|word| said.contains(word));
    // what the host's own programs print has a prefix, and it is no proof of a refusal
    let refuses = |line: &str| {
        !line.starts_with("remote:")
            && any(
                line,
                &["[remote rejected]", "[rejected]", "does not support"],
            )
    };
    if any(
        said,
        &[
            "stale info",
            "non-fast-forward",
            "fetch first",
            "cannot lock ref",
            "incorrect old value",
            "reference already exists",
        ],
    ) {
        Pushed::Moved
    } else if said.lines().any(refuses) {
        Pushed::Refused(said.to_string())
    } else {
        Pushed::Silent(said.to_string())
    }
}

/// One branch of the host and the commit it gets, where it now is at `old` (empty: there is no such branch).
#[derive(Debug, Clone, Copy)]
struct Move<'a> {
    branch: &'static str,
    commit: &'a str,
    old: &'a str,
}

impl<'a> Move<'a> {
    fn records(commit: &'a str, old: &'a str) -> Move<'a> {
        Move {
            branch: BRANCH,
            commit,
            old,
        }
    }
}

/// Make all of `moves` on the host, or none.
fn push(folder: &Path, remote: &Remote, moves: &[Move<'_>], limit: Duration) -> Pushed {
    let mut args: Vec<String> = ["push", "-q", "--atomic"].map(str::to_string).into();
    args.extend(
        moves
            .iter()
            .map(|to| format!("--force-with-lease={}:{}", to.branch, to.old)),
    );
    args.push(remote.url.clone());
    args.extend(
        moves
            .iter()
            .map(|to| format!("{}:{}", to.commit, to.branch)),
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match ask(folder, remote, &args, limit) {
        Ok(_) => Pushed::Taken,
        Err(Failed::Absent) => Pushed::Silent("no answer".to_string()),
        Err(Failed::Unreachable(said)) => judge(&said),
    }
}

/// Where the host's branches are, `None` for one it does not have.
#[derive(Debug, Default)]
struct Tips {
    records: Option<String>,
    pins: Option<String>,
}

fn host_tips(folder: &Path, remote: &Remote) -> Result<Tips, Trouble> {
    let args = ["ls-remote", &remote.url, BRANCH, PINS_BRANCH];
    let answer = ask(folder, remote, &args, ASK)?;
    let mut tips = Tips::default();
    for line in answer.lines() {
        match line.split_once('\t') {
            Some((commit, BRANCH)) => tips.records = Some(commit.to_string()),
            Some((commit, PINS_BRANCH)) => tips.pins = Some(commit.to_string()),
            _ => {}
        }
    }
    Ok(tips)
}

/// A folder that cannot be read does not say whether a call was written before.
fn not_known(failure: StoreError) -> StoreError {
    match failure {
        StoreError::Unavailable(why) => StoreError::Unconfirmed(why),
        other => other,
    }
}

/// Why a call is not run: nobody knows whether it was written when it may be one of the writes that lie aside. Without a key
/// it may be, and so it may when they cannot be read.
fn refusal(folder: &Path, call: &str, why: String) -> StoreError {
    let lies_aside = || -> Result<bool, StoreError> {
        if object(folder, ASIDE)?.is_none() {
            return Ok(false);
        }
        let format = format!("--format=%(trailers:key={CALL},valueonly,separator=%x2C)");
        let range = format!("{RECORDS_REF}..{ASIDE}");
        let calls = Git::new(folder, ["log", &format, &range, "--"]).text()?;
        Ok(call.is_empty() || calls.lines().any(|held| held == call))
    };
    if lies_aside().unwrap_or(true) {
        StoreError::Unconfirmed(why)
    } else {
        StoreError::Host(why)
    }
}

/// Whether the history that ends in `end` has `commit`.
fn is_in(folder: &Path, commit: &str, end: &str) -> Result<bool, StoreError> {
    let args = ["merge-base", "--is-ancestor", commit, end];
    Ok(Git::new(folder, args).answer()?.is_some())
}

/// The object `name` stands for, `None` when there is no such ref.
fn object(folder: &Path, name: &str) -> Result<Option<String>, StoreError> {
    Ok(Git::new(folder, ["rev-parse", "--verify", "-q", name]).answer()?)
}

fn forget(folder: &Path, name: &str) -> Result<(), StoreError> {
    history(folder, &["update-ref", "-d", name]).run()?;
    Ok(())
}

/// The refs of the folder below `prefixes`, each as `<ref> <object>`.
fn refs(folder: &Path, prefixes: &[&str]) -> Result<BTreeSet<String>, StoreError> {
    let mut args = vec!["for-each-ref", "--format=%(refname) %(objectname)"];
    args.extend(prefixes);
    Ok(Git::new(folder, args)
        .text()?
        .lines()
        .map(str::to_string)
        .collect())
}

/// The commits the chain that ends in `end` holds.
fn held_by(folder: &Path, end: &str) -> Result<BTreeSet<String>, StoreError> {
    let args = ["log", "--first-parent", "--format=%P", end, "--"];
    Ok(Git::new(folder, args)
        .text()?
        .lines()
        .flat_map(|parents| parents.split(' ').skip(1))
        .map(str::to_string)
        .collect())
}

/// Commits the host does not hold yet, in a chain on top of the one it has.
#[derive(Debug)]
struct Pins {
    /// The chain's end on the host, empty when it has none.
    old: String,
    end: String,
    held: BTreeSet<String>,
}

impl Pins {
    fn to_move(&self) -> Move<'_> {
        Move {
            branch: PINS_BRANCH,
            commit: &self.end,
            old: &self.old,
        }
    }
}

/// Add `new` to the chain that ends in `old`, empty for none: its new end, which no ref names yet.
fn chain(folder: &Path, old: &str, new: &[&String]) -> Result<String, StoreError> {
    let tree = history(folder, &["hash-object", "-t", "tree", "-w", "--stdin"]).text()?;
    let by = format!(
        "canon-server <token@canon.invalid> {} +0000",
        Utc::now().timestamp()
    );
    let link = |parents: String| -> Result<String, StoreError> {
        let text = format!(
            "tree {tree}\n{parents}author {by}\ncommitter {by}\n\ncode commits the records name\n"
        );
        let write = ["hash-object", "-t", "commit", "-w", "--stdin"];
        Ok(history(folder, &write).stdin(text).text()?)
    };
    // the first commit holds nothing, so that no first parent leads into the product's history
    let mut end = if old.is_empty() {
        link(String::new())?
    } else {
        old.to_string()
    };
    for some in new.chunks(HELD_BY_ONE) {
        let held: String = some.iter().map(|sha| format!("parent {sha}\n")).collect();
        end = link(format!("parent {end}\n{held}"))?;
    }
    Ok(end)
}

/// The trailer `key` of the commit `commit`, empty when it has none.
fn trailer(folder: &Path, commit: &str, key: &str) -> Result<String, StoreError> {
    let format = format!("--format=%(trailers:key={key},valueonly,separator=%x2C)");
    Ok(Git::new(folder, ["log", "-1", &format, commit, "--"]).text()?)
}

/// Refuse a state of the records that is none, or that is not one of this repository.
fn vet(folder: &Path, local: &str, theirs: &str) -> Result<(), Trouble> {
    let base = Git::new(folder, ["merge-base", local, theirs]).answer()?;
    let related = match base {
        Some(base) => !trailer(folder, &base, REVISION)?.is_empty(),
        None => false,
    };
    if !related {
        return Err(Trouble::Odd(format!(
            "commit {theirs} shares no commit of the records with the server's; look at the address in the settings"
        )));
    }
    whole(folder, theirs)
}

/// Refuse a commit that does not hold records as a server keeps them.
fn whole(folder: &Path, commit: &str) -> Result<(), Trouble> {
    let odd = |why: String| Trouble::Odd(format!("commit {commit}: {why}"));
    let files = entries(folder, commit, &[])?;
    let there = |found: bool, what: &str| {
        if found {
            Ok(())
        } else {
            Err(odd(format!("it has no {what}")))
        }
    };
    there(files.iter().any(|file| file.path == CANON_YAML), CANON_YAML)?;
    there(
        files.iter().any(|file| file.path.starts_with(".canon/")),
        ".canon/",
    )?;
    check(&files).map_err(|why| odd(why.to_string()))?;
    let settings = Git::new(folder, ["show", &format!("{commit}:{CANON_YAML}")]).text()?;
    if records_elsewhere(&settings).map_err(|why| odd(why.to_string()))? {
        return Err(odd("its canon.yaml points to a server".to_string()));
    }
    // a commit pushed by hand brings no settings in that a write may not
    let profile = match files.iter().find(|file| file.path == paths::PROJECT_FILE) {
        Some(file) => Some(Git::new(folder, ["cat-file", "blob", &file.blob]).text()?),
        None => None,
    };
    record_places(&settings, profile.as_deref()).map_err(|why| odd(why.to_string()))?;
    Ok(())
}

/// Tag `commit` as `name` with `facts`.
fn tag(folder: &Path, name: &str, commit: &str, facts: &Value) -> Result<(), StoreError> {
    let text = format!(
        "object {commit}\ntype commit\ntag {}\ntagger canon-server <token@canon.invalid> {} +0000\n\n{facts}\n",
        name.trim_start_matches("refs/canon/"),
        Utc::now().timestamp()
    );
    let made = history(folder, &["mktag"]).stdin(text).text()?;
    history(folder, &["update-ref", name, &made]).run()?;
    Ok(())
}

/// The facts of every tag below `prefix`, by the commit it is about.
fn tags(folder: &Path, prefix: &str) -> Result<Vec<(String, Value)>, StoreError> {
    let listed = Git::new(
        folder,
        [
            "for-each-ref",
            "--format=%(refname) %(contents:subject)",
            prefix,
        ],
    )
    .text()?;
    Ok(listed
        .lines()
        .filter_map(|line| {
            let (name, facts) = line.split_once(' ')?;
            let facts = serde_json::from_str(facts).ok()?;
            Some((name.strip_prefix(prefix)?.to_string(), facts))
        })
        .collect())
}

/// What a move of the host left behind and nobody has confirmed.
fn unconfirmed(folder: &Path) -> Result<Vec<(String, Value)>, StoreError> {
    let mut left = tags(folder, REPLACED)?;
    if !left.is_empty() {
        let confirmed = tags(folder, CONFIRMED)?;
        left.retain(|(commit, _)| !confirmed.iter().any(|(held, _)| held == commit));
    }
    Ok(left)
}

/// Forget each confirmation the host still has of an earlier time the same commit was left behind.
fn outdated(folder: &Path) -> Result<(), StoreError> {
    let confirmed = tags(folder, CONFIRMED)?;
    for (kept, facts) in tags(folder, REPLACED)? {
        let earlier = |held: &Value| held["at"].as_str() < facts["at"].as_str();
        if confirmed
            .iter()
            .any(|(commit, held)| *commit == kept && earlier(held))
        {
            forget(folder, &format!("{CONFIRMED}{kept}"))?;
        }
    }
    Ok(())
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

// ── a store whose records live on a host ──

/// A write that ran in the folder.
pub(crate) struct Job<'a> {
    pub commit: &'a str,
    pub writer: &'a Writer<'a>,
    pub operation: &'a str,
    pub files: &'a [Placed],
}

impl Store {
    /// The same store with the records of the repositories `host` names on it.
    #[must_use]
    pub fn on_host(mut self, host: Option<Host>) -> Store {
        self.hosting.host = host;
        self
    }

    pub(crate) fn host_of(&self, repository: &Repository) -> Option<&Host> {
        self.hosting
            .host
            .as_ref()
            .filter(|host| host.named.contains(repository))
    }

    /// How many writes about `repository` wait for their turn, the one that has it not counted.
    pub fn waiting(&self, repository: &Repository) -> usize {
        self.hosting.line(repository).queue().waiting
    }

    /// The write `job` of a repository whose records live on `host`: answered when the host has its commit.
    ///
    /// # Errors
    /// [`StoreError::Host`]: nothing was written. [`StoreError::Unconfirmed`]: nobody knows.
    pub(crate) fn write_on_host(
        &self,
        host: &Host,
        repository: &Repository,
        job: &Job<'_>,
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<u64, StoreError> {
        let asked = Instant::now();
        let folder = self.folder(repository).map_err(not_known)?;
        // without that answer nobody knows whether this is a repeat of a write that is there
        let mut repeated = || {
            self.repeated(repository, &folder, job, run)
                .map_err(not_known)
        };
        if let Some(revision) = repeated()? {
            return Ok(revision);
        }
        // the turn is held for as long as that takes, and no writer waits for so long
        if self.hosting.contact(repository, |contact| contact.busy) {
            let why = "the records are on their way between the server and the git host";
            let refused = refusal(&folder, job.writer.call, why.to_string());
            // it may have been settled since
            return repeated()?.ok_or(refused);
        }
        let line = self.hosting.line(repository);
        // from here on nothing may end the turn early while others' commits wait for their push
        let turn = line.writer();
        let occupied = self
            .hosting
            .contact(repository, |contact| contact.occupied)
            .is_some_and(|met| met > asked);
        if let Err(kept_out) = turn.across(&folder, if occupied { Duration::ZERO } else { ASK }) {
            // those who waited beside this one do not wait as long again
            self.hosting.contact(repository, |contact| {
                contact.occupied = Some(Instant::now());
            });
            let refused = refusal(&folder, job.writer.call, kept_out.to_string());
            return repeated()?.ok_or(refused);
        }
        if turn.is_first() {
            if let Err(refused) = self.ready(host, repository, asked, job.writer.call) {
                // it may have been settled while this one waited
                return repeated()?.ok_or(refused);
            }
        }
        let call = [
            (OPERATION, job.operation),
            ("Canon-Code", job.commit),
            (CALL, job.writer.call),
        ];
        let note = Note {
            subject: job.operation,
            writer: *job.writer,
            trailers: &call,
        };
        let ran = self
            .exclusive(repository, |folder| {
                set_aside(repository, folder, job, &note, run)
            })
            .map_err(|failure| match failure {
                // the first attempt of the same call may lie aside and still reach the host
                StoreError::Unavailable(why) => refusal(&folder, job.writer.call, why),
                other => other,
            });
        let ran = match ran {
            Ok((_, true)) => Store::files_first(host, repository, &folder, &turn).and(ran),
            ran => ran,
        };
        let revision = ran.as_ref().ok().map(|(revision, _)| *revision);
        let Some(end) = turn.join(matches!(ran, Ok((_, true)))) else {
            return ran.map(|(revision, _)| revision);
        };
        if turn.is_last(host.gather) {
            turn.close(match self.deliver(host, repository) {
                Ok(()) => End::Done,
                Err(StoreError::Unconfirmed(why)) => End::Unknown(why),
                Err(StoreError::Host(why)) => End::Nothing(why),
                // the commits may still lie aside
                Err(other) => End::Unknown(other.to_string()),
            });
        }
        drop(turn);
        let Some(revision) = revision else {
            return ran.map(|(revision, _)| revision);
        };
        // an answer that was judged on top of the others' commits is true only when the host has them
        drop(line.wait(line.queue(), |_| end.get().is_none()));
        match end.get() {
            Some(End::Done) => Ok(revision),
            Some(End::Nothing(why)) => Err(StoreError::Host(why.clone())),
            Some(End::Unknown(why)) => Err(StoreError::Unconfirmed(why.clone())),
            None => Err(StoreError::Unconfirmed("the push has no end".to_string())),
        }
    }

    /// Put the files of the last commit aside on the host. When they do not arrive, that commit is taken out and the ones
    /// before it stay.
    ///
    /// # Errors
    /// [`StoreError::Host`] and [`StoreError::Invalid`]: nothing of the write is kept.
    fn files_first(
        host: &Host,
        repository: &Repository,
        folder: &Path,
        turn: &Turn<'_>,
    ) -> Result<(), StoreError> {
        let send = || -> Result<(), StoreError> {
            let files = lfs::of_commits(folder, &["-1", ASIDE])?;
            if files.is_empty() {
                return Ok(());
            }
            if files.iter().any(|file| !file.is_held(folder)) {
                return Err(StoreError::Invalid {
                    what: "a git LFS pointer in place of the file it stands for".to_string(),
                    problem: "`git lfs pull` fetches the file".to_string(),
                });
            }
            let remote = host.remote(repository).map_err(unavailable)?;
            lfs::send(folder, &remote, &files, FILES)
                .map_err(|failed| unavailable(Trouble::from(failed)))
        };
        let Err(why) = send() else {
            return Ok(());
        };
        let taken_out = (|| {
            let before =
                Git::new(folder, ["rev-parse", "--verify", &format!("{ASIDE}^")]).text()?;
            if before == records_tip(folder)? {
                return forget(folder, ASIDE);
            }
            history(folder, &["update-ref", ASIDE, &before]).run()?;
            Ok(())
        })();
        if let Err(failure) = taken_out {
            // it must not go out with the others: the next write settles what lies aside first
            let why = format!("{why}, and its commit cannot be taken out: {failure}");
            turn.close(End::Unknown(why.clone()));
            return Err(StoreError::Unconfirmed(why));
        }
        Err(match why {
            StoreError::Unavailable(why) => StoreError::Host(why),
            other => other,
        })
    }

    /// Fetch the files the tree `treeish` names from the host: the paths of those it does not have, which the log names too.
    fn bring_files(
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        treeish: &str,
        limit: Duration,
    ) -> Result<Vec<String>, Trouble> {
        let missing = lfs::bring(folder, remote, treeish, limit)?;
        if !missing.is_empty() {
            log("files-missing", repository, &json!({"files": missing}));
        }
        Ok(missing)
    }

    /// The answer of a call the host has confirmed before: it lies in the records, so nobody has to be asked. `None` for any
    /// other call.
    fn repeated(
        &self,
        repository: &Repository,
        folder: &Path,
        job: &Job<'_>,
        run: &mut dyn FnMut(&Folder<'_>) -> bool,
    ) -> Result<Option<u64>, StoreError> {
        if job.writer.call.is_empty() {
            return Ok(None);
        }
        // asked without the lock, which a running write holds: the caller is to stand in the line by then
        let receipt = receipt(job.writer.call);
        let name = format!("{RECORDS_REF}:{receipt}");
        if Git::new(folder, ["cat-file", "-e", &name])
            .answer()?
            .is_none()
        {
            return Ok(None);
        }
        self.shared(repository, |folder| {
            // the host may have been put back since
            if !folder.join(&receipt).is_file() {
                return Ok(None);
            }
            // it finds the answer; for a write about works canon gives it again and records nothing
            run(&Folder {
                path: folder,
                commit: job.commit,
                history: RECORDS_REF,
            });
            revision(folder).map(Some)
        })
    }

    /// Push the commits that lie aside and put the folder on the last of them.
    ///
    /// # Errors
    /// [`StoreError::Host`] is proven: nothing was sent, or the host was asked after the push and does not have them. After any
    /// other nobody knows whether the host has them or will.
    fn deliver(&self, host: &Host, repository: &Repository) -> Result<(), StoreError> {
        let folder = self.folder(repository)?;
        let made = &object(&folder, ASIDE)?
            .ok_or_else(|| unavailable("the commits of the writes are gone"))?;
        let parent = records_tip(&folder)?;
        // the host is asked first: git's words about a push that failed do not prove that nothing was sent
        let asked = (|| -> Result<_, Trouble> {
            let remote = host.remote(repository)?;
            let theirs = self.host_state(repository, &folder, &remote)?;
            let pins = self.new_pins(repository, &folder)?;
            Ok((remote, theirs, pins))
        })();
        let (remote, theirs, pins) = match asked {
            Ok(asked) => asked,
            Err(trouble) => {
                forget(&folder, ASIDE)?;
                let why = trouble.to_string();
                self.hosting.learned(repository, &Err(trouble));
                return Err(StoreError::Host(why));
            }
        };
        if theirs.as_ref() != Some(&parent) {
            forget(&folder, ASIDE)?;
            // for the next write and for reads; what keeps them apart is logged
            drop(self.agree(host, repository));
            return Err(StoreError::Host(
                "the records changed on the git host".to_string(),
            ));
        }
        let mut moves = vec![Move::records(made, &parent)];
        moves.extend(pins.as_ref().map(Pins::to_move));
        let (why, said_no) = match push(&folder, &remote, &moves, PUSH) {
            Pushed::Taken => {
                // whatever fails here, the host has it, and the next request settles it first
                return self
                    .pins_taken(repository, &folder, pins)
                    .and_then(|()| self.put_on(repository, made))
                    .and_then(|()| forget(&folder, ASIDE))
                    .map_err(|failure| {
                        self.hosting
                            .contact(repository, |contact| contact.agreed = false);
                        StoreError::Unconfirmed(failure.to_string())
                    });
            }
            Pushed::Refused(why) => (why, true),
            Pushed::Moved => ("the records changed on the git host".to_string(), false),
            Pushed::Silent(why) => (why, false),
        };
        // after a refusal of the host's own nothing is on its way, so there is nothing to shut out
        let unchanged = said_no
            && matches!(self.host_state(repository, &folder, &remote), Ok(Some(tip)) if tip == parent);
        let settled = if unchanged {
            forget(&folder, ASIDE)?;
            Ok(false)
        } else {
            self.settle_aside(repository, &folder, &remote, made)
        };
        let known = settled.as_ref().map(|_| ()).map_err(|trouble| {
            Trouble::Silent(format!(
                "{trouble}, after a push that is not settled: {why}"
            ))
        });
        self.hosting.learned(repository, &known);
        match settled {
            Ok(true) => Ok(()),
            Ok(false) => Err(StoreError::Host(why)),
            Err(trouble) => Err(StoreError::Unconfirmed(trouble.to_string())),
        }
    }

    /// Before a write: the folder is on the host's state and nothing lies aside, or the write is refused. `call` is its key.
    fn ready(
        &self,
        host: &Host,
        repository: &Repository,
        asked: Instant,
        call: &str,
    ) -> Result<(), StoreError> {
        let folder = self.folder(repository).map_err(not_known)?;
        let aside = object(&folder, ASIDE).map_err(not_known)?;
        let contact = self.hosting.contact(repository, |contact| contact.clone());
        if contact.agreed && aside.is_none() {
            return Ok(());
        }
        // writers that waited while the host was asked share the answer
        let why = match contact.trouble.filter(|trouble| trouble.met > asked) {
            Some(trouble) => trouble.why,
            None => match self.agree(host, repository) {
                Ok(()) => return Ok(()),
                Err(trouble) => trouble.to_string(),
            },
        };
        Err(refusal(&folder, call, why))
    }

    /// Settle what lies aside and put the folder on the host's state. The caller has the repository's turn.
    fn agree(&self, host: &Host, repository: &Repository) -> Result<(), Trouble> {
        let outcome = self.compare(host, repository);
        self.hosting.learned(repository, &outcome);
        outcome
    }

    fn compare(&self, host: &Host, repository: &Repository) -> Result<(), Trouble> {
        let folder = self.folder(repository)?;
        let remote = host.remote(repository)?;
        if let Some(aside) = object(&folder, ASIDE)? {
            self.settle_aside(repository, &folder, &remote, &aside)?;
            return Ok(());
        }
        let local = records_tip(&folder)?;
        match self.host_state(repository, &folder, &remote)? {
            Some(theirs) if theirs == local => {}
            Some(theirs) => self.take(repository, &folder, &remote, &theirs)?,
            None => self.send_all(repository, &folder, &remote, &local)?,
        }
        hosted(&folder)?;
        Ok(())
    }

    /// The host's branch of a repository the server has: `None` only before the host had its records. A branch that is gone is
    /// neither taken nor filled, because nobody knows what became of the host.
    fn host_state(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
    ) -> Result<Option<String>, Trouble> {
        let Tips {
            records: theirs,
            pins,
        } = host_tips(folder, remote)?;
        self.know_pins(repository, folder, remote, pins)?;
        let gone = theirs.is_none() && at("read", folder, folder.join(HOSTED).try_exists())?;
        let was = self.hosting.contact(repository, |contact| {
            std::mem::replace(&mut contact.gone, gone)
        });
        if !gone {
            return Ok(theirs);
        }
        if !was {
            self.tell(repository, folder, true)?;
        }
        Err(Trouble::Odd(
            "its branch is gone, and the server had its records there; `canon-server publish` puts them there again".to_string(),
        ))
    }

    /// Take over which commits the host holds: `theirs` is the end of its chain.
    fn know_pins(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        theirs: Option<String>,
    ) -> Result<(), Trouble> {
        let known = self
            .hosting
            .contact(repository, |contact| contact.held.is_some());
        let here = object(folder, PINS)?;
        if known && here == theirs {
            return Ok(());
        }
        let held = match theirs {
            None => {
                forget(folder, PINS)?;
                BTreeSet::new()
            }
            Some(theirs) => {
                if here.as_ref() != Some(&theirs) {
                    if object(folder, &format!("{theirs}^{{commit}}"))?.is_some() {
                        history(folder, &["update-ref", PINS, &theirs]).run()?;
                    } else {
                        let branch = format!("+{PINS_BRANCH}:{PINS}");
                        let args = [
                            "fetch",
                            "-q",
                            "--no-tags",
                            "--no-write-fetch-head",
                            &remote.url,
                            &branch,
                        ];
                        ask(folder, remote, &args, FETCH)?;
                    }
                }
                held_by(folder, PINS)?
            }
        };
        self.hosting
            .contact(repository, |contact| contact.held = Some(Arc::new(held)));
        Ok(())
    }

    /// The code commits of the folder that the host does not hold, `None` when it holds all of them.
    fn new_pins(&self, repository: &Repository, folder: &Path) -> Result<Option<Pins>, StoreError> {
        let mut held: BTreeSet<String> = refs(folder, &[CODE])?
            .iter()
            .filter_map(|line| line.split_once(' '))
            .map(|(_, commit)| commit.to_string())
            .collect();
        let there = self
            .hosting
            .contact(repository, |contact| contact.held.clone())
            .unwrap_or_default();
        let new: Vec<&String> = held.difference(&there).collect();
        if new.is_empty() {
            return Ok(None);
        }
        let old = object(folder, PINS)?.unwrap_or_default();
        let end = chain(folder, &old, &new)?;
        held.extend(there.iter().cloned());
        Ok(Some(Pins { old, end, held }))
    }

    fn pins_taken(
        &self,
        repository: &Repository,
        folder: &Path,
        pins: Option<Pins>,
    ) -> Result<(), StoreError> {
        let Some(Pins { end, held, .. }) = pins else {
            return Ok(());
        };
        // read anew should the ref not move
        self.hosting
            .contact(repository, |contact| contact.held = None);
        history(folder, &["update-ref", PINS, &end]).run()?;
        self.hosting
            .contact(repository, |contact| contact.held = Some(Arc::new(held)));
        Ok(())
    }

    /// Push the whole history to a host that has nothing of it.
    fn send_all(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        local: &str,
    ) -> Result<(), Trouble> {
        lfs::send(folder, remote, &files_of(folder, local)?, FIRST_FETCH)?;
        let pins = self.new_pins(repository, folder)?;
        let mut moves = vec![Move::records(local, "")];
        moves.extend(pins.as_ref().map(Pins::to_move));
        match push(folder, remote, &moves, FIRST_FETCH) {
            Pushed::Taken => Ok(self.pins_taken(repository, folder, pins)?),
            Pushed::Moved => Err(Trouble::Odd(
                "somebody else pushed records to it at the same time".to_string(),
            )),
            Pushed::Refused(why) | Pushed::Silent(why) => Err(Trouble::Silent(why)),
        }
    }

    /// Find out what became of the push of `aside`: whether the records now hold it. After `false` it cannot arrive any more.
    fn settle_aside(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        aside: &str,
    ) -> Result<bool, Trouble> {
        // each turn of the loop answers a commit that came onto the host while it was asked
        for _ in 0..3 {
            let local = records_tip(folder)?;
            let theirs = self
                .host_state(repository, folder, remote)?
                .ok_or_else(|| Trouble::Odd("it has no records yet".to_string()))?;
            if theirs == aside {
                self.put_on(repository, aside)?;
                forget(folder, ASIDE)?;
                return Ok(true);
            }
            if theirs != local {
                self.take(repository, folder, remote, &theirs)?;
                let held = is_in(folder, aside, RECORDS_REF)?;
                forget(folder, ASIDE)?;
                return Ok(held);
            }
            let tree = Git::new(folder, ["rev-parse", &format!("{local}^{{tree}}")]).text()?;
            let note = Note {
                subject: "a push without an answer is shut out",
                writer: Writer {
                    token: "canon-server",
                    actor: "",
                    session: "",
                    call: "",
                },
                trailers: &[("Canon-Shut-Out", aside)],
            };
            let empty = commit_object(folder, &tree, &local, revision(folder)? + 1, &note)?;
            match push(folder, remote, &[Move::records(&empty, &local)], PUSH) {
                Pushed::Taken => {
                    self.put_on(repository, &empty)?;
                    forget(folder, ASIDE)?;
                    return Ok(false);
                }
                Pushed::Moved => {}
                Pushed::Refused(why) | Pushed::Silent(why) => return Err(Trouble::Silent(why)),
            }
        }
        Err(Trouble::Silent("its branch moves all the time".to_string()))
    }

    /// Put the folder on `theirs`, a state of the host the server did not make, and keep what it does not hold.
    fn take(
        &self,
        repository: &Repository,
        folder: &Path,
        remote: &Remote,
        theirs: &str,
    ) -> Result<(), Trouble> {
        let there = format!("{theirs}^{{commit}}");
        let theirs = if object(folder, &there)?.is_some() {
            theirs.to_string()
        } else {
            let branch = format!("+{BRANCH}:{TAKEN}");
            let args = [
                "fetch",
                "-q",
                "--no-tags",
                "--no-write-fetch-head",
                &remote.url,
                &branch,
            ];
            ask(folder, remote, &args, FETCH)?;
            // the branch may have moved again since it was asked
            object(folder, TAKEN)?.unwrap_or_else(|| theirs.to_string())
        };
        let local = records_tip(folder)?;
        vet(folder, &local, &theirs)?;
        Store::bring_files(repository, folder, remote, &theirs, FETCH)?;
        let writes = format!("--grep=^{OPERATION}: ");
        let left: u64 = Git::new(
            folder,
            [
                "rev-list",
                "--count",
                &writes,
                &local,
                &format!("^{theirs}"),
                "--",
            ],
        )
        .text()?
        .parse()
        .map_err(|_unparsed| unavailable("git rev-list gave no number"))?;
        if left > 0 {
            let facts = json!({"writes": left, "at": now(), "by": theirs});
            tag(folder, &format!("{REPLACED}{local}"), &local, &facts)?;
            // the same commit may have been left behind and confirmed before
            forget(folder, &format!("{CONFIRMED}{local}"))?;
        }
        self.put_on(repository, &theirs)?;
        log(
            "records-taken",
            repository,
            &json!({"from": local, "to": theirs, "writes": left}),
        );
        self.tell(repository, folder, true)?;
        Ok(())
    }

    /// Put the folder on the commit `to`, which the host holds.
    fn put_on(&self, repository: &Repository, to: &str) -> Result<(), StoreError> {
        self.exclusive(repository, |folder| crate::store::put_on(folder, to))
    }

    /// Name in the log that the host's branch is gone, and each move of the host that left writes behind and that nobody has
    /// confirmed.
    fn tell(
        &self,
        repository: &Repository,
        folder: &Path,
        at_once: bool,
    ) -> Result<(), StoreError> {
        let (due, gone) = self.hosting.contact(repository, |contact| {
            let due = at_once || contact.told.is_none_or(|told| told.elapsed() >= REPEAT);
            if due {
                contact.told = Some(Instant::now());
            }
            (due, contact.gone)
        });
        if due && gone {
            log("records-gone", repository, &json!({}));
        }
        if due {
            for (kept, facts) in unconfirmed(folder)? {
                log(
                    "records-replaced",
                    repository,
                    &json!({"writes": facts["writes"], "kept": kept}),
                );
            }
        }
        Ok(())
    }

    /// What everybody who works in `repository` has to know of its records.
    pub(crate) fn notice(&self, repository: &Repository) -> Option<String> {
        self.host_of(repository)?;
        let folder = self.folder(repository).ok()?;
        let contact = self.hosting.contact(repository, |contact| contact.clone());
        let mut lines = Vec::new();
        if contact.gone {
            lines.push("the git host has lost its branch of these records: no write is taken until the server's operator puts it there again or names another host".to_string());
        } else if let Some(trouble) = &contact.trouble {
            lines.push(format!(
                "{} since {} UTC; these are the records it last confirmed",
                trouble.what,
                trouble.began.format("%Y-%m-%d %H:%M")
            ));
        } else if !contact.agreed && !folder.join(HOSTED).exists() {
            lines.push("the git host does not have these records yet".to_string());
        }
        match unconfirmed(&folder) {
            Ok(left) => lines.extend(left.into_iter().map(|(kept, facts)| {
                let writes = facts["writes"].as_u64().unwrap_or_default();
                let one = writes == 1;
                let at = facts["at"].as_str().unwrap_or_default();
                format!(
                    "{writes} {} answered as done {} not in the current records: the git host was put back at {} UTC. The server keeps {} as {}; `canon records missing` lists {}, and the server's operator ends this",
                    if one { "write" } else { "writes" },
                    if one { "is" } else { "are" },
                    at.get(..16).unwrap_or(at).replace('T', " "),
                    if one { "it" } else { "them" },
                    kept.get(..8).unwrap_or(&kept),
                    if one { "it" } else { "them" },
                )
            })),
            Err(failure) => {
                log_problem("the kept writes cannot be read", &failure);
                lines.push("the server cannot say whether the git host was put back".to_string());
            }
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// Whether the host has records of `repository`, which is made in `folder`.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when it has; [`StoreError::Unavailable`] when it does not say.
    pub(crate) fn not_on_host_yet(
        &self,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        let Some(host) = self.host_of(repository) else {
            return Ok(());
        };
        let remote = host.remote(repository).map_err(unavailable)?;
        no_records(&host_tips(folder, &remote).map_err(unavailable)?)
    }

    /// Before a new repository gets its place: send the records in `folder` to the host, when they are to live there.
    ///
    /// # Errors
    /// [`StoreError::Invalid`] when the host has records of it; [`StoreError::Unavailable`] when it did not take them.
    pub(crate) fn publish_new(
        &self,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        let Some(host) = self.host_of(repository) else {
            return Ok(());
        };
        let remote = host.remote(repository).map_err(unavailable)?;
        let tips = host_tips(folder, &remote).map_err(unavailable)?;
        no_records(&tips)?;
        // before the records are there for another process to fetch
        let making = self.making(repository);
        let note = if is_closed(folder)? { "closed" } else { "" };
        at("write", &making, fs::write(&making, note))?;
        self.know_pins(repository, folder, &remote, tips.pins)
            .map_err(unavailable)?;
        let local = records_tip(folder)?;
        self.send_all(repository, folder, &remote, &local)
            .map_err(unavailable)?;
        hosted(folder)
    }

    /// Look at the host once: fetch a repository the server does not have, else agree with the host.
    ///
    /// # Errors
    /// What kept the two apart; reads go on.
    pub fn tend(&self, code: &Code, repository: &Repository) -> Result<(), StoreError> {
        let Some(host) = self.host_of(repository) else {
            return Ok(());
        };
        let here = self.has(repository)?;
        let long = !here || {
            let path = self.folder(repository)?.join(HOSTED);
            !at("read", &path, path.try_exists())?
        };
        // before the turn, so that no writer begins to wait for it
        self.hosting
            .contact(repository, |contact| contact.busy = long);
        let line = self.hosting.line(repository);
        let turn = line.alone();
        if here {
            let kept_out = turn.across(&self.folder(repository)?, ASK);
            if kept_out.is_err() {
                self.hosting
                    .contact(repository, |contact| contact.busy = false);
                return kept_out;
            }
            unlock(repository, &self.folder(repository)?);
        }
        let outcome = if here {
            self.agree(host, repository)
        } else {
            let filled = self.fill(host, code, repository);
            self.hosting.learned(repository, &filled);
            filled
        };
        self.hosting
            .contact(repository, |contact| contact.busy = false);
        let said = outcome.map_err(|trouble| match trouble {
            Trouble::Own(failure) => failure,
            other => StoreError::Host(other.to_string()),
        });
        if self.has(repository)? {
            let folder = self.folder(repository)?;
            if said.is_ok() {
                self.send_beside(host, repository, &folder)?;
            }
            self.tell(repository, &folder, false)?;
        }
        said
    }

    /// Send what no write brought to the host yet: commits a read named, what a move of the host left behind, a confirmation.
    fn send_beside(
        &self,
        host: &Host,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        let pins = self.new_pins(repository, folder)?;
        let tags = refs(folder, &TAGS.map(|(here, _)| here))?;
        let sent = self
            .hosting
            .contact(repository, |contact| contact.tags.clone());
        // the server alone makes these tags, so its state of one replaces the host's
        let new: Vec<String> = tags
            .difference(&sent)
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(name, _)| {
                let (here, there) = TAGS.iter().find(|(here, _)| name.starts_with(here))?;
                Some(format!("+{name}:{}", name.replacen(here, there, 1)))
            })
            .collect();
        if pins.is_none() && new.is_empty() {
            return Ok(());
        }
        let remote = host.remote(repository).map_err(unavailable)?;
        if let Some(pins) = pins {
            match push(folder, &remote, &[pins.to_move()], FIRST_FETCH) {
                Pushed::Taken => self.pins_taken(repository, folder, Some(pins))?,
                // the next look finds out what the host holds
                Pushed::Moved => return Ok(()),
                Pushed::Refused(why) | Pushed::Silent(why) => {
                    return Err(unavailable(Trouble::Silent(why)))
                }
            }
        }
        if !new.is_empty() {
            // the commits a move of the host left behind hold files too
            for kept in new
                .iter()
                .filter_map(|name| name.strip_prefix('+')?.strip_prefix(REPLACED))
                .filter_map(|name| name.split(':').next())
            {
                let files = lfs::of_commits(folder, &[kept, &format!("^{RECORDS_REF}")])?;
                lfs::send(folder, &remote, &files, FIRST_FETCH)
                    .map_err(|failed| unavailable(Trouble::from(failed)))?;
            }
            let mut args = vec!["push", "-q", &remote.url];
            args.extend(new.iter().map(String::as_str));
            ask(folder, &remote, &args, FIRST_FETCH)
                .map_err(|failed| unavailable(Trouble::from(failed)))?;
            self.hosting
                .contact(repository, |contact| contact.tags = tags);
        }
        Ok(())
    }

    /// Make the folder of a repository from the host's records and the code host's branches.
    fn fill(&self, host: &Host, code: &Code, repository: &Repository) -> Result<(), Trouble> {
        let remote = host.remote(repository)?;
        let source = code.source(repository).ok_or_else(|| {
            Trouble::Odd(format!(
                "{} is not an owner this server serves",
                repository.owner()
            ))
        })?;
        let mut absent = false;
        let mut trouble = None;
        let made = self.create(repository, |folder| {
            init(folder, &code::address(source, repository))?;
            let filled = (|| -> Result<(), Trouble> {
                let tips = host_tips(folder, &remote)?;
                if tips.records.is_none() {
                    absent = true;
                    return Ok(());
                }
                // the host has the records: what asks while they are fetched is told so
                self.hosting
                    .contact(repository, |contact| contact.absent = false);
                let mut args = vec![
                    "fetch".to_string(),
                    "-q".to_string(),
                    "--no-tags".to_string(),
                    "--no-write-fetch-head".to_string(),
                    remote.url.clone(),
                    format!("+{BRANCH}:{RECORDS_REF}"),
                ];
                if tips.pins.is_some() {
                    args.push(format!("+{PINS_BRANCH}:{PINS}"));
                }
                args.extend(
                    TAGS.iter()
                        .map(|(here, there)| format!("+{there}*:{here}*")),
                );
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                ask(folder, &remote, &args, FIRST_FETCH)?;
                whole(folder, RECORDS_REF)?;
                revision(folder)?;
                outdated(folder)?;
                Store::bring_files(repository, folder, &remote, RECORDS_REF, FIRST_FETCH)?;
                if tips.pins.is_some() {
                    let pins: String = held_by(folder, PINS)?
                        .iter()
                        .map(|sha| format!("update {CODE}{sha} {sha}\n"))
                        .collect();
                    // git flushes each ref on its own, about a minute for three thousand, so these are not flushed here
                    Git::new(folder, ["update-ref", "--stdin"])
                        .stdin(pins)
                        .run()?;
                }
                // all refs in one file, flushed once, before the folder gets its place: cut off earlier, the fill starts anew
                history(folder, &["pack-refs", "--all"]).run()?;
                Ok(())
            })();
            if let Err(why) = filled {
                trouble = Some(why);
            }
            if absent || trouble.is_some() {
                // nothing gets its place
                return Err(unavailable("the git host has no records to fetch"));
            }
            // without the code host the records are there all the same; its branches come with the next refresh
            if let Err(why) = code.fetch_into(repository, folder) {
                log("refresh", repository, &json!({"error": why.to_string()}));
            }
            // a closed repository that was cut off in its making stays closed
            let making = self.making(repository);
            if at("read", &making, fs::metadata(&making))?.len() > 0 {
                set_closed(folder, true)?;
            }
            settle(folder)?;
            unchanged(folder, folder, &entries(folder, RECORDS_REF, &[])?)?;
            hosted(folder)
        });
        self.hosting
            .contact(repository, |contact| contact.absent = absent);
        if let Some(why) = trouble {
            return Err(why);
        }
        match made {
            Ok(()) => {
                log("records-fetched", repository, &json!({}));
                Ok(())
            }
            // an import that runs beside was faster
            Err(StoreError::Exists) => Ok(()),
            Err(_) if absent => Ok(()),
            Err(failure) => Err(failure.into()),
        }
    }
}

fn hosted(folder: &Path) -> Result<(), StoreError> {
    let path = folder.join(HOSTED);
    if at("read", &path, path.try_exists())? {
        return Ok(());
    }
    at("write", &path, fs::write(&path, ""))
}

/// Refuse when the host has records.
fn no_records(tips: &Tips) -> Result<(), StoreError> {
    if tips.records.is_none() {
        return Ok(());
    }
    Err(StoreError::Invalid {
        what: "repository".to_string(),
        problem: "has records on the git host already; the server fetches them by itself"
            .to_string(),
    })
}

/// [`Store::tend`] each named repository now and every minute, each on a thread of its own, for the serving process.
pub fn keep(store: &Arc<Store>, code: &Arc<Code>) {
    let Some(host) = &store.hosting.host else {
        return;
    };
    for repository in store.repositories().unwrap_or_default() {
        if !host.named.contains(&repository) {
            log("records-here-only", &repository, &json!({}));
        }
    }
    for repository in host.named() {
        let (store, code) = (Arc::clone(store), Arc::clone(code));
        let repository = repository.clone();
        std::thread::spawn(move || {
            let mut last = None;
            loop {
                let said = store
                    .tend(&code, &repository)
                    .err()
                    .map(|why| why.to_string());
                if said.is_some() && said != last {
                    log("records-host", &repository, &json!({"error": said}));
                }
                last = said;
                std::thread::sleep(LOOK);
            }
        });
    }
}

/// The files the tree `treeish` names.
fn files_of(folder: &Path, treeish: &str) -> Result<Vec<lfs::Pointer>, StoreError> {
    let files = lfs::of_tree(folder, treeish)?;
    Ok(files.into_iter().map(|(_, file)| file).collect())
}

/// `canon-server publish`: put the records on a host whose branch somebody emptied, and make the attached files whole on both
/// sides: the host gets those it lost, the server those it does not have.
///
/// # Errors
/// When the repository is not on a host, or the host did not take them.
pub fn publish(store: &Store, repository: &Repository) -> Result<Value, StoreError> {
    let host = store.host_of(repository).ok_or_else(not_on_a_host)?;
    let folder = store.folder(repository)?;
    let line = store.hosting.line(repository);
    let turn = line.alone();
    turn.across(&folder, FIRST_FETCH)?;
    let remote = host.remote(repository).map_err(unavailable)?;
    let tips = host_tips(&folder, &remote).map_err(unavailable)?;
    if tips.records.is_some() {
        store.agree(host, repository).map_err(unavailable)?;
    } else {
        store
            .know_pins(repository, &folder, &remote, tips.pins)
            .map_err(unavailable)?;
        // writes nobody got an answer to go with the rest: a repeat of one finds its record
        let mut end = records_tip(&folder)?;
        if let Some(aside) = object(&folder, ASIDE)? {
            if is_in(&folder, &end, &aside)? {
                end = aside;
            }
        }
        store
            .send_all(repository, &folder, &remote, &end)
            .map_err(unavailable)?;
        store.put_on(repository, &end)?;
        forget(&folder, ASIDE)?;
        hosted(&folder)?;
    }
    let tip = records_tip(&folder)?;
    let files = lfs::of_tree(&folder, &tip)?;
    let (paths, files): (Vec<String>, Vec<lfs::Pointer>) = files.into_iter().unzip();
    lfs::send(&folder, &remote, &files, FIRST_FETCH)
        .map_err(|failed| unavailable(Trouble::from(failed)))?;
    let missing =
        Store::bring_files(repository, &folder, &remote, &tip, FIRST_FETCH).map_err(unavailable)?;
    store.exclusive(repository, |folder| refill(folder, &paths))?;
    Ok(json!({
        "repository": repository.to_string(),
        "records": tip,
        "missingFiles": missing,
    }))
}

fn not_on_a_host() -> StoreError {
    StoreError::Invalid {
        what: "repository".to_string(),
        problem: "is not named under `records.repositories` in the settings".to_string(),
    }
}

/// `canon-server replaced --confirmed <commit> --by <name>`: from now on nobody is told of the writes kept as `commit`, and
/// they stop no gate any more.
///
/// # Errors
/// [`StoreError::Invalid`] when nothing is kept as that commit, or while a record of it that could have stopped a change
/// still open has no newer one of its kind; [`StoreError::Unavailable`] when canon does not say.
pub fn confirm(
    store: &Store,
    operations: &Operations,
    repository: &Repository,
    commit: &str,
    by: &str,
) -> Result<(), StoreError> {
    let folder = store.folder(repository)?;
    let left = tags(&folder, REPLACED)?;
    let mut found = left
        .iter()
        .map(|(kept, _)| kept)
        .filter(|kept| commit.len() >= 8 && kept.starts_with(commit));
    let invalid = |problem: String| StoreError::Invalid {
        what: "confirmed".to_string(),
        problem,
    };
    let (Some(kept), None) = (found.next(), found.next()) else {
        return Err(invalid(format!("names no kept commit: {commit}")));
    };
    let open = still_open(operations, repository, kept)?;
    if !open.is_empty() {
        return Err(invalid(format!(
            "cannot end while these records are missing without a newer one of their kind: {}; have them written again first",
            open.join("; ")
        )));
    }
    let facts = json!({"by": by, "at": now()});
    tag(&folder, &format!("{CONFIRMED}{kept}"), kept, &facts)
}

/// The records kept as `kept` that hold the confirmation back, as `canon records missing` lists them.
fn still_open(
    operations: &Operations,
    repository: &Repository,
    kept: &str,
) -> Result<Vec<String>, StoreError> {
    let server = Caller {
        kind: Kind::Agent,
        name: "canon-server".to_string(),
        repositories: Repositories::All,
        may_approve: false,
        may_write: false,
    };
    let unsaid = |why: &dyn std::fmt::Display| {
        unavailable(format!(
            "canon does not say which records are missing: {why}"
        ))
    };
    let answer = operations
        .call(Invocation {
            repository,
            operation: "records.missing",
            input: serde_json::Map::new(),
            commit: None,
            caller: &server,
            acting: Acting::Agent {
                actor: None,
                session: None,
                session_origin: None,
                role: None,
            },
            key: None,
            files: Vec::new(),
            output: Output::Json,
        })
        .map_err(|refusal| unsaid(&refusal.message()))?;
    let document: Value =
        serde_json::from_str(&answer.run.stdout).map_err(|problem| unsaid(&problem))?;
    let open = document["data"]["open"]
        .as_array()
        .filter(|_| answer.run.exit == 0)
        .ok_or_else(|| unsaid(&"its answer has no list"))?;
    Ok(open
        .iter()
        .filter(|record| record["kept"] == kept)
        .map(|record| {
            let text = |name: &str| record[name].as_str().unwrap_or_default();
            format!("{} {} ({})", text("kind"), text("id"), text("mark"))
        })
        .collect())
}

/// `canon-server replaced`: the writes each move of the host left behind, and who confirmed it.
///
/// # Errors
/// When the repository's folder cannot be read.
pub fn replaced(store: &Store, repository: &Repository) -> Result<Value, StoreError> {
    let folder = store.folder(repository)?;
    let confirmations = tags(&folder, CONFIRMED)?;
    let mut report = Vec::new();
    for (kept, facts) in tags(&folder, REPLACED)? {
        let by = facts["by"].as_str().unwrap_or_default();
        let listed = Git::new(
            &folder,
            [
                "log",
                &format!("--grep=^{OPERATION}: "),
                "--format=%s%x09%an%x09%(trailers:key=Canon-Session,valueonly,separator=%x2C)%x09%cI",
                &kept,
                &format!("^{by}"),
                "--",
            ],
        )
        .text()?;
        let writes: Vec<Value> = listed
            .lines()
            .map(|line| {
                let mut parts = line.split('\t');
                let mut next = || parts.next().unwrap_or_default().to_string();
                json!({"operation": next(), "actor": next(), "session": next(), "at": next()})
            })
            .collect();
        let confirmation = confirmations.iter().find(|(held, _)| *held == kept);
        report.push(json!({
            "kept": kept,
            "noticedAt": facts["at"],
            "writes": writes,
            "confirmed": confirmation.map(|(_, facts)| facts),
        }));
    }
    Ok(json!({"repository": repository.to_string(), "replaced": report}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_that_say_so_count_as_a_refusal() {
        for (said, expected) in [
            (" ! [rejected]        a -> main (stale info)", Pushed::Moved),
            (
                "remote: error: cannot lock ref 'refs/heads/main': is at b but expected a\n ! [remote rejected] a -> main (failed to update ref)",
                Pushed::Moved,
            ),
        ] {
            assert_eq!(judge(said), expected, "{said}");
        }
        let said = " ! [remote rejected] a -> main (pre-receive hook declined)";
        assert!(matches!(judge(said), Pushed::Refused(_)), "{said}");
        for said in [
            "fatal: unable to access 'http://h/a.git/': Failed to connect to h port 80",
            "fatal: Authentication failed for 'http://h/a.git/'",
            "error: RPC failed; curl 52 Empty reply from server\nfatal: the remote end hung up unexpectedly",
            "`git push` did not finish within 20 s and was stopped",
            "remote: this hook does not support tags\nfatal: the remote end hung up unexpectedly",
            "something git never said before",
        ] {
            assert!(matches!(judge(said), Pushed::Silent(_)), "{said}");
        }
    }
}
