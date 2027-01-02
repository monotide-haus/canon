//! The verdict of the server on the pull requests of the owners that use the GitHub App.
//!
//! - **One way.** News of any kind (a webhook, a record written here, a look at the open pull requests) only says which
//!   pull request to look at again. Workers then read its head from GitHub, ask the gate about that commit and post
//!   the answer when it differs from the check run that is there. So news that is lost, late or sent twice ends in the same
//!   state, and nothing has to be kept over a restart.
//! - **Per-repository parallelism.** Multiple worker threads process different repositories concurrently while keeping at
//!   most one task active per repository, so a slow refresh or write burst on one repository does not block another
//!   repository's pull-request check runs.
//! - **Nobody waits.** Saying what to look at takes a lock for a moment and no input or output. What fails is tried again
//!   after a growing pause; GitHub's own pauses are kept.
//! - **Repair.** At the start, and when a repository has not been heard of for a while, its open pull requests are read from
//!   GitHub: the webhook may be off, and GitHub does not send a lost delivery again.
//! - **Merge queue.** GitHub's merge queue waits for the required checks on a commit it built itself. The push of its branch
//!   names the pull request, and that commit is judged as the head is, then and with every later news of the pull request.
//!   The webhook alone tells of it: with the webhook off, or after a restart, nothing is posted there and the queue gives the
//!   pull request up when its time for the check is over.
//! - **Conclusions.** `unverifiable` is `action_required`, not `neutral`: a required check that is `neutral` lets a commit
//!   be merged, and nobody has judged this one
//!   (<https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches#require-status-checks-before-merging>).
//! - **Files.** Where the settings have workflow triggers, the gate is also given the range of the pull request. Its base and
//!   the branches are fetched here for each judgement, because the gate leaves out what came with a merge of the default
//!   branch as the clone knows it. Without them nobody knows which triggers are raised: the pull request is `unverifiable`.
//! - **What GitHub is told.** The verdict, the names of changes, scenarios and workflow triggers, counts and addresses of the
//!   server's pages. The text of a record, a violation's message included, stays here.

mod directives;
mod format;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

pub use self::format::NAME;
use self::format::{Judged, Verdict, check_run, pull_of, question};
use crate::github::{App, Head, Posted, Trouble, is_sha};
use crate::run::{
    Acting, Caller, Code, Found, Invocation, Kind, Operations, Output, Records, Repositories,
    Repository, StoreError, Written,
};
use crate::store::CANON_YAML;

/// How many pull requests and pushes may wait. Past it their repository is read as a whole instead, so nothing is lost.
const WAITING: usize = 5_000;
/// How long a repository may be silent, in seconds, before its open pull requests are read.
const QUIET: i64 = 30 * 60;
/// How often every linked pull request is judged again without news, in seconds: a verdict can turn with the date.
const AFRESH: i64 = 6 * 60 * 60;
/// How often the runner looks for repositories to read.
const LOOK: Duration = Duration::from_secs(30);
/// How long a written record waits for the next one, so that a burst of them is judged once.
const SETTLE: Duration = Duration::from_millis(500);
/// The first and the longest pause after a failure.
const PAUSES: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(300));
/// After so many refusals GitHub will not change its mind; the next reading of the repository tries again.
const REFUSALS: u32 = 6;
/// GitHub asks for a second between two calls that write.
const BETWEEN_POSTS: Duration = Duration::from_secs(1);
/// Minimum and maximum worker threads running check-run tasks concurrently across repositories.
const MIN_WORKERS: usize = 2;
const MAX_WORKERS: usize = 8;

/// Who judges a pull request.
pub trait Gate: Send + Sync {
    /// The answer of canon's `gate.check` for `input`, its envelope, whatever the verdict.
    ///
    /// # Errors
    /// Why there is no answer.
    fn judge(&self, repository: &Repository, input: Map<String, Value>) -> Result<Value, String>;

    /// Run an internal read or write operation as `canon-server` (used for webhook directive transitions).
    ///
    /// # Errors
    /// Why the operation could not run.
    fn call_system(
        &self,
        _repository: &Repository,
        _operation: &str,
        _input: Map<String, Value>,
        _key: Option<&str>,
    ) -> Result<Value, String> {
        Ok(json!({"ok": true, "data": {}}))
    }
}

impl Gate for Operations {
    fn judge(&self, repository: &Repository, input: Map<String, Value>) -> Result<Value, String> {
        self.gate(repository, input)
            .map_err(|refusal| refusal.message().to_string())
    }

    fn call_system(
        &self,
        repository: &Repository,
        operation: &str,
        input: Map<String, Value>,
        key: Option<&str>,
    ) -> Result<Value, String> {
        let server = Caller {
            kind: Kind::Person,
            name: "canon-server".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: true,
            ci: None,
        };
        self.call(Invocation {
            repository,
            operation,
            input,
            commit: None,
            caller: &server,
            acting: Acting::Person,
            key,
            files: Vec::new(),
            output: Output::Json,
        })
        .map_err(|refusal| refusal.message().to_string())?
        .document()
        .map_err(|refusal| refusal.message().to_string())
    }
}

/// Something to look at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Task {
    /// Every open pull request, read from GitHub.
    Repository(Repository),
    /// The linked pull requests, after a record was written.
    Written(Repository),
    /// A branch went from one commit to another, or GitHub asked for a check of a commit (both the same then).
    Commit {
        repository: Repository,
        from: String,
        to: String,
    },
    Pull(Repository, u64),
    /// The commit the merge queue built for a pull request, named to [`Checks::queued`].
    Queued(Repository, u64),
    /// A pull request merged into `repository`: advance linked answering directives to `merged` (never `done`).
    PullMerged {
        repository: Repository,
        number: u64,
        rev: String,
        head_branch: Option<String>,
    },
    /// A tag was pushed to `repository`: advance matching `merged` directives to `released` (never `deployed`).
    TagReleased {
        repository: Repository,
        tag: String,
        rev: String,
    },
}

impl Task {
    fn repository(&self) -> &Repository {
        match self {
            Task::Repository(repository)
            | Task::Written(repository)
            | Task::Commit { repository, .. }
            | Task::Pull(repository, _)
            | Task::Queued(repository, _)
            | Task::PullMerged { repository, .. }
            | Task::TagReleased { repository, .. } => repository,
        }
    }

    /// Whether there can be any number of these.
    fn is_counted(&self) -> bool {
        matches!(
            self,
            Task::Commit { .. } | Task::Pull(..) | Task::Queued(..)
        )
    }
}

#[derive(Debug, Clone, Copy)]
struct Waiting {
    due: Instant,
    failures: u32,
    /// Post even when GitHub has this verdict already: someone asked for the check again.
    again: bool,
    /// GitHub spoke of it since it was last done: a failure before that says nothing of what is there now.
    heard: bool,
}

#[derive(Debug)]
struct Queue {
    tasks: HashMap<Task, Waiting>,
    /// When a webhook last spoke of a repository, by the app's clock.
    heard: BTreeMap<Repository, i64>,
    /// Repositories currently being processed by a worker (at most one active task per repository).
    busy: HashSet<Repository>,
    /// Next wall-clock instant at which a worker should run [`Checks::look_around`].
    look_due: Instant,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            tasks: HashMap::new(),
            heard: BTreeMap::new(),
            busy: HashSet::new(),
            look_due: Instant::now(),
        }
    }
}

impl Queue {
    /// `heard`: the news is GitHub's.
    fn add(&mut self, task: Task, due: Instant, again: bool, heard: bool) {
        let task = if task.is_counted()
            && self.tasks.len() >= WAITING
            && !self.tasks.contains_key(&task)
        {
            Task::Repository(task.repository().clone())
        } else {
            task
        };
        self.tasks
            .entry(task)
            .and_modify(|held| {
                held.again |= again;
                held.heard |= heard;
                // no other news shortens the pause after a failure
                if heard || held.failures == 0 {
                    held.due = held.due.min(due);
                }
            })
            .or_insert(Waiting {
                due,
                failures: 0,
                again,
                heard,
            });
    }

    /// Put a task back after a failure.
    fn retry(&mut self, task: Task, waiting: Waiting) {
        let again = waiting.again;
        self.tasks
            .entry(task)
            .and_modify(|held| {
                if !held.heard {
                    held.due = waiting.due;
                }
                held.failures = waiting.failures;
                held.again |= again;
            })
            .or_insert(waiting);
    }

    /// Earliest due task whose repository is not currently busy.
    fn next_eligible(&self) -> Option<(Task, Instant)> {
        self.tasks
            .iter()
            .filter(|(task, _)| !self.busy.contains(task.repository()))
            .min_by_key(|(_, waiting)| waiting.due)
            .map(|(task, waiting)| (task.clone(), waiting.due))
    }
}

/// An open pull request as last seen.
#[derive(Debug)]
struct Pull {
    head: String,
    /// The commit GitHub names for the branch it goes into: the files it is judged by turn on it.
    base: String,
    /// The gate's answer for these two; `None` until it was asked.
    judged: Option<Judged>,
}

#[derive(Debug, Default)]
struct Known {
    /// When the open pull requests were last read, and when they were last all judged, by the app's clock.
    read: Option<i64>,
    afresh: Option<i64>,
    pulls: BTreeMap<u64, Pull>,
    /// The commit the merge queue built last for a pull request, by its number.
    queued: BTreeMap<u64, String>,
    /// The check run on each of these commits, as GitHub is known to have it.
    posted: BTreeMap<String, Posted>,
}

impl Known {
    /// Forget the check runs of commits that are no open pull request's head and that the queue did not build.
    fn tidy(&mut self) {
        let heads = self.pulls.values().map(|pull| pull.head.as_str());
        let built = self.queued.values().map(String::as_str);
        let commits: BTreeSet<&str> = heads.chain(built).collect();
        self.posted
            .retain(|commit, _| commits.contains(commit.as_str()));
    }

    /// The other open pull requests of the commit `head`.
    fn beside(&self, number: u64, head: &str) -> Vec<u64> {
        self.pulls
            .iter()
            .filter(|(other, pull)| **other != number && pull.head == head)
            .map(|(other, _)| *other)
            .collect()
    }
}

/// Releases a repository from [`Queue::busy`] and wakes waiting workers when dropped.
struct BusyGuard<'a> {
    checks: &'a Checks,
    repository: Repository,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.checks.queue().busy.remove(&self.repository);
        self.checks.news.notify_all();
    }
}

enum Next<'a> {
    LookAround,
    Work(Task, Waiting, BusyGuard<'a>),
}

/// The verdicts of the pull requests, and what is still to be done about them.
pub struct Checks {
    app: Arc<App>,
    records: Arc<dyn Records>,
    code: Arc<dyn Code>,
    /// The server's own address, for links to its pages.
    url: String,
    /// Optional hub repository where directive transitions (`merged` / `released`) are recorded.
    directives_repo: Option<Repository>,
    /// Number of concurrent worker threads across repositories.
    workers: usize,
    queue: Mutex<Queue>,
    /// Per-repository state; accessed only briefly under the mutex (never across I/O), and mutated
    /// for a given repository only by the single worker holding its [`BusyGuard`], but for `queued`,
    /// which the webhook writes too.
    known: Mutex<BTreeMap<Repository, Known>>,
    /// Next allowed timestamp for a GitHub check-run write call (respects [`BETWEEN_POSTS`] without
    /// holding a lock across sleep or HTTP).
    next_post: Mutex<Option<Instant>>,
    news: Condvar,
}

impl fmt::Debug for Checks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Checks")
            .field("workers", &self.workers)
            .finish_non_exhaustive()
    }
}

impl Written for Checks {
    /// A record of `repository` was written by `operation`. This returns at once.
    fn wrote(&self, repository: &Repository, operation: &str, input: &Map<String, Value>) {
        if !self.app.serves(repository.owner()) {
            return;
        }
        let mut tasks = vec![Task::Written(repository.clone())];
        if matches!(operation, "changes.link" | "changes.unlink") {
            // One that was not linked before, or that no webhook spoke of, is not among the linked ones known here. A
            // link to another repository counts too: the check names it as one that was not counted.
            let named = input.get("url").and_then(Value::as_str).and_then(pull_of);
            tasks.extend(named.map(|(_, number)| Task::Pull(repository.clone(), number)));
        }
        self.add(tasks, SETTLE, false);
    }
}

fn default_workers() -> usize {
    std::thread::available_parallelism()
        .map_or(4, NonZeroUsize::get)
        .clamp(MIN_WORKERS, MAX_WORKERS)
}

impl Checks {
    /// Nothing happens until [`Checks::run`]. `url` is the server's outside address without a trailing `/`.
    pub fn new(app: Arc<App>, records: Arc<dyn Records>, code: Arc<dyn Code>, url: &str) -> Checks {
        Checks {
            app,
            records,
            code,
            url: url.to_string(),
            directives_repo: None,
            workers: default_workers(),
            queue: Mutex::default(),
            known: Mutex::default(),
            next_post: Mutex::default(),
            news: Condvar::new(),
        }
    }

    /// Configure the repository where webhook-driven directive transitions (`merged` / `released`)
    /// are recorded. When unset, the event's own repository is used.
    #[must_use]
    pub fn with_directives_repo(mut self, repository: Option<Repository>) -> Checks {
        self.directives_repo = repository;
        self
    }

    /// Configure how many concurrent worker threads process distinct repositories (at least 1).
    #[must_use]
    pub fn with_workers(mut self, workers: usize) -> Checks {
        self.workers = workers.max(1);
        self
    }

    /// Whether news about `repository` is for this server: its owner uses the app and the server holds it.
    ///
    /// # Errors
    /// When the server cannot say which repositories it holds.
    pub fn holds(&self, repository: &Repository) -> Result<bool, StoreError> {
        Ok(
            self.app.serves(repository.owner())
                && self.records.repositories()?.contains(repository),
        )
    }

    /// GitHub spoke of `repository`: look at `tasks`. This returns at once.
    pub fn heard(&self, repository: &Repository, tasks: Vec<Task>, again: bool) {
        let now = self.app.now();
        self.queue().heard.insert(repository.clone(), now);
        self.put(tasks, Duration::ZERO, again, true);
    }

    /// The merge queue built `commit` to merge the pull request `number` by, and waits for the check there. This returns at
    /// once.
    pub(crate) fn queued(&self, repository: &Repository, number: u64, commit: &str) {
        self.known()
            .entry(repository.clone())
            .or_default()
            .queued
            .insert(number, commit.to_string());
        self.heard(
            repository,
            vec![Task::Queued(repository.clone(), number)],
            false,
        );
    }

    /// The branch of the queue's `commit` for the pull request `number` is deleted: later news of the pull request does not
    /// judge that commit again.
    pub(crate) fn unqueued(&self, repository: &Repository, number: u64, commit: &str) {
        let mut map = self.known();
        // the queue's next branch may have been told of first: its commit stays
        if let Some(known) = map.get_mut(repository)
            && known.queued.get(&number).is_some_and(|held| held == commit)
        {
            known.queued.remove(&number);
        }
    }

    fn queued_commit(&self, repository: &Repository, number: u64) -> Option<String> {
        self.known()
            .get(repository)
            .and_then(|known| known.queued.get(&number).cloned())
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self) -> MutexGuard<'_, BTreeMap<Repository, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, tasks: impl IntoIterator<Item = Task>, wait: Duration, again: bool) {
        self.put(tasks, wait, again, false);
    }

    fn put(&self, tasks: impl IntoIterator<Item = Task>, wait: Duration, again: bool, heard: bool) {
        let due = Instant::now() + wait;
        let mut queue = self.queue();
        let mut added = false;
        for task in tasks {
            queue.add(task, due, again, heard);
            added = true;
        }
        drop(queue);
        if added {
            self.news.notify_all();
        }
    }

    /// Do what is to be done, asking `gate`, across a pool of per-repository workers. It does not return.
    pub fn run(&self, gate: &dyn Gate) {
        std::thread::scope(|scope| {
            for _ in 0..self.workers {
                scope.spawn(|| self.worker_loop(gate));
            }
        });
    }

    fn worker_loop(&self, gate: &dyn Gate) {
        loop {
            match self.take_next() {
                Next::LookAround => self.look_around(),
                Next::Work(task, mut waiting, _busy) => {
                    if let Err(trouble) = self.work(gate, &task, &mut waiting.again) {
                        self.failed(task, waiting, &trouble);
                    }
                }
            }
        }
    }

    /// Claim the next due task for a non-busy repository, or claim the periodic [`look_around`] turn.
    fn take_next(&self) -> Next<'_> {
        let mut queue = self.queue();
        loop {
            let now = Instant::now();
            if now >= queue.look_due {
                queue.look_due = now + LOOK;
                return Next::LookAround;
            }
            let first = queue.next_eligible();
            let wait_until = match first {
                Some((task, due)) if due <= now => {
                    if let Some((task, waiting)) = queue.tasks.remove_entry(&task) {
                        let repository = task.repository().clone();
                        queue.busy.insert(repository.clone());
                        let guard = BusyGuard {
                            checks: self,
                            repository,
                        };
                        return Next::Work(task, waiting, guard);
                    }
                    continue;
                }
                Some((_, due)) => due.min(queue.look_due),
                None => queue.look_due,
            };
            queue = self
                .news
                .wait_timeout(queue, wait_until.saturating_duration_since(now))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn failed(&self, task: Task, waiting: Waiting, trouble: &Trouble) {
        let failures = waiting.failures.saturating_add(1);
        let refused = matches!(trouble, Trouble::Refused { .. } | Trouble::NotThere(_));
        let gives_up = refused && failures >= REFUSALS;
        log(
            task.repository(),
            &json!({"error": trouble.to_string(), "failures": failures, "again": !gives_up}),
        );
        if gives_up {
            return;
        }
        let mut pause = pause_after(failures);
        if let Trouble::Limited { until } = trouble {
            let seconds = u64::try_from(until - self.app.now()).unwrap_or_default();
            pause = pause.max(Duration::from_secs(seconds));
        }
        self.queue().retry(
            task,
            Waiting {
                due: Instant::now() + pause,
                failures,
                again: waiting.again,
                heard: false,
            },
        );
    }

    /// Say which repositories are to be read from GitHub.
    fn look_around(&self) {
        let held = match self.records.repositories() {
            Ok(held) => held,
            Err(failure) => {
                eprintln!(
                    "{}",
                    json!({"event": "checks", "error": failure.to_string()})
                );
                return;
            }
        };
        let now = self.app.now();
        let timestamps: BTreeMap<Repository, (Option<i64>, Option<i64>)> = {
            let mut known = self.known();
            known.retain(|repository, _| held.contains(repository));
            held.iter()
                .map(|repository| {
                    let entry = known.get(repository);
                    (
                        repository.clone(),
                        (entry.and_then(|k| k.read), entry.and_then(|k| k.afresh)),
                    )
                })
                .collect()
        };
        let mut silent = Vec::new();
        {
            let mut queue = self.queue();
            queue
                .heard
                .retain(|repository, _| held.contains(repository));
            for repository in held {
                if !self.app.serves(repository.owner()) {
                    continue;
                }
                let (read, afresh) = timestamps.get(&repository).copied().unwrap_or((None, None));
                let last = read.max(queue.heard.get(&repository).copied());
                let is_due = read.is_none()
                    || last.is_none_or(|last| now - last >= QUIET)
                    || afresh.is_none_or(|afresh| now - afresh >= AFRESH);
                if is_due {
                    silent.push(Task::Repository(repository));
                }
            }
        }
        self.add(silent, Duration::ZERO, false);
    }

    /// Do `task`; `again` is taken back once the run that was asked for is posted.
    fn work(&self, gate: &dyn Gate, task: &Task, again: &mut bool) -> Result<(), Trouble> {
        match task {
            Task::Repository(repository) => self.read(repository),
            Task::Written(repository) => {
                let linked = self.pulls(repository, |pull| {
                    pull.judged
                        .as_ref()
                        .is_none_or(|judged| judged.verdict != Verdict::None)
                });
                self.add(linked, Duration::ZERO, false);
                Ok(())
            }
            Task::Commit {
                repository,
                from,
                to,
            } => {
                let moved = self.pulls(repository, |pull| pull.head == *from || pull.head == *to);
                self.put(moved, Duration::ZERO, *again, true);
                // the commit is here before someone names it; if not, the request that names it fetches it
                if let Some(why) = self.missing(repository, to) {
                    log(repository, &json!({"commit": to, "error": why}));
                }
                Ok(())
            }
            Task::Pull(repository, number) => {
                // what is news of a pull request is news of the commit the queue built for it
                if self.queued_commit(repository, *number).is_some() {
                    let built = Task::Queued(repository.clone(), *number);
                    self.add([built], Duration::ZERO, false);
                }
                self.look_at(gate, repository, *number, again)
            }
            Task::Queued(repository, number) => {
                self.look_at_queued(gate, repository, *number, again)
            }
            Task::PullMerged {
                repository,
                number,
                rev,
                head_branch,
            } => {
                let target = self.directives_target(repository);
                directives::on_pull_merged(
                    gate,
                    target,
                    repository,
                    *number,
                    rev,
                    head_branch.as_deref(),
                );
                Ok(())
            }
            Task::TagReleased {
                repository,
                tag,
                rev,
            } => {
                let target = self.directives_target(repository);
                directives::on_tag_released(gate, target, repository, tag, rev);
                Ok(())
            }
        }
    }

    fn directives_target<'a>(&'a self, fallback: &'a Repository) -> &'a Repository {
        self.directives_repo.as_ref().unwrap_or(fallback)
    }

    fn pulls(&self, repository: &Repository, which: impl Fn(&Pull) -> bool) -> Vec<Task> {
        self.known()
            .get(repository)
            .into_iter()
            .flat_map(|known| &known.pulls)
            .filter(|(_, pull)| which(pull))
            .map(|(number, _)| Task::Pull(repository.clone(), *number))
            .collect()
    }

    /// Read the open pull requests, and look at those that are news here.
    fn read(&self, repository: &Repository) -> Result<(), Trouble> {
        let open = self.app.open_pulls(repository)?;
        let now = self.app.now();
        let (open_count, news) = {
            let mut map = self.known();
            let known = map.entry(repository.clone()).or_default();
            let all = known.afresh.is_none_or(|afresh| now - afresh >= AFRESH);
            let mut before = std::mem::take(&mut known.pulls);
            let mut news = Vec::new();
            for Head { number, sha, base } in open {
                let held = before
                    .remove(&number)
                    .filter(|pull| pull.head == sha && pull.base == base);
                let is_news = held.as_ref().is_none_or(|pull| pull.judged.is_none());
                // a commit whose check run could not be posted is news too
                if all || is_news || !known.posted.contains_key(&sha) {
                    news.push(Task::Pull(repository.clone(), number));
                }
                known.pulls.insert(
                    number,
                    held.unwrap_or(Pull {
                        head: sha,
                        base,
                        judged: None,
                    }),
                );
            }
            // one that is gone may have shared its commit with one that is not
            for pull in before.into_values() {
                let shared = known.beside(0, &pull.head);
                news.extend(
                    shared
                        .into_iter()
                        .map(|number| Task::Pull(repository.clone(), number)),
                );
            }
            known
                .queued
                .retain(|number, _| known.pulls.contains_key(number));
            // a commit of the queue whose check run could not be posted is news too
            let unposted = known
                .queued
                .iter()
                .filter(|(_, commit)| !known.posted.contains_key(*commit));
            news.extend(unposted.map(|(number, _)| Task::Queued(repository.clone(), *number)));
            known.tidy();
            known.read = Some(now);
            if all {
                known.afresh = Some(now);
            }
            (known.pulls.len(), news)
        };
        log(
            repository,
            &json!({"open": open_count, "toJudge": news.len()}),
        );
        self.add(news, Duration::ZERO, false);
        Ok(())
    }

    /// Why the commit is not here, `None` when it is.
    fn missing(&self, repository: &Repository, sha: &str) -> Option<String> {
        match self.code.ensure(repository, sha) {
            Ok(Found::Found) => None,
            Ok(Found::NotThere) => Some("GitHub has no such commit".to_string()),
            Ok(Found::Unreachable(why)) => Some(why),
            Err(failure) => Some(failure.to_string()),
        }
    }

    /// The range the gate asks the workflow triggers of: from the last commit the two sides share, so that what the base
    /// branch got since is not taken for the pull request's. `None` where no trigger is set: nothing turns on the base then.
    ///
    /// What a merge of the default branch brought in is left out by the tip `refs/remotes/origin/HEAD` has, so the branches
    /// are fetched first: the pull request may have merged what was pushed a moment ago.
    ///
    /// # Errors
    /// Why the base or the branches cannot be had.
    fn range(
        &self,
        repository: &Repository,
        base: &str,
        head: &str,
    ) -> Result<Option<String>, String> {
        if !self.has_triggers(repository, head) {
            return Ok(None);
        }
        self.code
            .refresh(repository)
            .map_err(|failure| format!("the branches cannot be fetched: {failure}"))?;
        match self.missing(repository, base) {
            None => Ok(Some(format!("{base}...{head}"))),
            Some(why) => Err(format!("its base {base} cannot be read: {why}")),
        }
    }

    /// Whether the settings of `repository` have workflow triggers. Settings that do not read count as if they had: what is
    /// wrong with them is the gate's to say.
    fn has_triggers(&self, repository: &Repository, head: &str) -> bool {
        let mut has = true;
        let read = self.records.read(repository, head, &mut |folder| {
            has = std::fs::read_to_string(folder.path.join(CANON_YAML))
                .ok()
                .and_then(|text| serde_yaml::from_str::<serde_yaml::Value>(&text).ok())
                .is_none_or(|settings| {
                    settings["workflows"]["triggers"]
                        .as_sequence()
                        .is_some_and(|triggers| !triggers.is_empty())
                });
        });
        read.is_err() || has
    }

    /// Bring the check run of the pull request `number` up to date.
    fn look_at(
        &self,
        gate: &dyn Gate,
        repository: &Repository,
        number: u64,
        again: &mut bool,
    ) -> Result<(), Trouble> {
        let Head {
            sha: head, base, ..
        } = match self.app.pull(repository, number) {
            Ok(Some(pull)) => pull,
            Ok(None) => return self.gone(repository, number),
            Err(Trouble::NotThere(what)) => {
                log(
                    repository,
                    &json!({"pullRequest": number, "notThere": what}),
                );
                return self.gone(repository, number);
            }
            Err(trouble) => return Err(trouble),
        };
        let old_head = {
            let mut map = self.known();
            let known = map.entry(repository.clone()).or_default();
            let before = known.pulls.insert(
                number,
                Pull {
                    head: head.clone(),
                    base: base.clone(),
                    judged: None,
                },
            );
            before
                .filter(|before| before.head != head)
                .map(|before| before.head)
        };
        if let Some(old_head) = old_head {
            self.parted(repository, number, &old_head);
        }
        let (judged, open) = self.judge(gate, repository, number, &head, &base);
        {
            let mut map = self.known();
            let known = map.entry(repository.clone()).or_default();
            if let Some(pull) = known.pulls.get_mut(&number) {
                pull.judged = Some(judged);
            }
        }
        self.post(repository, &head, *again)?;
        // what is asked again from here on is no new run
        *again = false;
        open.map_or(Ok(()), Err)
    }

    /// Bring the check run on the commit the merge queue built for the pull request `number` up to date. It is judged as the
    /// head is: over the same base and for the same linked changes.
    fn look_at_queued(
        &self,
        gate: &dyn Gate,
        repository: &Repository,
        number: u64,
        again: &mut bool,
    ) -> Result<(), Trouble> {
        let Some(commit) = self.queued_commit(repository, number) else {
            return Ok(());
        };
        let not_judged = |why: &str| {
            log(
                repository,
                &json!({"pullRequest": number, "commit": commit, "notJudged": why}),
            );
        };
        let base = match self.app.pull(repository, number) {
            Ok(Some(pull)) => pull.base,
            Ok(None) => {
                not_judged("the pull request is not open");
                return self.gone(repository, number);
            }
            Err(trouble @ Trouble::NotThere(_)) => {
                not_judged(&trouble.to_string());
                return self.gone(repository, number);
            }
            Err(trouble) => return Err(trouble),
        };
        // the queue makes commits of its own, and the check run of a head is of the pull requests that have it
        let is_head = self
            .known()
            .get(repository)
            .is_some_and(|known| known.pulls.values().any(|pull| pull.head == commit));
        if is_head {
            not_judged("it is the head of an open pull request");
            return Ok(());
        }
        let (judged, open) = self.judge(gate, repository, number, &commit, &base);
        let run = check_run(&self.url, repository, &commit, &[(number, &judged)]);
        self.send(repository, &commit, &run, &[number], *again)?;
        *again = false;
        open.map_or(Ok(()), Err)
    }

    /// What the gate says of the pull request `number` at `commit`, and, when it could not judge it, why it is to be asked
    /// again.
    fn judge(
        &self,
        gate: &dyn Gate,
        repository: &Repository,
        number: u64,
        commit: &str,
        base: &str,
    ) -> (Judged, Option<Trouble>) {
        // the gate fetches the commit, and calls one it cannot get unverifiable
        let answer = self
            .range(repository, base, commit)
            .and_then(|range| gate.judge(repository, question(repository, number, commit, range)));
        let judged = Judged::read(answer.as_ref().ok(), commit);
        // what is posted says so; ask again, because the answer may be there later
        let open = (judged.verdict == Verdict::Unverifiable).then(|| {
            let why = answer.err().unwrap_or_else(|| "unverifiable".to_string());
            Trouble::Unreachable(format!("pull request {number} is not judged: {why}"))
        });
        (judged, open)
    }

    /// The pull request is not open any more.
    fn gone(&self, repository: &Repository, number: u64) -> Result<(), Trouble> {
        let removed_head = {
            let mut map = self.known();
            let known = map.entry(repository.clone()).or_default();
            known.queued.remove(&number);
            known.pulls.remove(&number).map(|pull| pull.head)
        };
        if let Some(head) = removed_head {
            self.parted(repository, number, &head);
        }
        Ok(())
    }

    /// The pull request `number` left the commit `head`: what is posted there is now of the others alone.
    fn parted(&self, repository: &Repository, number: u64, head: &str) {
        let others = {
            let mut map = self.known();
            let known = map.entry(repository.clone()).or_default();
            let others = known.beside(number, head);
            known.tidy();
            others
        };
        self.add(
            others
                .into_iter()
                .map(|other| Task::Pull(repository.clone(), other)),
            Duration::ZERO,
            false,
        );
    }

    fn pace_post(&self) {
        let slot = {
            let mut next = self
                .next_post
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let slot = next.map_or(now, |at| at.max(now));
            *next = Some(slot + BETWEEN_POSTS);
            slot
        };
        let wait = slot.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }

    /// Post the verdict on `head`. A check run is of a commit, so pull requests with the same head share one: it is the
    /// worst of their verdicts, and there is none before each has its own.
    fn post(&self, repository: &Repository, head: &str, again: bool) -> Result<(), Trouble> {
        let (run, pr_numbers) = {
            let mut map = self.known();
            let known = map.entry(repository.clone()).or_default();
            let mut judged = Vec::new();
            let mut open = Vec::new();
            for (number, pull) in known.pulls.iter().filter(|(_, pull)| pull.head == head) {
                match &pull.judged {
                    Some(answer) => judged.push((*number, answer)),
                    None => open.push(Task::Pull(repository.clone(), *number)),
                }
            }
            if !open.is_empty() {
                drop(map);
                self.add(open, Duration::ZERO, again);
                return Ok(());
            }
            let run = check_run(&self.url, repository, head, &judged);
            let pr_numbers: Vec<u64> = judged.iter().map(|(number, _)| *number).collect();
            (run, pr_numbers)
        };
        self.send(repository, head, &run, &pr_numbers, again)
    }

    /// Have GitHub hold `run`, which is of `pr_numbers`, as the check run of `commit`, unless it does already.
    fn send(
        &self,
        repository: &Repository,
        commit: &str,
        run: &Value,
        pr_numbers: &[u64],
        again: bool,
    ) -> Result<(), Trouble> {
        let mark = run["external_id"].as_str().unwrap_or_default();
        let cached = self
            .known()
            .get(repository)
            .and_then(|known| known.posted.get(commit).cloned());
        let there = match cached {
            Some(posted) => Some(posted),
            None => self.app.check_run(repository, commit, NAME)?,
        };
        if let Some(there) = there.as_ref().filter(|there| !again && there.mark == mark) {
            self.known()
                .entry(repository.clone())
                .or_default()
                .posted
                .insert(commit.to_string(), there.clone());
            return Ok(());
        }
        // GitHub may take the run and its answer be lost: until it says so, what it has is not known
        self.known()
            .entry(repository.clone())
            .or_default()
            .posted
            .remove(commit);
        self.pace_post();
        // asked for again, GitHub expects a new run; else the old verdict goes with its run
        let replaces = there.filter(|_| !again).map(|there| there.id);
        let id = self.app.post_check_run(repository, replaces, run)?;
        log(
            repository,
            &json!({"commit": commit, "conclusion": run["conclusion"], "pullRequests": pr_numbers}),
        );
        let mark = mark.to_string();
        self.known()
            .entry(repository.clone())
            .or_default()
            .posted
            .insert(commit.to_string(), Posted { id, mark });
        Ok(())
    }
}

fn pause_after(failures: u32) -> Duration {
    let doubled = 2_u32.saturating_pow(failures.saturating_sub(1));
    PAUSES.0.saturating_mul(doubled).min(PAUSES.1)
}

pub(crate) fn log(repository: &Repository, what: &Value) {
    eprintln!(
        "{}",
        json!({"event": "checks", "repository": repository.to_string(), "what": what})
    );
}

/// Whether `sha` names a commit: a branch or tag that is deleted goes to the commit of zeros, which is none.
pub(crate) fn is_commit(sha: &str) -> bool {
    is_sha(sha) && sha.bytes().any(|byte| byte != b'0')
}

/// The task of a push from `from` to `to`, or of a check asked for `to`; `None` when `to` is no commit.
pub fn commit_task(repository: &Repository, from: &str, to: &str) -> Option<Task> {
    is_commit(to).then(|| Task::Commit {
        repository: repository.clone(),
        from: from.to_string(),
        to: to.to_string(),
    })
}

/// The task of a merged pull request; `None` when `rev` is no commit.
pub fn pull_merged_task(
    repository: &Repository,
    number: u64,
    rev: &str,
    head_branch: Option<String>,
) -> Option<Task> {
    is_commit(rev).then(|| Task::PullMerged {
        repository: repository.clone(),
        number,
        rev: rev.to_string(),
        head_branch,
    })
}

/// The task of a pushed tag; `None` when `tag` is empty or `rev` is no commit (deleted tag).
pub fn tag_released_task(repository: &Repository, tag: &str, rev: &str) -> Option<Task> {
    (!tag.trim().is_empty() && is_commit(rev)).then(|| Task::TagReleased {
        repository: repository.clone(),
        tag: tag.to_string(),
        rev: rev.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "ce587453ced02b1526dfb4cb910479d431683101";

    fn repository() -> Repository {
        Repository::parse("acme/widget").unwrap()
    }

    #[test]
    fn news_past_the_limit_becomes_a_reading_of_the_repository() {
        let mut queue = Queue::default();
        let now = Instant::now();
        for number in 0..=WAITING as u64 {
            queue.add(Task::Pull(repository(), number), now, false, false);
        }
        assert_eq!(queue.tasks.len(), WAITING + 1);
        assert!(queue.tasks.contains_key(&Task::Repository(repository())));
    }

    #[test]
    fn news_of_github_ends_the_pause_after_a_failure_and_no_other_news_does() {
        let now = Instant::now();
        let paused = Waiting {
            due: now + PAUSES.1,
            failures: 7,
            again: false,
            heard: false,
        };
        let pull = Task::Pull(repository(), 7);
        let due = |queue: &Queue| queue.tasks[&pull].due;
        let mut queue = Queue::default();
        queue.retry(pull.clone(), paused);
        queue.add(pull.clone(), now, false, false);
        assert_eq!(due(&queue), paused.due);
        queue.add(pull.clone(), now, false, true);
        assert_eq!(due(&queue), now);

        // it came while the task was being done, which then failed
        let mut queue = Queue::default();
        queue.add(pull.clone(), now, false, true);
        queue.retry(pull.clone(), paused);
        assert_eq!(due(&queue), now);
        assert_eq!(queue.tasks[&pull].failures, 7);
    }

    #[test]
    fn busy_repository_is_skipped_so_another_repository_runs_concurrently() {
        let mut queue = Queue::default();
        let repo_a = Repository::parse("acme/slow").unwrap();
        let repo_b = Repository::parse("acme/fast").unwrap();
        let now = Instant::now();
        queue.add(Task::Pull(repo_a.clone(), 1), now, false, false);
        queue.add(
            Task::Pull(repo_b.clone(), 2),
            now + Duration::from_millis(5),
            false,
            false,
        );
        // While repo_a is busy, repo_b is selected next instead of blocking behind repo_a.
        queue.busy.insert(repo_a.clone());
        let picked = queue.next_eligible().map(|(task, _)| task);
        assert_eq!(picked, Some(Task::Pull(repo_b, 2)));
        // Another task for busy repo_a waits until repo_a finishes.
        queue.tasks.retain(|t, _| t.repository() == &repo_a);
        assert_eq!(queue.next_eligible(), None);
    }

    #[test]
    fn pull_merged_and_tag_released_tasks_reject_zero_sha_and_empty_tag() {
        let zero = "0".repeat(40);
        assert!(pull_merged_task(&repository(), 5, &zero, None).is_none());
        assert!(pull_merged_task(&repository(), 5, HEAD, Some("feat/a".into())).is_some());
        assert!(tag_released_task(&repository(), "", HEAD).is_none());
        assert!(tag_released_task(&repository(), "v1.0.0", &zero).is_none());
        assert_eq!(
            tag_released_task(&repository(), "v1.0.0", HEAD),
            Some(Task::TagReleased {
                repository: repository(),
                tag: "v1.0.0".into(),
                rev: HEAD.into(),
            })
        );
    }
}
