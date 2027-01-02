//! The one address of the server that GitHub calls.
//!
//! The body is read up to GitHub's own limit and its signature checked before anything in it is looked at. An answer only
//! says that the news was taken: what follows from it is the work of [`crate::checks`], in the background, because GitHub
//! gives up after 10 seconds. News of an account that is not in the settings, or of a repository the server does not hold,
//! is dropped: the app is public on GitHub, so anyone can install it.

use std::collections::{HashSet, VecDeque};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ring::hmac;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::json;

use crate::checks::{
    Checks, Task, commit_task, is_commit, log, pull_merged_task, tag_released_task,
};
use crate::github::App;
use crate::run::{Body, Hook, Repository, WebResponse};

/// GitHub sends no larger body (<https://docs.github.com/en/webhooks/webhook-events-and-payloads#payload-cap>).
const LIMIT: u64 = 25 * 1024 * 1024;
/// Below this, GitHub's merge queue pushes the commit it merges a pull request by, and waits for the required checks on
/// that commit
/// (<https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue>).
/// The `push` is the news of it: the `merge_group` event needs a permission the app does not have.
///
/// The repository's rule `Only merge non-failing pull requests` has to be on, since a group's commit is named after its last
/// pull request only. Each pull request ahead of that one has a commit and a check of its own, and with the rule off the queue
/// merges the group although one of those failed.
const QUEUE: &str = "refs/heads/gh-readonly-queue/";
/// The account GitHub's merge queue pushes its branches as. Whoever may write can push such a branch with any commit on it,
/// which would then get the check of a pull request it is not. No user's name holds brackets, so a push of this sender is
/// GitHub's own.
const QUEUE_PUSHER: &str = "github-merge-queue[bot]";
/// How many bodies are read at once: a caller who cannot sign can still send one.
const AT_ONCE: usize = 4;
/// How many deliveries are remembered.
const REMEMBERED: usize = 10_000;
/// The longest delivery id taken; GitHub's have 36 characters.
const LONGEST_ID: usize = 100;

/// The deliveries that were taken, the oldest first.
#[derive(Debug, Default)]
struct Seen {
    ids: HashSet<Arc<str>>,
    order: VecDeque<Arc<str>>,
}

impl Seen {
    /// Whether `id` is new; it is remembered then.
    fn take(&mut self, id: &str) -> bool {
        let id: Arc<str> = id.into();
        if !self.ids.insert(Arc::clone(&id)) {
            return false;
        }
        self.order.push_back(id);
        if self.order.len() > REMEMBERED
            && let Some(oldest) = self.order.pop_front()
        {
            self.ids.remove(&oldest);
        }
        true
    }
}

/// The receiver of GitHub's news.
#[derive(Debug)]
pub struct Webhook {
    path: String,
    app: Arc<App>,
    checks: Arc<Checks>,
    seen: Mutex<Seen>,
    reading: AtomicUsize,
}

/// One of the places where a body may be read, given back when it is dropped.
struct Reading<'a>(&'a AtomicUsize);

impl<'a> Reading<'a> {
    fn begin(count: &'a AtomicUsize) -> Option<Reading<'a>> {
        let place = Reading(count);
        (count.fetch_add(1, Ordering::AcqRel) < AT_ONCE).then_some(place)
    }
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The parts of a payload that say what to look at.
#[derive(Deserialize)]
struct Payload {
    #[serde(default)]
    action: String,
    repository: Option<Named>,
    /// Of a push.
    #[serde(rename = "ref", default)]
    git_ref: String,
    #[serde(default)]
    before: String,
    #[serde(default)]
    after: String,
    pull_request: Option<Numbered>,
    /// Who pushed.
    sender: Option<Account>,
    /// What an `edited` pull request had before.
    changes: Option<Changes>,
    check_suite: Option<Suite>,
}

impl Payload {
    /// Whether the pull request goes into another branch now: the files it is judged by are others then.
    fn has_new_base(&self) -> bool {
        self.changes
            .as_ref()
            .is_some_and(|before| before.base.is_some())
    }
}

#[derive(Deserialize)]
struct Changes {
    base: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Deserialize)]
struct Named {
    full_name: String,
}

#[derive(Deserialize)]
struct HeadRef {
    #[serde(rename = "ref", default)]
    git_ref: String,
    /// Absent when the fork it came from is gone.
    #[serde(default)]
    repo: Option<Named>,
}

#[derive(Deserialize)]
struct Numbered {
    number: u64,
    #[serde(default)]
    merged: bool,
    #[serde(default)]
    merge_commit_sha: Option<String>,
    #[serde(default)]
    head: Option<HeadRef>,
}

#[derive(Deserialize)]
struct Suite {
    head_sha: String,
    /// Empty for a pull request from a fork.
    #[serde(default)]
    pull_requests: Vec<Numbered>,
}

impl Webhook {
    /// The receiver at `path`.
    pub fn new(path: &str, app: Arc<App>, checks: Arc<Checks>) -> Webhook {
        Webhook {
            path: path.to_string(),
            app,
            checks,
            seen: Mutex::default(),
            reading: AtomicUsize::new(0),
        }
    }

    fn receive(
        &self,
        headers: &[(String, String)],
        content_length: Option<u64>,
        body: &mut dyn Read,
    ) -> (u16, &'static str) {
        let header = |name: &str| {
            headers
                .iter()
                .find(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.trim())
        };
        let Some(signature) = header("X-Hub-Signature-256").and_then(signature) else {
            return (401, "the request has no signature");
        };
        if content_length.is_some_and(|length| length > LIMIT) {
            return (413, "the body is too large");
        }
        let secret = match self.app.webhook_secret() {
            Ok(secret) => secret,
            Err(trouble) => {
                eprintln!(
                    "{}",
                    json!({"event": "webhook", "error": trouble.to_string()})
                );
                return (503, "the server cannot check a signature now");
            }
        };
        let Some(_reading) = Reading::begin(&self.reading) else {
            return (503, "too many requests at once");
        };
        let mut bytes = Vec::new();
        if body.take(LIMIT + 1).read_to_end(&mut bytes).is_err() {
            return (400, "the body did not arrive");
        }
        if bytes.len() as u64 > LIMIT {
            return (413, "the body is too large");
        }
        // `verify` takes the same time wherever the two differ
        let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        if hmac::verify(&key, &bytes, &signature).is_err() {
            return (401, "the signature is not of this body");
        }
        let id = header("X-GitHub-Delivery").filter(|id| !id.is_empty() && id.len() <= LONGEST_ID);
        let (Some(id), Some(event)) = (id, header("X-GitHub-Event")) else {
            return (400, "the request names no delivery or no event");
        };
        if event == "ping" {
            return (200, "pong");
        }
        if !matches!(event, "push" | "pull_request" | "check_suite") {
            return (202, "ignored");
        }
        let Ok(payload) = serde_json::from_slice::<Payload>(&bytes) else {
            return (400, "the body is not an event");
        };
        self.take(id, event, &payload)
    }

    /// Hand a signed event over to the background.
    fn take(&self, id: &str, event: &str, payload: &Payload) -> (u16, &'static str) {
        let Some(repository) = payload
            .repository
            .as_ref()
            .and_then(|named| Repository::parse(&named.full_name).ok())
        else {
            return (202, "ignored");
        };
        match self.checks.holds(&repository) {
            Ok(true) => {}
            Ok(false) => return (202, "ignored"),
            Err(failure) => {
                eprintln!(
                    "{}",
                    json!({"event": "webhook", "error": failure.to_string()})
                );
                return (503, "the server cannot read its repositories now");
            }
        }
        let is_new = self
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(id);
        eprintln!(
            "{}",
            json!({"event": "webhook", "delivery": id, "kind": event, "action": payload.action, "repository": repository.to_string(), "new": is_new})
        );
        if !is_new {
            return (202, "taken before");
        }
        match payload.git_ref.strip_prefix(QUEUE) {
            Some(branch) if event == "push" => {
                self.queue_pushed(&repository, branch, payload);
            }
            _ => {
                let (tasks, again) = tasks(&repository, event, payload);
                self.checks.heard(&repository, tasks, again);
            }
        }
        (202, "taken")
    }

    /// The push of the merge queue's branch `branch`, named without [`QUEUE`].
    fn queue_pushed(&self, repository: &Repository, branch: &str, payload: &Payload) {
        let number = queued_pull(branch);
        // the branch is deleted: nothing waits for a check on its commit any more
        if !is_commit(&payload.after) {
            if let Some(number) = number {
                self.checks.unqueued(repository, number, &payload.before);
            }
            return;
        }
        let pusher = payload.sender.as_ref().map(|sender| sender.login.as_str());
        let why = match number {
            _ if pusher != Some(QUEUE_PUSHER) => "GitHub's merge queue did not push it",
            Some(number) => return self.checks.queued(repository, number, &payload.after),
            None => "its name says no pull request",
        };
        log(
            repository,
            &json!({"queueBranch": branch, "commit": payload.after, "notJudged": why}),
        );
    }
}

/// What `event` asks to look at, and whether a check is to be posted even when it says nothing new.
fn tasks(repository: &Repository, event: &str, payload: &Payload) -> (Vec<Task>, bool) {
    let pull = |numbered: &Numbered| Task::Pull(repository.clone(), numbered.number);
    let mut tasks = Vec::new();
    let mut again = false;
    match event {
        // a deleted branch goes to the commit of zeros, which is none
        "push" if payload.git_ref.starts_with("refs/heads/") => {
            tasks.extend(commit_task(repository, &payload.before, &payload.after));
        }
        "push" if payload.git_ref.starts_with("refs/tags/") => {
            if let Some(tag) = payload.git_ref.strip_prefix("refs/tags/") {
                tasks.extend(tag_released_task(repository, tag, &payload.after));
            }
        }
        "pull_request"
            if matches!(
                payload.action.as_str(),
                "opened" | "synchronize" | "reopened" | "closed"
            ) || payload.action == "edited" && payload.has_new_base() =>
        {
            tasks.extend(payload.pull_request.iter().map(pull));
            if payload.action == "closed"
                && let Some(pr) = payload.pull_request.as_ref().filter(|pr| pr.merged)
                && let Some(rev) = pr.merge_commit_sha.as_deref()
            {
                // the branch of a fork is not one of the repository, whatever its name says
                let is_own = |head: &&HeadRef| {
                    head.repo.as_ref().is_some_and(|named| {
                        Repository::parse(&named.full_name).is_ok_and(|named| named == *repository)
                    })
                };
                let head_branch = pr
                    .head
                    .as_ref()
                    .filter(is_own)
                    .map(|head| head.git_ref.clone())
                    .filter(|name| !name.is_empty());
                tasks.extend(pull_merged_task(repository, pr.number, rev, head_branch));
            }
        }
        "check_suite" if matches!(payload.action.as_str(), "requested" | "rerequested") => {
            again = payload.action == "rerequested";
            if let Some(suite) = &payload.check_suite {
                tasks.extend(suite.pull_requests.iter().map(pull));
                if tasks.is_empty() {
                    tasks.extend(commit_task(repository, &suite.head_sha, &suite.head_sha));
                }
            }
        }
        _ => {}
    }
    (tasks, again)
}

/// The number of the pull request in `<base>/pr-<number>-<sha>`, what the merge queue names a branch below [`QUEUE`].
/// `<base>` may hold slashes.
fn queued_pull(branch: &str) -> Option<u64> {
    let (_base, entry) = branch.rsplit_once('/')?;
    let (number, sha) = entry.strip_prefix("pr-")?.split_once('-')?;
    let is_named = !sha.is_empty() && sha.bytes().all(|byte| byte.is_ascii_hexdigit());
    number.parse().ok().filter(|_| is_named)
}

/// The bytes of `sha256=<64 hex characters>`.
fn signature(text: &str) -> Option<[u8; 32]> {
    let hex = text.strip_prefix("sha256=")?.as_bytes();
    let mut bytes = [0; 32];
    if hex.len() != 2 * bytes.len() {
        return None;
    }
    for (byte, pair) in bytes.iter_mut().zip(hex.as_chunks::<2>().0) {
        let digit = |at: usize| char::from(pair[at]).to_digit(16);
        *byte = u8::try_from(digit(0)? * 16 + digit(1)?).ok()?;
    }
    Some(bytes)
}

impl Hook for Webhook {
    fn path(&self) -> &str {
        &self.path
    }

    fn answer(
        &self,
        method: &str,
        headers: &[(String, String)],
        content_length: Option<u64>,
        body: &mut dyn Read,
    ) -> WebResponse {
        let mut answered = vec![("Content-Type", "application/json".to_string())];
        let (status, said) = if method == "POST" {
            self.receive(headers, content_length, body)
        } else {
            answered.push(("Allow", "POST".to_string()));
            (405, "only POST")
        };
        let key = if status < 400 { "result" } else { "error" };
        let body = json!({ key: said });
        WebResponse {
            status,
            headers: answered,
            body: Body::Bytes(body.to_string().into_bytes()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_of_the_merge_queue_names_its_pull_request() {
        let sha = "a".repeat(40);
        assert_eq!(queued_pull(&format!("main/pr-7-{sha}")), Some(7));
        assert_eq!(queued_pull(&format!("release/2.x/pr-12-{sha}")), Some(12));
        for other in [
            format!("pr-7-{sha}"),
            format!("main/pr-x-{sha}"),
            "main/pr-7".to_string(),
            "main/pr-7-".to_string(),
            "main/pr-7-next".to_string(),
            format!("main/7-{sha}"),
        ] {
            assert_eq!(queued_pull(&other), None, "{other}");
        }
    }

    #[test]
    fn a_merged_pull_request_tells_its_branch_unless_it_is_of_a_fork() {
        let repository = Repository::parse("acme/widget").unwrap();
        let told = |head_repository: serde_json::Value| {
            let payload: Payload = serde_json::from_value(json!({
                "action": "closed",
                "repository": {"full_name": "Acme/Widget"},
                "pull_request": {
                    "number": 7,
                    "merged": true,
                    "merge_commit_sha": "a".repeat(40),
                    "head": {"ref": "feat/line", "repo": head_repository},
                },
            }))
            .unwrap();
            let (tasks, _) = tasks(&repository, "pull_request", &payload);
            tasks
                .into_iter()
                .find_map(|task| match task {
                    Task::PullMerged { head_branch, .. } => Some(head_branch),
                    _ => None,
                })
                .expect("the merge is told")
        };
        assert_eq!(
            told(json!({"full_name": "Acme/Widget"})).as_deref(),
            Some("feat/line")
        );
        assert_eq!(told(json!({"full_name": "someone/widget"})), None);
        // the fork is gone
        assert_eq!(told(serde_json::Value::Null), None);
    }
}
