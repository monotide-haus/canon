//! The committed texts of the briefs (0.62.1, #401), for a record of 0.61 that holds nothing but a digest of the text it
//! read.
//!
//! One search of the history covers every brief on every ref and answers every such record of a command. What it lists,
//! which commit holds which version of which brief, is kept in the git directory that all work trees of a clone share, so
//! a text that is not there is known as well as one that is. The next command compares the tips of the refs with the
//! ones the copy was made at: the same tips need no search, new ones a search of the commits they bring, and the commits
//! that no ref holds any more are dropped. So the answer is always that of a search of the whole history now: a copy that
//! is missing, damaged or cannot be written costs that search and changes nothing. Two commands that write it at once each
//! leave a whole copy, and the one that stays is brought up to date like any other.
//!
//! Where the records have a history of their own ([`code_commit::records_ref`]) that ref stands for every ref: the
//! branches of the product say nothing about the records of a server.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use canon_ingest::contract::{self, Version, WholeFile};
use canon_model::{paths, ChangeId};
use canon_store::code_commit;
use canon_store::git::GitCall;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cat_file::CatFile;

/// The histories this process has read, by repository. Each is read outside the lock: a search takes seconds in a large
/// repository, and the dashboard answers for others meanwhile.
static HISTORIES: Mutex<BTreeMap<PathBuf, Arc<OnceLock<History>>>> = Mutex::new(BTreeMap::new());

/// Drops the histories read so far. The dashboard outlives a `git fetch`, so it calls this before each page.
pub fn forget_histories() {
    HISTORIES
        .lock()
        .expect("brief history lock poisoned")
        .clear();
}

/// The newest committed version of `change`'s brief, live or archived, that `recorded` is a whole-file digest of.
pub(crate) fn version(repo: &Path, change: &ChangeId, recorded: &str) -> Option<Arc<Version>> {
    let history = slot(repo);
    history
        .get_or_init(|| History::read(repo))
        .version(change, recorded)
}

/// Whether the clone's history is cut short, which is why a version may be missing.
pub(crate) fn shallow(repo: &Path) -> bool {
    slot(repo).get_or_init(|| History::read(repo)).shallow
}

/// Whether git could not read the history, or a version of `change`'s brief in it: then a version [`version`] does not
/// find may well be there.
pub(crate) fn unread(repo: &Path, change: &ChangeId) -> bool {
    slot(repo)
        .get_or_init(|| History::read(repo))
        .unread(change)
}

/// Where the history of `repo` is, once it is read.
fn slot(repo: &Path) -> Arc<OnceLock<History>> {
    let mut histories = HISTORIES.lock().expect("brief history lock poisoned");
    Arc::clone(histories.entry(repo.to_path_buf()).or_default())
}

/// The committed versions of the briefs of one repository.
#[derive(Debug)]
struct History {
    shallow: bool,
    /// git gave no answer about a repository that is there.
    failed: bool,
    index: Index,
    reader: Mutex<Reader>,
}

impl History {
    /// A git that answers nothing leaves a record unrecoverable, which the refusal says.
    fn read(repo: &Path) -> History {
        let place = Place::of(repo);
        let index = place.as_ref().and_then(|place| Index::current(repo, place));
        History {
            shallow: place.as_ref().is_some_and(|place| place.shallow.is_some()),
            failed: index.is_none() && repo.ancestors().any(|dir| dir.join(".git").exists()),
            index: index.unwrap_or_default(),
            reader: Mutex::new(Reader {
                repo: repo.to_path_buf(),
                objects: None,
                committed: BTreeMap::new(),
                digests: BTreeMap::new(),
                found: BTreeMap::new(),
                unread: BTreeSet::new(),
            }),
        }
    }

    fn version(&self, change: &ChangeId, recorded: &str) -> Option<Arc<Version>> {
        self.reader
            .lock()
            .expect("brief history lock poisoned")
            .version(&self.index, change, recorded)
    }

    fn unread(&self, change: &ChangeId) -> bool {
        self.failed
            || self
                .reader
                .lock()
                .expect("brief history lock poisoned")
                .unread(change)
    }
}

/// The format of the copy, in its name: a canon that writes another one keeps a copy of its own.
const FORMAT: u32 = 1;

/// Where the clone keeps the copy, and what cuts its history short or rewrites it.
struct Place {
    file: PathBuf,
    /// The digest of the clone's `shallow` file; `None` for a whole history.
    shallow: Option<String>,
    /// The digest of the clone's replace refs and `info/grafts`, which give a commit other parents than it has; `None`
    /// without either.
    rewrites: Option<String>,
}

impl Place {
    fn of(repo: &Path) -> Option<Place> {
        let said = GitCall::new(repo)
            .args([
                "rev-parse",
                "--path-format=absolute",
                "--git-common-dir",
                "--show-prefix",
                "--is-shallow-repository",
                // Each replace ref's value, then its name, which is the commit it replaces: asked of git here so that
                // no command runs another for it.
                "--glob=refs/replace/",
                "--symbolic-full-name",
                "--glob=refs/replace/",
            ])
            .run()
            .ok()?;
        let said = String::from_utf8_lossy(&said.stdout);
        let mut lines = said.lines();
        let (common, prefix, shallow) = (Path::new(lines.next()?), lines.next()?, lines.next()?);
        let mut rewrites = lines.collect::<Vec<_>>().join("\n").into_bytes();
        rewrites.extend(std::fs::read(common.join("info/grafts")).unwrap_or_default());
        Some(Place {
            // The ledger of a directory below the top of the work tree has briefs of its own.
            file: common.join(format!(
                "canon-brief-history-v{FORMAT}-{:.16}",
                sha256(prefix.as_bytes())
            )),
            shallow: (shallow == "true")
                .then(|| sha256(&std::fs::read(common.join("shallow")).unwrap_or_default())),
            rewrites: (!rewrites.is_empty()).then(|| sha256(&rewrites)),
        })
    }
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A commit that holds a version of a brief other than one of its parents does.
#[derive(Debug, Serialize, Deserialize)]
struct Commit {
    id: String,
    /// Those versions, by their place in [`Index::versions`].
    versions: Vec<usize>,
}

/// What a search of the history from `tips` lists.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    /// The commits every ref and every work tree stood at.
    tips: BTreeSet<String>,
    /// [`Place::shallow`] at the search. Deepening a clone brings commits below ones already searched.
    shallow: Option<String>,
    /// [`Place::rewrites`] at the search: other parents make another history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rewrites: Option<String>,
    /// Each version once, as its change and its blob: a busy repository has it in dozens of merges.
    versions: Vec<(String, String)>,
    /// In the order `git log --all` lists them, the newest first.
    commits: Vec<Commit>,
}

/// What a search of the history starts from: the ref of the records, else every ref.
fn every_tip() -> &'static str {
    code_commit::records_ref().unwrap_or("--all")
}

impl Index {
    /// The index of `repo` as its refs are now, from the kept copy as far as that goes. `None` when git cannot say.
    fn current(repo: &Path, place: &Place) -> Option<Index> {
        // What `git log --all` starts from: every ref, and the `HEAD` of every work tree.
        let tips = GitCall::new(repo)
            .args(["rev-list", every_tip(), "--no-walk=unsorted"])
            .tree_listing()
            .run()
            .ok()?;
        // In git's order: of two commits of one second a search lists first the one whose tip it was given first.
        let tips: Vec<String> = String::from_utf8_lossy(&tips.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        let kept = Index::load(&place.file)
            .filter(|kept| kept.shallow == place.shallow && kept.rewrites == place.rewrites);
        let index = match kept {
            Some(kept)
                if kept.tips.len() == tips.len()
                    && tips.iter().all(|tip| kept.tips.contains(tip)) =>
            {
                return Some(kept);
            }
            Some(kept) => kept.moved_to(repo, &tips),
            None => None,
        };
        let index = index.or_else(|| Index::whole(repo, tips, place))?;
        // A copy that cannot be written costs the next command its search.
        let _ = index.save(&place.file);
        Some(index)
    }

    /// The index of a repository nothing is kept of. `None` when git cannot say.
    fn whole(repo: &Path, tips: Vec<String>, place: &Place) -> Option<Index> {
        let mut index = Index {
            shallow: place.shallow.clone(),
            rewrites: place.rewrites.clone(),
            ..Index::default()
        };
        index.search(repo, &tips)?;
        index.tips = tips.into_iter().collect();
        Some(index)
    }

    /// The kept index brought to `tips`. `None` when git cannot say.
    fn moved_to(mut self, repo: &Path, tips: &[String]) -> Option<Index> {
        // Every commit a ref holds now, in the order of a search of everything. A walk without paths reads no tree, so it
        // costs a fraction of a search.
        let walk = GitCall::new(repo)
            .args(["rev-list", every_tip()])
            .tree_listing()
            .run()
            .ok()?;
        let walk = String::from_utf8_lossy(&walk.stdout);
        let held: HashMap<&str, usize> = walk.lines().zip(0..).collect();
        // git may have pruned a tip no ref holds, and refuses a range that names it.
        self.tips.retain(|tip| held.contains_key(tip.as_str()));
        let new: Vec<String> = tips
            .iter()
            .filter(|tip| !self.tips.contains(*tip))
            .cloned()
            .collect();
        self.search(repo, &new)?;
        self.commits
            .retain(|commit| held.contains_key(commit.id.as_str()));
        self.commits
            .sort_by_key(|commit| held.get(commit.id.as_str()).copied());
        // A tip that went between the two calls counts as new when it comes back.
        self.tips = tips
            .iter()
            .filter(|tip| held.contains_key(tip.as_str()))
            .cloned()
            .collect();
        Some(self)
    }

    /// Adds what the commits hold that `from` reaches and the tips searched so far do not: the one search of the history,
    /// over every brief, live or archived. `None` when git cannot say.
    fn search(&mut self, repo: &Path, from: &[String]) -> Option<()> {
        if from.is_empty() {
            return Some(());
        }
        let mut args = vec![
            "-c",
            "log.diffMerges=separate",
            "log",
            "--stdin",
            "--full-history",
            "-m",
            "--root",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--no-show-signature",
            "-z",
            "--format=commit %H",
        ];
        if !self.tips.is_empty() {
            // git leaves out a merge that differs only from a parent outside the range; a search of everything lists it.
            args.push("--sparse");
        }
        let live = format!(":(glob){}/*/brief.md", paths::CHANGES_DIR);
        let archived = format!(":(glob){}/archive/*/brief.md", paths::CHANGES_DIR);
        args.extend(["--", live.as_str(), archived.as_str()]);
        let log = GitCall::new(repo)
            .args(args)
            .stdin(range(from, &self.tips).as_bytes())
            .tree_listing()
            .run()
            .ok()?;
        let log = String::from_utf8_lossy(&log.stdout);

        let mut places: HashMap<(String, String), usize> = std::mem::take(&mut self.versions)
            .into_iter()
            .enumerate()
            .map(|(place, version)| (version, place))
            .collect();
        let mut found: Vec<Commit> = Vec::new();
        let mut fields = log.split('\0').map(|field| field.trim_start_matches('\n'));
        while let Some(field) = fields.next() {
            if let Some(id) = field.strip_prefix("commit ") {
                // A merge has a header for each parent it differs from.
                if found.last().is_none_or(|last| last.id != id) {
                    found.push(Commit {
                        id: id.to_string(),
                        versions: Vec::new(),
                    });
                }
            } else if let Some(entry) = field.strip_prefix(':') {
                // `<mode> <mode> <blob before> <blob after> <status>`, then the path.
                let blob = entry.split(' ').nth(3)?;
                let change = fields.next()?.rsplit('/').nth(1)?;
                if blob.bytes().all(|digit| digit == b'0') {
                    continue;
                }
                let next = places.len();
                let place = *places
                    .entry((change.to_string(), blob.to_string()))
                    .or_insert(next);
                let versions = &mut found.last_mut()?.versions;
                if !versions.contains(&place) {
                    versions.push(place);
                }
            }
        }
        let mut versions = vec![(String::new(), String::new()); places.len()];
        for (version, place) in places {
            versions[place] = version;
        }
        self.versions = versions;

        // A commit that only a dropped tip bounded is listed again.
        let known: HashSet<&str> = self.commits.iter().map(|known| known.id.as_str()).collect();
        found.retain(|commit| !commit.versions.is_empty() && !known.contains(commit.id.as_str()));
        self.commits.append(&mut found);
        Some(())
    }

    /// The versions of `change`'s brief, the newest first, each as the newest commit that holds it and its blob.
    fn of_change(&self, change: &ChangeId) -> Vec<(String, String)> {
        let mut seen = BTreeSet::new();
        self.commits
            .iter()
            .flat_map(|commit| commit.versions.iter().map(move |place| (commit, *place)))
            .filter(|(_, place)| self.versions[*place].0 == change.as_str() && seen.insert(*place))
            .map(|(commit, place)| (commit.id.clone(), self.versions[place].1.clone()))
            .collect()
    }

    /// The copy in `file`: the digest of what follows on its first line. `None` when it is missing or damaged.
    fn load(file: &Path) -> Option<Index> {
        let kept = std::fs::read(file).ok()?;
        let end = kept.iter().position(|byte| *byte == b'\n')?;
        let body = &kept[end + 1..];
        if sha256(body).as_bytes() != &kept[..end] {
            return None;
        }
        let index: Index = serde_json::from_slice(body).ok()?;
        index
            .commits
            .iter()
            .flat_map(|commit| &commit.versions)
            .all(|place| *place < index.versions.len())
            .then_some(index)
    }

    fn save(&self, file: &Path) -> std::io::Result<()> {
        let body = serde_json::to_vec(self)?;
        let mut kept = sha256(&body).into_bytes();
        kept.push(b'\n');
        kept.extend_from_slice(&body);
        canon_store::atomic::write_atomic(file, &kept)
    }
}

/// The commits `from` reaches and `not` does not, as `--stdin` takes them.
fn range(from: &[String], not: &BTreeSet<String>) -> String {
    let mut range = String::new();
    for commit in from {
        range.push_str(commit);
        range.push('\n');
    }
    for commit in not {
        range.push('^');
        range.push_str(commit);
        range.push('\n');
    }
    range
}

/// Reads the versions the records of a command ask for, each once.
#[derive(Debug)]
struct Reader {
    repo: PathBuf,
    objects: Option<CatFile>,
    /// [`Index::of_change`] of each change asked for.
    committed: BTreeMap<ChangeId, Arc<[(String, String)]>>,
    /// The whole-file digests of each version read; `None` for one that is not a text.
    digests: BTreeMap<String, Option<WholeFile>>,
    found: BTreeMap<(ChangeId, String), Option<Arc<Version>>>,
    /// The versions git did not give.
    unread: BTreeSet<String>,
}

impl Reader {
    fn version(
        &mut self,
        index: &Index,
        change: &ChangeId,
        recorded: &str,
    ) -> Option<Arc<Version>> {
        let key = (change.clone(), recorded.to_string());
        if let Some(known) = self.found.get(&key) {
            return known.clone();
        }
        let committed = Arc::clone(
            self.committed
                .entry(change.clone())
                .or_insert_with(|| index.of_change(change).into()),
        );
        let found = committed
            .iter()
            .find(|(_, blob)| self.holds(blob, recorded))
            .and_then(|(commit, blob)| {
                Some(Arc::new(Version {
                    text: self.text(blob)?,
                    required: self.required_at(commit),
                }))
            });
        self.found.insert(key, found.clone());
        found
    }

    /// Whether `recorded` is a whole-file digest of the text of `blob`.
    fn holds(&mut self, blob: &str, recorded: &str) -> bool {
        if !self.digests.contains_key(blob) {
            let digests = self.text(blob).as_deref().map(WholeFile::of);
            self.digests.insert(blob.to_string(), digests);
        }
        self.digests[blob]
            .as_ref()
            .is_some_and(|digests| digests.matches(recorded))
    }

    fn text(&mut self, blob: &str) -> Option<String> {
        let Some(bytes) = self.object(blob) else {
            self.unread.insert(blob.to_string());
            return None;
        };
        String::from_utf8(bytes).ok()
    }

    /// Whether a version of `change`'s brief is among those git did not give.
    fn unread(&self, change: &ChangeId) -> bool {
        self.committed
            .get(change)
            .is_some_and(|versions| versions.iter().any(|(_, blob)| self.unread.contains(blob)))
    }

    /// The sections the `canon.yaml` of `commit` requires; none without a file that parses.
    fn required_at(&mut self, commit: &str) -> Vec<String> {
        // `./` reads the path from `repo`, which need not be the top of the work tree.
        self.object(&format!("{commit}:./canon.yaml"))
            .and_then(|bytes| serde_yaml::from_slice::<serde_yaml::Value>(&bytes).ok())
            .map_or_default(|doc| contract::required_sections(&doc))
    }

    fn object(&mut self, name: &str) -> Option<Vec<u8>> {
        if self.objects.is_none() {
            self.objects = CatFile::spawn(&self.repo).ok();
        }
        match self.objects.as_mut().map(|objects| objects.read(name)) {
            Some(Ok(Some((_, bytes)))) => return Some(bytes),
            Some(Ok(None)) => {}
            // The next object starts a process of its own.
            Some(Err(_)) | None => self.objects = None,
        }
        // A partial clone fetches what it left out, within the deadline of a call.
        GitCall::new(&self.repo)
            .args(["cat-file", "blob", name])
            .tree_listing()
            .run()
            .ok()
            .map(|output| output.stdout)
    }
}
