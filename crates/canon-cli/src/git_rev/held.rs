//! The code tree as a command asks for it, and what one command or batch holds of a reading so that it computes it once.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use canon_store::code_commit;

use crate::cli_error::CliError;
use crate::git_rev::files::spec_root_prefixes;
use crate::git_rev::scratch::{uncomputed, Filtered, Scratch};
use crate::git_rev::seed::{copy_index, gone_attributes, on_index, os_path, unprove, Seed, Times};
#[cfg(doc)]
use crate::git_rev::{bind, differ::TreeDiffer};
use crate::git_rev::{code_exclude, no_commit, resolve_rev, CodeTree, DEFAULT_REV};

/// The code of one repository's working tree, read over its `HEAD`.
#[derive(Debug)]
pub(crate) struct Reading {
    /// The repository, its path resolved, and the commit the working tree was read over.
    of: (PathBuf, Option<String>),
    /// Whether the code is the commit's own, and nothing of the disk was read ([`code_commit::named`]).
    named: bool,
    pub(crate) scratch: Rc<Scratch>,
    pub(crate) tree: String,
    /// Whether any code file is there.
    any: bool,
    /// Whether the code differs from the commit's; `None` when the commit was not read in a way that tells.
    pub(crate) dirty: Option<bool>,
}

/// What a command holds of the code it has read.
#[derive(Debug, Default)]
struct HeldCode {
    readings: Vec<Rc<Reading>>,
    /// The code trees had from those kept between calls ([`kept_code_tree`]), by repository and commit.
    pub(crate) kept: Vec<((PathBuf, Option<String>), CodeTree)>,
    /// What a write computed of the kept trees, written once it has landed ([`keep_code_trees`]).
    unsaved: Option<crate::code_kept::CodeTrees>,
}

impl HeldCode {
    /// The code tree of the working tree over the commit `of` names, when it is here already.
    fn tree(&self, of: &(PathBuf, Option<String>), named: bool) -> Option<CodeTree> {
        let read = self
            .readings
            .iter()
            .find(|reading| reading.named == named && reading.of == *of)
            .and_then(|reading| {
                Some(CodeTree {
                    tree: reading.tree.clone(),
                    dirty: reading.dirty?,
                })
            });
        read.or_else(|| {
            let (_, code) = self.kept.iter().find(|(had, _)| had == of)?;
            Some(code.clone())
        })
    }
}

thread_local! {
    /// What the command on this thread holds; `None` while no command holds any.
    static HELD: RefCell<Option<HeldCode>> = const { RefCell::new(None) };
    /// The seeded index a batch keeps between its items; `None` outside a batch.
    static KEPT: RefCell<Option<Batch>> = const { RefCell::new(None) };
}

/// What a batch keeps between its items: nothing before the first of them that reads a working tree.
#[derive(Debug)]
struct Batch(Option<Kept>);

/// While it lives, what this thread reads of a working tree is read once and answered from then on
/// ([`hold_one_reading`]). Dropping it forgets every reading.
#[derive(Debug)]
#[must_use]
pub struct OneReading(PhantomData<Rc<()>>);

impl Drop for OneReading {
    fn drop(&mut self) {
        HELD.set(None);
    }
}

/// Hold the code of each working tree this thread reads, from here until the guard is dropped: one command computes it
/// once (#362). Only for a command that writes no code file, since a held reading does not see one: records and
/// everything else canon writes under `.canon/` and the spec roots are not code. It belongs to the command, never to the
/// process: a process that answers more than one (`canon dashboard`) takes none, and reads the files each time.
pub fn hold_one_reading() -> OneReading {
    HELD.set(Some(HeldCode::default()));
    OneReading(PhantomData)
}

/// While it lives, the index this thread seeds from a commit is kept for the next command that reads a working tree
/// ([`keep_code_index`]). Dropping it removes the index.
#[derive(Debug)]
#[must_use]
pub struct KeptIndex(PhantomData<Rc<()>>);

impl Drop for KeptIndex {
    fn drop(&mut self) {
        KEPT.set(None);
    }
}

/// Keep the seeded index from one command of this thread to the next, until the guard is dropped: the items of a batch
/// read the working tree as it is at each of them, and seed the index once. It is seeded again when `HEAD`, the settings
/// that say what code is, or the attributes of its code files are no longer what it was read from. What git's
/// configuration says reaches no file whose stat the seeding proved: its bytes are its blob's.
pub fn keep_code_index() -> KeptIndex {
    KEPT.set(Some(Batch(None)));
    KeptIndex(PhantomData)
}

/// A seeded index kept between commands: a copy of it as it was seeded, beside the one `git add` writes.
#[derive(Debug)]
struct Kept {
    /// The repository, its path resolved, and the commit.
    of: (PathBuf, String),
    /// `code.exclude` and the spec roots.
    settings: (Vec<String>, Vec<String>),
    pub(crate) scratch: Rc<Scratch>,
    seed: Seed,
    /// The last reading of the working tree over it.
    last: Filtered,
}

impl Scratch {
    /// The copy of the temporary index as it was seeded.
    pub(crate) fn seeded(&self) -> PathBuf {
        self.tmp.0.join("seeded")
    }
}

impl Kept {
    /// Put the index back as it was seeded, with a stat only where it still proves what it did; `false` when what the
    /// seeding read is no longer so.
    fn restored(&self) -> bool {
        let (repo, index) = (self.scratch.repo.as_path(), &self.scratch.index);
        copy_index(&self.scratch.seeded(), index.index_file()).is_ok()
            && on_index(
                repo,
                index,
                &["check-attr", "-z", "--stdin", "-a"],
                Some(&self.seed.asked),
            )
            .is_ok_and(|attributes| attributes == self.seed.attributes)
            && self.seed.gone
                == self
                    .seed
                    .rules
                    .iter()
                    .any(|path| gone_attributes(repo, path))
            && unprove(repo, index, &self.changed_since_seeding()).is_ok()
    }

    /// The entries proven at the seeding whose file does not have the times it had then, to the nanosecond. `git add`
    /// alone would not do: it compares seconds, and takes a file edited again within one, at the same size and
    /// modification time, for unchanged.
    fn changed_since_seeding(&self) -> Vec<u8> {
        let repo = self.scratch.repo.as_path();
        let mut changed = Vec::new();
        let records = self.seed.proven.split_inclusive(|&b| b == 0);
        for (record, times) in records.zip(&self.seed.times) {
            let now = record
                .iter()
                .position(|&b| b == b'\t')
                .and_then(|tab| record[tab + 1..].strip_prefix(self.scratch.prefix.as_slice()))
                .and_then(|path| path.strip_suffix(b"\0"))
                .and_then(os_path)
                .and_then(|path| Times::of(&repo.join(path)));
            if now != Some(*times) {
                changed.extend_from_slice(record);
            }
        }
        changed
    }
}

/// Read the working tree of the repository `of` names, over its commit, into an index of its own.
fn read_fresh(repo: &Path, of: (PathBuf, Option<String>)) -> Result<Reading, CliError> {
    let scratch = Scratch::open(repo)?;
    let seed = scratch.seed(of.1.as_deref()).map_err(uncomputed)?;
    let read = scratch.added(None, None).map_err(uncomputed)?;
    let dirty = seed.map(|seed| read.differs_from(&seed, &scratch.prefix));
    Ok(Reading {
        of,
        named: false,
        scratch: Rc::new(scratch),
        tree: read.tree,
        any: read.any,
        dirty,
    })
}

/// [`read_fresh`] over commit `sha`, with the index `kept` holds when that still stands, and keeping the one seeded
/// here otherwise.
fn read_kept(
    repo: &Path,
    of: (PathBuf, Option<String>),
    sha: &str,
    kept: &mut Option<Kept>,
) -> Result<Reading, CliError> {
    let key = (of.0.clone(), sha.to_string());
    let settings = (code_exclude(repo)?, spec_root_prefixes(repo)?);
    let stands = kept
        .take()
        .filter(|held| held.of == key && held.settings == settings && held.restored());
    let (scratch, seed, read) = if let Some(held) = stands {
        let read = held
            .scratch
            .added(None, Some(held.last))
            .map_err(uncomputed)?;
        (held.scratch, Some(held.seed), read)
    } else {
        let scratch = Rc::new(Scratch::open(repo)?);
        let seed = scratch.seed(Some(sha)).map_err(uncomputed)?;
        // Without the copy nothing is kept, and the next command seeds again.
        let seed =
            seed.filter(|_| copy_index(scratch.index.index_file(), &scratch.seeded()).is_ok());
        let read = scratch.added(None, None).map_err(uncomputed)?;
        (scratch, seed, read)
    };
    let dirty = seed
        .as_ref()
        .map(|seed| read.differs_from(seed, &scratch.prefix));
    let reading = Reading {
        of,
        named: false,
        scratch: Rc::clone(&scratch),
        tree: read.tree.clone(),
        any: read.any,
        dirty,
    };
    *kept = seed.map(|seed| Kept {
        of: key,
        settings,
        scratch,
        seed,
        last: read,
    });
    Ok(reading)
}

/// Read the code of the commit `of` names, which stands for the working tree, into an index of its own. The index a batch
/// keeps is a working tree's: it is neither used nor replaced.
fn read_named(repo: &Path, of: (PathBuf, Option<String>)) -> Result<Reading, CliError> {
    let Some(sha) = &of.1 else {
        return Err(no_commit(
            "the commit whose code is judged is not in this directory",
        ));
    };
    let scratch = Scratch::open(repo)?;
    scratch.read_commit(sha).map_err(uncomputed)?;
    let read = scratch.filtered(None).map_err(uncomputed)?;
    Ok(Reading {
        of,
        named: true,
        scratch: Rc::new(scratch),
        tree: read.tree,
        any: read.any,
        dirty: Some(false),
    })
}

/// The code of the working tree of `repo` over `head`, or of the commit that stands for it: the one the command holds,
/// else one read now.
pub(crate) fn read_worktree(repo: &Path, head: Option<String>) -> Result<Rc<Reading>, CliError> {
    read_code(repo, head, code_commit::named().is_some())
}

/// What a reading of `repo` over `head` is held by.
pub(crate) fn of(repo: &Path, head: Option<String>) -> (PathBuf, Option<String>) {
    let repo = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    (repo, head)
}

/// [`worktree_code_tree`] over commit `head` for a write, which records the tree: from the trees kept between calls
/// ([`crate::code_kept`]) where they hold, else computed so that it can be kept, which happens once the write has landed
/// ([`keep_code_trees`]). A command that holds its reading asks once. A batch has its own kept index ([`keep_code_index`]).
pub(crate) fn kept_code_tree(repo: &Path, head: String) -> Result<CodeTree, CliError> {
    if KEPT.with_borrow(Option::is_some) {
        return worktree_code_tree(repo, Some(head));
    }
    let of = of(repo, Some(head));
    let named = code_commit::named().is_some();
    if let Some(code) = HELD.with_borrow(|held| held.as_ref()?.tree(&of, named)) {
        return Ok(code);
    }
    let mut trees = crate::code_kept::CodeTrees::open(repo);
    let kept = trees.worktree().and_then(|tree| {
        let committed = trees.commit(of.1.as_deref()?)?;
        Some(CodeTree {
            dirty: tree != committed,
            tree,
        })
    });
    let code = match kept {
        Some(code) => code,
        None => worktree_code_tree(repo, of.1.clone())?,
    };
    HELD.with_borrow_mut(|held| {
        if let Some(held) = held {
            held.kept.push((of, code.clone()));
            held.unsaved = Some(trees);
        }
    });
    Ok(code)
}

/// Writes the code trees the write of this command computed, once it has landed: a refused one leaves no file.
pub fn keep_code_trees() {
    if let Some(trees) = HELD.with_borrow_mut(|held| held.as_mut()?.unsaved.take()) {
        trees.save();
    }
}

/// The tree id of the working tree's code over commit `head` where nothing has to be computed over the whole work tree for
/// it: the command holds it, or the trees kept between calls answer. Nothing is kept here.
fn taken_tree(repo: &Path, head: String) -> Option<String> {
    if KEPT.with_borrow(Option::is_some) {
        return None;
    }
    let of = of(repo, Some(head));
    let named = code_commit::named().is_some();
    HELD.with_borrow(|held| held.as_ref()?.tree(&of, named))
        .map(|code| code.tree)
        .or_else(|| crate::code_kept::CodeTrees::taking(repo).worktree())
}

/// [`taken_tree`] of the working tree as it is now; `None` where only a computation answers ([`TreeDiffer`]).
pub fn kept_worktree_tree(repo: &Path) -> Option<String> {
    taken_tree(repo, resolve_rev(repo, DEFAULT_REV).ok()?)
}

/// The tree id of the code of the working tree as it is now, as [`bind`] records it, keeping nothing; [`TreeDiffer`] holds
/// the files too.
///
/// # Errors
/// As [`TreeDiffer::new`].
pub fn worktree_tree(repo: &Path) -> Result<String, CliError> {
    let head = resolve_rev(repo, DEFAULT_REV).ok();
    if let Some(tree) = head.clone().and_then(|head| taken_tree(repo, head)) {
        return Ok(tree);
    }
    Ok(read_worktree(repo, head)?.tree.clone())
}

/// [`read_worktree`], where `named` says that `head` stands for the working tree.
pub(crate) fn read_code(
    repo: &Path,
    head: Option<String>,
    named: bool,
) -> Result<Rc<Reading>, CliError> {
    let of = of(repo, head);
    let held = HELD.with_borrow(|held| {
        held.iter()
            .flat_map(|held| &held.readings)
            .find(|reading| reading.named == named && reading.of == of)
            .cloned()
    });
    if let Some(reading) = held {
        return Ok(reading);
    }
    let reading = if named {
        read_named(repo, of)?
    } else {
        KEPT.with_borrow_mut(|batch| match (batch, of.1.clone()) {
            (Some(Batch(kept)), Some(sha)) => read_kept(repo, of, &sha, kept),
            _ => read_fresh(repo, of),
        })?
    };
    let reading = Rc::new(reading);
    HELD.with_borrow_mut(|held| {
        if let Some(held) = held {
            held.readings.push(Rc::clone(&reading));
        }
    });
    Ok(reading)
}

/// The code tree of the working tree (`rev` is `None`) or of a commit. The commit [`code_commit::named`] names stands
/// for the working tree.
///
/// Files are read into a temporary index: for a commit `git read-tree <sha>`;
/// for the working tree `HEAD`'s tree (when there is a commit) followed by
/// `git add -A`, so tracked and untracked files count, gitignored files do not
/// and a deleted file is gone. `.canon/`, every configured spec root and the
/// `code.exclude` globs ([`code_exclude`]) are then removed and `git write-tree`
/// names the rest. Never `<rev>^{tree}`. `dirty` is whether the working tree's
/// code tree differs from `HEAD`'s (true when there is no commit yet and the
/// working tree holds code); it is false for a named rev. A directory that is
/// not a git work tree is `COMMIT_REQUIRED`. A caller that does not read
/// `dirty` takes [`TreeDiffer::tree`].
pub fn code_tree(repo: &Path, rev: Option<&str>) -> Result<CodeTree, CliError> {
    if let Some(rev) = rev {
        let scratch = Scratch::open(repo)?;
        let sha = resolve_rev(repo, rev)?;
        let tree = scratch.commit(&sha).map_err(uncomputed)?;
        return Ok(CodeTree { tree, dirty: false });
    }
    worktree_code_tree(repo, resolve_rev(repo, DEFAULT_REV).ok())
}

/// [`code_tree`] of the working tree over `head`.
fn worktree_code_tree(repo: &Path, head: Option<String>) -> Result<CodeTree, CliError> {
    let reading = read_worktree(repo, head)?;
    let dirty = match (&reading.of.1, reading.dirty) {
        (_, Some(dirty)) => dirty,
        (Some(sha), None) => reading.scratch.commit(sha).map_err(uncomputed)? != reading.tree,
        (None, None) => reading.any,
    };
    Ok(CodeTree {
        tree: reading.tree.clone(),
        dirty,
    })
}
