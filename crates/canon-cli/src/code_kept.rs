//! The code trees a command asks for, kept under `.canon/index/` (#374): a write records them and keeps them once it has
//! landed, `status` and the gate check take what is kept, and a read of one change does both. Each is computed by
//! [`crate::git_rev`]: nothing here says what a code tree is.
//!
//! # A commit's
//! Kept by its id: a commit's tree never changes. What is not code, where the repository lies in its work tree and the
//! replace refs are what else it takes, and a change of any drops all that is kept.
//!
//! # The working tree's
//! Computed once over `HEAD` as ever, which leaves `HEAD`'s code in an index of its own ([`paths::CODE_INDEX_FILE`]) and,
//! for each of its files, the times it had while it was as committed. From then on `git add` is given only the files that
//! may differ: those `git status` names, and those whose times no longer prove them committed. `status` alone would not
//! do: it compares whole seconds, and says nothing of an entry marked assume-unchanged. No file is read where none may
//! differ, and the tree of a state already computed is answered from the file.
//!
//! The whole directory is read again where what reaches files `status` does not name has changed: git's settings, an
//! attributes file, a submodule, the exclusion list. Nothing is kept where times cannot prove a file: with an entry marked
//! assume-unchanged or skip-worktree, a submodule, or a code file a `filter` rewrites, whose program is in none of these.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_model::path_glob::{Anchor, Glob};
use canon_model::paths;
use canon_store::code_commit;
use canon_store::git::GitCall;
use canon_store::git_tier::FileStamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::git_rev::{
    code_exclude, code_tree, code_tree_from, code_tree_keeping, is_code, spec_root_prefixes, Times,
    INDEX_CONFIG,
};

/// What the file has to say of itself to be read: this canon, and this shape.
const MADE_BY: &str = concat!("canon ", env!("CARGO_PKG_VERSION"), " code 2");

/// The most files of `HEAD` that may be listed only because they were changed a moment before the computation; with more,
/// `HEAD`'s code is not kept, and the next call computes it again.
const UNSETTLED: usize = 32;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Held {
    made_by: String,
    /// The digest of [`Place`] and the settings that say what code is.
    settings: String,
    /// The code tree of each commit, by its id.
    commits: BTreeMap<String, String>,
    base: Option<Base>,
    dirty: Option<Dirty>,
}

/// `HEAD`'s code as a computation found it.
#[derive(Debug, Serialize, Deserialize)]
struct Base {
    /// `HEAD`'s tree.
    head: String,
    /// The digest of git's settings and of the attribute and ignore files outside the work tree.
    config: String,
    /// The directories that hold a code file, from the repository, and the digest of the attribute files in and above
    /// them.
    dirs: Vec<String>,
    attributes: String,
    /// `HEAD`'s code tree.
    tree: String,
    /// The digest of the index file.
    index: String,
    /// The code files, in the order of git's index, each with the times it had while it was as committed; none for one
    /// that has to be read whatever its times.
    files: Vec<(String, Option<Times>)>,
}

impl Base {
    fn at(&self, path: &str) -> Option<usize> {
        self.files
            .binary_search_by(|(file, _)| file.as_str().cmp(path))
            .ok()
    }
}

/// The tree of a working tree that differs from `HEAD`.
#[derive(Debug, Serialize, Deserialize)]
struct Dirty {
    /// The digest of all it was computed from ([`Place::state`]).
    state: String,
    tree: String,
}

/// Where the repository stands, asked of git in one call.
#[derive(Debug)]
struct Place {
    /// The repository as git names it from the top of the work tree: empty, or a directory with its `/`.
    prefix: String,
    head_tree: String,
    head: String,
    /// The clone's own attributes and ignore files.
    attributes: PathBuf,
    ignored: PathBuf,
    exclude: Vec<Glob>,
    roots: Vec<String>,
}

/// A file `git status` names.
struct Change<'a> {
    /// From the repository.
    path: &'a str,
    untracked: bool,
    submodule: bool,
}

/// How the working tree's tree was had.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// No file may differ: `HEAD`'s.
    Committed,
    /// A state computed before.
    Kept,
    /// `git add` was given the files that may differ.
    Named,
    /// The whole directory was read, and `HEAD`'s code kept from it.
    Whole,
}

#[derive(Debug)]
pub(crate) struct CodeTrees {
    repo: PathBuf,
    /// Whether `HEAD`'s code is kept where it is not yet ([`Self::open`]), which costs more than a computation alone.
    keeping: bool,
    /// `None` where nothing may be kept: every tree is then computed, as a read of every change computes it.
    place: Option<Place>,
    held: Held,
    /// The index file to write beside what is held.
    index: Option<Vec<u8>>,
    changed: bool,
    /// `None` for the computation that keeps nothing.
    #[cfg(test)]
    way: Option<Way>,
}

/// What one git call wrote; `None` for one that did not succeed.
fn said(repo: &Path, args: &[&str], stdin: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut call = GitCall::new(repo)
        .args(INDEX_CONFIG)
        .args(args)
        .no_lazy_fetch()
        .tree_listing();
    if let Some(bytes) = stdin {
        call = call.stdin(bytes);
    }
    call.run().ok().map(|out| out.stdout)
}

fn feed(hash: &mut Sha256, part: &[u8]) {
    hash.update(part.len().to_le_bytes());
    hash.update(part);
}

fn hex(hash: Sha256) -> String {
    format!("{:x}", hash.finalize())
}

fn digest(bytes: &[u8]) -> String {
    hex(Sha256::new_with_prefix(bytes))
}

/// Adds the state of the file at `path` to `hash`; `false` for one changed too lately for its times to tell the next
/// change apart.
fn state_of(hash: &mut Sha256, path: &Path) -> bool {
    let times = Times::of(path);
    for part in times.map_or_default(<[u32; 4]>::from) {
        hash.update(part.to_le_bytes());
    }
    hash.update([u8::from(times.is_some())]);
    times.is_none_or(|times| times.older_than(FileStamp::SETTLE))
}

/// The files that may differ from what `base` holds: those `status` names, and each of its own whose times do not prove it
/// committed; in order. And those of them `base` has no entry for that are in git's index, which git may yet ignore.
fn differing<'a>(
    repo: &Path,
    base: &'a Base,
    changes: &[Change<'a>],
) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut paths: BTreeSet<&str> = changes.iter().map(|change| change.path).collect();
    paths.extend(
        base.files
            .iter()
            .filter(|(path, proof)| {
                proof.is_none_or(|proof| Times::of(&repo.join(path)) != Some(proof))
            })
            .map(|(path, _)| path.as_str()),
    );
    // one that is neither there nor in `HEAD` is nothing to add, and git refuses to be named it
    paths.retain(|path| {
        base.at(path).is_some() || std::fs::symlink_metadata(repo.join(path)).is_ok()
    });
    let staged = changes
        .iter()
        .filter(|change| {
            !change.untracked && base.at(change.path).is_none() && paths.contains(change.path)
        })
        .map(|change| change.path)
        .collect();
    (paths.into_iter().collect(), staged)
}

impl Place {
    fn of(repo: &Path) -> Option<(Place, String)> {
        let head = code_commit::head();
        let said = said(
            repo,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "info/attributes",
                "--git-path",
                "info/exclude",
                "--show-prefix",
                &format!("{head}^{{tree}}"),
                &format!("{head}^{{commit}}"),
                // each replace ref's value, then its name, which is the commit it replaces
                "--glob=refs/replace/",
                "--symbolic-full-name",
                "--glob=refs/replace/",
            ],
            None,
        )?;
        let said = String::from_utf8(said).ok()?;
        let mut lines = said.lines();
        let attributes = PathBuf::from(lines.next()?);
        let ignored = PathBuf::from(lines.next()?);
        let prefix = lines.next()?.to_string();
        let head_tree = lines.next()?.to_string();
        let head = lines.next()?.to_string();
        let exclude = code_exclude(repo).ok()?;
        let roots = spec_root_prefixes(repo).ok()?;
        let mut hash = Sha256::new();
        // the lengths keep the last entry of one list from reading as the first of the next
        for length in [exclude.len(), roots.len()] {
            feed(&mut hash, &length.to_le_bytes());
        }
        for part in exclude
            .iter()
            .chain(&roots)
            .map(String::as_str)
            .chain([prefix.as_str()])
            .chain(lines)
        {
            feed(&mut hash, part.as_bytes());
        }
        let place = Place {
            prefix,
            head_tree,
            head,
            attributes,
            ignored,
            exclude: exclude
                .iter()
                .map(|glob| Glob::new(glob, Anchor::Anywhere))
                .collect(),
            roots,
        };
        Some((place, hex(hash)))
    }

    /// The digest of the settings of git that reach a file on its way into git, and of the attribute and ignore files that
    /// are in no work tree. `None` with `attr.tree` set: attributes are then read from what that names, which moves while
    /// the setting stands, so nothing of the working tree is kept or used.
    fn config(&self, repo: &Path) -> Option<String> {
        let listed = said(repo, &["config", "--list", "-z"], None)?;
        let mut hash = Sha256::new();
        let (mut attributes, mut ignored) = (None, None);
        for entry in listed.split(|&b| b == 0) {
            if entry.starts_with(b"attr.tree\n") {
                return None;
            }
            if [b"core.".as_slice(), b"filter.", b"attr."]
                .iter()
                .any(|section| entry.starts_with(section))
            {
                feed(&mut hash, entry);
            }
            let named = |key: &[u8]| {
                entry
                    .strip_prefix(key)
                    .map(|path| String::from_utf8_lossy(path).into_owned())
            };
            attributes = named(b"core.attributesfile\n").or(attributes);
            ignored = named(b"core.excludesfile\n").or(ignored);
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        // the file git reads where the setting names none
        let beside = |name: &str| {
            std::env::var_os("XDG_CONFIG_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|home| home.join(".config")))
                .map(|dir| dir.join("git").join(name))
        };
        let global = |setting: Option<String>, name: &str| match setting {
            Some(path) => match (path.strip_prefix("~/"), &home) {
                (Some(rest), Some(home)) => Some(home.join(rest)),
                _ => Some(repo.join(path)),
            },
            None => beside(name),
        };
        for path in [
            Some(self.attributes.clone()),
            global(attributes, "attributes"),
            Some(PathBuf::from("/etc/gitattributes")),
            Some(self.ignored.clone()),
            global(ignored, "ignore"),
        ] {
            let read = path.and_then(|path| std::fs::read(path).ok());
            feed(&mut hash, &read.unwrap_or_default());
        }
        Some(hex(hash))
    }

    /// What `git status` says of the repository's directory, records and specs aside.
    fn status(&self, repo: &Path) -> Option<Vec<u8>> {
        let others: Vec<String> = std::iter::once(paths::CANON_DIR)
            .chain(self.roots.iter().map(String::as_str))
            .map(|dir| format!(":(exclude,literal){dir}"))
            .collect();
        let mut args = vec![
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=none",
            "--",
            ".",
        ];
        args.extend(others.iter().map(String::as_str));
        said(repo, &args, None)
    }

    /// The code and attributes files of a [`Self::status`]; `None` for one that reads otherwise.
    fn changes<'a>(&self, listed: &'a [u8]) -> Option<Vec<Change<'a>>> {
        let mut changes = Vec::new();
        for record in listed.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            // the fields before the path, by the kind of the record
            let before = match record[0] {
                b'1' => 8,
                b'u' => 10,
                b'?' => 1,
                _ => return None,
            };
            // the third field of a tracked entry says whether it is a submodule
            let submodule =
                record[0] != b'?' && record.split(|&b| b == b' ').nth(2)?.starts_with(b"S");
            let path = record
                .splitn(before + 1, |&b| b == b' ')
                .nth(before)?
                .strip_prefix(self.prefix.as_bytes())?;
            let path = std::str::from_utf8(path).ok()?;
            if is_code(path.as_bytes(), &self.roots, &self.exclude) || is_attributes(path) {
                changes.push(Change {
                    path,
                    untracked: record[0] == b'?',
                    submodule,
                });
            }
        }
        Some(changes)
    }

    /// Whether a change of a code file of the index shows in its times: none is marked assume-unchanged or skip-worktree,
    /// none is a submodule, and no `filter` rewrites one.
    fn keepable(&self, repo: &Path) -> bool {
        let Some(listed) = said(repo, &["ls-files", "-s", "-v", "-z", "--", "."], None) else {
            return false;
        };
        let mut asked = Vec::new();
        for record in listed
            .split(|&b| b == 0)
            .filter(|record| !record.is_empty())
        {
            let Some(tab) = record.iter().position(|&b| b == b'\t') else {
                return false;
            };
            let path = &record[tab + 1..];
            if !is_code(path, &self.roots, &self.exclude) {
                continue;
            }
            // `H` is an entry with no mark; 160000 is a submodule
            if !record.starts_with(b"H ") || record[2..].starts_with(b"160000 ") {
                return false;
            }
            asked.extend_from_slice(path);
            asked.push(0);
        }
        said(
            repo,
            &["check-attr", "-z", "--stdin", "filter"],
            Some(&asked),
        )
        .is_some_and(|answered| {
            answered
                .split(|&b| b == 0)
                .skip(2)
                .step_by(3)
                .all(|value| value == b"unspecified" || value == b"unset")
        })
    }

    /// The digest of everything the tree of a working tree that differs from `base` is computed from, and whether every
    /// file of it has been left alone long enough. A file of `staged` is in the tree unless it is ignored, which `status`
    /// does not say of a file in git's index: the `.gitignore` files that reach it are part of its state.
    fn state(
        &self,
        repo: &Path,
        base: &Base,
        listed: &[u8],
        paths: &[&str],
        staged: &[&str],
    ) -> (String, bool) {
        let mut hash = Sha256::new();
        for part in [&base.head, &base.config, &base.attributes] {
            feed(&mut hash, part.as_bytes());
        }
        feed(&mut hash, listed);
        let mut settled = true;
        for path in paths {
            feed(&mut hash, path.as_bytes());
            settled &= state_of(&mut hash, &repo.join(path));
        }
        // an attributes file git ignores reaches a file of a new directory too, and `status` does not name it
        let new_dirs: BTreeSet<&str> = paths
            .iter()
            .filter(|path| base.at(path).is_none())
            .flat_map(|path| path.match_indices('/').map(|(at, _)| &path[..at]))
            .filter(|dir| {
                base.dirs
                    .binary_search_by(|held| held.as_str().cmp(dir))
                    .is_err()
            })
            .collect();
        for dir in new_dirs {
            settled &= state_of(&mut hash, &repo.join(dir).join(".gitattributes"));
        }
        if !staged.is_empty() {
            let mut dirs = BTreeSet::from([""]);
            for path in staged {
                dirs.extend(path.match_indices('/').map(|(at, _)| &path[..at]));
            }
            for dir in dirs {
                settled &= state_of(&mut hash, &repo.join(dir).join(".gitignore"));
            }
            for above in self.above(repo) {
                settled &= state_of(&mut hash, &above.join(".gitignore"));
            }
        }
        (hex(hash), settled)
    }

    /// The directories of the work tree above the repository's.
    fn above<'a>(&self, repo: &'a Path) -> impl Iterator<Item = &'a Path> {
        repo.ancestors()
            .skip(1)
            .take(self.prefix.matches('/').count())
    }

    /// The digest of the attributes files that reach a file in `dirs`, and whether all of them have been left alone long
    /// enough.
    fn attributes(&self, repo: &Path, dirs: &[String]) -> (String, bool) {
        let mut hash = Sha256::new();
        let mut settled = true;
        for dir in dirs {
            settled &= state_of(&mut hash, &repo.join(dir).join(".gitattributes"));
        }
        for above in self.above(repo) {
            settled &= state_of(&mut hash, &above.join(".gitattributes"));
        }
        (hex(hash), settled)
    }
}

fn is_attributes(path: &str) -> bool {
    path.rsplit('/').next() == Some(".gitattributes")
}

/// The directories of `files` and those above them, the repository's own as the empty one.
fn dirs_of(files: &[(String, Option<Times>)]) -> Vec<String> {
    let mut dirs = BTreeSet::from([""]);
    for (path, _) in files {
        let mut dir = path.as_str();
        while let Some((parent, _)) = dir.rsplit_once('/') {
            if !dirs.insert(parent) {
                break;
            }
            dir = parent;
        }
    }
    dirs.into_iter().map(str::to_string).collect()
}

/// The code tree of the working tree (`commit` is `None`) or of a commit, computed.
fn computed(repo: &Path, commit: Option<&str>) -> Option<String> {
    code_tree(repo, commit).ok().map(|code| code.tree)
}

impl CodeTrees {
    pub(crate) fn open(repo: &Path) -> CodeTrees {
        let (place, settings) = match Place::of(repo) {
            Some((place, settings)) => (Some(place), settings),
            None => (None, String::new()),
        };
        let held = canon_store::eio::read(repo.join(paths::CODE_TREE_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Held>(&bytes).ok())
            .filter(|held| held.made_by == MADE_BY && held.settings == settings)
            .unwrap_or_else(|| Held {
                made_by: MADE_BY.to_string(),
                settings,
                ..Held::default()
            });
        CodeTrees {
            repo: repo.to_path_buf(),
            keeping: true,
            place,
            held,
            index: None,
            changed: false,
            #[cfg(test)]
            way: None,
        }
    }

    /// [`Self::open`] for a call that takes what is kept and writes nothing: where nothing kept answers, the tree is
    /// computed alone.
    pub(crate) fn taking(repo: &Path) -> CodeTrees {
        CodeTrees {
            keeping: false,
            ..CodeTrees::open(repo)
        }
    }

    /// The code tree of commit `commit`; `None` when it cannot be computed, or this clone does not hold the commit. A
    /// partial clone would ask its remote for it, and once more at each call where the remote lacks it too. A commit's tree
    /// cannot change, so a kept one is the answer also once the clone holds the commit no more.
    pub(crate) fn commit(&mut self, commit: &str) -> Option<String> {
        // only a full id says the same commit for ever
        let named = self.place.is_some()
            && commit.len() == 40
            && commit.bytes().all(|b| b.is_ascii_hexdigit());
        if let Some(tree) = named.then(|| self.held.commits.get(commit)).flatten() {
            return Some(tree.clone());
        }
        // `HEAD`'s own is what its code is kept with
        let heads = |base: &&Base| {
            self.place
                .as_ref()
                .is_some_and(|place| place.head == commit && place.head_tree == base.head)
        };
        if let Some(tree) = self
            .held
            .base
            .as_ref()
            .filter(heads)
            .map(|b| b.tree.clone())
        {
            // under the commit too, which stays when `HEAD` moves
            if named {
                self.held.commits.insert(commit.to_string(), tree.clone());
                self.changed = true;
            }
            return Some(tree);
        }
        if matches!(
            canon_gate::staleness::commit_is_here(&self.repo, commit),
            Ok(false)
        ) {
            return None;
        }
        let tree = computed(&self.repo, Some(commit))?;
        if named {
            self.held.commits.insert(commit.to_string(), tree.clone());
            self.changed = true;
        }
        Some(tree)
    }

    /// The code tree of the working tree as it is now; `None` when it cannot be computed, or, of a call that takes
    /// ([`Self::taking`]), when nothing kept answers.
    pub(crate) fn worktree(&mut self) -> Option<String> {
        // `commit` asks whether there is a `place`, so it keeps its own while the named commit is looked up
        if code_commit::named().is_some() {
            if let Some(head) = self.place.as_ref().map(|place| place.head.clone()) {
                return self.commit(&head);
            }
        }
        let Some(place) = self.place.take() else {
            return self.computed_to_keep();
        };
        let tree = self.over_head(&place).or_else(|| self.computed_to_keep());
        self.place = Some(place);
        tree
    }

    /// The computation for a call that keeps; one that takes computes for itself, and gets `dirty` with it.
    fn computed_to_keep(&self) -> Option<String> {
        self.keeping.then(|| computed(&self.repo, None)).flatten()
    }

    /// The working tree's tree from what is kept of `HEAD`, or computed so that it can be kept; `None` where only the
    /// computation that keeps nothing answers.
    fn over_head(&mut self, place: &Place) -> Option<String> {
        // nothing is kept to answer from, and this call keeps nothing: git is not asked what differs
        if !self.keeping && self.held.base.is_none() {
            return None;
        }
        let repo = self.repo.as_path();
        let config = place.config(repo)?;
        let listed = place.status(repo)?;
        let changes = place.changes(&listed)?;
        // what an attributes file or a submodule changes reaches files `status` does not name, and so does a commit in a
        // repository inside the work tree, which `status` names as a directory whatever it holds
        if changes.iter().any(|change| {
            change.submodule || change.path.ends_with('/') || is_attributes(change.path)
        }) {
            return None;
        }
        let Held { base, dirty, .. } = &mut self.held;
        if let Some(base) = base.as_ref().filter(|base| {
            base.head == place.head_tree
                && base.config == config
                && place.attributes(repo, &base.dirs).0 == base.attributes
        }) {
            let (paths, staged) = differing(repo, base, &changes);
            if paths.is_empty() {
                #[cfg(test)]
                self.way.replace(Way::Committed);
                return Some(base.tree.clone());
            }
            let (before, settled) = place.state(repo, base, &listed, &paths, &staged);
            if let Some(kept) = dirty.as_ref().filter(|kept| kept.state == before) {
                #[cfg(test)]
                self.way.replace(Way::Kept);
                return Some(kept.tree.clone());
            }
            let (held, new): (Vec<&str>, Vec<&str>) =
                paths.iter().partition(|path| base.at(path).is_some());
            let index = canon_store::eio::read(repo.join(paths::CODE_INDEX_FILE))
                .ok()
                .filter(|bytes| digest(bytes) == base.index);
            if let Some(index) = index {
                let tree = code_tree_from(repo, &index, &held, &new, &staged)?;
                #[cfg(test)]
                self.way.replace(Way::Named);
                // what is kept is what stood before the tree was computed and still stands after
                if settled && place.state(repo, base, &listed, &paths, &staged).0 == before {
                    *dirty = Some(Dirty {
                        state: before,
                        tree: tree.clone(),
                    });
                    self.changed = true;
                }
                return Some(tree);
            }
        }
        if !self.keeping {
            return None;
        }
        self.whole(place, config, &listed, &changes)
    }

    /// Computes the tree over the whole directory, and keeps `HEAD`'s code as the computation found it, and the tree
    /// under the state it was computed from. `None` where `HEAD`'s code cannot be kept.
    fn whole(
        &mut self,
        place: &Place,
        config: String,
        listed: &[u8],
        changes: &[Change<'_>],
    ) -> Option<String> {
        let repo = self.repo.as_path();
        if !place.keepable(repo) {
            return None;
        }
        let times_of = |path: &str| Times::of(&repo.join(path));
        let named: BTreeMap<&str, Option<Times>> = changes
            .iter()
            .map(|change| (change.path, times_of(change.path)))
            .collect();
        let mut before = Vec::new();
        let computed = code_tree_keeping(repo, &place.head, |files| {
            before = files.iter().map(|path| times_of(path)).collect();
        })?;
        #[cfg(test)]
        self.way.replace(Way::Whole);
        let mut unsettled = 0;
        let files: Vec<(String, Option<Times>)> = computed
            .committed
            .into_iter()
            .zip(&before)
            .map(|((path, committed), times)| {
                let proof = times.filter(|_| committed);
                let settled = proof.filter(|times| times.older_than(FileStamp::SETTLE));
                unsettled += usize::from(proof.is_some() && settled.is_none());
                (path, settled)
            })
            .collect();
        let dirs = dirs_of(&files);
        let (attributes, settled) = place.attributes(repo, &dirs);
        if unsettled > UNSETTLED || !settled {
            return Some(computed.tree);
        }
        let base = Base {
            head: place.head_tree.clone(),
            config,
            dirs,
            attributes,
            tree: computed.start.tree,
            index: digest(&computed.start.index),
            files,
        };
        let (paths, staged) = differing(repo, &base, changes);
        // The computed tree is that of the state the next call finds, unless a file changed meanwhile or the tree holds
        // one that no call would be told of.
        let stood = !paths.is_empty()
            && paths.iter().all(|&path| {
                let then = match base.at(path) {
                    Some(at) => before[at],
                    None => named.get(path).copied().flatten(),
                };
                times_of(path) == then
            })
            && computed
                .files
                .iter()
                .all(|file| base.at(file).is_some() || paths.binary_search(&file.as_str()).is_ok())
            && place.status(repo).is_some_and(|now| now == listed);
        if stood {
            let (state, settled) = place.state(repo, &base, listed, &paths, &staged);
            if settled {
                self.held.dirty = Some(Dirty {
                    state,
                    tree: computed.tree.clone(),
                });
            }
        }
        self.held.base = Some(base);
        self.index = Some(computed.start.index);
        self.changed = true;
        Some(computed.tree)
    }

    /// Writes what was computed for the next call. What cannot be written is computed again.
    pub(crate) fn save(self) {
        if !self.changed {
            return;
        }
        let file = self.repo.join(paths::CODE_TREE_FILE);
        let (Some(dir), Ok(bytes)) = (file.parent(), serde_json::to_vec(&self.held)) else {
            return;
        };
        if crate::search::index::prepare_dir(dir).is_ok() {
            // the index first: what is held names it by its digest
            if let Some(index) = &self.index {
                let index_file = self.repo.join(paths::CODE_INDEX_FILE);
                let _unwritten = canon_store::atomic::write_rebuildable(&index_file, index);
            }
            let _unwritten = canon_store::atomic::write_rebuildable(&file, &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

    fn git(repo: &Path, args: &[&str]) -> String {
        let out = GitCall::new(repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{args:?}: {error}"));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Writes `text` with the time of an hour ago, so that the file counts as left alone.
    fn write(repo: &Path, path: &str, text: &str) {
        let file = repo.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        aged(&file, SystemTime::now() - Duration::from_secs(3600));
    }

    fn aged(file: &Path, at: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    /// Ages every file git has just written below `dir`. A symlink keeps its time.
    fn settle(dir: &Path) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() && entry.file_name() != ".git" {
                settle(&entry.path());
            } else if kind.is_file() {
                let modified = entry.metadata().unwrap().modified().unwrap();
                if modified
                    .elapsed()
                    .is_ok_and(|age| age < Duration::from_secs(60))
                {
                    aged(&entry.path(), SystemTime::now() - Duration::from_mins(30));
                }
            }
        }
    }

    fn commit(repo: &Path) {
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", "x"]);
    }

    const YAML: &str = "code:\n  exclude: [\"canon.yaml\", \"notes/**\", \".gitignore\"]\n";

    /// A repository in the folder `app` of its work tree, with code inside and outside it, all committed.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().to_path_buf();
        git(&top, &["init", "-q", "-b", "main"]);
        let app = top.join("app");
        write(&app, "canon.yaml", YAML);
        write(&app, ".gitignore", "ignored/\n");
        for file in [
            "src/a.rs",
            "src/b.rs",
            "src/e.rs",
            "src/g/h.rs",
            "src/s p.rs",
        ] {
            write(&app, file, "1\n");
        }
        write(&app, "notes/n.txt", "1\n");
        write(&top, "outside.rs", "1\n");
        commit(&top);
        (dir, app)
    }

    /// Asks as a call does: what is kept is read, used and written.
    fn ask(app: &Path) -> (String, Option<Way>) {
        let mut trees = CodeTrees::open(app);
        let tree = trees.worktree().unwrap();
        let way = trees.way;
        trees.save();
        (tree, way)
    }

    const PLANTED: &str = "0000000000000000000000000000000000000000";

    /// Puts something of its own into what is kept: a later answer of it was taken from the file.
    fn plant(app: &Path, change: impl FnOnce(&mut Held)) {
        let mut trees = CodeTrees::open(app);
        change(&mut trees.held);
        trees.changed = true;
        trees.save();
    }

    /// Keeps `HEAD`'s code with [`PLANTED`] as its tree.
    fn kept(app: &Path) {
        assert_eq!(Some(ask(app).0), computed(app, None));
        plant(app, |held| {
            held.base.as_mut().expect("HEAD's code is kept").tree = PLANTED.to_string();
        });
        assert_eq!(
            ask(app),
            (PLANTED.to_string(), Some(Way::Committed)),
            "the kept tree is used while nothing changes"
        );
    }

    /// After `change`, the answer is the computed one.
    fn answers_as_computed_after(change: impl FnOnce(&Path)) {
        let (_dir, app) = repo();
        kept(&app);
        change(&app);
        assert_eq!(Some(ask(&app).0), computed(&app, None));
    }

    /// With `change` made before the first call, nothing of the working tree is kept.
    fn keeps_nothing_after(change: impl FnOnce(&Path)) {
        let (_dir, app) = repo();
        change(&app);
        assert_eq!(Some(ask(&app).0), computed(&app, None));
        let held = CodeTrees::open(&app).held;
        assert!(held.base.is_none() && held.dirty.is_none());
    }

    #[test]
    fn an_edited_file() {
        answers_as_computed_after(|app| write(app, "src/a.rs", "22\n"));
    }

    #[test]
    fn a_new_untracked_file() {
        answers_as_computed_after(|app| write(app, "src/new.rs", "1\n"));
    }

    #[test]
    fn a_deleted_file() {
        answers_as_computed_after(|app| std::fs::remove_file(app.join("src/b.rs")).unwrap());
    }

    #[test]
    fn a_staged_change() {
        answers_as_computed_after(|app| {
            write(app, "src/a.rs", "22\n");
            git(app, &["add", "src/a.rs"]);
        });
    }

    #[test]
    fn a_file_assumed_unchanged_and_edited() {
        answers_as_computed_after(|app| {
            git(app, &["update-index", "--assume-unchanged", "src/a.rs"]);
            write(app, "src/a.rs", "22\n");
            assert_eq!(
                git(app, &["status", "--porcelain"]),
                "",
                "git does not tell"
            );
        });
        keeps_nothing_after(|app| {
            git(app, &["update-index", "--assume-unchanged", "src/a.rs"]);
        });
        keeps_nothing_after(|app| {
            git(app, &["update-index", "--skip-worktree", "src/a.rs"]);
        });
    }

    #[test]
    fn another_head() {
        // a commit that changes code outside the repository's folder touches no file that `status` or the times tell of
        answers_as_computed_after(|app| {
            let top = app.parent().unwrap();
            write(top, "outside.rs", "22\n");
            commit(top);
        });
    }

    #[test]
    fn a_changed_exclusion_list() {
        // `canon.yaml` is no code itself, so only the settings say that `src/b.rs` no longer is
        answers_as_computed_after(|app| {
            write(app, "canon.yaml", &YAML.replace("notes/**", "src/b.rs"));
        });
    }

    #[test]
    fn a_file_edited_within_the_second_and_left_at_its_size_and_time() {
        let (_dir, app) = repo();
        let file = app.join("src/a.rs");
        let time = std::fs::metadata(&file).unwrap().modified().unwrap();
        kept(&app);
        // `git status` compares whole seconds, so what the index notes and the edit have to fall in one
        for _ in 0..20 {
            write(&app, "src/a.rs", "1\n");
            aged(&file, time);
            git(&app, &["update-index", "--refresh"]);
            std::fs::write(&file, "2\n").unwrap();
            aged(&file, time);
            if git(&app, &["status", "--porcelain"]).is_empty() {
                assert_eq!(Some(ask(&app).0), computed(&app, None));
                return;
            }
        }
        panic!("git told of every such edit");
    }

    #[test]
    fn the_tree_of_a_dirty_state_is_computed_once() {
        let (_dir, app) = repo();
        kept(&app);
        write(&app, "src/a.rs", "22\n");
        let tree = computed(&app, None).unwrap();
        assert_eq!(ask(&app), (tree.clone(), Some(Way::Named)));
        assert_eq!(ask(&app), (tree, Some(Way::Kept)));
        plant(&app, |held| {
            held.dirty.as_mut().unwrap().tree = PLANTED.to_string();
        });
        assert_eq!(ask(&app).0, PLANTED);
    }

    #[test]
    fn a_call_that_finds_a_dirty_tree_first_keeps_its_tree_too() {
        let (_dir, app) = repo();
        write(&app, "src/a.rs", "22\n");
        let tree = computed(&app, None).unwrap();
        assert_eq!(ask(&app), (tree.clone(), Some(Way::Whole)));
        assert_eq!(ask(&app), (tree, Some(Way::Kept)));
    }

    /// About thirty states one after another over what the states before them kept: each answer is the whole
    /// computation's.
    #[cfg(unix)]
    #[test]
    fn every_state_answers_as_the_whole_computation() {
        use std::os::unix::fs::{symlink, PermissionsExt as _};
        use Way::{Committed, Kept, Named, Whole};

        let (_dir, app) = repo();
        let top = app.parent().unwrap().to_path_buf();
        let at = |path: &str| app.join(path);
        let run = |args: &[&str]| {
            git(&app, args);
        };
        let remove = |path: &str| std::fs::remove_file(at(path)).unwrap();
        let link = |target: &str, path: &str| {
            std::fs::remove_file(at(path)).unwrap();
            symlink(target, at(path)).unwrap();
        };
        let mode = |path: &str, bits| {
            std::fs::set_permissions(at(path), std::fs::Permissions::from_mode(bits)).unwrap();
        };
        // `way` is how the tree has to be had; `None` for the computation that keeps nothing
        let state = |name: &str, way: Option<Way>, change: &dyn Fn()| {
            change();
            settle(&top);
            let computed = computed(&app, None).unwrap();
            assert_eq!(ask(&app), (computed.clone(), way), "{name}");
            assert_eq!(ask(&app).0, computed, "{name}, asked again");
        };

        state("all committed", Some(Whole), &|| {});
        state("edited", Some(Named), &|| write(&app, "src/a.rs", "22\n"));
        // the same size and time, and `status` says what it said
        state("edited again within the second", Some(Named), &|| {
            let time = std::fs::metadata(at("src/a.rs"))
                .unwrap()
                .modified()
                .unwrap();
            std::fs::write(at("src/a.rs"), "33\n").unwrap();
            aged(&at("src/a.rs"), time);
        });
        state("edited back", Some(Named), &|| {
            write(&app, "src/a.rs", "1\n");
        });
        state("deleted", Some(Named), &|| remove("src/b.rs"));
        state("renamed, staged", Some(Named), &|| {
            run(&["checkout", "-q", "--", "src/b.rs"]);
            run(&["mv", "src/b.rs", "src/c.rs"]);
        });
        state("renamed on disk", Some(Named), &|| {
            std::fs::rename(at("src/a.rs"), at("src/d.rs")).unwrap();
        });
        state("untracked", Some(Named), &|| {
            write(&app, "src/new.rs", "1\n");
        });
        state("ignored", Some(Kept), &|| {
            write(&app, "ignored/x.rs", "1\n");
        });
        state("ignored, added by force", Some(Named), &|| {
            run(&["add", "-f", "ignored/x.rs"]);
        });
        state("ignored, added and edited", Some(Named), &|| {
            write(&app, "ignored/x.rs", "22\n");
        });
        state("the rules changed", Some(Named), &|| {
            write(&app, ".gitignore", "ignored/\nother/\n");
        });
        // `status` says of both files what it said, and the one added by name is no longer ignored
        state("the rule that ignored it gone", Some(Named), &|| {
            write(&app, ".gitignore", "other/\n");
        });
        state("the rule back", Some(Named), &|| {
            write(&app, ".gitignore", "ignored/\n");
        });
        state("committed", Some(Whole), &|| commit(&top));
        state("ignored and tracked, edited", Some(Named), &|| {
            write(&app, "ignored/x.rs", "333\n");
        });
        state("made executable", Some(Named), &|| mode("src/d.rs", 0o755));
        state("made plain", Some(Named), &|| mode("src/d.rs", 0o644));
        state("a symlink for a file", Some(Named), &|| {
            link("d.rs", "src/c.rs");
        });
        state("the symlink pointed elsewhere", Some(Named), &|| {
            link("e.rs", "src/c.rs");
        });
        state("a file for the symlink", Some(Named), &|| {
            remove("src/c.rs");
            write(&app, "src/c.rs", "1\n");
        });
        state("a folder for a file", Some(Named), &|| {
            remove("src/e.rs");
            write(&app, "src/e.rs/f.rs", "1\n");
        });
        state("a file for a folder", Some(Named), &|| {
            std::fs::remove_dir_all(at("src/g")).unwrap();
            write(&app, "src/g", "1\n");
        });
        state("staged, then edited again", Some(Named), &|| {
            write(&app, "src/d.rs", "22\n");
            run(&["add", "src/d.rs"]);
            write(&app, "src/d.rs", "333\n");
        });
        state("unstaged", Some(Named), &|| run(&["reset", "-q"]));
        state("an excluded path touched", Some(Named), &|| {
            write(&app, "notes/n.txt", "22\n");
            write(&app, "notes/new.txt", "1\n");
        });
        state("names git would read as patterns", Some(Named), &|| {
            write(&app, "src/[d].rs", "1\n");
            write(&app, "src/*.rs", "1\n");
            write(&app, "src/s p.rs", "22\n");
        });
        state("out of the index only", Some(Named), &|| {
            run(&["rm", "-q", "--cached", "src/d.rs"]);
        });
        state("assumed unchanged and edited", Some(Named), &|| {
            run(&["update-index", "--assume-unchanged", "src/c.rs"]);
            write(&app, "src/c.rs", "22\n");
        });
        state("no longer ignored", Some(Named), &|| {
            write(&app, "ignored/y.rs", "1\n");
            write(&app, ".gitignore", "other/\n");
        });
        state("an attributes file", None, &|| {
            write(&app, "src/.gitattributes", "*.rs text eol=crlf\n");
            write(&app, "src/d.rs", "1\r\n2\r\n");
        });
        state("the attributes file gone", Some(Named), &|| {
            remove("src/.gitattributes");
        });
        state("all as committed again", Some(Named), &|| {
            run(&["update-index", "--no-assume-unchanged", "src/c.rs"]);
            run(&["reset", "-q", "--hard"]);
            run(&["clean", "-qfd"]);
        });
        state("another commit, a file edited", Some(Whole), &|| {
            run(&["checkout", "-q", "-b", "other", "HEAD~1"]);
            write(&app, "src/a.rs", "22\n");
        });
        // git does not add a path that goes through a symlink, so the whole directory is read
        state("a symlink for a folder", None, &|| {
            std::fs::create_dir_all(at("moved")).unwrap();
            std::fs::rename(at("src/g/h.rs"), at("moved/h.rs")).unwrap();
            std::fs::remove_dir(at("src/g")).unwrap();
            symlink("../moved", at("src/g")).unwrap();
        });
        state("committed with the symlink", Some(Whole), &|| commit(&top));
        state("edited after that", Some(Named), &|| {
            write(&app, "src/a.rs", "333\n");
        });
        state("edited back to committed", Some(Named), &|| {
            run(&["checkout", "-q", "--", "src/a.rs"]);
        });
        // `Committed` is what a state no file of which was touched since answers
        state("left alone after a commit", Some(Whole), &|| {
            // a symlink cannot be given an old time, and one made a moment ago is read by every call
            run(&["rm", "-q", "src/g"]);
            run(&["commit", "-q", "-m", "y"]);
            write(&top, "outside.rs", "22\n");
            commit(&top);
        });
        state("nothing touched", Some(Committed), &|| {});
    }

    #[test]
    fn an_exclusion_that_becomes_a_spec_root() {
        let (_dir, app) = repo();
        write(&app, "src/docs/a.rs", "1\n");
        write(&app, "docs/b.rs", "1\n");
        let yaml = |exclude: &str, roots: &str| {
            format!("code:\n  exclude: [{exclude}]\nspecs:\n  roots: [{roots}]\n")
        };
        let other = "{ id: \"app\", root: \"app\" }";
        write(&app, "canon.yaml", &yaml("\"canon.yaml\", \"docs\"", other));
        commit(&app);
        kept(&app);
        // the same words in the same order, one of them now in the second list
        let docs = format!("{{ id: \"docs\", root: \"docs\" }}, {other}");
        write(&app, "canon.yaml", &yaml("\"canon.yaml\"", &docs));
        assert_eq!(Some(ask(&app).0), computed(&app, None));
    }

    /// `attr.tree` names a ref, which moves while the setting and every file stand.
    #[test]
    fn attributes_read_from_a_ref() {
        let (dir, app) = repo();
        let top = dir.path();
        let point = |attributes: &str| {
            let put = |args: &[&str], stdin: &str| {
                let out = GitCall::new(top)
                    .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                    .args(args)
                    .stdin(stdin.as_bytes())
                    .run()
                    .unwrap();
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            };
            let blob = put(&["hash-object", "-w", "--stdin"], attributes);
            let tree = put(
                &["mktree"],
                &format!("100644 blob {blob}\t.gitattributes\n"),
            );
            let commit = put(&["commit-tree", &tree, "-m", "a"], "");
            git(top, &["update-ref", "refs/heads/attrs", &commit]);
        };
        point("*.rs -text\n");
        git(top, &["config", "attr.tree", "refs/heads/attrs"]);
        write(&app, "src/new.rs", "1\r\n");
        let as_it_is = computed(&app, None).unwrap();
        assert_eq!(ask(&app).0, as_it_is);
        let held = CodeTrees::open(&app).held;
        assert!(held.base.is_none() && held.dirty.is_none());
        point("*.rs text eol=lf\n");
        let converted = computed(&app, None).unwrap();
        assert_ne!(converted, as_it_is);
        assert_eq!(ask(&app).0, converted);
    }

    #[test]
    fn a_commit_keeps_its_tree() {
        let (_dir, app) = repo();
        let head = git(&app, &["rev-parse", "HEAD"]).trim().to_string();
        let mut trees = CodeTrees::open(&app);
        assert_eq!(trees.commit(&head), computed(&app, Some(&head)));
        trees.held.commits.insert(head.clone(), PLANTED.to_string());
        trees.save();
        assert_eq!(CodeTrees::open(&app).commit(&head).unwrap(), PLANTED);
        write(&app, "canon.yaml", &YAML.replace("notes/**", "src/b.rs"));
        assert_eq!(
            CodeTrees::open(&app).commit(&head),
            computed(&app, Some(&head))
        );
    }

    /// `status` says of a repository inside the work tree only that it is there, and its directory keeps its times.
    #[cfg(unix)]
    #[test]
    fn a_commit_inside_a_nested_repository() {
        let (_dir, app) = repo();
        let nested = app.join("vendor/lib");
        write(&nested, "x.rs", "1\n");
        git(&nested, &["init", "-q", "-b", "main"]);
        commit(&nested);
        // the directory as one left alone, which is what lets a dirty state be kept
        std::fs::File::open(&nested)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        let before = computed(&app, None).unwrap();
        assert_eq!(ask(&app).0, before);
        assert_eq!(ask(&app).0, before);
        write(&nested, "x.rs", "22\n");
        commit(&nested);
        let after = computed(&app, None).unwrap();
        assert_ne!(after, before, "the tree links the nested commit");
        assert_eq!(ask(&app).0, after);
    }
}
