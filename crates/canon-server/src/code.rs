//! The product's commits: fetched when a request names one the folder does not have, and pinned.
//!
//! - **Pins.** A commit a request named is held by `refs/canon/code/<sha>`, so neither a force-push nor git's clean-up can
//!   take it away. Branches are at `refs/remotes/origin/*`, with a symbolic `origin/HEAD`; heads of pull requests are at
//!   `refs/canon/pull/*`; tags are at `refs/canon/tags/*`.
//! - **Sources.** Each owner has its own [`Source`]. GitHub's "no such commit" is an answer ([`Found::NotThere`]); a
//!   mirror's is not, because it may lag, so it counts as [`Found::Unreachable`].
//! - **Secrets.** git gets a [`Credential`] from a credential helper that prints a file only this process's user can read. It
//!   is made for one call and names one host. The secret is in no argument, URL, setting, log or error.
//!
//! Fetching writes objects and refs only, never a file of the folder, so it takes no lock of the store: reads and writes go
//! on. Fetches of one repository follow each other, those of two repositories do not.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::config::{CodeSource, Config};
use crate::git::{Git, GitError};
use crate::run::{Found, Repository, StoreError, RECORDS_REF};
use crate::store::{at, unavailable, unlock, Store};
use crate::works::Works;

/// How long a fetch for one request may take; with canon's own 60 s a client waits less than two minutes.
const FETCH: Duration = Duration::from_secs(45);
/// How long the first fetch of a repository may take.
pub(crate) const FIRST_FETCH: Duration = Duration::from_mins(30);
/// How often [`Code::keep_fresh`] asks for new branch tips.
const FRESH: Duration = Duration::from_mins(1);
/// How long a host that is asked for something may say nothing.
const SILENT: Duration = Duration::from_secs(20);
/// How many commits one fetch names at most.
const AT_ONCE: usize = 256;

/// A user name and a secret for the code host.
#[derive(Clone)]
pub struct Credential {
    pub username: String,
    pub secret: String,
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credential")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// Who knows the credential of an owner's code: files, or a GitHub App that gets a new one every hour.
pub trait Credentials: fmt::Debug + Send + Sync {
    /// The credential for `owner`'s repositories now.
    ///
    /// # Errors
    /// Why there is none, without any secret in it.
    fn credential(&self, owner: &str) -> Result<Credential, String>;
}

/// A credential in two files, read at each use, so that a rotated secret needs no restart.
#[derive(Debug, Clone)]
pub struct CredentialFiles {
    pub username: PathBuf,
    pub secret: PathBuf,
}

impl Credentials for CredentialFiles {
    fn credential(&self, _owner: &str) -> Result<Credential, String> {
        let read = |path: &Path| {
            let text = std::fs::read_to_string(path)
                .map_err(|cause| format!("cannot read {}: {cause}", path.display()))?;
            match text.trim() {
                "" => Err(format!("{} is empty", path.display())),
                text => Ok(text.to_string()),
            }
        };
        Ok(Credential {
            username: read(&self.username)?,
            secret: read(&self.secret)?,
        })
    }
}

/// Where an owner's code comes from: `<base>/<owner>/<name>.git`.
#[derive(Debug, Clone)]
pub struct Source {
    pub base: String,
    /// `None`: the code is read without signing in.
    pub credentials: Option<Arc<dyn Credentials>>,
    /// Whether "no such commit" from this host is true for good.
    pub proves_absence: bool,
}

/// The source of each owner the server serves, by lowercase owner.
pub type Sources = BTreeMap<String, Source>;

/// A GitHub App that is not set up: every use of it says so.
#[derive(Debug)]
struct NoApp;

impl Credentials for NoApp {
    fn credential(&self, owner: &str) -> Result<Credential, String> {
        Err(format!(
            "{owner}'s code comes from a GitHub App, and this server has none set up"
        ))
    }
}

/// The sources the settings name; `app` knows the credentials of the owners whose code a GitHub App reads.
pub fn sources(config: &Config, app: Option<Arc<dyn Credentials>>) -> Sources {
    let app = app.unwrap_or_else(|| Arc::new(NoApp));
    config
        .owners
        .iter()
        .filter_map(|owner| {
            let source = match owner.code {
                CodeSource::GithubApp => Source {
                    base: config.github_app.as_ref()?.git_url.clone(),
                    credentials: Some(Arc::clone(&app)),
                    proves_absence: true,
                },
                CodeSource::Mirror => {
                    let mirror = config.mirror.as_ref()?;
                    Source {
                        base: mirror.url.clone(),
                        credentials: Some(Arc::new(CredentialFiles {
                            username: mirror.username_file.clone(),
                            secret: mirror.token_file.clone(),
                        })),
                        proves_absence: false,
                    }
                }
            };
            Some((owner.name.to_ascii_lowercase(), source))
        })
        .collect()
}

/// One git repository on another host.
#[derive(Debug)]
pub(crate) struct Remote {
    pub url: String,
    pub credential: Option<Credential>,
}

/// How a call to another host failed.
#[derive(Debug)]
pub(crate) enum Failed {
    /// The host answered that it has no such commit or branch, in these words.
    Absent(String),
    /// No useful answer; the text holds no secret.
    Unreachable(String),
}

impl From<Failed> for StoreError {
    fn from(failed: Failed) -> StoreError {
        match failed {
            Failed::Absent(_) => unavailable("the code host does not have what was asked for"),
            Failed::Unreachable(why) => unavailable(format!("the code host gave no answer: {why}")),
        }
    }
}

/// The file a credential helper prints, removed when the call is over.
struct Helper(PathBuf);

impl Helper {
    fn new(credential: &Credential) -> Result<Helper, StoreError> {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let lines = [&credential.username, &credential.secret];
        if lines.iter().any(|text| text.contains(['\n', '\0'])) {
            return Err(unavailable(
                "the credential of the code host has a line break",
            ));
        }
        let path = std::env::temp_dir().join(format!(
            "canon-git-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        ));
        // one of the same name is of a process that was killed and had the number of this one
        drop(std::fs::remove_file(&path));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = at("make", &path, options.open(&path))?;
        let helper = Helper(path);
        at(
            "write",
            &helper.0,
            write!(
                file,
                "username={}\npassword={}\n",
                credential.username, credential.secret
            ),
        )?;
        Ok(helper)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // a file that stays is readable by the server's user only, who can read the credential anyway
        drop(std::fs::remove_file(&self.0));
    }
}

/// `scheme://host[:port]` of `url`: what a credential is for.
fn host(url: &str) -> &str {
    let from = url.find("://").map_or(0, |at| at + 3);
    let to = url[from..].find('/').map_or(url.len(), |at| from + at);
    &url[..to]
}

/// `git <args>` in `folder` against `remote`.
pub(crate) fn ask(
    folder: &Path,
    remote: &Remote,
    args: &[&str],
    limit: Duration,
) -> Result<String, Failed> {
    // a host that is pushed to says nothing while it works through what it got, and that ends at the limit alone
    let silent = if args.first() == Some(&"push") {
        limit
    } else {
        SILENT
    };
    let git = Git::new(folder, args)
        .config("http.lowSpeedLimit", "1")
        .config("http.lowSpeedTime", silent.as_secs().to_string());
    signed(git, remote, limit)
}

/// Run `git` against `remote` with its credential.
pub(crate) fn signed(git: Git, remote: &Remote, limit: Duration) -> Result<String, Failed> {
    let unreachable = |why: String| Failed::Unreachable(why);
    let mut git = git.limit(limit);
    let mut held = None;
    if let Some(credential) = &remote.credential {
        let helper = Helper::new(credential).map_err(|cause| unreachable(cause.to_string()))?;
        git = git
            .env("CANON_GIT_CREDENTIAL", &helper.0)
            // for this host alone, so that a redirect to another one takes nothing along
            .config(
                format!("credential.{}.helper", host(&remote.url)),
                "!f() { test \"$1\" = get && cat \"$CANON_GIT_CREDENTIAL\"; }; f",
            );
        held = Some(helper);
    }
    let answer = git.text();
    drop(held);
    answer.map_err(|failure| {
        let GitError::Refused { said, .. } = &failure else {
            return unreachable(failure.to_string());
        };
        let said = match &remote.credential {
            // git does not print it; nothing below git can make it
            Some(credential) => said.replace(&credential.secret, "[secret]"),
            None => said.clone(),
        };
        if ["not our ref", "couldn't find remote ref"]
            .iter()
            .any(|absent| said.contains(absent))
        {
            Failed::Absent(said)
        } else {
            unreachable(said)
        }
    })
}

/// Fetch every branch and tag of `remote`, and the heads of its pull requests when `pulls`.
pub(crate) fn fetch_refs(
    folder: &Path,
    remote: &Remote,
    pulls: bool,
    limit: Duration,
) -> Result<(), Failed> {
    let mut args = vec![
        "fetch",
        "-q",
        "--no-tags",
        "--no-write-fetch-head",
        "--prune",
        &remote.url,
        "+refs/heads/*:refs/remotes/origin/*",
        "+refs/tags/*:refs/canon/tags/*",
    ];
    if pulls {
        args.push("+refs/pull/*/head:refs/canon/pull/*");
    }
    ask(folder, remote, &args, limit).map(|_quiet| ())
}

/// Ask `remote` for the name of its default branch.
pub(crate) fn default_branch(
    folder: &Path,
    remote: &Remote,
    limit: Duration,
) -> Result<Option<String>, Failed> {
    let answer = ask(
        folder,
        remote,
        &["ls-remote", "--symref", &remote.url, "HEAD"],
        limit,
    )?;
    Ok(answer
        .lines()
        .find_map(|line| {
            line.strip_prefix("ref: refs/heads/")?
                .strip_suffix("\tHEAD")
        })
        .map(str::to_string))
}

/// Say which branch of `origin` is the default one.
pub(crate) fn set_default_branch(folder: &Path, branch: &str) -> Result<(), StoreError> {
    let target = format!("refs/remotes/origin/{branch}");
    Git::new(
        folder,
        ["symbolic-ref", "refs/remotes/origin/HEAD", &target],
    )
    .run()?;
    Ok(())
}

/// The commit the default branch of `origin` is at, as last fetched.
pub(crate) fn tip(folder: &Path) -> Result<Option<String>, StoreError> {
    Ok(Git::new(
        folder,
        [
            "rev-parse",
            "--verify",
            "-q",
            "refs/remotes/origin/HEAD^{commit}",
        ],
    )
    .answer()?)
}

/// Whether `text` is a whole commit id.
pub(crate) fn is_full_sha(text: &str) -> bool {
    text.len() == 40
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f'))
}

/// Whether the folder has the commit `sha`; it is pinned when it has.
pub(crate) fn pin(folder: &Path, sha: &str) -> Result<bool, StoreError> {
    let name = format!("refs/canon/code/{sha}");
    let pinned = Git::new(folder, ["rev-parse", "--verify", "-q", &name]).answer()?;
    if pinned.is_some() {
        return Ok(true);
    }
    let kind = Git::new(folder, ["cat-file", "-t", sha]).answer()?;
    if kind.as_deref() != Some("commit") {
        return Ok(false);
    }
    Git::new(folder, ["update-ref", &name, sha]).run()?;
    Ok(true)
}

/// Those of `names`, whole commit ids, that the folder has as commits; each of them is pinned.
pub(crate) fn pin_all<'n>(
    folder: &Path,
    names: &[&'n str],
) -> Result<HashSet<&'n str>, StoreError> {
    let asked: String = names.iter().flat_map(|name| [*name, "\n"]).collect();
    let kinds = Git::new(folder, ["cat-file", "--batch-check=%(objecttype)"])
        .stdin(asked)
        .text()?;
    let there: HashSet<&str> = names
        .iter()
        .zip(kinds.lines())
        .filter(|(_, kind)| *kind == "commit")
        .map(|(name, _)| *name)
        .collect();
    let pins: String = there
        .iter()
        .map(|name| format!("update refs/canon/code/{name} {name}\n"))
        .collect();
    Git::new(folder, ["update-ref", "--stdin"])
        .stdin(pins)
        .run()?;
    Ok(there)
}

/// Ask `remote` for the commits `names` by their names, which also finds those that no branch holds any more. One the host
/// does not have refuses them all.
pub(crate) fn by_name(
    folder: &Path,
    remote: &Remote,
    names: &[&str],
    limit: Duration,
) -> Result<(), Failed> {
    let mut args = vec![
        "fetch",
        "-q",
        "--no-tags",
        "--no-write-fetch-head",
        &remote.url,
    ];
    args.extend(names);
    ask(folder, remote, &args, limit).map(|_quiet| ())
}

/// Bring the commits `names` into the folder and pin them, [`AT_ONCE`] with one fetch: those the host has. One it does not
/// have it names, and the others are asked for again together, before any object has come. When it refuses without a name, half
/// of them are asked for, and so on until one is left, which is the one. `remote` says the host and its credential before each
/// fetch, so a token that runs out meanwhile is replaced.
pub(crate) fn bring_all<'n>(
    folder: &Path,
    remote: &dyn Fn() -> Result<Remote, Failed>,
    names: &[&'n str],
    limit: Duration,
) -> Result<HashSet<&'n str>, StoreError> {
    let mut there = HashSet::new();
    let mut left = names.to_vec();
    // how many of the first ones a refusal without a name was about: the host lacks one of them
    let mut doubted = 0;
    while !left.is_empty() {
        if doubted == 1 {
            left.remove(0);
            doubted = 0;
            continue;
        }
        let some = if doubted == 0 { AT_ONCE } else { doubted / 2 };
        let some = left.len().min(some);
        match by_name(folder, &remote()?, &left[..some], limit) {
            // pinned at once: the next fetch tells the host of them, and gets nothing twice
            Ok(()) => {
                there.extend(pin_all(folder, &left.drain(..some).collect::<Vec<_>>())?);
                doubted = doubted.saturating_sub(some);
            }
            Err(Failed::Absent(said)) => {
                doubted = match left[..some].iter().position(|name| said.contains(name)) {
                    Some(named) => {
                        left.remove(named);
                        0
                    }
                    None => some,
                };
            }
            Err(silent) => return Err(silent.into()),
        }
    }
    Ok(there)
}

/// Bring the commit `sha` from `remote` into the folder: by its name, else with every branch and pull request.
fn bring(
    folder: &Path,
    remote: &Remote,
    sha: &str,
    proves_absence: bool,
    limit: Duration,
) -> Result<Found, StoreError> {
    let mut answer = by_name(folder, remote, &[sha], limit);
    if matches!(answer, Err(Failed::Absent(_))) {
        answer = fetch_refs(folder, remote, true, limit);
    }
    if pin(folder, sha)? {
        return Ok(Found::Found);
    }
    Ok(match answer {
        Err(Failed::Unreachable(why)) => Found::Unreachable(why),
        _ if proves_absence => Found::NotThere,
        _ => Found::Unreachable(format!(
            "the mirror does not have commit {sha} yet; it may lag behind"
        )),
    })
}

/// The last failure of a repository's host, and when it was.
type LastFailure = Option<(Instant, String)>;

/// The code of every repository of a store.
#[derive(Debug)]
pub struct Code {
    store: Arc<Store>,
    sources: Sources,
    /// The repositories without code. Each has one commit in place of it, which the server made.
    without: BTreeSet<Repository>,
    lines: Mutex<HashMap<Repository, Arc<Mutex<LastFailure>>>>,
    /// Who is told of a fetch.
    works: Mutex<Weak<Works>>,
}

impl Code {
    pub fn new(store: Arc<Store>, sources: Sources) -> Code {
        Code {
            store,
            sources,
            without: BTreeSet::new(),
            lines: Mutex::default(),
            works: Mutex::default(),
        }
    }

    /// The code of a server on which `repositories` have none.
    #[must_use]
    pub fn without(mut self, repositories: impl IntoIterator<Item = Repository>) -> Code {
        self.without.extend(repositories);
        self
    }

    /// The source of `repository`'s owner; `None` when the server does not serve the owner.
    pub(crate) fn source(&self, repository: &Repository) -> Option<&Source> {
        self.sources.get(repository.owner())
    }

    /// The address of `repository` on its owner's code host, and the credential for it.
    pub(crate) fn remote(&self, repository: &Repository) -> Result<Remote, Failed> {
        let source = self.source(repository).ok_or_else(|| {
            Failed::Unreachable(format!(
                "{} is not an owner this server serves",
                repository.owner()
            ))
        })?;
        let credential = source
            .credentials
            .as_ref()
            .map(|known| known.credential(repository.owner()))
            .transpose()
            .map_err(Failed::Unreachable)?;
        Ok(Remote {
            url: address(source, repository),
            credential,
        })
    }

    fn line(&self, repository: &Repository) -> Arc<Mutex<LastFailure>> {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(lines.entry(repository.clone()).or_default())
    }

    /// A fetch may have moved the tip of the default branch of `repository`.
    fn fetched(&self, repository: &Repository) {
        // the guard goes before git runs for the key, so that no fetch waits for another one
        let works = self
            .works
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .upgrade();
        if let Some(works) = works {
            works.wrote(repository);
        }
    }

    /// Fetch the branches of `repository` and the name of the default one.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] when the host gives no answer; what was fetched before stays.
    pub fn refresh(&self, repository: &Repository) -> Result<(), StoreError> {
        if self.without.contains(repository) {
            return Ok(());
        }
        let folder = self.store.folder(repository)?;
        let line = self.line(repository);
        let turn = line.lock().unwrap_or_else(PoisonError::into_inner);
        unlock(repository, &folder);
        let remote = self.remote(repository)?;
        fetch_refs(&folder, &remote, false, FETCH)?;
        // the branches are there now, whether or not the host names the default one
        let named = default_branch(&folder, &remote, FETCH)
            .map_err(StoreError::from)
            .and_then(|branch| match branch {
                Some(branch) => set_default_branch(&folder, &branch),
                None => Ok(()),
            });
        drop(turn);
        self.fetched(repository);
        named
    }

    /// Bring the branches of `repository` into `folder`, which has no place in the store yet.
    pub(crate) fn fetch_into(
        &self,
        repository: &Repository,
        folder: &Path,
    ) -> Result<(), StoreError> {
        if self.without.contains(repository) {
            // the records lie on top of the commit that stands for the code
            let args = ["rev-list", "--max-parents=0", RECORDS_REF];
            let first = Git::new(folder, args).text()?;
            return stand_for_code(folder, &first);
        }
        let remote = self.remote(repository)?;
        fetch_refs(folder, &remote, true, FIRST_FETCH)?;
        if let Some(branch) = default_branch(folder, &remote, FETCH)? {
            set_default_branch(folder, &branch)?;
        }
        if let Some(tip) = tip(folder)? {
            Git::new(folder, ["update-ref", "--no-deref", "HEAD", &tip]).run()?;
        }
        Ok(())
    }

    /// [`Code::refresh`] every repository each minute, for a thread of the serving process. It does not return. Each owner
    /// has a thread of its own, so that a code host that does not answer holds up its own owners only.
    pub fn keep_fresh(&self) {
        std::thread::scope(|scope| {
            for owner in self.sources.keys() {
                scope.spawn(|| self.keep_owner_fresh(owner));
            }
        });
    }

    fn keep_owner_fresh(&self, owner: &str) {
        loop {
            std::thread::sleep(FRESH);
            let repositories = self.store.repositories().unwrap_or_default();
            for repository in repositories.iter().filter(|held| held.owner() == owner) {
                if let Err(failure) = self.refresh(repository) {
                    eprintln!(
                        "{}",
                        json!({"event": "refresh", "repository": repository.to_string(), "error": failure.to_string()})
                    );
                }
            }
        }
    }
}

/// The name of the default branch of a repository without code.
const ONLY_BRANCH: &str = "main";

/// Make `commit` what the folder of a repository without code has in its place.
pub(crate) fn stand_for_code(folder: &Path, commit: &str) -> Result<(), StoreError> {
    let branch = format!("refs/remotes/origin/{ONLY_BRANCH}");
    Git::new(folder, ["update-ref", &branch, commit]).run()?;
    set_default_branch(folder, ONLY_BRANCH)?;
    pin(folder, commit)?;
    Git::new(folder, ["update-ref", "--no-deref", "HEAD", commit]).run()?;
    Ok(())
}

/// `<base>/<owner>/<name>.git`.
pub(crate) fn address(source: &Source, repository: &Repository) -> String {
    format!(
        "{}/{}/{}.git",
        source.base.trim_end_matches('/'),
        repository.owner(),
        repository.name()
    )
}

impl crate::run::Code for Code {
    fn ensure(&self, repository: &Repository, sha: &str) -> Result<Found, StoreError> {
        let folder = self.store.folder(repository)?;
        let sha = sha.to_ascii_lowercase();
        if !is_full_sha(&sha) {
            return Ok(Found::NotThere);
        }
        if self.without.contains(repository) {
            // the folder has the commits of the records too, and none of them is code
            let is_it = tip(&folder)?.is_some_and(|tip| tip == sha);
            return Ok(if is_it { Found::Found } else { Found::NotThere });
        }
        if pin(&folder, &sha)? {
            return Ok(Found::Found);
        }
        let asked = Instant::now();
        let line = self.line(repository);
        let mut last = line.lock().unwrap_or_else(PoisonError::into_inner);
        // requests that waited while the host was down share the answer instead of each waiting for it in turn
        if let Some((_, why)) = last.as_ref().filter(|(failed, _)| *failed > asked) {
            return Ok(Found::Unreachable(why.clone()));
        }
        if pin(&folder, &sha)? {
            return Ok(Found::Found);
        }
        let found = match (self.remote(repository), self.source(repository)) {
            (Ok(remote), Some(source)) => {
                bring(&folder, &remote, &sha, source.proves_absence, FETCH)?
            }
            (Err(Failed::Unreachable(why)), _) => Found::Unreachable(why),
            _ => Found::Unreachable("the owner has no code source".to_string()),
        };
        if let Found::Unreachable(why) = &found {
            *last = Some((Instant::now(), why.clone()));
        }
        drop(last);
        self.fetched(repository);
        Ok(found)
    }

    fn refresh(&self, repository: &Repository) -> Result<(), StoreError> {
        Code::refresh(self, repository)
    }

    fn tip(&self, repository: &Repository) -> Result<Option<String>, StoreError> {
        tip(&self.store.folder(repository)?)
    }

    fn on_fetch(&self, works: &Arc<Works>) {
        *self.works.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(works);
    }

    fn is_without(&self, repository: &Repository) -> bool {
        self.without.contains(repository)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credential_is_for_the_host_of_the_address_only() {
        assert_eq!(
            host("https://git.example.com:8443/acme/widget.git"),
            "https://git.example.com:8443"
        );
        assert_eq!(host("https://git.example.com"), "https://git.example.com");
    }

    #[test]
    fn a_credential_does_not_show_its_secret() {
        let held = Credential {
            username: "reader".into(),
            secret: "s3cret".into(),
        };
        assert!(!format!("{held:?}").contains("s3cret"));
    }

    #[test]
    fn fetch_refs_mirrors_annotated_and_lightweight_tags_and_prunes_deleted_tags() {
        let dir = tempfile::tempdir().expect("temp dir");
        let remote_dir = dir.path().join("remote.git");
        let work_dir = dir.path().join("work");
        let local_dir = dir.path().join("local");
        std::fs::create_dir_all(&remote_dir).expect("remote dir");
        std::fs::create_dir_all(&work_dir).expect("work dir");
        std::fs::create_dir_all(&local_dir).expect("local dir");

        Git::new(
            &remote_dir,
            ["init", "-q", "--bare", "--initial-branch=main", "."],
        )
        .run()
        .expect("init bare remote");
        Git::new(&work_dir, ["init", "-q", "--initial-branch=main", "."])
            .run()
            .expect("init work");
        std::fs::write(work_dir.join("README.md"), "release notes\n").expect("write file");
        Git::new(&work_dir, ["add", "README.md"])
            .run()
            .expect("stage file");
        Git::new(&work_dir, ["commit", "-q", "-m", "initial commit"])
            .config("user.name", "Test")
            .config("user.email", "test@example.com")
            .run()
            .expect("initial commit");
        let commit = Git::new(&work_dir, ["rev-parse", "HEAD"])
            .text()
            .expect("head commit");
        Git::new(&work_dir, ["tag", "v0.1.0"])
            .run()
            .expect("lightweight tag");
        Git::new(&work_dir, ["tag", "-a", "v1.0.0", "-m", "release 1.0.0"])
            .config("user.name", "Test")
            .config("user.email", "test@example.com")
            .run()
            .expect("annotated tag");

        let remote_url = format!("file://{}", remote_dir.display());
        Git::new(
            &work_dir,
            [
                "push",
                "-q",
                &remote_url,
                "main",
                "refs/tags/v0.1.0",
                "refs/tags/v1.0.0",
            ],
        )
        .run()
        .expect("push main and tags");

        Git::new(&local_dir, ["init", "-q", "--initial-branch=main", "."])
            .run()
            .expect("init local");
        let remote = Remote {
            url: remote_url,
            credential: None,
        };
        fetch_refs(&local_dir, &remote, false, FETCH).expect("initial fetch_refs");

        assert_eq!(
            Git::new(
                &local_dir,
                [
                    "rev-parse",
                    "--verify",
                    "-q",
                    "refs/canon/tags/v0.1.0^{commit}"
                ],
            )
            .answer()
            .expect("resolve lightweight mirrored tag"),
            Some(commit.clone())
        );
        assert_eq!(
            Git::new(
                &local_dir,
                [
                    "rev-parse",
                    "--verify",
                    "-q",
                    "refs/canon/tags/v1.0.0^{commit}"
                ],
            )
            .answer()
            .expect("resolve annotated mirrored tag"),
            Some(commit.clone())
        );
        assert_eq!(
            Git::new(&local_dir, ["cat-file", "-t", "refs/canon/tags/v1.0.0"])
                .answer()
                .expect("annotated tag object type")
                .as_deref(),
            Some("tag")
        );
        assert_eq!(
            Git::new(
                &local_dir,
                ["rev-parse", "--verify", "-q", "refs/tags/v0.1.0"]
            )
            .answer()
            .expect("local refs/tags stays clean for lightweight tag"),
            None
        );
        assert_eq!(
            Git::new(
                &local_dir,
                ["rev-parse", "--verify", "-q", "refs/tags/v1.0.0"]
            )
            .answer()
            .expect("local refs/tags stays clean for annotated tag"),
            None
        );

        Git::new(&remote_dir, ["update-ref", "-d", "refs/tags/v0.1.0"])
            .run()
            .expect("delete remote tag");
        fetch_refs(&local_dir, &remote, false, FETCH).expect("prune fetch_refs");

        assert_eq!(
            Git::new(
                &local_dir,
                ["rev-parse", "--verify", "-q", "refs/canon/tags/v0.1.0"],
            )
            .answer()
            .expect("deleted tag pruned"),
            None
        );
        assert_eq!(
            Git::new(
                &local_dir,
                [
                    "rev-parse",
                    "--verify",
                    "-q",
                    "refs/canon/tags/v1.0.0^{commit}"
                ],
            )
            .answer()
            .expect("remaining tag preserved"),
            Some(commit)
        );
    }
}
