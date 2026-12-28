//! Comparing the working tree's code with that of earlier commits.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use crate::cli_error::CliError;
#[cfg(doc)]
use crate::git_rev::held::code_tree;
use crate::git_rev::held::{read_worktree, Reading};
use crate::git_rev::scratch::{Named, Scratch};
use crate::git_rev::seed::{copy_index, on_index};
use crate::git_rev::{git, resolve_rev, DEFAULT_REV};

/// `HEAD`'s code in a temporary index, which a later computation of the working tree's code tree starts from
/// ([`code_tree_from`]).
#[derive(Debug)]
pub(crate) struct Start {
    /// The index file: every entry as committed, none with a stat, so that `git add` reads each file it is given.
    pub(crate) index: Vec<u8>,
    /// `HEAD`'s code tree: that of a working tree in which no code file differs from it.
    pub(crate) tree: String,
}

/// What [`code_tree_keeping`] computed, and what a later computation can start from.
#[derive(Debug)]
pub(crate) struct Computed {
    pub(crate) tree: String,
    pub(crate) start: Start,
    /// The code files of the computed tree, relative to the repository.
    pub(crate) files: Vec<String>,
    /// Those of `HEAD`, in the order of the index, each with whether the computed tree holds it as committed.
    pub(crate) committed: Vec<(String, bool)>,
}

/// The working tree's code tree over commit `head`, computed as [`code_tree`] computes it. `before` is told the code
/// files of `head` before any of them is read from disk. `None` where git does not answer or a path is not UTF-8:
/// [`code_tree`] then says why.
pub(crate) fn code_tree_keeping(
    repo: &Path,
    head: &str,
    before: impl FnOnce(&[&str]),
) -> Option<Computed> {
    let scratch = Scratch::open(repo).ok()?;
    scratch.seed(Some(head)).ok()?;
    copy_index(scratch.index.index_file(), &scratch.seeded()).ok()?;
    let committed = scratch.filtered(None).ok()?;
    let records = committed.kept.clone();
    scratch.rewritten(&records).ok()?;
    let start = Start {
        index: std::fs::read(scratch.index.index_file()).ok()?,
        tree: committed.tree.clone(),
    };
    let own = scratch.own_records(&records)?;
    before(&own.iter().map(|(path, _)| *path).collect::<Vec<_>>());
    copy_index(&scratch.seeded(), scratch.index.index_file()).ok()?;
    let now = scratch.added(None, Some(committed)).ok()?;
    let found = scratch.own_records(&now.kept)?;
    let held: HashSet<&[u8]> = found.iter().map(|(_, record)| *record).collect();
    Some(Computed {
        start,
        committed: own
            .iter()
            .map(|(path, record)| (path.to_string(), held.contains(record)))
            .collect(),
        files: found.iter().map(|(path, _)| path.to_string()).collect(),
        tree: now.tree,
    })
}

/// The working tree's code tree from the index `start` holds ([`Start::index`]): `git add` is given the files `held`,
/// which `start` has, and `new`, which it has not, and reads no other: every other code file has to be as `start` has it.
/// `staged` are those of `new` that git may ignore: `git add -A` leaves an ignored one out, and refuses to be named one.
/// `None` where git does not answer.
pub(crate) fn code_tree_from(
    repo: &Path,
    start: &[u8],
    held: &[&str],
    new: &[&str],
    staged: &[&str],
) -> Option<String> {
    let scratch = Scratch::open(repo).ok()?;
    std::fs::write(scratch.index.index_file(), start).ok()?;
    let ignored = if staged.is_empty() {
        Vec::new()
    } else {
        let mut args = vec![
            "--literal-pathspecs",
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--",
        ];
        args.extend_from_slice(staged);
        on_index(repo, &scratch.index, &args, None).ok()?
    };
    let ignored: HashSet<&[u8]> = ignored.split(|&b| b == 0).collect();
    let new: Vec<&str> = new
        .iter()
        .copied()
        .filter(|path| !ignored.contains(path.as_bytes()))
        .collect();
    let only = Named { held, new: &new };
    Some(scratch.added(Some(only), None).ok()?.tree)
}

/// The code of the working tree as it is now, held in a scratch object directory so that the code tree
/// of a commit can be compared with it (0.38): the paths that differ, and the files there are. A code tree is
/// never an object of the repository (it is the commit's tree with `.canon/`, the spec roots and the
/// `code.exclude` globs removed), so the old tree is recomputed from the commit an evidence record names and
/// trusted only when it comes out as the id the record carries.
#[derive(Debug)]
pub struct TreeDiffer {
    now: Rc<Reading>,
    /// The code tree of each commit asked about, `None` where it cannot be read.
    old: RefCell<HashMap<String, Option<String>>>,
}

impl TreeDiffer {
    /// The working tree's code, as [`code_tree`] reads it. Outside a git work tree the answer is `COMMIT_REQUIRED`.
    pub fn new(repo: &Path) -> Result<Self, CliError> {
        let head = resolve_rev(repo, DEFAULT_REV).ok();
        Ok(Self {
            now: read_worktree(repo, head)?,
            old: RefCell::default(),
        })
    }

    /// The code tree of commit `sha`, read once however many records name it.
    fn commit_tree(&self, sha: &str) -> Option<String> {
        if let Some(known) = self.old.borrow().get(sha) {
            return known.clone();
        }
        let tree = self.now.scratch.commit(sha).ok();
        self.old.borrow_mut().insert(sha.to_string(), tree.clone());
        tree
    }

    /// The tree id of the working tree's code.
    pub fn tree(&self) -> &str {
        &self.now.tree
    }

    /// Every code file of the working tree, repo-relative with `/` separators.
    pub fn files(&self) -> Option<Vec<String>> {
        let listing = git(
            &self.now.scratch.repo,
            Some(&self.now.scratch.index),
            &["ls-tree", "-r", "-z", "--name-only", &self.now.tree],
            None,
        )
        .ok()?
        .stdout;
        Some(
            listing
                .split(|&b| b == 0)
                .filter(|p| !p.is_empty())
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect(),
        )
    }

    /// The paths that differ between the code tree of commit `sha` and the working tree's: added, modified and
    /// deleted files, a renamed file as its old and its new path. `None` when the old tree cannot be had: the
    /// commit is gone, or its code tree is not `recorded` (the record was made over uncommitted code, or
    /// `code.exclude` changed since).
    pub fn changed_since(&self, sha: &str, recorded: &str) -> Option<Vec<String>> {
        let old = self.commit_tree(sha)?;
        if old != recorded {
            return None;
        }
        if old == self.now.tree {
            return Some(Vec::new());
        }
        let listing = git(
            &self.now.scratch.repo,
            Some(&self.now.scratch.index),
            &[
                "diff-tree",
                "-r",
                "-z",
                "--no-renames",
                "--name-only",
                &old,
                &self.now.tree,
            ],
            None,
        )
        .ok()?
        .stdout;
        let mut paths: Vec<String> = listing
            .split(|&b| b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect();
        paths.sort();
        paths.dedup();
        Some(paths)
    }
}
