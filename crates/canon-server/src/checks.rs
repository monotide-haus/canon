//! The verdict of the server on the pull requests of the owners that use the GitHub App.
//!
//! - **One way.** News of any kind (a webhook, a record written here, a look at the open pull requests) only says which
//!   pull request to look at again. One thread then reads its head from GitHub, asks the gate about that commit and posts
//!   the answer when it differs from the check run that is there. So news that is lost, late or sent twice ends in the same
//!   state, and nothing has to be kept over a restart.
//! - **Nobody waits.** Saying what to look at takes a lock for a moment and no input or output. What fails is tried again
//!   after a growing pause; GitHub's own pauses are kept.
//! - **Repair.** At the start, and when a repository has not been heard of for a while, its open pull requests are read from
//!   GitHub: the webhook may be off, and GitHub does not send a lost delivery again.
//! - **Conclusions.** `unverifiable` is `action_required`, not `neutral`: a required check that is `neutral` lets a commit
//!   be merged, and nobody has judged this one
//!   (<https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches#require-status-checks-before-merging>).
//! - **Files.** Where the settings have workflow triggers, the gate is also given the range of the pull request. Its base and
//!   the branches are fetched here for each judgement, because the gate leaves out what came with a merge of the default
//!   branch as the clone knows it. Without them nobody knows which triggers are raised: the pull request is `unverifiable`.
//! - **What GitHub is told.** The verdict, the names of changes, scenarios and workflow triggers, counts and addresses of the
//!   server's pages. The text of a record, a violation's message included, stays here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use canon_model::{ChangeId, ScenarioId};
use serde_json::{Map, Value, json};

use crate::github::{App, Head, Posted, Trouble, is_sha};
use crate::run::{
    Acting, Caller, Code, Found, Invocation, Kind, Operations, Output, Records, Repositories,
    Repository, StoreError, Written,
};
use crate::store::CANON_YAML;

/// The name of the check run.
pub const NAME: &str = "canon";
/// How many pull requests and pushes may wait. Past it their repository is read as a whole instead, so nothing is lost.
const WAITING: usize = 5_000;
/// How long a repository may be silent, in seconds, before its open pull requests are read.
const QUIET: i64 = 30 * 60;
/// How often every linked pull request is judged again without news, in seconds: a verdict can turn with the date.
const AFRESH: i64 = 6 * 60 * 60;
/// How often the thread looks for repositories to read.
const LOOK: Duration = Duration::from_secs(30);
/// How long a written record waits for the next one, so that a burst of them is judged once.
const SETTLE: Duration = Duration::from_millis(500);
/// The first and the longest pause after a failure.
const PAUSES: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(300));
/// After so many refusals GitHub will not change its mind; the next reading of the repository tries again.
const REFUSALS: u32 = 6;
/// GitHub asks for a second between two calls that write.
const BETWEEN_POSTS: Duration = Duration::from_secs(1);
/// How many names a list in the summary holds.
const NAMES: usize = 50;
/// The longest summary; GitHub takes 65535 characters.
const SUMMARY: usize = 60_000;
/// What the subject of a violation begins with when a workflow trigger has no open change to ask; its id follows.
const TRIGGER: &str = "workflow trigger:";
/// What the subject of a violation begins with when a workflow step is incomplete; `<change>:<workflow>:<step>` follows.
const WORKFLOW_STEP: &str = "workflow ";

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
            | Task::PullMerged { repository, .. }
            | Task::TagReleased { repository, .. } => repository,
        }
    }

    /// Whether there can be any number of these.
    fn is_counted(&self) -> bool {
        matches!(self, Task::Commit { .. } | Task::Pull(..))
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

#[derive(Debug, Default)]
struct Queue {
    tasks: HashMap<Task, Waiting>,
    /// When a webhook last spoke of a repository, by the app's clock.
    heard: BTreeMap<Repository, i64>,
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
    queue: Mutex<Queue>,
    news: Condvar,
}

impl fmt::Debug for Checks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Checks").finish_non_exhaustive()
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

impl Checks {
    /// Nothing happens until [`Checks::run`]. `url` is the server's outside address without a trailing `/`.
    pub fn new(app: Arc<App>, records: Arc<dyn Records>, code: Arc<dyn Code>, url: &str) -> Checks {
        Checks {
            app,
            records,
            code,
            url: url.to_string(),
            directives_repo: None,
            queue: Mutex::default(),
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

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, tasks: impl IntoIterator<Item = Task>, wait: Duration, again: bool) {
        self.put(tasks, wait, again, false);
    }

    fn put(&self, tasks: impl IntoIterator<Item = Task>, wait: Duration, again: bool, heard: bool) {
        let due = Instant::now() + wait;
        let mut queue = self.queue();
        for task in tasks {
            queue.add(task, due, again, heard);
        }
        drop(queue);
        self.news.notify_one();
    }

    /// Do what is to be done, asking `gate`, for one thread of the serving process. It does not return.
    pub fn run(&self, gate: &dyn Gate) {
        let mut worker = Worker {
            checks: self,
            gate,
            known: BTreeMap::new(),
            posted_at: None,
        };
        let mut look = Instant::now();
        loop {
            if Instant::now() >= look {
                worker.look_around();
                look = Instant::now() + LOOK;
            }
            if let Some((task, mut waiting)) = self.next(look)
                && let Err(trouble) = worker.work(&task, &mut waiting.again)
            {
                self.failed(task, waiting, &trouble);
            }
        }
    }

    /// The task that is due first, once it is; `None` at `until`.
    fn next(&self, until: Instant) -> Option<(Task, Waiting)> {
        let mut queue = self.queue();
        loop {
            let first = queue
                .tasks
                .iter()
                .min_by_key(|(_, waiting)| waiting.due)
                .map(|(task, waiting)| (task.clone(), waiting.due));
            let now = Instant::now();
            let due = match first {
                Some((task, due)) if due <= now => {
                    return queue.tasks.remove_entry(&task);
                }
                Some((_, due)) => due.min(until),
                None => until,
            };
            if now >= until {
                return None;
            }
            queue = self
                .news
                .wait_timeout(queue, due.saturating_duration_since(now))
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
}

fn pause_after(failures: u32) -> Duration {
    let doubled = 2_u32.saturating_pow(failures.saturating_sub(1));
    PAUSES.0.saturating_mul(doubled).min(PAUSES.1)
}

fn log(repository: &Repository, what: &Value) {
    eprintln!(
        "{}",
        json!({"event": "checks", "repository": repository.to_string(), "what": what})
    );
}

/// The repository and the number of the pull request `url` names.
fn pull_of(url: &str) -> Option<(Repository, u64)> {
    let (_, rest) = url.split_once("://")?;
    let mut parts = rest.split('/').skip(1);
    let repository = format!("{}/{}", parts.next()?, parts.next()?);
    if parts.next()? != "pull" {
        return None;
    }
    let number = parts.next()?.split(['?', '#']).next()?.parse().ok()?;
    Some((Repository::parse(&repository).ok()?, number))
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
    /// The check run on each head, as GitHub is known to have it.
    posted: BTreeMap<String, Posted>,
}

impl Known {
    /// Forget the check runs of heads no open pull request has.
    fn tidy(&mut self) {
        let heads: BTreeSet<&str> = self.pulls.values().map(|pull| pull.head.as_str()).collect();
        self.posted.retain(|head, _| heads.contains(head.as_str()));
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

/// What only the one thread knows.
struct Worker<'a> {
    checks: &'a Checks,
    gate: &'a dyn Gate,
    known: BTreeMap<Repository, Known>,
    posted_at: Option<Instant>,
}

impl Worker<'_> {
    /// Say which repositories are to be read from GitHub.
    fn look_around(&mut self) {
        let held = match self.checks.records.repositories() {
            Ok(held) => held,
            Err(failure) => {
                eprintln!(
                    "{}",
                    json!({"event": "checks", "error": failure.to_string()})
                );
                return;
            }
        };
        let now = self.checks.app.now();
        self.known.retain(|repository, _| held.contains(repository));
        let mut silent = Vec::new();
        {
            let mut queue = self.checks.queue();
            queue
                .heard
                .retain(|repository, _| held.contains(repository));
            for repository in held {
                if !self.checks.app.serves(repository.owner()) {
                    continue;
                }
                let known = self.known.get(&repository);
                let read = known.and_then(|known| known.read);
                let afresh = known.and_then(|known| known.afresh);
                let last = read.max(queue.heard.get(&repository).copied());
                let is_due = read.is_none()
                    || last.is_none_or(|last| now - last >= QUIET)
                    || afresh.is_none_or(|afresh| now - afresh >= AFRESH);
                if is_due {
                    silent.push(Task::Repository(repository));
                }
            }
        }
        self.checks.add(silent, Duration::ZERO, false);
    }

    /// Do `task`; `again` is taken back once the run that was asked for is posted.
    fn work(&mut self, task: &Task, again: &mut bool) -> Result<(), Trouble> {
        match task {
            Task::Repository(repository) => self.read(repository),
            Task::Written(repository) => {
                let linked = self.pulls(repository, |pull| {
                    pull.judged
                        .as_ref()
                        .is_none_or(|judged| judged.verdict != Verdict::None)
                });
                self.checks.add(linked, Duration::ZERO, false);
                Ok(())
            }
            Task::Commit {
                repository,
                from,
                to,
            } => {
                let moved = self.pulls(repository, |pull| pull.head == *from || pull.head == *to);
                self.checks.put(moved, Duration::ZERO, *again, true);
                // the commit is here before someone names it; if not, the request that names it fetches it
                if let Some(why) = self.missing(repository, to) {
                    log(repository, &json!({"commit": to, "error": why}));
                }
                Ok(())
            }
            Task::Pull(repository, number) => self.look_at(repository, *number, again),
            Task::PullMerged {
                repository,
                number,
                rev,
                head_branch,
            } => {
                self.on_pull_merged(repository, *number, rev, head_branch.as_deref());
                Ok(())
            }
            Task::TagReleased {
                repository,
                tag,
                rev,
            } => {
                self.on_tag_released(repository, tag, rev);
                Ok(())
            }
        }
    }

    fn directives_target<'b>(&'b self, fallback: &'b Repository) -> &'b Repository {
        self.checks.directives_repo.as_ref().unwrap_or(fallback)
    }

    /// On a merged PR, find answering works (never standing directives or PR-body reference mentions)
    /// that match this PR by URL/reference or branch+repo, and record `directives.mark merged`.
    fn on_pull_merged(
        &self,
        repository: &Repository,
        number: u64,
        rev: &str,
        head_branch: Option<&str>,
    ) {
        let target_repo = self.directives_target(repository);
        let works_doc = match self.gate.call_system(
            target_repo,
            "works.list",
            json_map(json!({"all": true})),
            None,
        ) {
            Ok(doc) => doc,
            Err(err) => {
                log(repository, &json!({"pullMerged": number, "error": err}));
                return;
            }
        };
        let skip_directives = self.non_mergeable_directives(target_repo);
        let repo_lower = repository.to_string().to_ascii_lowercase();
        let target_repo_lower = target_repo.to_string().to_ascii_lowercase();
        let pr_url_needle = format!("{repo_lower}/pull/{number}");
        let pr_short_needle = format!("{repo_lower}#{number}");
        let mut matched_directives = BTreeSet::new();

        for work in works_doc["data"]["works"].as_array().into_iter().flatten() {
            let linked_directives: Vec<&str> = work["directives"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|id| !skip_directives.contains(*id))
                .collect();
            if linked_directives.is_empty() {
                continue;
            }
            if work_matches_merged_pr(
                work,
                &repo_lower,
                &target_repo_lower,
                &pr_url_needle,
                &pr_short_needle,
                head_branch,
            ) {
                for directive in linked_directives {
                    matched_directives.insert(directive.to_string());
                }
            }
        }

        for directive in matched_directives {
            let key = format!("webhook:pr-merged:{repo_lower}:{number}:{rev}:{directive}");
            let input = json_map(json!({
                "directive": directive,
                "mark": "merged",
                "pr": number,
                "rev": rev,
                "releaseRepo": repository.to_string(),
                "actor": "canon-server",
                "session": "canon-server-webhook",
            }));
            match self
                .gate
                .call_system(target_repo, "directives.mark", input, Some(&key))
            {
                Ok(doc) => log(
                    repository,
                    &json!({"directiveMerged": directive, "pr": number, "rev": rev, "ok": doc["ok"]}),
                ),
                Err(err) => log(
                    repository,
                    &json!({"directiveMerged": directive, "pr": number, "error": err}),
                ),
            }
        }
    }

    /// On a pushed release tag, advance actionable directives currently in `merged` state for
    /// `repository` to `released` (never `deployed`).
    fn on_tag_released(&self, repository: &Repository, tag: &str, rev: &str) {
        let target_repo = self.directives_target(repository);
        let list_doc = match self.gate.call_system(
            target_repo,
            "directives.list",
            json_map(
                json!({"all": true, "directiveState": "merged", "directiveKind": "actionable"}),
            ),
            None,
        ) {
            Ok(doc) => doc,
            Err(err) => {
                log(repository, &json!({"tagReleased": tag, "error": err}));
                return;
            }
        };
        let repo_lower = repository.to_string().to_ascii_lowercase();
        let target_repo_lower = target_repo.to_string().to_ascii_lowercase();
        for row in list_doc["data"]["directives"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(directive) = row["directive"].as_str() else {
                continue;
            };
            if !directive_matches_release_repo(row, &repo_lower, &target_repo_lower) {
                continue;
            }
            let key = format!("webhook:tag-released:{repo_lower}:{tag}:{rev}:{directive}");
            let input = json_map(json!({
                "directive": directive,
                "mark": "released",
                "tag": tag,
                "rev": rev,
                "releaseRepo": repository.to_string(),
                "actor": "canon-server",
                "session": "canon-server-webhook",
            }));
            match self
                .gate
                .call_system(target_repo, "directives.mark", input, Some(&key))
            {
                Ok(doc) => log(
                    repository,
                    &json!({"directiveReleased": directive, "tag": tag, "rev": rev, "ok": doc["ok"]}),
                ),
                Err(err) => log(
                    repository,
                    &json!({"directiveReleased": directive, "tag": tag, "error": err}),
                ),
            }
        }
    }

    fn non_mergeable_directives(&self, target_repo: &Repository) -> BTreeSet<String> {
        let Ok(doc) = self.gate.call_system(
            target_repo,
            "directives.list",
            json_map(json!({"all": true})),
            None,
        ) else {
            return BTreeSet::new();
        };
        doc["data"]["directives"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| directive_should_skip_merge(row))
            .filter_map(|row| row["directive"].as_str())
            .map(ToString::to_string)
            .collect()
    }

    fn pulls(&self, repository: &Repository, which: impl Fn(&Pull) -> bool) -> Vec<Task> {
        self.known
            .get(repository)
            .into_iter()
            .flat_map(|known| &known.pulls)
            .filter(|(_, pull)| which(pull))
            .map(|(number, _)| Task::Pull(repository.clone(), *number))
            .collect()
    }

    /// Read the open pull requests, and look at those that are news here.
    fn read(&mut self, repository: &Repository) -> Result<(), Trouble> {
        let open = self.checks.app.open_pulls(repository)?;
        let now = self.checks.app.now();
        let known = self.known.entry(repository.clone()).or_default();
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
        known.tidy();
        known.read = Some(now);
        if all {
            known.afresh = Some(now);
        }
        log(
            repository,
            &json!({"open": known.pulls.len(), "toJudge": news.len()}),
        );
        self.checks.add(news, Duration::ZERO, false);
        Ok(())
    }

    /// Why the commit is not here, `None` when it is.
    fn missing(&self, repository: &Repository, sha: &str) -> Option<String> {
        match self.checks.code.ensure(repository, sha) {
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
        self.checks
            .code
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
        let read = self.checks.records.read(repository, head, &mut |folder| {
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
        &mut self,
        repository: &Repository,
        number: u64,
        again: &mut bool,
    ) -> Result<(), Trouble> {
        let Head {
            sha: head, base, ..
        } = match self.checks.app.pull(repository, number) {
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
        let known = self.known.entry(repository.clone()).or_default();
        let before = known.pulls.insert(
            number,
            Pull {
                head: head.clone(),
                base: base.clone(),
                judged: None,
            },
        );
        if let Some(before) = before.filter(|before| before.head != head) {
            self.parted(repository, number, &before.head);
        }
        // the gate fetches the head, and calls one it cannot get unverifiable
        let answer = self.range(repository, &base, &head).and_then(|range| {
            self.gate
                .judge(repository, question(repository, number, &head, range))
        });
        let judged = Judged::read(answer.as_ref().ok(), &head);
        let is_open = judged.verdict == Verdict::Unverifiable;
        let known = self.known.entry(repository.clone()).or_default();
        if let Some(pull) = known.pulls.get_mut(&number) {
            pull.judged = Some(judged);
        }
        self.post(repository, &head, *again)?;
        // what is asked again from here on is no new run
        *again = false;
        if is_open {
            // what is posted says so; ask again, because the answer may be there later
            let why = answer.err().unwrap_or_else(|| "unverifiable".to_string());
            return Err(Trouble::Unreachable(format!(
                "pull request {number} is not judged: {why}"
            )));
        }
        Ok(())
    }

    /// The pull request is not open any more.
    fn gone(&mut self, repository: &Repository, number: u64) -> Result<(), Trouble> {
        let known = self.known.entry(repository.clone()).or_default();
        if let Some(pull) = known.pulls.remove(&number) {
            self.parted(repository, number, &pull.head);
        }
        Ok(())
    }

    /// The pull request `number` left the commit `head`: what is posted there is now of the others alone.
    fn parted(&mut self, repository: &Repository, number: u64, head: &str) {
        let known = self.known.entry(repository.clone()).or_default();
        let others = known.beside(number, head);
        known.tidy();
        self.checks.add(
            others
                .into_iter()
                .map(|other| Task::Pull(repository.clone(), other)),
            Duration::ZERO,
            false,
        );
    }

    /// Post the verdict on `head`. A check run is of a commit, so pull requests with the same head share one: it is the
    /// worst of their verdicts, and there is none before each has its own.
    fn post(&mut self, repository: &Repository, head: &str, again: bool) -> Result<(), Trouble> {
        let known = self.known.entry(repository.clone()).or_default();
        let mut judged = Vec::new();
        let mut open = Vec::new();
        for (number, pull) in known.pulls.iter().filter(|(_, pull)| pull.head == head) {
            match &pull.judged {
                Some(answer) => judged.push((*number, answer)),
                None => open.push(Task::Pull(repository.clone(), *number)),
            }
        }
        if !open.is_empty() {
            self.checks.add(open, Duration::ZERO, again);
            return Ok(());
        }
        let run = check_run(&self.checks.url, repository, head, &judged);
        let mark = run["external_id"].as_str().unwrap_or_default().to_string();
        let app = &self.checks.app;
        let there = match known.posted.get(head) {
            Some(posted) => Some(posted.clone()),
            None => app.check_run(repository, head, NAME)?,
        };
        if let Some(there) = there.as_ref().filter(|there| !again && there.mark == mark) {
            known.posted.insert(head.to_string(), there.clone());
            return Ok(());
        }
        // GitHub may take the run and its answer be lost: until it says so, what it has is not known
        known.posted.remove(head);
        if let Some(at) = self.posted_at {
            std::thread::sleep(BETWEEN_POSTS.saturating_sub(at.elapsed()));
        }
        self.posted_at = Some(Instant::now());
        // asked for again, GitHub expects a new run; else the old verdict goes with its run
        let replaces = there.filter(|_| !again).map(|there| there.id);
        let id = app.post_check_run(repository, replaces, &run)?;
        log(
            repository,
            &json!({"commit": head, "conclusion": run["conclusion"], "pullRequests": judged.iter().map(|(number, _)| number).collect::<Vec<_>>()}),
        );
        known.posted.insert(head.to_string(), Posted { id, mark });
        Ok(())
    }
}

/// The input of `gate.check` for the pull request `number` of `repository` at `head`; `range` names its files.
fn question(
    repository: &Repository,
    number: u64,
    head: &str,
    range: Option<String>,
) -> Map<String, Value> {
    let mut input = Map::from_iter([
        (
            "pullRequest".to_string(),
            json!(format!("{repository}#{number}")),
        ),
        ("rev".to_string(), json!(head)),
    ]);
    input.extend(range.map(|range| ("diff".to_string(), json!(range))));
    input
}

/// What the gate says of a pull request, the one that decides over the others last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    None,
    Pass,
    Unverifiable,
    Fail,
}

/// The part of the gate's answer GitHub may be told.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Judged {
    verdict: Verdict,
    changes: BTreeSet<String>,
    /// The scenarios something is held against.
    scenarios: BTreeSet<String>,
    /// The incomplete workflow steps (`<change>: <workflow> / <step>`) something is held against.
    workflows: BTreeSet<String>,
    /// Other safe rule identifiers (`<change>: <rule>` or `<rule>`) for violations outside scenarios and workflows.
    other_rules: BTreeSet<String>,
    problems: usize,
    /// The workflow triggers the pull request raises and has no open change for.
    triggers: BTreeSet<String>,
    /// Of each workflow trigger that not every linked change was asked for, who was and who was not.
    claims: BTreeSet<String>,
    /// The links of this number to another repository, `<change>: <owner>/<name>#<number>`: the repository may have been
    /// renamed, and its old links would then be missing without a word.
    not_counted: BTreeSet<String>,
}

impl Judged {
    /// The answer of `gate.check` for the commit `head`. Whatever does not read as an answer about that commit is
    /// unverifiable, so that no broken answer is ever green.
    fn read(answer: Option<&Value>, head: &str) -> Judged {
        let mut judged = Judged {
            verdict: Verdict::Unverifiable,
            changes: BTreeSet::new(),
            scenarios: BTreeSet::new(),
            workflows: BTreeSet::new(),
            other_rules: BTreeSet::new(),
            problems: 0,
            triggers: BTreeSet::new(),
            claims: BTreeSet::new(),
            not_counted: BTreeSet::new(),
        };
        let Some(data) = answer.and_then(|answer| answer.get("data")) else {
            return judged;
        };
        judged.changes = data["pullRequest"]["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            // nothing but a name gets out
            .filter(|name| ChangeId::parse(*name).is_ok())
            .map(str::to_string)
            .collect();
        judged.not_counted = data["pullRequest"]["notCounted"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|link| {
                let change = ChangeId::parse(link["change"].as_str()?).ok()?;
                let (elsewhere, number) = pull_of(link["url"].as_str()?)?;
                Some(format!("{}: {elsewhere}#{number}", change.as_str()))
            })
            .collect();
        let violations = data["violations"].as_array().map_or(&[][..], Vec::as_slice);
        judged.problems = violations.len();
        judged.scenarios = violations
            .iter()
            .filter_map(|violation| violation["subject"].as_str())
            .filter(|subject| ScenarioId::parse(*subject).is_ok())
            .map(str::to_string)
            .collect();
        judged.workflows = violations
            .iter()
            .filter_map(|violation| violation["subject"].as_str())
            .filter_map(parse_workflow_step)
            .collect();
        judged.triggers = violations
            .iter()
            .filter_map(|violation| violation["subject"].as_str()?.strip_prefix(TRIGGER))
            .filter(|id| is_trigger_id(id))
            .map(str::to_string)
            .collect();
        judged.other_rules = violations.iter().filter_map(other_rule_item).collect();
        judged.claims = data["triggerClaims"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(claim_line)
            .collect();
        judged.verdict = match data["verdict"].as_str() {
            Some("none") => Verdict::None,
            Some("fail") => Verdict::Fail,
            Some("pass") if data["commit"] == head => Verdict::Pass,
            _ => Verdict::Unverifiable,
        };
        judged
    }
}

fn is_trigger_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Parse a `workflow <change>:<workflow>:<step>` violation subject into a safe identifier-only label.
fn parse_workflow_step(subject: &str) -> Option<String> {
    let rest = subject.strip_prefix(WORKFLOW_STEP)?;
    let mut parts = rest.split(':');
    let change = parts.next()?;
    let workflow = parts.next()?;
    let step = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if ChangeId::parse(change).is_err() {
        return None;
    }
    if workflow.is_empty()
        || !workflow.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.' | b'@')
        })
    {
        return None;
    }
    if step.is_empty()
        || !step
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(format!("{change}: {workflow} / {step}"))
}

/// Safe rule-identifier label for a violation that is not a scenario, workflow trigger, or workflow step.
fn other_rule_item(violation: &Value) -> Option<String> {
    let subject = violation["subject"].as_str();
    if let Some(sub) = subject
        && (ScenarioId::parse(sub).is_ok()
            || sub.strip_prefix(TRIGGER).is_some_and(is_trigger_id)
            || parse_workflow_step(sub).is_some())
    {
        return None;
    }
    let rule = violation["rule"].as_str().filter(|id| is_trigger_id(id))?;
    if let Some(sub) = subject
        && ChangeId::parse(sub).is_ok()
    {
        return Some(format!("{sub}: {rule}"));
    }
    Some(rule.to_string())
}

/// What the summary says of one of the answer's `triggerClaims`, of nothing but names.
fn claim_line(claim: &Value) -> Option<String> {
    let trigger = claim["trigger"].as_str().filter(|id| is_trigger_id(id))?;
    let named = |changes: &Value| {
        let mut names = changes
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| ChangeId::parse(*name).is_ok());
        let listed: Vec<String> = names
            .by_ref()
            .take(NAMES)
            .map(|name| format!("`{name}`"))
            .collect();
        let mut said = listed.join(", ");
        let more = names.count();
        if more > 0 {
            said.push_str(&format!(", and {more} more"));
        }
        (!listed.is_empty()).then_some(said)
    };
    let mut line = format!("`{trigger}`: asked of {}", named(&claim["asked"])?);
    if let Some(not_asked) = named(&claim["notAsked"]) {
        line.push_str(&format!(
            "; not of {not_asked}, whose `touches` names none of the files that raised it"
        ));
    }
    if let Some(before) = named(&claim["answeredBefore"]) {
        line.push_str(&format!(
            "; answer older than the files, so `touches` not counted: {before}"
        ));
    }
    if let Some(undated) = named(&claim["undated"]) {
        line.push_str(&format!(
            "; dates could not be read, so `touches` not counted: {undated}"
        ));
    }
    Some(line)
}

fn count(number: usize, one: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {one}{plural}")
}

/// The check run GitHub is sent for the pull requests `judged` at `head`. Its `external_id` is a digest of the rest, by
/// which a run is known again.
fn check_run(url: &str, repository: &Repository, head: &str, judged: &[(u64, &Judged)]) -> Value {
    let verdict = judged
        .iter()
        .map(|(_, judged)| judged.verdict)
        .max()
        .unwrap_or(Verdict::Unverifiable);
    let changes: BTreeSet<&str> = judged
        .iter()
        .flat_map(|(_, judged)| &judged.changes)
        .map(String::as_str)
        .collect();
    let problems: usize = judged.iter().map(|(_, judged)| judged.problems).sum();
    let triggers: usize = judged.iter().map(|(_, judged)| judged.triggers.len()).sum();
    let (conclusion, title) = match verdict {
        Verdict::Pass => (
            "success",
            format!("Pass: {} judged", count(changes.len(), "change")),
        ),
        Verdict::Fail if triggers > 0 && triggers == problems => (
            "failure",
            format!(
                "Fail: no open change is linked for {}",
                count(triggers, "workflow trigger")
            ),
        ),
        Verdict::Fail => (
            "failure",
            format!(
                "Fail: {} in {}",
                count(problems, "problem"),
                count(changes.len(), "change")
            ),
        ),
        Verdict::Unverifiable => (
            "action_required",
            "Unverifiable: the commit or the records could not be read".to_string(),
        ),
        Verdict::None => (
            "success",
            if judged
                .iter()
                .all(|(_, judged)| judged.not_counted.is_empty())
            {
                "Nothing judged: no change is linked".to_string()
            } else {
                "Nothing judged: the links are of another repository".to_string()
            },
        ),
    };
    let page = format!("{url}/web/{repository}");
    let change_page = |change: &str| format!("{page}/changes/{change}");
    let mut summary = String::new();
    for (number, judged) in judged {
        summary.push_str(&section(*number, judged, &change_page));
    }
    if summary.len() > SUMMARY {
        let end = summary[..summary.floor_char_boundary(SUMMARY)]
            .rfind('\n')
            .unwrap_or_default();
        summary.truncate(end);
    }
    let details = match changes.iter().next() {
        Some(change) if changes.len() == 1 => change_page(change),
        _ => page,
    };
    let mark = ring::digest::digest(
        &ring::digest::SHA256,
        format!("{conclusion}\n{title}\n{details}\n{summary}").as_bytes(),
    );
    let mark: String = mark
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    json!({
        "name": NAME,
        "head_sha": head,
        "status": "completed",
        "conclusion": conclusion,
        "external_id": mark,
        "details_url": details,
        "output": {"title": title, "summary": summary},
    })
}

/// What the summary says of one pull request.
fn section(number: u64, judged: &Judged, page: &dyn Fn(&str) -> String) -> String {
    let mut text = format!("**Pull request #{number}**: ");
    text.push_str(match judged.verdict {
        Verdict::Pass => "nothing is held against the linked changes.\n",
        Verdict::Fail if judged.triggers.is_empty() => {
            "the server's page of each change says what is missing.\n"
        }
        Verdict::Fail => {
            "its files raise the workflow triggers below, and no open change is linked. `canon changes link <change> --url <address of this pull request>` links the one that answers them, and the check runs again.\n"
        }
        Verdict::Unverifiable => {
            "nothing is said of the changes. The server asks again by itself; a record that does not read needs a person.\n"
        }
        Verdict::None => {
            "nothing was judged. `canon changes link <change> <address of this pull request>` links a change, and the check runs again.\n"
        }
    });
    list(&mut text, "Changes", &judged.changes, |change| {
        format!("[`{change}`]({})", page(change))
    });
    list(
        &mut text,
        "Scenarios with a problem",
        &judged.scenarios,
        |scenario| format!("`{scenario}`"),
    );
    list(
        &mut text,
        "Workflow steps with a problem",
        &judged.workflows,
        |step| format!("`{step}`"),
    );
    list(
        &mut text,
        "Other rules with a problem",
        &judged.other_rules,
        |rule| format!("`{rule}`"),
    );
    list(
        &mut text,
        "Workflow triggers no open change answers",
        &judged.triggers,
        |trigger| format!("`{trigger}`"),
    );
    list(
        &mut text,
        "Workflow triggers asked by the `touches` of the briefs",
        &judged.claims,
        str::to_string,
    );
    list(
        &mut text,
        "Links not counted, because they are of another repository (after a rename, link the change again)",
        &judged.not_counted,
        |link| format!("`{link}`"),
    );
    text.push('\n');
    text
}

fn list(text: &mut String, title: &str, names: &BTreeSet<String>, item: impl Fn(&str) -> String) {
    if names.is_empty() {
        return;
    }
    text.push_str(&format!("\n{title}:\n"));
    for name in names.iter().take(NAMES) {
        text.push_str(&format!("- {}\n", item(name)));
    }
    if names.len() > NAMES {
        text.push_str(&format!("- and {} more\n", names.len() - NAMES));
    }
}

/// The task of a push from `from` to `to`, or of a check asked for `to`; `None` when `to` is no commit.
pub fn commit_task(repository: &Repository, from: &str, to: &str) -> Option<Task> {
    let is_commit = is_sha(to) && to.bytes().any(|byte| byte != b'0');
    is_commit.then(|| Task::Commit {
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
    let is_commit = is_sha(rev) && rev.bytes().any(|byte| byte != b'0');
    is_commit.then(|| Task::PullMerged {
        repository: repository.clone(),
        number,
        rev: rev.to_string(),
        head_branch,
    })
}

/// The task of a pushed tag; `None` when `tag` is empty or `rev` is no commit (deleted tag).
pub fn tag_released_task(repository: &Repository, tag: &str, rev: &str) -> Option<Task> {
    let is_commit = is_sha(rev) && rev.bytes().any(|byte| byte != b'0');
    (!tag.trim().is_empty() && is_commit).then(|| Task::TagReleased {
        repository: repository.clone(),
        tag: tag.to_string(),
        rev: rev.to_string(),
    })
}

fn json_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn contains_pr_ref(haystack_lower: &str, needle_lower: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = haystack_lower[start..].find(needle_lower) {
        let end = start + offset + needle_lower.len();
        let next_is_digit = haystack_lower
            .as_bytes()
            .get(end)
            .is_some_and(u8::is_ascii_digit);
        if !next_is_digit {
            return true;
        }
        start += offset + needle_lower.len();
    }
    false
}

fn directive_should_skip_merge(row: &Value) -> bool {
    if row["directiveKind"].as_str() == Some("standing") {
        return true;
    }
    matches!(
        row["state"].as_str(),
        Some("released" | "deployed" | "done" | "answered" | "dropped" | "superseded" | "nothing")
    )
}

fn work_matches_merged_pr(
    work: &Value,
    repo_lower: &str,
    target_repo_lower: &str,
    pr_url_needle: &str,
    pr_short_needle: &str,
    head_branch: Option<&str>,
) -> bool {
    let mentions_pr = work["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|s| {
            let lower = s.to_ascii_lowercase();
            contains_pr_ref(&lower, pr_url_needle) || contains_pr_ref(&lower, pr_short_needle)
        });
    if mentions_pr {
        return true;
    }
    let Some(branch) = head_branch.filter(|b| !b.is_empty()) else {
        return false;
    };
    let branch_matches = work["branches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|b| b == branch);
    if !branch_matches {
        return false;
    }
    let for_repos: Vec<&str> = work["forRepositories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !for_repos.is_empty() {
        return for_repos.iter().any(|r| r.eq_ignore_ascii_case(repo_lower));
    }
    let work_repo = work["repository"].as_str().unwrap_or(target_repo_lower);
    work_repo.eq_ignore_ascii_case(repo_lower)
}

fn directive_matches_release_repo(row: &Value, repo_lower: &str, target_repo_lower: &str) -> bool {
    if let Some(merged_repo) = row["merged"]["repository"].as_str() {
        return merged_repo.eq_ignore_ascii_case(repo_lower);
    }
    row["works"].as_array().into_iter().flatten().any(|work| {
        let work_repo = work["repository"].as_str().unwrap_or(target_repo_lower);
        work_repo.eq_ignore_ascii_case(repo_lower)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "ce587453ced02b1526dfb4cb910479d431683101";

    fn repository() -> Repository {
        Repository::parse("acme/widget").unwrap()
    }

    fn answer(verdict: &str, commit: &str) -> Value {
        json!({"ok": verdict == "pass", "data": {"verdict": verdict, "commit": commit,
        "pullRequest": {"number": 7, "changes": ["add-cart"], "notCounted": [
            {"change": "old-cart", "url": "https://github.com/acme/former/pull/7"},
            {"change": "old-cart", "url": "https://github.com/private words/x/pull/7"},
        ]},
        "violations": [
            {"class": "stale", "subject": "cart.add.01", "message": "private words", "line": "private words"},
            {"class": "open-blocker", "subject": "private subject", "message": "private words", "line": "x"},
        ]}})
    }

    #[test]
    fn an_answer_that_is_not_about_the_head_is_never_green() {
        let verdict = |answer: Option<&Value>| Judged::read(answer, HEAD).verdict;
        assert_eq!(verdict(Some(&answer("pass", HEAD))), Verdict::Pass);
        let other = "0".repeat(40);
        for broken in [
            answer("pass", &other),
            answer("maybe", HEAD),
            json!({"ok": false}),
        ] {
            assert_eq!(verdict(Some(&broken)), Verdict::Unverifiable, "{broken}");
        }
        assert_eq!(verdict(None), Verdict::Unverifiable);
    }

    #[test]
    fn an_unverifiable_commit_cannot_be_merged_and_an_unlinked_one_can() {
        let conclusion = |verdict: &str| {
            let judged = Judged::read(Some(&answer(verdict, HEAD)), HEAD);
            check_run(
                "https://canon.example",
                &repository(),
                HEAD,
                &[(7, &judged)],
            )["conclusion"]
                .clone()
        };
        assert_eq!(conclusion("unverifiable"), "action_required");
        assert_eq!(conclusion("none"), "success");
    }

    #[test]
    fn server_github_01_a_check_run_holds_names_and_no_text_of_a_record() {
        let judged = Judged::read(Some(&answer("fail", HEAD)), HEAD);
        let run = check_run(
            "https://canon.example",
            &repository(),
            HEAD,
            &[(7, &judged)],
        );
        let text = run.to_string();
        assert!(!text.contains("private"), "{text}");
        assert!(
            text.contains("add-cart")
                && text.contains("cart.add.01")
                && text.contains("`old-cart: acme/former#7`"),
            "{text}"
        );
        assert_eq!(run["output"]["title"], "Fail: 2 problems in 1 change");
        assert_eq!(
            run["details_url"],
            "https://canon.example/web/acme/widget/changes/add-cart"
        );
    }

    #[test]
    fn server_github_02_check_run_lists_workflow_steps_and_rules_without_leaking_text() {
        let answer = json!({"ok": true, "data": {
            "verdict": "fail",
            "commit": HEAD,
            "pullRequest": {"number": 7, "changes": ["add-cart"]},
            "violations": [
                {
                    "rule": "workflow-trigger",
                    "subject": "workflow add-cart:cold-review@1.1.0:cold-review",
                    "message": "private workflow detail"
                },
                {
                    "rule": "brief-approval",
                    "subject": "add-cart",
                    "message": "private brief text"
                },
                {
                    "rule": "workflow-trigger",
                    "subject": "workflow bad change:private words:step",
                    "message": "private bad subject"
                }
            ]
        }});
        let judged = Judged::read(Some(&answer), HEAD);
        let run = check_run(
            "https://canon.example",
            &repository(),
            HEAD,
            &[(7, &judged)],
        );
        let summary = run["output"]["summary"].as_str().unwrap_or("");
        assert!(!summary.contains("private"), "{summary}");
        assert!(
            summary.contains(
                "Workflow steps with a problem:\n- `add-cart: cold-review@1.1.0 / cold-review`"
            ),
            "{summary}"
        );
        assert!(
            summary.contains("Other rules with a problem:\n- `add-cart: brief-approval`"),
            "{summary}"
        );
    }

    #[test]
    fn two_pull_requests_with_one_head_get_the_worse_verdict() {
        let pass = Judged::read(Some(&answer("pass", HEAD)), HEAD);
        let fail = Judged::read(Some(&answer("fail", HEAD)), HEAD);
        let run = check_run(
            "https://canon.example",
            &repository(),
            HEAD,
            &[(7, &fail), (8, &pass)],
        );
        assert_eq!(run["conclusion"], "failure");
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
    fn a_link_names_a_repository_and_a_pull_request() {
        let widget = Some((repository(), 57));
        for url in [
            "https://github.com/Acme/widget/pull/57",
            "https://github.com/acme/widget/pull/57/files",
            "https://github.com/acme/widget/pull/57#discussion",
        ] {
            assert_eq!(pull_of(url), widget, "{url}");
        }
        assert_eq!(pull_of("https://github.com/acme/widget/issues/57"), None);
    }

    #[test]
    fn gate_claims_09_a_long_list_of_names_says_how_many_it_leaves_out() {
        let names: Vec<String> = (0..NAMES + 2).map(|n| format!("change-{n}")).collect();
        let claim = json!({"trigger": "ui", "asked": ["a"], "notAsked": names, "undated": ["b"]});
        let said = claim_line(&claim).unwrap();
        assert!(said.contains("`change-49`, and 2 more, whose"), "{said}");
        assert!(
            said.ends_with("dates could not be read, so `touches` not counted: `b`"),
            "{said}"
        );
    }

    #[test]
    fn work_matches_merged_pr_by_url_short_ref_or_branch_and_repo() {
        let work_url = json!({
            "results": ["code: https://github.com/acme/widget/pull/42"],
            "branches": [],
            "forRepositories": ["acme/widget"]
        });
        assert!(work_matches_merged_pr(
            &work_url,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/42",
            "acme/widget#42",
            None
        ));
        // Digit boundary: PR #4 must not match #42 or /pull/42.
        assert!(!work_matches_merged_pr(
            &work_url,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/4",
            "acme/widget#4",
            None
        ));

        let work_short = json!({
            "results": ["code: acme/widget#42 (merged)"],
            "branches": []
        });
        assert!(work_matches_merged_pr(
            &work_short,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/42",
            "acme/widget#42",
            None
        ));
        assert!(!work_matches_merged_pr(
            &work_short,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/4",
            "acme/widget#4",
            None
        ));

        let work_branch = json!({
            "results": [],
            "branches": ["feat/checkout"],
            "forRepositories": ["acme/widget"]
        });
        assert!(work_matches_merged_pr(
            &work_branch,
            "acme/widget",
            "acme/hub",
            "acme/widget/pull/42",
            "acme/widget#42",
            Some("feat/checkout")
        ));
        assert!(!work_matches_merged_pr(
            &work_branch,
            "acme/other",
            "acme/hub",
            "acme/other/pull/42",
            "acme/other#42",
            Some("feat/checkout")
        ));

        // Same-repo work omits `repository` and `forRepositories`: falls back to target_repo.
        let work_same_repo = json!({
            "results": [],
            "branches": ["feat/same-repo"]
        });
        assert!(work_matches_merged_pr(
            &work_same_repo,
            "acme/widget",
            "acme/widget",
            "acme/widget/pull/99",
            "acme/widget#99",
            Some("feat/same-repo")
        ));
    }

    #[test]
    fn directive_matches_release_repo_by_merged_or_work_repo_with_target_fallback() {
        let with_merged = json!({
            "directive": "d-1",
            "merged": {"pr": 42, "commit": HEAD, "repository": "Acme/Widget"}
        });
        assert!(directive_matches_release_repo(
            &with_merged,
            "acme/widget",
            "acme/hub"
        ));
        assert!(!directive_matches_release_repo(
            &with_merged,
            "acme/other",
            "acme/hub"
        ));

        let with_work = json!({
            "directive": "d-2",
            "works": [{"id": "w1", "repository": "acme/widget"}]
        });
        assert!(directive_matches_release_repo(
            &with_work,
            "acme/widget",
            "acme/hub"
        ));
        assert!(!directive_matches_release_repo(
            &with_work,
            "acme/other",
            "acme/hub"
        ));

        // Same-repo work omits `repository` and falls back to target_repo.
        let with_same_repo_work = json!({
            "directive": "d-3",
            "works": [{"id": "w2"}]
        });
        assert!(directive_matches_release_repo(
            &with_same_repo_work,
            "acme/widget",
            "acme/widget"
        ));
        assert!(!directive_matches_release_repo(
            &with_same_repo_work,
            "acme/other",
            "acme/widget"
        ));
    }

    #[test]
    fn directive_should_skip_merge_guards_standing_and_released_states() {
        assert!(directive_should_skip_merge(&json!({
            "directive": "d-standing",
            "directiveKind": "standing",
            "state": "registered"
        })));
        assert!(directive_should_skip_merge(&json!({
            "directive": "d-released",
            "directiveKind": "actionable",
            "state": "released"
        })));
        assert!(directive_should_skip_merge(&json!({
            "directive": "d-done",
            "directiveKind": "actionable",
            "state": "done"
        })));
        assert!(!directive_should_skip_merge(&json!({
            "directive": "d-open",
            "directiveKind": "actionable",
            "state": "open"
        })));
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
