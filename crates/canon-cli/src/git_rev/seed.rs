//! Seeding a temporary index from a commit while keeping the stat that proves a file unchanged.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use canon_store::git::{GitCall, ScratchIndex};

use crate::git_rev::scratch::Scratch;
use crate::git_rev::{git, text, why, INDEX_CONFIG};

/// One call on the seeded index. It never fetches an object from a remote: what a partial clone lacks is unknown here.
pub(crate) fn on_index(
    repo: &Path,
    index: &ScratchIndex,
    args: &[&str],
    stdin: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let mut call = GitCall::new(repo)
        .args(INDEX_CONFIG)
        .args(args)
        .scratch(index)
        .no_lazy_fetch()
        .tree_listing();
    if let Some(bytes) = stdin {
        call = call.stdin(bytes);
    }
    call.run().map(|out| out.stdout).map_err(|e| why(&e))
}

/// The change time and the modification time of a file, each as the seconds and nanoseconds an index entry holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "[u32; 4]", into = "[u32; 4]")]
pub(crate) struct Times {
    /// Always zero where the system has none.
    changed: (u32, u32),
    modified: (u32, u32),
}

impl From<[u32; 4]> for Times {
    fn from([changed, changed_nanos, modified, modified_nanos]: [u32; 4]) -> Self {
        Self {
            changed: (changed, changed_nanos),
            modified: (modified, modified_nanos),
        }
    }
}

impl From<Times> for [u32; 4] {
    fn from(times: Times) -> Self {
        let (changed, modified) = (times.changed, times.modified);
        [changed.0, changed.1, modified.0, modified.1]
    }
}

impl Times {
    /// Whether the file was modified longer than `ago` before now: one changed later may change again within one tick of
    /// the file system's clock and keep these times.
    pub(crate) fn older_than(self, ago: std::time::Duration) -> bool {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .is_ok_and(|now| now.as_secs().saturating_sub(self.modified.0.into()) > ago.as_secs())
    }

    /// The times of the file at `path` now; `None` when there is none.
    #[cfg(unix)]
    pub(crate) fn of(path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt as _;
        let file = std::fs::symlink_metadata(path).ok()?;
        // An index entry keeps the low 32 bits.
        let low = |value: i64| u32::try_from(value & 0xffff_ffff).ok();
        Some(Self {
            changed: (low(file.ctime())?, low(file.ctime_nsec())?),
            modified: (low(file.mtime())?, low(file.mtime_nsec())?),
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let modified = std::fs::symlink_metadata(path).ok()?.modified().ok()?;
        let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Self {
            changed: (0, 0),
            modified: (u32::try_from(since.as_secs()).ok()?, since.subsec_nanos()),
        })
    }
}

/// The path git names by these bytes; `None` when this system has no such path.
#[cfg(unix)]
pub(crate) fn os_path(bytes: &[u8]) -> Option<&Path> {
    use std::os::unix::ffi::OsStrExt as _;
    Some(Path::new(std::ffi::OsStr::from_bytes(bytes)))
}

#[cfg(not(unix))]
pub(crate) fn os_path(bytes: &[u8]) -> Option<&Path> {
    std::str::from_utf8(bytes).ok().map(Path::new)
}

/// An entry of the seeded index, from one record of `git ls-files -s -z --debug`.
pub(crate) struct Entry<'a> {
    /// `<mode> <object> <stage>`, as `git update-index --index-info` takes it.
    pub(crate) head: &'a str,
    /// Relative to the directory git ran in.
    path: &'a [u8],
    /// When the file changed and when it was modified, as its stat was cached.
    pub(crate) times: Times,
    /// The size of the file when its stat was cached; zero for an entry git itself no longer trusts.
    size: u64,
    /// No flag is set: not assumed unchanged, not left out of the work tree, not an intent to add.
    plain: bool,
}

impl Entry<'_> {
    /// Append this entry as `git update-index --index-info` takes it, its path from the top of the work tree.
    fn record(&self, prefix: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(self.head.as_bytes());
        out.push(b'\t');
        out.extend_from_slice(prefix);
        out.extend_from_slice(self.path);
        out.push(0);
    }
}

/// The records of `git ls-files -s -z --debug`: `<mode> <object> <stage>\t<path>\0`, then the cached stat on lines of
/// `name: value` pairs that end with the flags. `None` when the listing reads otherwise.
pub(crate) fn entries(listing: &[u8]) -> Option<Vec<Entry<'_>>> {
    let mut found = Vec::new();
    let mut rest = listing;
    while !rest.is_empty() {
        let tab = rest.iter().position(|&b| b == b'\t')?;
        let head = std::str::from_utf8(&rest[..tab]).ok()?;
        rest = &rest[tab + 1..];
        let nul = rest.iter().position(|&b| b == 0)?;
        let path = &rest[..nul];
        rest = &rest[nul + 1..];
        let (mut changed, mut modified, mut size, mut plain) = (None, None, None, None);
        let time = |value: &str| -> Option<(u32, u32)> {
            let (seconds, nanos) = value.split_once(':')?;
            Some((seconds.parse().ok()?, nanos.parse().ok()?))
        };
        while plain.is_none() {
            let end = rest.iter().position(|&b| b == b'\n')?;
            let line = std::str::from_utf8(&rest[..end]).ok()?;
            rest = &rest[end + 1..];
            for pair in line.trim().split('\t') {
                match pair.split_once(": ")? {
                    ("ctime", value) => changed = Some(time(value)?),
                    ("mtime", value) => modified = Some(time(value)?),
                    ("size", value) => size = Some(value.parse().ok()?),
                    ("flags", value) => plain = Some(value == "0"),
                    _ => {}
                }
            }
        }
        found.push(Entry {
            head,
            path,
            times: Times {
                changed: if cfg!(unix) { changed? } else { (0, 0) },
                modified: modified?,
            },
            size: size?,
            plain: plain?,
        });
    }
    Some(found)
}

/// The name of the file git reads attributes from.
const ATTRIBUTES: &[u8] = b".gitattributes";

/// The last name of a path as git writes it.
fn file_name(path: &[u8]) -> &[u8] {
    path.rsplit(|&b| b == b'/').next().unwrap_or(path)
}

/// Whether git reads rules of its own from this file: attributes, ignored names, submodules.
fn holds_git_rules(path: &[u8]) -> bool {
    matches!(file_name(path), ATTRIBUTES | b".gitignore" | b".gitmodules")
}

/// Whether the file at `path` is an attributes file that is not on disk while its directory is. Git reads it from the
/// index until `git add` removes its entry, so what it converts depends on the files `git add` reads before that one,
/// records among them.
pub(crate) fn gone_attributes(repo: &Path, path: &[u8]) -> bool {
    file_name(path) == ATTRIBUTES
        && os_path(path).is_some_and(|path| {
            let at = repo.join(path);
            std::fs::symlink_metadata(&at).is_err() && at.parent().is_some_and(Path::is_dir)
        })
}

/// The mode of a submodule's entry, as an [`Entry::head`] starts.
pub(crate) const GITLINK: &str = "160000 ";

/// The paths of `git check-attr -z --stdin -a` whose attributes rewrite a file on its way into git whatever the blob it is
/// compared with holds. `text=auto` is not one: git converts no line ending of a file whose blob holds the same bytes.
fn converted(listing: &[u8]) -> HashSet<&[u8]> {
    #[derive(Default)]
    struct Seen {
        auto: bool,
        text: bool,
        eol: bool,
        other: bool,
    }
    let mut seen: HashMap<&[u8], Seen> = HashMap::new();
    let mut fields = listing.split(|&b| b == 0);
    while let (Some(path), Some(name), Some(value)) = (fields.next(), fields.next(), fields.next())
    {
        let unset = value == b"unset";
        let entry = seen.entry(path).or_default();
        match name {
            b"text" | b"crlf" if value == b"auto" => entry.auto = true,
            b"text" | b"crlf" => entry.text |= !unset,
            b"eol" => entry.eol |= !unset,
            b"filter" | b"ident" | b"working-tree-encoding" => entry.other |= !unset,
            _ => {}
        }
    }
    seen.into_iter()
        .filter(|(_, seen)| seen.other || seen.text || (seen.eol && !seen.auto))
        .map(|(path, _)| path)
        .collect()
}

/// Read commit `sha` into the scratch index as `git read-tree <sha>` does, with the stat the repository's own index caches
/// for each file that is as committed. `git add` then reads the files that changed and skips the rest; an index with no stat
/// makes it read every file of the work tree.
///
/// The repository's index is copied and never locked or written: git replaces it by a rename, so the one open file is a
/// whole index even while another git writes the next one. Nothing but stat is taken from it. Its entries (staged changes,
/// removals, conflicts, flags) give way to the commit's, and a stat is dropped again unless it proves that hashing the file
/// would give the commit's blob:
/// - the entry carries no flag that hides a change of the file (assume-unchanged, skip-worktree);
/// - the file had the size of the blob, so it was not converted when it was written or when its stat was cached;
/// - no attribute converts it now;
/// - its times are the cached ones to the nanosecond. Git stores the nanoseconds and compares the seconds: it takes a file
///   changed twice in one second, the second time after its stat was cached, for unchanged.
///
/// One conversion leaves no trace to find: a filter that kept the size of a file, whose rule is gone since. The file counts
/// as committed, as it does for `git status`.
///
/// The copy keeps the time of the index, by which git tells the files it must compare byte by byte (one changed in the
/// second the index was written); a copy that reads as younger, on a file system that rounds times up, gives no stat.
///
/// An `Err` says the index gives no stat: there is none, it does not read, or git lists it in another form than the one
/// read here (that of `--debug` is not a stable one). The caller reads the commit without it.
pub(crate) fn seed_index(scratch: &Scratch, sha: &str) -> Result<Seed, String> {
    let (repo, index) = (scratch.repo.as_path(), &scratch.index);
    let own = PathBuf::from(text(git(
        repo,
        None,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        None,
    )?));
    copy_index(&own, index.index_file()).map_err(|e| e.to_string())?;
    on_index(repo, index, &["read-tree", "--reset", sha], None)?;
    let listing = on_index(repo, index, &["ls-files", "-s", "-z", "--debug"], None)?;
    let all = entries(&listing).ok_or("the index listing does not read")?;
    // An entry the listing leaves out would keep a stat, and a flag, that nothing here looked at.
    let committed = on_index(
        repo,
        index,
        &["ls-tree", "-r", "-z", "--name-only", sha],
        None,
    )?
    .split(|&b| b == 0)
    .filter(|name| !name.is_empty())
    .count();
    if all.len() != committed {
        return Err(format!(
            "the index listing holds {} of {committed} entries",
            all.len()
        ));
    }
    let mut code = Vec::new();
    let mut rules = Vec::new();
    for entry in &all {
        if scratch.is_own_code(entry.path) {
            entry.record(&scratch.prefix, &mut code);
        }
        if file_name(entry.path) == ATTRIBUTES {
            rules.push(entry.path.to_vec());
        }
    }
    // What is not code is asked nothing about. A file git reads its own rules from stays as any other entry, excluded or
    // not: git reads one that is marked skip-worktree and is not on disk from the index, and its rules reach code. With
    // an attributes file gone, every entry stays: which files `git add` reads then matters.
    let whole = rules.iter().any(|path| gone_attributes(repo, path));
    let (entries, others): (Vec<Entry>, Vec<Entry>) = all
        .into_iter()
        .partition(|entry| whole || scratch.is_own_code(entry.path) || holds_git_rules(entry.path));
    let mut paths = Vec::new();
    for entry in &entries {
        paths.extend_from_slice(entry.path);
        paths.push(0);
    }
    let attributes = on_index(
        repo,
        index,
        &["check-attr", "-z", "--stdin", "-a"],
        Some(&paths),
    )?;
    let converted = converted(&attributes);
    let sizes = scratch.blob_sizes(&entries)?;

    let (mut unproven, mut proven, mut times) = (Vec::new(), Vec::new(), Vec::new());
    for (entry, size) in entries.iter().zip(sizes) {
        if entry.plain
            && size == Some(entry.size)
            && !converted.contains(entry.path)
            && os_path(entry.path).and_then(|path| Times::of(&repo.join(path))) == Some(entry.times)
        {
            entry.record(&scratch.prefix, &mut proven);
            times.push(entry.times);
        } else {
            entry.record(&scratch.prefix, &mut unproven);
        }
    }
    unprove(repo, index, &unproven)?;
    // With no code among the entries nothing is skipped: git refuses a `git add -- .` whose every match is skip-worktree.
    if !others.is_empty() && !entries.is_empty() {
        let mut skipped = Vec::new();
        for entry in &others {
            skipped.extend_from_slice(entry.path);
            skipped.push(0);
        }
        // `git add` neither reads nor stats the file of a skip-worktree entry, and the entry keeps it from counting as
        // untracked; [`Scratch::filtered`] drops the entry before the tree is written.
        on_index(
            repo,
            index,
            &["update-index", "--skip-worktree", "-z", "--stdin"],
            Some(&skipped),
        )?;
    }
    drop(converted);
    Ok(Seed {
        code,
        asked: paths,
        attributes,
        rules,
        gone: whole,
        proven,
        times,
    })
}

/// What a seeded index was read from besides its commit.
#[derive(Debug)]
pub(crate) struct Seed {
    /// The code entries of the commit, as [`Scratch::filtered`] lists the entries it keeps.
    pub(crate) code: Vec<u8>,
    /// The paths git was asked the attributes of, each with its NUL, and what it answered.
    pub(crate) asked: Vec<u8>,
    pub(crate) attributes: Vec<u8>,
    /// The committed attributes files, and whether one of them was gone ([`gone_attributes`]).
    pub(crate) rules: Vec<Vec<u8>>,
    pub(crate) gone: bool,
    /// The entries whose stat the seeding kept, each as `git update-index --index-info` takes it, and in the same order
    /// the times each file had then.
    pub(crate) proven: Vec<u8>,
    pub(crate) times: Vec<Times>,
}

/// Store the entries `records` again, as they are: with no stat and no flag, so `git add` reads their files.
pub(crate) fn unprove(repo: &Path, index: &ScratchIndex, records: &[u8]) -> Result<(), String> {
    if records.is_empty() {
        return Ok(());
    }
    on_index(
        repo,
        index,
        &["update-index", "-z", "--index-info"],
        Some(records),
    )
    .map(drop)
}

/// Copy the index at `from` to `to` with the time it was written, by which git tells the files it must compare byte by
/// byte; an error where the copy reads as younger than what it was copied from.
pub(crate) fn copy_index(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::io::Read as _;
    let mut source = std::fs::File::open(from)?;
    let written = source.metadata()?.modified()?;
    let mut bytes = Vec::new();
    source.read_to_end(&mut bytes)?;
    std::fs::write(to, bytes)?;
    let target = std::fs::File::options().write(true).open(to)?;
    target.set_modified(written)?;
    if target.metadata()?.modified()? > written {
        return Err(std::io::Error::other(
            "the copy of the index reads as younger than the index",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::git_rev::differ::TreeDiffer;
    use crate::git_rev::held::{code_tree, hold_one_reading, keep_code_index, read_code};
    use crate::git_rev::{resolve_rev, DEFAULT_REV};

    /// A committed repository whose files are an hour old and whose index caches their stat.
    fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        let call = |args: &[&str]| {
            git(dir.path(), None, args, None).unwrap();
        };
        call(&["init", "-q"]);
        for (name, body) in files {
            let path = dir.path().join(name);
            std::fs::write(&path, body).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(3600))
                .unwrap();
        }
        call(&["-c", "core.safecrlf=false", "add", "-A"]);
        call(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "one",
        ]);
        dir
    }

    /// The files `git add` would read: the ones whose stat the seeded index does not vouch for.
    fn to_read(repo: &Path) -> Vec<String> {
        let scratch = Scratch::open(repo).unwrap();
        let head = resolve_rev(repo, DEFAULT_REV).unwrap();
        seed_index(&scratch, &head).unwrap();
        let listed = on_index(
            repo,
            &scratch.index,
            &["diff-files", "-z", "--name-only"],
            None,
        )
        .unwrap();
        String::from_utf8(listed)
            .unwrap()
            .split_terminator('\0')
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn only_a_file_whose_stat_does_not_prove_its_blob_is_read_again() {
        let dir = repo(&[
            (".gitattributes", "* text=auto eol=lf\n*.up filter=up\n"),
            ("empty.rs", ""),
            ("plain.rs", "plain\n"),
            ("hidden.rs", "hidden\n"),
            ("shout.up", "shout\n"),
            ("changed.rs", "one\n"),
        ]);
        let r = dir.path();
        assert_eq!(to_read(r), ["shout.up"], "the filter may have changed");
        git(
            r,
            None,
            &["update-index", "--assume-unchanged", "hidden.rs"],
            None,
        )
        .unwrap();
        std::fs::write(r.join("changed.rs"), "two\n").unwrap();
        assert_eq!(to_read(r), ["changed.rs", "hidden.rs", "shout.up"]);
    }

    #[test]
    fn an_index_that_is_not_there_gives_no_stat() {
        let dir = repo(&[("plain.rs", "plain\n")]);
        let r = dir.path();
        std::fs::remove_file(r.join(".git/index")).unwrap();
        let scratch = Scratch::open(r).unwrap();
        let head = resolve_rev(r, DEFAULT_REV).unwrap();
        seed_index(&scratch, &head).unwrap_err();
    }

    /// #398 point 2: every tracked file excluded, `canon.yaml` included, is an empty code tree, not a refusal.
    #[test]
    fn a_tree_with_every_tracked_file_excluded_is_computed() {
        let dir = repo(&[
            (
                "canon.yaml",
                "code:\n  exclude: [\"*.rs\", \"canon.yaml\"]\n",
            ),
            ("plain.rs", "plain\n"),
        ]);
        let read = code_tree(dir.path(), None).unwrap();
        assert!(!read.dirty);
        assert_eq!(read.tree, code_tree(dir.path(), Some("HEAD")).unwrap().tree);
    }

    /// One command reads the working tree once; the next one, and a process that holds nothing, read it again.
    #[test]
    fn a_held_reading_lasts_as_long_as_its_guard() {
        let dir = repo(&[("plain.rs", "plain\n")]);
        let r = dir.path();
        let now = || code_tree(r, None).unwrap().tree;
        let held = hold_one_reading();
        let first = now();
        std::fs::write(r.join("plain.rs"), "changed\n").unwrap();
        assert_eq!(now(), first, "the command holds what it read");
        assert_eq!(TreeDiffer::new(r).unwrap().tree(), first);
        drop(held);
        let after = now();
        assert_ne!(after, first);
        std::fs::write(r.join("plain.rs"), "changed again\n").unwrap();
        assert_ne!(now(), after, "nothing is held without a guard");
    }

    /// What a command holds and a batch keeps of the working tree never answers for a commit that stands for it, nor the
    /// reverse, though both are read over the same commit.
    #[test]
    fn a_reading_of_the_working_tree_and_one_of_a_named_commit_do_not_answer_for_each_other() {
        let dir = repo(&[("plain.rs", "plain\n")]);
        let r = dir.path();
        let head = resolve_rev(r, DEFAULT_REV).unwrap();
        let committed = code_tree(r, Some(&head)).unwrap().tree;
        std::fs::write(r.join("plain.rs"), "changed\n").unwrap();
        let read = |named: bool| {
            let reading = read_code(r, Some(head.clone()), named).unwrap();
            (reading.tree.clone(), reading.dirty)
        };
        let _index = keep_code_index();
        for first in [true, false] {
            let _held = hold_one_reading();
            for named in [first, !first, first] {
                let (tree, dirty) = read(named);
                assert_eq!(tree == committed, named);
                assert_eq!(dirty, Some(!named));
            }
        }
    }
}
