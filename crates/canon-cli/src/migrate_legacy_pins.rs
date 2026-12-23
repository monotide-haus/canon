//! What a pre-0.15 review's pinned commit says about its scenario; read
//! only by `canon migrate` (0.23 D6).
//!
//! A review written before 0.15 carries no `pins`, but it carries `pin`,
//! the commit it reviewed. That commit holds the scenario as the reviewer
//! saw it, so its per-scenario digest — the exact normalization `canon
//! inventory sync` stores as `Scenario.scenario_digest`
//! ([`canon_fmt::gherkin::scenario_digests`]) applied to the file's text
//! at that commit — tells whether the scenario has changed since.
//! [`crate::migrate_pins`] decides from these digests whether the review
//! is still current (it is then pinned to what the scenario and its
//! evidence say now) or not (it is left as it is, and does not count).
//!
//! # Where the git read happens
//! [`resolve`] needs to know which `.feature` file holds each scenario now
//! and where each spec root lives; the caller passes them in as
//! [`SpecSources`]. The `sources` closure runs only when there is a
//! commit to read, so a repo without one never scans its spec corpus or
//! starts git.
//!
//! # How git is read
//! One `git cat-file --batch` process serves every object read of a run.
//! Each pin is checked once (`<pin>^{commit}`), each `(pin, file)` is read
//! and digested once, and each `(pin, spec root directory)` is listed once
//! (`git ls-tree`) when a scenario is not in its current file at the pin
//! and its old file has to be found: the root's directory now, then each
//! directory `canon migrate` moved the root from (0.17 D6), so a review
//! pinned before the move still finds its scenario.
//! `GIT_NO_LAZY_FETCH=1` keeps a partial clone
//! from fetching a missing object: a read never touches the network.
//!
//! # No answer, and no history
//! A pin that is not a hex object id, a folder that is not a git checkout,
//! a commit the repository does not have, or a scenario id that no
//! `.feature` file of its root holds at that commit, leaves the question
//! open for good: the review is not pinned. History the clone leaves out is
//! different, because a fetch brings it in and the answer with it
//! ([`Lack`]): `canon migrate` refuses then, and names the fetch
//! ([`CloneHistory::completion_commands`]). Both are told by the objects the
//! clone holds. A missing commit is history the clone leaves out when the
//! clone is shallow or a remote's fetch refspecs leave branches out; a
//! commit whose trees or files are not all here lacks them in any clone,
//! whatever its configuration says (a refetched filtered clone still names
//! its filter).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use canon_model::{ProjectId, Review, ScenarioId, SpecDigest};
use canon_store::git::{GitCall, GitError};

/// What a pre-0.15 review's pinned commit holds for its scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedScenario {
    /// The scenario's digest at the pinned commit.
    Digest(SpecDigest),
    /// The review's pin is not a commit id.
    NoCommit,
    /// The folder is not a git checkout.
    NotCheckout,
    /// The pin is not a commit of this repository, and the clone leaves
    /// out neither depth nor branches.
    CommitMissing,
    /// The commit is here, but no `.feature` file of the scenario's spec
    /// root holds the scenario id at it.
    ScenarioMissing,
    /// The clone leaves out history that can hold the answer.
    NotFetched(Lack),
}

/// Which part of the history a clone leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lack {
    /// The reviewed commit, in a shallow clone or one that fetches only
    /// some branches.
    Commit,
    /// Trees or files of the reviewed commit (a blob or tree filter).
    Files,
}

/// What of the repository's history a clone leaves out, and the remotes
/// that can bring it in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloneHistory {
    /// The history is cut at a depth.
    shallow: bool,
    /// Every remote.
    remotes: Vec<String>,
    /// Remotes whose fetch refspecs leave branches out.
    narrow: Vec<String>,
    /// Remotes fetched with an object filter.
    filtered: Vec<String>,
}

impl CloneHistory {
    fn read(repo: &Path) -> Result<Self, HistoryError> {
        let shallow = GitCall::new(repo)
            .args(["rev-parse", "--is-shallow-repository"])
            .run()?
            .stdout_trimmed()
            == "true";
        let remotes: Vec<String> = GitCall::new(repo)
            .args(["remote"])
            .run()?
            .stdout_trimmed()
            .lines()
            .map(str::to_string)
            .collect();
        // Exit 1 is "no such key": a repository without remotes.
        let config = match GitCall::new(repo)
            .args([
                "config",
                "-z",
                "--get-regexp",
                r"^remote\..*\.(fetch|promisor)$",
            ])
            .run()
        {
            Ok(out) => out.stdout,
            Err(e) if e.is_exit() => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let config = String::from_utf8_lossy(&config);
        let settings: Vec<(&str, &str)> = config
            .split('\0')
            .filter_map(|entry| entry.split_once('\n'))
            .collect();
        let mut narrow = Vec::new();
        let mut filtered = Vec::new();
        for remote in &remotes {
            let fetch = format!("remote.{remote}.fetch");
            let refspecs = settings
                .iter()
                .filter(|(key, _)| *key == fetch)
                .map(|(_, value)| *value);
            if !fetches_every_branch(refspecs) {
                narrow.push(remote.clone());
            }
            let promisor = format!("remote.{remote}.promisor");
            if settings.contains(&(promisor.as_str(), "true")) {
                filtered.push(remote.clone());
            }
        }
        Ok(Self {
            shallow,
            remotes,
            narrow,
            filtered,
        })
    }

    /// Whether a commit can be missing because the clone left it out.
    fn leaves_out_commits(&self) -> bool {
        self.shallow || !self.narrow.is_empty()
    }

    /// The git commands that bring in the missing `commits` and `files`,
    /// in the order to run them.
    pub fn completion_commands(&self, commits: bool, files: bool) -> Vec<String> {
        let mut out = Vec::new();
        if commits {
            if self.shallow {
                out.push("git fetch --unshallow".to_string());
            }
            for remote in &self.narrow {
                out.push(format!("git remote set-branches {remote} '*'"));
                out.push(format!("git fetch {remote}"));
            }
        }
        // A filtered clone fetches the commits it lacked without their files, too.
        if files || (commits && !self.filtered.is_empty()) {
            let named = if self.filtered.is_empty() {
                &self.remotes
            } else {
                &self.filtered
            };
            if named.is_empty() {
                out.push("git fetch --refetch --no-filter <remote>".to_string());
            }
            for remote in named {
                out.push(format!("git fetch --refetch --no-filter {remote}"));
            }
        }
        out
    }
}

/// Whether fetch refspecs take every branch of their remote.
fn fetches_every_branch<'a>(refspecs: impl Iterator<Item = &'a str>) -> bool {
    let mut every = false;
    for refspec in refspecs {
        if let Some(excluded) = refspec.strip_prefix('^') {
            if excluded.starts_with("refs/heads/") {
                return false;
            }
            continue;
        }
        let refspec = refspec.strip_prefix('+').unwrap_or(refspec);
        let source = refspec
            .split_once(':')
            .map_or(refspec, |(source, _)| source);
        every |= source == "refs/heads/*" || source == "refs/*";
    }
    every
}

/// Why git could not be asked. A commit or file the clone lacks is not one
/// of these: it is an answer ([`PinnedScenario`]).
#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("cannot read objects with `git cat-file --batch`: {0}")]
    CatFile(#[from] std::io::Error),
}

/// [`PinnedScenario`] per `(pin, project_id, scenario_id)` of the reviews
/// [`resolve`] was given, and what the clone leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyPins {
    at_pin: BTreeMap<(String, ProjectId, ScenarioId), PinnedScenario>,
    clone: CloneHistory,
}

impl LegacyPins {
    /// What `review`'s pin holds for its scenario; `None` when it was not
    /// resolved.
    pub fn get(&self, review: &Review) -> Option<&PinnedScenario> {
        self.at_pin.get(&(
            review.pin.clone(),
            review.project_id.clone(),
            review.scenario_id.clone()?,
        ))
    }

    /// What the clone leaves out. Read only when a pin's commit or files
    /// were not found, so it is empty otherwise.
    pub fn clone_history(&self) -> &CloneHistory {
        &self.clone
    }
}

/// Where the spec corpus lives now, repo-relative: the `.feature` file
/// holding each scenario, and the directories each spec root's history
/// lives under, searched at a pinned commit when the scenario was in
/// another file then: the root's directory now, then every directory
/// `canon migrate` moved it from (`specs.roots[].former_roots`, 0.17 D6).
/// A former directory is the same project's corpus at the commits before
/// the move, so the search never reaches another root's scenarios.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecSources {
    pub files: BTreeMap<(ProjectId, ScenarioId), PathBuf>,
    pub roots: BTreeMap<ProjectId, Vec<PathBuf>>,
}

/// Read the pinned commit of each of `reviews` (scenario reviews without
/// `pins`, whose answer history can still change), once per `(pin, file)`
/// (module doc). `sources` is called only when there is a commit to read.
pub fn resolve(
    repo: &Path,
    reviews: &[&Review],
    sources: impl FnOnce() -> SpecSources,
) -> Result<LegacyPins, HistoryError> {
    let targets: BTreeSet<(&str, &ProjectId, &ScenarioId)> = reviews
        .iter()
        .filter_map(|r| {
            r.scenario_id
                .as_ref()
                .map(|id| (r.pin.as_str(), &r.project_id, id))
        })
        .collect();
    let mut resolved = LegacyPins::default();
    let (named, unnamed): (Vec<_>, Vec<_>) = targets
        .into_iter()
        .partition(|(pin, _, _)| is_commit_id(pin));
    for (pin, project_id, scenario_id) in unnamed {
        resolved.at_pin.insert(
            (pin.to_string(), project_id.clone(), scenario_id.clone()),
            PinnedScenario::NoCommit,
        );
    }
    if named.is_empty() {
        return Ok(resolved);
    }
    if !is_checkout(repo)? {
        for (pin, project_id, scenario_id) in named {
            resolved.at_pin.insert(
                (pin.to_string(), project_id.clone(), scenario_id.clone()),
                PinnedScenario::NotCheckout,
            );
        }
        return Ok(resolved);
    }
    let sources = sources();
    let mut git = PinReader::new(repo)?;
    let mut missing = false;
    for (pin, project_id, scenario_id) in named {
        let pinned = git.scenario_at(pin, project_id, scenario_id, &sources)?;
        missing |= matches!(
            pinned,
            PinnedScenario::CommitMissing | PinnedScenario::NotFetched(_)
        );
        resolved.at_pin.insert(
            (pin.to_string(), project_id.clone(), scenario_id.clone()),
            pinned,
        );
    }
    if missing {
        resolved.clone = CloneHistory::read(repo)?;
        if resolved.clone.leaves_out_commits() {
            for pinned in resolved.at_pin.values_mut() {
                if *pinned == PinnedScenario::CommitMissing {
                    *pinned = PinnedScenario::NotFetched(Lack::Commit);
                }
            }
        }
    }
    Ok(resolved)
}

/// Only a hex object id counts: a pin is the commit a review saw, never a
/// ref that moves.
fn is_commit_id(pin: &str) -> bool {
    (4..=64).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_checkout(repo: &Path) -> Result<bool, HistoryError> {
    match GitCall::new(repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .run()
    {
        Ok(out) => Ok(out.stdout_trimmed() == "true"),
        Err(e) if e.is_exit() && e.stderr_text().contains("not a git repository") => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// The per-scenario digests of one `.feature` file.
type Digests = BTreeMap<String, SpecDigest>;

/// The blob id of every `.feature` file of one directory at one commit;
/// `None` when a tree the listing needs is not in the clone.
type Listing = Option<Vec<String>>;

/// A run's cached reads of pinned commits (module doc).
struct PinReader {
    repo: PathBuf,
    batch: CatFile,
    commits: BTreeMap<String, bool>,
    blobs: BTreeMap<String, Option<Digests>>,
    trees: BTreeMap<(String, String), Listing>,
}

impl PinReader {
    fn new(repo: &Path) -> Result<Self, HistoryError> {
        Ok(Self {
            repo: repo.to_path_buf(),
            batch: CatFile::spawn(repo)?,
            commits: BTreeMap::new(),
            blobs: BTreeMap::new(),
            trees: BTreeMap::new(),
        })
    }

    fn scenario_at(
        &mut self,
        pin: &str,
        project_id: &ProjectId,
        scenario_id: &ScenarioId,
        sources: &SpecSources,
    ) -> Result<PinnedScenario, HistoryError> {
        if !self.has_commit(pin)? {
            return Ok(PinnedScenario::CommitMissing);
        }
        let id = scenario_id.as_str();
        let current = sources
            .files
            .get(&(project_id.clone(), scenario_id.clone()))
            .and_then(|path| git_path(path));
        if let Some(file) = &current {
            let spec = format!("{pin}:./{file}");
            let digests = read_digests(&mut self.batch, &mut self.blobs, &spec)?;
            if let Some(digest) = digests.and_then(|d| d.get(id)) {
                return Ok(PinnedScenario::Digest(digest.clone()));
            }
        }
        let Some(dirs) = sources.roots.get(project_id) else {
            return Ok(PinnedScenario::ScenarioMissing);
        };
        // A scenario id is declared once in its project, so a file that holds it
        // answers even when another file of the commit is not here.
        let mut lacking = false;
        for dir in dirs {
            let Some(dir) = git_path(dir).or_else(|| is_repo_root(dir).then(|| ".".to_string()))
            else {
                continue;
            };
            let key = (pin.to_string(), dir);
            if !self.trees.contains_key(&key) {
                let listing = list_feature_files(&self.repo, pin, &key.1)?;
                self.trees.insert(key.clone(), listing);
            }
            let Some(files) = &self.trees[&key] else {
                lacking = true;
                continue;
            };
            for blob in files {
                match read_digests(&mut self.batch, &mut self.blobs, blob)? {
                    Some(digests) => {
                        if let Some(digest) = digests.get(id) {
                            return Ok(PinnedScenario::Digest(digest.clone()));
                        }
                    }
                    None => lacking = true,
                }
            }
        }
        Ok(if lacking {
            PinnedScenario::NotFetched(Lack::Files)
        } else {
            PinnedScenario::ScenarioMissing
        })
    }

    /// Whether `pin` names a commit this clone has.
    fn has_commit(&mut self, pin: &str) -> Result<bool, HistoryError> {
        if let Some(known) = self.commits.get(pin) {
            return Ok(*known);
        }
        let present = self
            .batch
            .read(&format!("{pin}^{{commit}}"))?
            .is_some_and(|(kind, _)| kind == "commit");
        self.commits.insert(pin.to_string(), present);
        Ok(present)
    }
}

/// The per-scenario digests of the file `object` names (`<pin>:./<path>` or
/// a blob id), read once per name; `None` when the clone holds no such file.
fn read_digests<'a>(
    batch: &mut CatFile,
    cache: &'a mut BTreeMap<String, Option<Digests>>,
    object: &str,
) -> Result<Option<&'a Digests>, HistoryError> {
    if !cache.contains_key(object) {
        let digests = batch
            .read(object)?
            .filter(|(kind, _)| kind == "blob")
            .map(|(_, bytes)| {
                std::str::from_utf8(&bytes)
                    .ok()
                    .map_or_default(canon_fmt::gherkin::scenario_digests)
            });
        cache.insert(object.to_string(), digests);
    }
    Ok(cache[object].as_ref())
}

/// Every `.feature` file under `root` at `pin`.
fn list_feature_files(repo: &Path, pin: &str, root: &str) -> Result<Listing, HistoryError> {
    let listed = GitCall::new(repo)
        .args(["ls-tree", "-r", "-z", pin, "--", root])
        .no_lazy_fetch()
        .tree_listing()
        .run();
    let out = match listed {
        Ok(out) => out,
        // git stops on a tree it does not have.
        Err(e) if e.is_exit() => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some(
        out.stdout
            .split(|b| *b == 0)
            .filter_map(|entry| std::str::from_utf8(entry).ok())
            .filter_map(|entry| {
                let (meta, path) = entry.split_once('\t')?;
                let mut meta = meta.split(' ');
                let (_mode, kind, id) = (meta.next()?, meta.next()?, meta.next()?);
                (kind == "blob" && path.ends_with(".feature")).then(|| id.to_string())
            })
            .collect(),
    ))
}

/// A repo-relative path as git names it (`/`-separated), or `None` for a
/// path that leaves the repo or cannot be named on one batch line.
fn git_path(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let joined = parts.join("/");
    (!joined.is_empty() && !joined.contains(['\n', '\r'])).then_some(joined)
}

/// Whether `path` names the repo root itself (an empty or `.` path).
fn is_repo_root(path: &Path) -> bool {
    path.components()
        .all(|component| component == Component::CurDir)
}

/// One `git cat-file --batch` process: a request line in, a header and
/// the object's bytes out.
struct CatFile {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl CatFile {
    fn spawn(repo: &Path) -> std::io::Result<Self> {
        let mut child = GitCall::new(repo)
            .args(["cat-file", "--batch"])
            .no_lazy_fetch()
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other("the child has no pipes"));
        };
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    /// The object `spec` names, as `(type, bytes)`; `None` when git has
    /// no such object here.
    fn read(&mut self, spec: &str) -> std::io::Result<Option<(String, Vec<u8>)>> {
        if spec.contains(['\n', '\r']) {
            return Ok(None);
        }
        writeln!(self.stdin, "{spec}")?;
        self.stdin.flush()?;
        let mut header = String::new();
        if self.stdout.read_line(&mut header)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [_, kind, size] = fields.as_slice() else {
            return Ok(None);
        };
        let Ok(size) = size.parse::<usize>() else {
            return Ok(None);
        };
        let mut bytes = vec![0; size + 1];
        self.stdout.read_exact(&mut bytes)?;
        bytes.truncate(size);
        Ok(Some((kind.to_string(), bytes)))
    }
}

impl Drop for CatFile {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
