//! The works of all repositories, as far as the server has to do with them (`docs/design/020-plan-graph.md`, "How it is built").
//!
//! The database is one SQLite file, `<data>/works.db`. The server never opens it: the `canon` it runs does, and is told where it
//! is ([`WorksPlace`]). What the server does is
//!
//! - bring the other repositories up to date in it ([`Works::place`]): a repository whose [key](crate::run::Records::works_key)
//!   or default branch moved since is read again, by `canon works-index` under the lock of its readers. A run whose refusal
//!   depends on them waits for that, before it takes the lock of its own repository, so no run holds one lock and waits for
//!   another; `works get` and `works list` wait for none and name what is not read as it is;
//! - remember which session called last ([`Works::saw`]) and hand that on with the next run, so that no other operation touches
//!   the database;
//! - copy the database for a backup ([`back_up`]) and put it back where there is none ([`restore`]), at its start too
//!   ([`bring_back`]).
//!
//! What a run says is never logged here, since it may tell of a private work.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use canon_model::works_place::{
    CoveredRepository, MergedPull, NamedSession, SeenSession, WORKS_ENV, WorksNote, WorksPlace,
};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use serde_json::{Value, json};

use crate::line::Line;
use crate::run::{
    Caller, Code, Folder, Kept, Kind, Records, Repository, StoreError, canon_command, finish,
    log_problem, own_environment,
};
use crate::store::{Store, at, records_held, unavailable};

const DB: &str = "works.db";
/// The folder of the backups that holds the events of private works.
const PRIVATE: &str = "works-private";
/// How long a run waits in all for the other repositories to be read.
const READING: Duration = Duration::from_secs(20);
/// How many repositories are asked at once whether they moved.
const KEYS_AT_ONCE: usize = 8;
/// How long a session counts as just seen, and how often what was seen is handed on when no run about works does it.
const MINUTE: Duration = Duration::from_mins(1);
/// How many bytes of names one run is handed at most. The system takes 128 KiB for one variable.
const SEEN_BYTES: usize = 48 * 1024;
/// How long the copy of the database may take.
const COPYING: Duration = Duration::from_mins(10);
/// How long canon may take to read a copy that comes back. The server answers nobody before that.
const CHECKING: Duration = Duration::from_mins(2);
/// What follows the name of a file that is not whole yet.
const PART: &str = "@";
/// Held, in the data folder, by the one process that copies the database or puts it back.
const COPY_LOCK: &str = "works-copy.lock";

/// The folder for the events of private works below the folder `backup` of the settings.
pub fn private_below(backup: &Path) -> PathBuf {
    backup.join(PRIVATE)
}

/// What a run is told of the other repositories.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Others {
    /// Nothing is judged from them.
    Unasked,
    /// What the run refuses depends on them: they are brought up to date first, for [`READING`] in all.
    Awaited,
    /// The answer is not held up for them: one that the database does not hold as it is now is named as not ready, from what is
    /// known here alone.
    AsHeld,
}

/// Reading one repository into the database. The runs are counted, so that whoever asks can wait for one that began after.
#[derive(Debug, Default)]
struct Reading {
    /// The number of the last run somebody asked for, of the last that began and of the last that ended.
    wanted: u64,
    begun: u64,
    ended: u64,
    /// When the run that goes on was asked for, or began when it follows another.
    since: Option<Instant>,
    /// Whether a thread sees to the runs.
    running: bool,
    /// What the database holds, by the key and the commit of the last run that went well.
    held: Option<String>,
    /// Whether at least one index of this repository succeeded into `works.db`, so SQLite already holds a committed snapshot
    /// while a background refresh runs.
    indexed: bool,
    /// Why the last run did not.
    failed: Option<&'static str>,
}

impl Reading {
    /// How long one who gives up at `deadline` still waits at `now`; `None`: no longer. Nobody waits for a run that has lasted for
    /// `limit`, whoever asked for it: else each caller would wait anew for a repository that is stuck.
    fn patience(&self, now: Instant, deadline: Instant, limit: Duration) -> Option<Duration> {
        let until = self
            .since
            .map_or(deadline, |since| deadline.min(since + limit));
        until
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
    }
}

/// When a session was last seen, and up to when the database knows it.
#[derive(Debug)]
struct Seen {
    at: DateTime<Utc>,
    noted: Option<DateTime<Utc>>,
}

/// The works of a server that serves.
pub struct Works {
    db: PathBuf,
    private: Option<PathBuf>,
    records: Arc<dyn Records>,
    code: Arc<dyn Code>,
    canon: PathBuf,
    environment: Vec<(&'static str, OsString)>,
    timeout: Duration,
    line: Arc<Line>,
    readings: Mutex<HashMap<Repository, Reading>>,
    read: Condvar,
    seen: Mutex<HashMap<(String, String), Seen>>,
    /// The answers that are given again.
    pub(crate) kept: Kept,
}

impl fmt::Debug for Works {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Works")
            .field("db", &self.db)
            .field("private", &self.private)
            .finish_non_exhaustive()
    }
}

/// What [`Works`] runs canon with, which it shares with the operations.
pub(crate) struct Running {
    pub records: Arc<dyn Records>,
    pub code: Arc<dyn Code>,
    pub canon: PathBuf,
    pub timeout: Duration,
    pub line: Arc<Line>,
}

impl Works {
    /// The works of the server with the data folder `data` and the backup folder `backup`.
    pub(crate) fn new(running: Running, data: &Path, backup: Option<&Path>) -> Works {
        let private = backup.map(private_below);
        if let Some(Err(problem)) = private.as_deref().map(own_folder) {
            // the storage of the backups may come later; until then canon refuses private works
            log_problem("the folder for private works cannot be made", &problem);
        }
        Works {
            db: data.join(DB),
            private,
            records: running.records,
            code: running.code,
            canon: running.canon,
            environment: own_environment(),
            timeout: running.timeout,
            line: running.line,
            readings: Mutex::default(),
            read: Condvar::new(),
            seen: Mutex::default(),
            kept: Kept::default(),
        }
    }

    fn readings(&self) -> MutexGuard<'_, HashMap<Repository, Reading>> {
        self.readings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<(String, String), Seen>> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a run for `caller` in `here` is told, of the other repositories what `others` says; one that is not ready is named
    /// with the reason.
    ///
    /// # Errors
    /// When the repositories cannot be listed.
    pub(crate) fn place(
        self: &Arc<Self>,
        here: &Repository,
        caller: &Caller,
        others: Others,
    ) -> Result<WorksPlace, StoreError> {
        let repositories = self.records.repositories()?;
        let rest = repositories.iter().filter(|held| *held != here);
        let mut not_ready = match others {
            Others::Unasked => HashMap::new(),
            Others::Awaited => self.bring(&rest.collect::<Vec<_>>(), READING),
            Others::AsHeld => self.as_held(rest),
        };
        // canon writes a work for an agent alone
        let writes = caller.may_write && matches!(caller.kind, Kind::Agent | Kind::Machine);
        let covered = repositories
            .iter()
            .map(|repository| {
                let readable = caller.may(repository);
                CoveredRepository {
                    name: repository.to_string(),
                    readable,
                    writable: readable && writes,
                    without_code: self.code.is_without(repository),
                    not_ready: not_ready.remove(repository).map(str::to_string),
                    path: readable
                        .then(|| {
                            self.records
                                .folder_path(repository)
                                .map(|p| p.to_string_lossy().into_owned())
                        })
                        .flatten(),
                }
            })
            .collect();
        Ok(self.told(here, covered))
    }

    fn told(&self, here: &Repository, repositories: Vec<CoveredRepository>) -> WorksPlace {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        WorksPlace {
            db: text(&self.db),
            here: here.to_string(),
            private: self.private.as_deref().map(text),
            repositories,
            repeat: false,
            seen: self.not_noted(),
            state: None,
            asks: true,
            merged: None,
        }
    }

    /// Brings `repositories` up to date in the database and waits for that, no longer than `limit` and for no run that has lasted
    /// as long: why each of the others is not.
    fn bring<'r>(
        self: &Arc<Self>,
        repositories: &[&'r Repository],
        limit: Duration,
    ) -> HashMap<&'r Repository, &'static str> {
        let deadline = Instant::now() + limit;
        let mut not_ready = HashMap::new();
        let mut asked: Vec<(&Repository, u64)> = Vec::new();
        for (repository, key) in repositories.iter().zip(self.keys(repositories)) {
            match key {
                Ok((key, _)) => {
                    let held = self
                        .readings()
                        .get(repository)
                        .is_some_and(|reading| reading.held.as_ref() == Some(&key));
                    if held {
                        continue;
                    }
                    asked.push((repository, self.ask(repository)));
                }
                Err(why) => {
                    // what was read of it before cannot be told from what is there now
                    let mut readings = self.readings();
                    let reading = readings.entry((*repository).clone()).or_default();
                    (reading.held, reading.failed) = (None, Some(why));
                    not_ready.insert(*repository, why);
                }
            }
        }
        let mut readings = self.readings();
        for (repository, number) in asked {
            loop {
                let reading = readings.entry(repository.clone()).or_default();
                if reading.ended >= number {
                    if let Some(why) = reading.failed {
                        not_ready.insert(repository, why);
                    }
                    break;
                }
                let Some(left) = reading.patience(Instant::now(), deadline, limit) else {
                    not_ready.insert(repository, TOO_LONG);
                    break;
                };
                readings = self
                    .read
                    .wait_timeout(readings, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
        }
        not_ready
    }

    /// Why each of `repositories` is not in the database as it is, as far as is known here: no git runs and nothing is waited
    /// for. One that was never asked for is read, for a later call; [`Works::keep`] tries the others again.
    fn as_held<'r>(
        self: &Arc<Self>,
        repositories: impl Iterator<Item = &'r Repository>,
    ) -> HashMap<&'r Repository, &'static str> {
        let mut not_ready = HashMap::new();
        let mut never_asked = Vec::new();
        {
            let readings = self.readings();
            for repository in repositories {
                let why = match readings.get(repository) {
                    Some(reading) if reading.held.is_some() => continue,
                    Some(reading)
                        if reading.running && reading.indexed && reading.failed.is_none() =>
                    {
                        continue;
                    }
                    Some(reading) if reading.running => BEING_READ,
                    Some(reading) => reading.failed.unwrap_or(NOT_YET),
                    None => {
                        never_asked.push(repository);
                        NOT_YET
                    }
                };
                not_ready.insert(repository, why);
            }
        }
        for repository in never_asked {
            self.ask(repository);
        }
        not_ready
    }

    /// [`Works::key`] of each of `repositories`. git answers in milliseconds, and an opening waits for all of them.
    fn keys(&self, repositories: &[&Repository]) -> Vec<Result<(String, String), &'static str>> {
        let share = repositories.len().div_ceil(KEYS_AT_ONCE).max(1);
        std::thread::scope(|scope| {
            let shares: Vec<_> = repositories
                .chunks(share)
                .map(|some| {
                    let keys = move || some.iter().map(|one| self.key(one)).collect::<Vec<_>>();
                    (some.len(), scope.spawn(keys))
                })
                .collect();
            shares
                .into_iter()
                .flat_map(|(count, keys)| {
                    keys.join().unwrap_or_else(|_| vec![Err(NOT_READ); count])
                })
                .collect()
        })
    }

    /// The state of the records and the code the database has to hold of `repository`, and the commit of the code.
    fn key(&self, repository: &Repository) -> Result<(String, String), &'static str> {
        let unreadable = |problem: StoreError| {
            log_problem("a repository cannot be read for the works", &problem);
            NOT_READ
        };
        if self.records.is_closed(repository).map_err(unreadable)? {
            return Err("it is being moved in");
        }
        let commit = self
            .code
            .tip(repository)
            .map_err(unreadable)?
            .ok_or("its code was not fetched yet")?;
        let records = self.records.works_key(repository).map_err(unreadable)?;
        Ok((format!("{commit}\n{records}"), commit))
    }

    /// Asks for a run that reads `repository` from now on: its number.
    fn ask(self: &Arc<Self>, repository: &Repository) -> u64 {
        self.ask_with(repository, false)
    }

    fn ask_with(self: &Arc<Self>, repository: &Repository, clear_held: bool) -> u64 {
        let mut readings = self.readings();
        let reading = readings.entry(repository.clone()).or_default();
        if clear_held {
            reading.held = None;
        }
        reading.wanted = reading.begun + 1;
        let number = reading.wanted;
        if reading.running {
            return number;
        }
        reading.running = true;
        reading.since = Some(Instant::now());
        drop(readings);
        let works = Arc::clone(self);
        let repository = repository.clone();
        std::thread::spawn(move || works.read_wanted(&repository));
        number
    }

    /// The runs for `repository` until nobody wants another.
    fn read_wanted(&self, repository: &Repository) {
        loop {
            let number = {
                let mut readings = self.readings();
                let reading = readings.entry(repository.clone()).or_default();
                if reading.begun >= reading.wanted {
                    reading.running = false;
                    return;
                }
                reading.begun += 1;
                reading.since.get_or_insert_with(Instant::now);
                reading.begun
            };
            let outcome = self.index(repository);
            let mut readings = self.readings();
            let reading = readings.entry(repository.clone()).or_default();
            reading.ended = number;
            reading.since = None;
            (reading.held, reading.failed) = match outcome {
                Ok(key) => {
                    reading.indexed = true;
                    (Some(key), None)
                }
                Err(why) => (None, Some(why)),
            };
            drop(readings);
            self.read.notify_all();
        }
    }

    /// Reads `repository` into the database with `canon works-index`: the key of what was read.
    fn index(&self, repository: &Repository) -> Result<String, &'static str> {
        let (_, commit) = self.key(repository)?;
        let mut place = self.told(repository, vec![self.whole(repository)]);
        let mut outcome = Err(NOT_READ);
        self.records
            .read(repository, &commit, &mut |folder| {
                // no write runs now, so this is what the run finds
                place.state = state_of(&*self.records, repository, folder);
                outcome = self
                    .records
                    .works_key(repository)
                    .map_err(|problem| problem.to_string())
                    .and_then(|records| {
                        self.run_index(repository, folder, &place)?;
                        Ok(format!("{commit}\n{records}"))
                    })
                    .map_err(|problem| {
                        let what = format!("the works of {repository} cannot be read");
                        log_problem(&what, &problem);
                        NOT_READ
                    });
            })
            .map_err(|problem| {
                log_problem("a repository cannot be read for the works", &problem);
                NOT_READ
            })?;
        if outcome.is_ok() {
            self.noted(&place.seen);
        }
        outcome
    }

    /// `repository` as a run of the server's own sees it: to read and to write.
    fn whole(&self, repository: &Repository) -> CoveredRepository {
        CoveredRepository {
            name: repository.to_string(),
            readable: true,
            writable: true,
            without_code: self.code.is_without(repository),
            not_ready: None,
            path: self
                .records
                .folder_path(repository)
                .map(|p| p.to_string_lossy().into_owned()),
        }
    }

    /// Has a run of `works-index` note that a pull request of `repository` was merged, and gives which works it belongs to;
    /// null for one that was noted before.
    ///
    /// # Errors
    /// Why nothing was noted. Nobody tries again.
    pub(crate) fn merged(
        &self,
        repository: &Repository,
        merged: MergedPull,
    ) -> Result<Value, String> {
        let (_, commit) = self.key(repository)?;
        let repositories = self.records.repositories();
        let repositories = repositories.map_err(|problem| problem.to_string())?;
        // the works of every repository may be about it, and their changes may have it linked
        let covered = repositories.iter().map(|one| self.whole(one)).collect();
        let mut place = self.told(repository, covered);
        place.merged = Some(merged);
        let mut outcome = Err("no run read the repository".to_string());
        self.records
            .read(repository, &commit, &mut |folder| {
                place.state = state_of(&*self.records, repository, folder);
                outcome = self.run_index(repository, folder, &place);
            })
            .map_err(|problem| problem.to_string())?;
        let mut data = outcome?;
        self.noted(&place.seen);
        Ok(data["merged"].take())
    }

    fn run_index(
        &self,
        repository: &Repository,
        folder: &Folder<'_>,
        place: &WorksPlace,
    ) -> Result<Value, String> {
        let _place = self
            .line
            .enter(records_held(folder.path), Instant::now())
            .map_err(|waited| format!("no run was free for {} s", waited.as_secs()))?;
        let mut environment = self.environment.clone();
        environment.push(("CANON_CODE_COMMIT", folder.commit.into()));
        environment.push(("CANON_RECORDS_REF", folder.history.into()));
        let since = self.kept.moves();
        let (outcome, note) = run_machine(
            &self.canon,
            environment,
            folder.path,
            &["works-index"],
            place,
            self.timeout,
        );
        let moves = self.kept.changed(repository, note.as_ref());
        if let Some(holding) = note.and_then(|note| note.holding) {
            self.kept.learned(since, moves, &holding);
        }
        outcome
    }

    /// What the database holds of `repository` may differ from its records: a run about works wrote there, or read it at another
    /// commit. It is read again, and nobody waits for that.
    pub(crate) fn moved(self: &Arc<Self>, repository: &Repository) {
        self.ask_with(repository, true);
    }

    /// A write that said nothing of works went into `repository`, or its code was fetched. When that moved what the database is
    /// to hold of it, a run is asked for; nobody waits for that run.
    pub(crate) fn wrote(self: &Arc<Self>, repository: &Repository) {
        self.bring(&[repository], Duration::ZERO);
    }

    /// Notes that a session called, whatever it asked for.
    pub(crate) fn saw(&self, actor: Option<&str>, session: Option<&str>) {
        let given = |text: Option<&str>| {
            text.map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let (Some(actor), Some(session)) = (given(actor), given(session)) else {
            return;
        };
        let now = Utc::now();
        {
            let mut seen = self.sessions();
            let held = seen
                .entry((actor.clone(), session.clone()))
                .or_insert(Seen {
                    at: now,
                    noted: None,
                });
            let minute = TimeDelta::from_std(MINUTE).unwrap_or_default();
            if held.noted.is_some_and(|noted| now - noted < minute) {
                return;
            }
            held.at = now;
        };
        self.kept.called(&NamedSession { actor, session }, now);
    }

    /// The last call of `session` that is remembered here.
    pub(crate) fn last_call(&self, session: &NamedSession) -> Option<DateTime<Utc>> {
        let name = (session.actor.clone(), session.session.clone());
        self.sessions().get(&name).map(|seen| seen.at)
    }

    /// The sessions the database has to hear of, as many as one run may be told.
    fn not_noted(&self) -> Vec<SeenSession> {
        let mut bytes = 0;
        self.sessions()
            .iter()
            .filter(|(_, seen)| seen.noted.is_none_or(|noted| noted < seen.at))
            .take_while(|((actor, session), _)| {
                // each name can double when it is written as JSON
                bytes += 2 * (actor.len() + session.len()) + 100;
                bytes <= SEEN_BYTES
            })
            .map(|((actor, session), seen)| SeenSession {
                actor: actor.clone(),
                session: session.clone(),
                at: seen.at,
            })
            .collect()
    }

    /// The database has heard of `sessions`.
    pub(crate) fn noted(&self, sessions: &[SeenSession]) {
        let mut seen = self.sessions();
        for session in sessions {
            let name = (session.actor.clone(), session.session.clone());
            if let Some(held) = seen.get_mut(&name) {
                held.noted = held.noted.max(Some(session.at));
            }
        }
        let minute = TimeDelta::from_std(MINUTE).unwrap_or_default();
        let now = Utc::now();
        seen.retain(|_, held| {
            held.noted
                .is_none_or(|noted| noted < held.at || now - noted < minute)
        });
    }

    /// Reads every repository that moved, one after the other: how many there are and how many of them are not read.
    pub fn catch_up(self: &Arc<Self>) -> (usize, usize) {
        let repositories = self.records.repositories().unwrap_or_else(|problem| {
            log_problem("the repositories cannot be listed", &problem);
            Vec::new()
        });
        let not_read = repositories
            .iter()
            .filter(|repository| !self.bring(&[*repository], self.timeout).is_empty())
            .count();
        (repositories.len(), not_read)
    }

    /// Reads every repository, so that the first caller does not wait for that. Then, once a minute, reads those that moved
    /// with no call that says so, as by a fetch of their code, and hands on which sessions were seen, when no run about works
    /// did, or asks again who holds a work. For a thread of the serving process; it does not return.
    pub fn keep(self: &Arc<Self>) {
        let since = Instant::now();
        let (repositories, not_read) = self.catch_up();
        eprintln!(
            "{}",
            json!({"event": "works", "repositories": repositories, "notRead": not_read, "ms": u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)})
        );
        loop {
            std::thread::sleep(MINUTE);
            self.catch_up();
            if self.not_noted().is_empty() && self.kept.knows_the_holders() {
                continue;
            }
            // any repository will do: the sessions are of none, and the database names the holders of all
            for repository in self.records.repositories().unwrap_or_default() {
                if self.index(&repository).is_ok() {
                    break;
                }
            }
        }
    }
}

const TOO_LONG: &str = "the server did not read it in time";
const NOT_READ: &str = "the server cannot read it now";
const BEING_READ: &str = "the server is reading it";
const NOT_YET: &str = "the server has not read it yet";

/// What canon is told that a run reads in `folder` of `repository`, for one who keeps the writes out until that run ends. `None`
/// when it cannot be said: the run then looks at every file.
pub(crate) fn state_of(
    records: &dyn Records,
    repository: &Repository,
    folder: &Folder<'_>,
) -> Option<String> {
    let held = records.ends(repository).ok()?.records;
    (!held.is_empty()).then(|| format!("{} {held}", folder.commit))
}

/// Runs one of canon's commands for the works in `folder`: what came of it, and what it said it changed. The problem holds the
/// code of canon's refusal and none of its text.
fn run_machine(
    canon: &Path,
    environment: Vec<(&'static str, OsString)>,
    folder: &Path,
    words: &[&str],
    place: &WorksPlace,
    limit: Duration,
) -> (Result<Value, String>, Option<WorksNote>) {
    let ended = answer_of(canon, environment, folder, words, place, limit);
    let (mut answer, note, status) = match ended {
        Ok(ended) => ended,
        Err(problem) => return (Err(problem), None),
    };
    if status.success() {
        return (Ok(answer["data"].take()), note);
    }
    let code = answer["error"]["code"].as_str().unwrap_or("no code");
    let problem = format!("canon {} ended with {status} ({code})", words[0]);
    (Err(problem), note)
}

/// What `canon <words>` answers in `folder`, null when that is no JSON, what it said it changed, and how it ended.
fn answer_of(
    canon: &Path,
    mut environment: Vec<(&'static str, OsString)>,
    folder: &Path,
    words: &[&str],
    place: &WorksPlace,
    limit: Duration,
) -> Result<(Value, Option<WorksNote>, ExitStatus), String> {
    let place = serde_json::to_string(place).map_err(|problem| problem.to_string())?;
    environment.push((WORKS_ENV, place.into()));
    environment.push(("CANON_SERVED", "1".into()));
    let mut child = canon_command(canon, &environment)
        .args(words)
        .args(["--repo", ".", "--json"])
        .current_dir(folder)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|problem| format!("canon does not start: {problem}"))?;
    let (stdout, stderr, status) = finish(&mut child, Instant::now() + limit)
        .map_err(|problem| format!("canon's output cannot be read: {problem}"))?
        .ok_or_else(|| format!("canon {} did not end in {} s", words[0], limit.as_secs()))?;
    let answer = serde_json::from_slice(&stdout).unwrap_or_default();
    let note = WorksNote::take(&mut String::from_utf8_lossy(&stderr).into_owned());
    Ok((answer, note, status))
}

/// Runs `canon <words>` for the operator in the folder of `repository`, which lies in `store` or is about to: its answer.
///
/// # Errors
/// When canon does not run or does not end in `limit`.
pub(crate) fn run_in(
    store: &Store,
    canon: &Path,
    (repository, without_code): (&Repository, bool),
    folder: &Folder<'_>,
    words: &[&str],
    limit: Duration,
) -> Result<Value, StoreError> {
    let place = WorksPlace {
        db: store.data().join(DB).to_string_lossy().into_owned(),
        here: repository.to_string(),
        private: None,
        repositories: vec![CoveredRepository {
            name: repository.to_string(),
            readable: true,
            writable: true,
            without_code,
            not_ready: None,
            path: Some(store.path(repository).to_string_lossy().into_owned()),
        }],
        repeat: false,
        seen: Vec::new(),
        state: None,
        asks: false,
        merged: None,
    };
    let mut environment = own_environment();
    environment.push(("CANON_CODE_COMMIT", folder.commit.into()));
    environment.push(("CANON_RECORDS_REF", folder.history.into()));
    environment.push(("CANON_ROLE", "orchestrator".into()));
    let (answer, _, status) =
        answer_of(canon, environment, folder.path, words, &place, limit).map_err(unavailable)?;
    if answer["ok"].as_bool() == Some(status.success()) {
        Ok(answer)
    } else {
        Err(unavailable(format!(
            "canon {} gave no answer ({status})",
            words[0]
        )))
    }
}

/// Whether the server in `store` has a database of the works.
pub(crate) fn has_database(store: &Store) -> Result<bool, StoreError> {
    let db = store.data().join(DB);
    at("read", &db, db.try_exists())
}

/// Copies the database of `store` to `out`: whether there was one. It goes before the records, which may then be newer than the
/// copy and never older. The copy is made in the data folder, so SQLite opens nothing on the storage of the backups.
///
/// # Errors
/// When canon cannot make the copy or a file cannot be written. The last copy is still there.
pub(crate) fn back_up(store: &Store, canon: &Path, out: &Path) -> Result<bool, StoreError> {
    let db = store.data().join(DB);
    if !at("read", &db, db.try_exists())? {
        return Ok(false);
    }
    at("make", out, fs::create_dir_all(out))?;
    let _turn = copy_turn(store, out)?;
    let made = beside(&db);
    let copied = copy_whole(store, canon, &db, &made, COPYING)
        .and_then(|()| copy_file(&made, &out.join(DB)));
    drop(fs::remove_file(&made));
    copied.map(|()| true)
}

/// Copies the events of private works to `out`, when they are kept elsewhere. It goes after the records: an event is written
/// before its record, so every record of the backup finds its event there.
///
/// # Errors
/// When a file cannot be read or written.
pub(crate) fn back_up_private(private: &Path, out: &Path) -> Result<(), StoreError> {
    copy_events(private, &out.join(PRIVATE))
}

/// Brings the database back from the backups in `from`, when the server has none, and the events of private works it lacks:
/// whether the database was put there. Nothing that is there is replaced. canon reads the copy whole before it counts.
///
/// # Errors
/// When the copy does not open, or a file cannot be read or written. The server then still has no database.
pub fn restore(
    store: &Store,
    canon: &Path,
    private: Option<&Path>,
    from: &Path,
) -> Result<bool, StoreError> {
    if let Some(private) = private {
        copy_events(&from.join(PRIVATE), private)?;
    }
    let (copy, db) = (from.join(DB), store.data().join(DB));
    let wanted = || -> Result<bool, StoreError> {
        Ok(!at("read", &db, db.try_exists())? && at("read", &copy, copy.try_exists())?)
    };
    if !wanted()? {
        return Ok(false);
    }
    let _turn = copy_turn(store, from)?;
    if !wanted()? {
        return Ok(false);
    }
    // what SQLite kept beside a file that is gone does not belong to the one that comes
    for left in ["-wal", "-shm"] {
        let left = store.data().join(format!("{DB}{left}"));
        if at("read", &left, left.try_exists())? {
            at("remove", &left, fs::remove_file(&left))?;
        }
    }
    let (brought, whole) = (beside(&db), beside(&db));
    let put = copy_file(&copy, &brought)
        .and_then(|()| copy_whole(store, canon, &brought, &whole, CHECKING))
        .and_then(|()| put(&whole, &db));
    for part in [&brought, &whole] {
        drop(fs::remove_file(part));
    }
    put.map(|()| true)
}

/// [`restore`] for a server that starts, from its own backups, before anything makes a new database. What came of it goes to the
/// log. A copy that does not come back gets another name beside the backups, since the next backup takes its place.
pub fn bring_back(store: &Store, canon: &Path, backups: &Path) {
    let copy = backups.join(DB);
    let made: Option<DateTime<Utc>> = fs::metadata(&copy)
        .and_then(|copy| copy.modified())
        .ok()
        .map(DateTime::from);
    let problem = match restore(store, canon, Some(&private_below(backups)), backups) {
        Ok(false) => return,
        Ok(true) => {
            let made = made.map(|made| made.to_rfc3339_opts(SecondsFormat::Secs, true));
            let line = json!({"event": "works-restored", "from": copy.display().to_string(), "madeAt": made});
            eprintln!("{line}");
            return;
        }
        Err(problem) => problem,
    };
    let name = format!("{DB}.unread-{}", Utc::now().format("%Y%m%dT%H%M%SZ"));
    let kept = backups.join(name);
    let what = match fs::rename(&copy, &kept) {
        Ok(()) => format!(
            "the copy of the works did not come back and is kept as {}; the server starts without it",
            kept.display()
        ),
        Err(cause) => format!(
            "the copy of the works did not come back, and {} cannot be renamed ({cause}): the next backup replaces it",
            copy.display()
        ),
    };
    log_problem(&what, &problem);
}

/// The turn to copy the database of `store` to `backups` or back, over when the file is dropped. What one who had it before was
/// killed over is removed.
fn copy_turn(store: &Store, backups: &Path) -> Result<File, StoreError> {
    let turn = store.data().join(COPY_LOCK);
    let file = at("open", &turn, File::create(&turn))?;
    at("lock", &turn, file.lock())?;
    let part = format!("{DB}{PART}");
    for folder in [store.data(), backups] {
        for entry in at("list", folder, fs::read_dir(folder))? {
            let entry = at("list", folder, entry)?;
            if entry.file_name().to_string_lossy().starts_with(&part) {
                at("remove", &entry.path(), fs::remove_file(entry.path()))?;
            }
        }
    }
    Ok(file)
}

/// canon's copy of the database `db` in the new file `to`; it reads every page of `db` for that.
fn copy_whole(
    store: &Store,
    canon: &Path,
    db: &Path,
    to: &Path,
    limit: Duration,
) -> Result<(), StoreError> {
    let place = WorksPlace {
        db: db.to_string_lossy().into_owned(),
        here: String::new(),
        private: None,
        repositories: Vec::new(),
        repeat: false,
        seen: Vec::new(),
        state: None,
        asks: false,
        merged: None,
    };
    run_machine(
        canon,
        own_environment(),
        store.data(),
        &["works-backup", "--output", &to.to_string_lossy()],
        &place,
        limit,
    )
    .0
    .map(drop)
    .map_err(unavailable)
}

/// Copies the file `from` to `to`, which is there whole or as it was before.
fn copy_file(from: &Path, to: &Path) -> Result<(), StoreError> {
    let new = beside(to);
    let copied = at("copy", from, fs::copy(from, &new)).and_then(|_| put(&new, to));
    if copied.is_err() {
        drop(fs::remove_file(&new));
    }
    copied
}

/// A name beside `path` that nobody else uses, for a file that is not whole yet.
fn beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        "{PART}{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    path.with_file_name(name)
}

/// Moves the whole file `new` to `place`, on the disk and for its owner alone.
fn put(new: &Path, place: &Path) -> Result<(), StoreError> {
    for_the_owner(new, 0o600)?;
    at(
        "save",
        new,
        File::open(new).and_then(|file| file.sync_all()),
    )?;
    at("make", place, fs::rename(new, place))?;
    let folder = place.parent().unwrap_or(place);
    at(
        "save",
        folder,
        File::open(folder).and_then(|folder| folder.sync_all()),
    )
}

/// Makes `folder`, for its owner alone.
fn own_folder(folder: &Path) -> Result<(), StoreError> {
    at("make", folder, fs::create_dir_all(folder))?;
    for_the_owner(folder, 0o700)
}

fn for_the_owner(path: &Path, mode: u32) -> Result<(), StoreError> {
    let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
    at("save", path, fs::set_permissions(path, mode))
}

/// Copies the events `to` lacks from `from`. An event never changes, so one that is there stays.
fn copy_events(from: &Path, to: &Path) -> Result<(), StoreError> {
    let same = from
        .canonicalize()
        .is_ok_and(|from| to.canonicalize().ok() == Some(from));
    if same {
        return Ok(());
    }
    let events = match fs::read_dir(from) {
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        events => at("list", from, events)?,
    };
    own_folder(to)?;
    for event in events {
        let event = at("list", from, event)?;
        let place = to.join(event.file_name());
        // one that is still written has another ending
        let whole = event.path().extension().is_some_and(|end| end == "json");
        if !whole || at("read", &place, place.try_exists())? {
            continue;
        }
        copy_file(&event.path(), &place)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use super::*;
    use crate::run::{Found, Placed, Writer};

    /// Two repositories, whose folder is the same.
    struct Two(PathBuf);

    impl Records for Two {
        fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
            ["acme/quick", "acme/stuck"]
                .into_iter()
                .map(Repository::parse)
                .collect()
        }

        fn read(
            &self,
            repository: &Repository,
            commit: &str,
            run: &mut dyn FnMut(&Folder<'_>),
        ) -> Result<u64, StoreError> {
            run(&Folder {
                path: &self.0.join(repository.name()),
                commit,
                history: "",
            });
            Ok(1)
        }

        fn write(
            &self,
            _: &Repository,
            _: &str,
            _: &Writer<'_>,
            _: &str,
            _: &[Placed],
            _: &mut dyn FnMut(&Folder<'_>) -> bool,
        ) -> Result<u64, StoreError> {
            Err(StoreError::NotFound)
        }

        fn works_key(&self, _: &Repository) -> Result<String, StoreError> {
            Ok("the same".to_string())
        }
    }

    impl Code for Two {
        fn ensure(&self, _: &Repository, _: &str) -> Result<Found, StoreError> {
            Ok(Found::Found)
        }

        fn refresh(&self, _: &Repository) -> Result<(), StoreError> {
            Ok(())
        }

        fn tip(&self, _: &Repository) -> Result<Option<String>, StoreError> {
            Ok(Some("0".repeat(40)))
        }

        fn on_fetch(&self, _: &Arc<Works>) {}
    }

    #[test]
    fn a_run_that_lasted_as_long_as_one_waits_is_waited_for_no_longer() {
        let limit = Duration::from_secs(20);
        let second = Duration::from_secs(1);
        let asked = Instant::now();
        let reading = Reading {
            since: Some(asked),
            ..Reading::default()
        };
        let left = |now: Instant, deadline| reading.patience(now, deadline, limit);
        assert_eq!(left(asked, asked + limit), Some(limit));
        // one who comes late has a deadline of his own, and waits only for what is left of the run's time
        let late = asked + limit.checked_sub(second).unwrap();
        assert_eq!(left(late, late + limit), Some(second));
        let later = asked + limit;
        assert_eq!(left(later, later + limit), None);
        // his own deadline ends it too, and between two runs it is all there is
        assert_eq!(left(asked, asked + second), Some(second));
        let none = Reading::default();
        assert_eq!(none.patience(later, later + limit, limit), Some(limit));
    }

    #[test]
    fn a_repository_that_is_stuck_is_not_read_and_the_other_is_and_no_caller_starts_another_run() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["quick", "stuck"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        let (canon, hold) = (dir.path().join("canon"), dir.path().join("hold"));
        fs::write(&hold, "").unwrap();
        let script = "#!/bin/sh\necho run >> runs\n\
                      case \"$PWD\" in *stuck) while [ -e ../hold ]; do sleep 0.05; done ;; esac\n";
        fs::write(&canon, script).unwrap();
        for_the_owner(&canon, 0o700).unwrap();
        let long = Duration::from_mins(10);
        let two = Arc::new(Two(dir.path().to_path_buf()));
        let running = Running {
            records: Arc::<Two>::clone(&two),
            code: Arc::<Two>::clone(&two),
            canon,
            timeout: long,
            line: Arc::new(Line::new(NonZeroUsize::new(4).unwrap(), u64::MAX, long)),
        };
        let works = Arc::new(Works::new(running, dir.path(), None));
        let all = two.repositories().unwrap();
        let all: Vec<&Repository> = all.iter().collect();
        let (quick, stuck) = (all[0], all[1]);
        let runs = |of: &Repository| {
            fs::read_to_string(dir.path().join(of.name()).join("runs")).unwrap_or_default()
        };
        assert_eq!(works.bring(&[quick], long), HashMap::new());
        works.ask(stuck);
        while runs(stuck).is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..3 {
            let not_ready = works.bring(&all, Duration::from_millis(1));
            assert_eq!(not_ready, HashMap::from([(stuck, TOO_LONG)]));
        }
        assert_eq!(runs(stuck), "run\n");
        assert_eq!(runs(quick), "run\n", "it did not change");
        fs::remove_file(&hold).unwrap();
        assert_eq!(works.bring(&all, long), HashMap::new(), "it goes on");
    }
}
