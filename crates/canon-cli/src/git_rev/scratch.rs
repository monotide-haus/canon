//! The temporary index a code tree is computed in: opening it, adding the working tree and dropping what is not code.

use std::path::{Path, PathBuf};

use canon_model::path_glob::{Anchor, Glob};
use canon_store::git::ScratchIndex;

use crate::cli_error::CliError;
use crate::git_rev::files::{spec_root_prefixes, TempIndex};
use crate::git_rev::seed::{on_index, seed_index, Entry, Seed, GITLINK};
use crate::git_rev::{code_exclude, git, is_code, no_commit, text, why, work_tree_prefix};

/// Where the code trees of one repository are computed: what is not code in it, and a temporary index and object directory.
#[derive(Debug)]
pub(crate) struct Scratch {
    pub(crate) repo: PathBuf,
    pub(crate) exclude: Vec<Glob>,
    roots: Vec<String>,
    /// `repo` as git names it from the top of the work tree: empty, or a directory with its `/`.
    pub(crate) prefix: Vec<u8>,
    pub(crate) tmp: TempIndex,
    pub(crate) index: ScratchIndex,
}

/// The refusal of a code tree git could not compute.
pub(crate) fn uncomputed(why: String) -> CliError {
    no_commit(format!("git could not compute the code tree: {why}"))
}

impl Scratch {
    /// `COMMIT_REQUIRED` when `repo` is not a git work tree.
    pub(crate) fn open(repo: &Path) -> Result<Self, CliError> {
        let exclude = code_exclude(repo)?
            .iter()
            .map(|glob| Glob::new(glob, Anchor::Anywhere))
            .collect();
        let roots = spec_root_prefixes(repo)?;
        let prefix = work_tree_prefix(repo)?;
        let tmp = TempIndex::new();
        std::fs::create_dir_all(&tmp.0).map_err(|e| uncomputed(e.to_string()))?;
        let index = ScratchIndex::open(repo, &tmp.0).map_err(|e| uncomputed(why(&e)))?;
        Ok(Self {
            repo: repo.to_path_buf(),
            exclude,
            roots,
            prefix,
            tmp,
            index,
        })
    }

    /// [`is_code`] under this repository's settings.
    pub(crate) fn is_own_code(&self, path: &[u8]) -> bool {
        is_code(path, &self.roots, &self.exclude)
    }

    /// The entries of `records` (as [`Filtered::kept`] holds them) that lie in the repository's directory, each with
    /// its path from there; `None` when one of those paths is not UTF-8.
    pub(crate) fn own_records<'a>(&self, records: &'a [u8]) -> Option<Vec<(&'a str, &'a [u8])>> {
        records
            .split_inclusive(|&b| b == 0)
            .filter_map(|record| {
                let tab = record.iter().position(|&b| b == b'\t')?;
                let path = record[tab + 1..].strip_prefix(self.prefix.as_slice())?;
                Some(
                    std::str::from_utf8(path.strip_suffix(b"\0").unwrap_or(path))
                        .ok()
                        .map(|path| (path, record)),
                )
            })
            .collect()
    }

    /// The size of the committed blob of each of `entries`, in their order: none for a submodule, and none for an object
    /// that is not in the object store (a partial clone).
    pub(crate) fn blob_sizes(&self, entries: &[Entry<'_>]) -> Result<Vec<Option<u64>>, String> {
        let mut objects = Vec::new();
        let mut asked = 0;
        for entry in entries.iter().filter(|e| !e.head.starts_with(GITLINK)) {
            let object = entry
                .head
                .split(' ')
                .nth(1)
                .ok_or("the index listing does not read")?;
            objects.extend_from_slice(object.as_bytes());
            objects.push(b'\n');
            asked += 1;
        }
        let answers = on_index(
            &self.repo,
            &self.index,
            &["cat-file", "--batch-check=%(objectsize)"],
            Some(&objects),
        )?;
        let lines: Vec<&[u8]> = answers.split_inclusive(|&b| b == b'\n').collect();
        if lines.len() != asked {
            return Err("git did not answer for every object".to_string());
        }
        let mut lines = lines.into_iter();
        Ok(entries
            .iter()
            .map(|entry| {
                if entry.head.starts_with(GITLINK) {
                    return None;
                }
                let line = lines.next()?.strip_suffix(b"\n")?;
                std::str::from_utf8(line).ok()?.parse().ok()
            })
            .collect())
    }

    /// Write the tree of what is code in the temporary index. The entries that stay are written into a new index: git
    /// moves every later entry for each one it removes, which costs more than all the rest where most of a repository is
    /// records. With the entries of `last` it writes nothing: they make the tree it has.
    pub(crate) fn filtered(&self, last: Option<Filtered>) -> Result<Filtered, String> {
        let (repo, index) = (self.repo.as_path(), Some(&self.index));
        let whole_tree = ["ls-files", "-s", "-z", "--full-name", "--", ":/"];
        let listing = git(repo, index, &whole_tree, None)?.stdout;
        let mut keep = Vec::with_capacity(listing.len());
        let (mut any, mut dropped) = (false, false);
        for record in listing.split_inclusive(|&b| b == 0) {
            let path = record
                .iter()
                .position(|&b| b == b'\t')
                .map(|tab| {
                    record[tab + 1..]
                        .strip_suffix(b"\0")
                        .unwrap_or(&record[tab + 1..])
                })
                .ok_or("the index listing does not read")?;
            // What lies outside the repository's own directory is no question of its settings.
            if let Some(own) = path.strip_prefix(self.prefix.as_slice()) {
                if !self.is_own_code(own) {
                    dropped = true;
                    continue;
                }
                any = true;
            }
            keep.extend_from_slice(record);
        }
        if let Some(last) = last.filter(|last| last.kept == keep) {
            return Ok(last);
        }
        let tree = if dropped {
            self.rewritten(&keep)?
        } else {
            text(git(repo, index, &["write-tree"], None)?)
        };
        Ok(Filtered {
            tree,
            any,
            kept: keep,
        })
    }

    /// Make the temporary index hold `records` and nothing else, none with a stat, and write their tree.
    pub(crate) fn rewritten(&self, records: &[u8]) -> Result<String, String> {
        let (repo, index) = (self.repo.as_path(), Some(&self.index));
        std::fs::remove_file(self.index.index_file()).map_err(|e| e.to_string())?;
        git(
            repo,
            index,
            &["update-index", "-z", "--index-info"],
            Some(records),
        )?;
        // Every entry comes from a commit or from `git add`. The new index has no trees that vouch for the objects, and
        // git would look for each: one that a partial clone lacks is not needed for the id.
        Ok(text(git(
            repo,
            index,
            &["write-tree", "--missing-ok"],
            None,
        )?))
    }

    pub(crate) fn read_commit(&self, sha: &str) -> Result<(), String> {
        let _ = std::fs::remove_file(self.index.index_file());
        git(&self.repo, Some(&self.index), &["read-tree", sha], None).map(drop)
    }

    /// The code tree of commit `sha`.
    pub(crate) fn commit(&self, sha: &str) -> Result<String, String> {
        self.read_commit(sha)?;
        Ok(self.filtered(None)?.tree)
    }

    /// Read commit `head` into the temporary index: with the stat of the repository's own index, or, when that gives
    /// none, without it.
    pub(crate) fn seed(&self, head: Option<&str>) -> Result<Option<Seed>, String> {
        let _ = std::fs::remove_file(self.index.index_file());
        let Some(sha) = head else { return Ok(None) };
        if let Ok(seed) = seed_index(self, sha) {
            return Ok(Some(seed));
        }
        self.read_commit(sha)?;
        Ok(None)
    }

    /// The code tree of the working tree, over the commit the temporary index holds. `only` are the files that may differ
    /// from what the index holds: `git add` then reads no other. Without it, the whole directory.
    pub(crate) fn added(
        &self,
        only: Option<Named<'_>>,
        last: Option<Filtered>,
    ) -> Result<Filtered, String> {
        let (repo, index) = (self.repo.as_path(), Some(&self.index));
        let Some(only) = only else {
            git(repo, index, &["add", "-A", "--", "."], None)?;
            return self.filtered(last);
        };
        // A file the index holds is updated without a look at the ignore rules: named to `git add -A` in an ignored
        // directory, it is refused. It goes first, so that a file or a folder that took its place finds it gone.
        for (how, files) in [("-u", only.held), ("-A", only.new)] {
            // with no file named, `git add` would take every one
            if files.is_empty() {
                continue;
            }
            let args = [
                "--literal-pathspecs",
                "add",
                how,
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ];
            let named: Vec<u8> = files
                .iter()
                .flat_map(|path| path.bytes().chain([0]))
                .collect();
            git(repo, index, &args, Some(&named))?;
        }
        self.filtered(last)
    }
}

/// The files of a working tree that may differ from an index, relative to the repository.
#[derive(Clone, Copy)]
pub(crate) struct Named<'a> {
    /// Those the index has an entry for.
    pub(crate) held: &'a [&'a str],
    pub(crate) new: &'a [&'a str],
}

/// The code entries of a temporary index and the tree they make.
#[derive(Debug)]
pub(crate) struct Filtered {
    pub(crate) tree: String,
    /// Whether any code file is there.
    pub(crate) any: bool,
    /// The entries of the tree, as `git ls-files -s -z --full-name` lists them.
    pub(crate) kept: Vec<u8>,
}

impl Filtered {
    /// Whether the code of this working tree differs from that of the commit `seed` was read from: the two trees differ
    /// exactly when the code entries do. What lies outside the repository's directory is the commit's in both.
    pub(crate) fn differs_from(&self, seed: &Seed, prefix: &[u8]) -> bool {
        let mut committed = Some(seed.code.as_slice());
        for record in self.kept.split_inclusive(|&b| b == 0) {
            let own = record
                .iter()
                .position(|&b| b == b'\t')
                .is_some_and(|tab| record[tab + 1..].starts_with(prefix));
            if own {
                committed = committed.and_then(|rest| rest.strip_prefix(record));
            }
        }
        committed.is_none_or(|rest| !rest.is_empty())
    }
}
