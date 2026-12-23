//! Git revisions and the code tree (0.28 D7b).
//!
//! [`resolve_rev`] turns any git revision into a full sha. [`code_tree`]
//! names "the code" of a working tree or a commit as a git tree id that
//! ignores everything that is not code, so a record can say which code it
//! saw and a later commit with the same code compares equal.
//!
//! # `code.exclude` in `canon.yaml`
//! ```yaml
//! code:
//!   exclude: ["docs/**", "*.md"]   # the default when the key is absent
//! ```
//! Globs are matched against repo-relative paths with `/` separators by
//! [`canon_model::path_glob`], the matcher `code_scopes` and a `--surface-ref` use too:
//! - `*` matches any run of characters except `/`; `?` one byte except `/`;
//!   `**` matches any run of characters including `/`; every other character is literal.
//! - A pattern without `/` matches the file name at any depth (`*.md` matches
//!   `README.md` and `a/b/c.md`).
//! - A pattern with `/` is anchored at the repo root (a leading `/` is allowed);
//!   `docs/**` matches everything below `docs/`, and a pattern that names a
//!   directory (`docs`, or `docs/`: a trailing `/` is dropped) also excludes everything below it.
//!
//! `.canon/` and every configured `specs.roots[]` directory inside the repo
//! are always excluded, whatever `code.exclude` says.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use canon_model::path_glob::{Anchor, Glob};
use canon_store::git::{GitCall, GitError, GitOutput, ScratchIndex};

use crate::cli_error::CliError;

/// The code of a working tree or a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeTree {
    /// The git tree id of the code files.
    pub tree: String,
    /// The working tree's code differs from `HEAD`'s (always false for a named rev).
    pub dirty: bool,
}

const DEFAULT_EXCLUDE: [&str; 2] = ["docs/**", "*.md"];
const NO_COMMIT_HINT: &str = "run the command inside a git work tree that has at least one commit (`git init` and `git commit`)";

/// The `COMMIT_REQUIRED` refusal with its hint.
pub fn no_commit(message: impl Into<String>) -> CliError {
    crate::cli_error::refused("COMMIT_REQUIRED", message).hint(atip::Hint::text(NO_COMMIT_HINT))
}

/// What git said, as a message: its stderr for a failed exit, the whole error (the subcommand and the deadline or
/// the limit) for a call that did not give an answer.
fn why(error: &GitError) -> String {
    if error.is_exit() {
        error.stderr_text()
    } else {
        error.to_string()
    }
}

/// The settings of every call on a [`ScratchIndex`]. The first three make a cached stat count for no less than the whole of
/// it, whatever the user's configuration says: a file whose bytes changed is then read again. The last three keep what a
/// copy of the repository's index may carry (a list of untracked files, a base index shared with the repository, collapsed
/// directories) out of the answer and out of `.git`: one call without `core.splitIndex=false` writes a shared index there.
const INDEX_CONFIG: [&str; 12] = [
    "-c",
    "core.trustctime=true",
    "-c",
    "core.checkStat=default",
    "-c",
    "core.ignoreStat=false",
    "-c",
    "core.untrackedCache=false",
    "-c",
    "core.splitIndex=false",
    "-c",
    "index.sparse=false",
];

/// One call of the code tree's git. `scratch` is where it keeps what it writes (see [`ScratchIndex`]: the run reads
/// the repository and writes nothing in it, `.git` included, so a refusal changes nothing (atip/1 8.2) and a read
/// command (`gate check`) does not grow `.git/objects`; a code tree is only ever compared as an id, never read
/// back as an object, so its objects need not outlive the run). `-z` listings of a whole tree may be large.
fn git(
    repo: &Path,
    scratch: Option<&ScratchIndex>,
    args: &[&str],
    stdin: Option<&[u8]>,
) -> Result<GitOutput, String> {
    let mut call = GitCall::new(repo);
    if let Some(scratch) = scratch {
        call = call.args(INDEX_CONFIG).scratch(scratch);
    }
    call = call.args(args);
    if let Some(bytes) = stdin {
        call = call.stdin(bytes);
    }
    if matches!(args.first(), Some(&("ls-files" | "ls-tree"))) {
        call = call.tree_listing();
    }
    call.run().map_err(|e| why(&e))
}

fn text(out: GitOutput) -> String {
    out.stdout_trimmed()
}

/// `COMMIT_REQUIRED` unless `repo` is a git work tree.
fn require_work_tree(repo: &Path) -> Result<(), CliError> {
    GitCall::new(repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .run()
        .map(drop)
        .map_err(|e| {
            if e.is_exit() {
                no_commit("this directory is not a git work tree")
            } else {
                no_commit(format!("git could not compute the code tree: {e}"))
            }
        })
}

/// The full sha of `rev` (`git rev-parse --verify <rev>^{commit}`, run in
/// `repo`). A directory outside a git work tree, a repo with no commits and a
/// revision git does not know are all `COMMIT_REQUIRED`.
pub fn resolve_rev(repo: &Path, rev: &str) -> Result<String, CliError> {
    let spec = format!("{rev}^{{commit}}");
    git(
        repo,
        None,
        &["rev-parse", "--verify", "--quiet", &spec],
        None,
    )
    .map(text)
    .map_err(|why| {
        no_commit(format!(
            "`{rev}` names no commit in this directory{}",
            if why.is_empty() {
                String::new()
            } else {
                format!(": {why}")
            }
        ))
    })
}

/// The revision every commit option defaults to.
pub const DEFAULT_REV: &str = "HEAD";

/// What a record that is "about a commit" stores: the full sha of the
/// revision and the code it saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    /// The full sha of the revision.
    pub sha: canon_model::Sha,
    /// The git tree id of the code the command saw.
    pub code_tree: String,
    /// The working tree's code differs from `HEAD`'s.
    pub worktree_dirty: bool,
}

/// Resolve a commit option (`--rev`, `--resolution-rev`, `--introduced-rev`).
///
/// The default [`DEFAULT_REV`] stands for the working tree as it is now:
/// `codeTree` is the working tree's, and `worktreeDirty` says whether it
/// differs from `HEAD`. Any other value names a commit, whose own code tree is
/// recorded (`worktreeDirty` false). Uncommitted code is recorded, never
/// refused; outside a git work tree, in a repo with no commit, or for a
/// revision git does not know the answer is `COMMIT_REQUIRED`.
pub fn bind(repo: &Path, rev: &str) -> Result<Bound, CliError> {
    let sha = resolve_rev(repo, rev)?;
    let sha = canon_model::Sha::parse(&sha).map_err(|e| {
        no_commit(format!(
            "`{rev}` resolves to `{sha}`, which is not a 40-digit sha: {e}"
        ))
    })?;
    let CodeTree { tree, dirty } = code_tree(repo, (rev != DEFAULT_REV).then_some(rev))?;
    Ok(Bound {
        sha,
        code_tree: tree,
        worktree_dirty: dirty,
    })
}

/// The code tree of the working tree as it is now, for a record that carries
/// one only when there is one (an approval, 0.37): `None` outside a git work
/// tree and in one with no commit, where [`bind`] refuses with
/// `COMMIT_REQUIRED`; any other failure (a malformed `canon.yaml`) stays an error.
pub fn code_tree_if_committed(repo: &Path) -> Result<Option<String>, CliError> {
    if resolve_rev(repo, DEFAULT_REV).is_err() {
        return Ok(None);
    }
    match TreeDiffer::new(repo) {
        Ok(code) => Ok(Some(code.now)),
        Err(e) if e.code() == "COMMIT_REQUIRED" => Ok(None),
        Err(e) => Err(e),
    }
}

/// The `code.exclude` globs of `<repo>/canon.yaml` ([`DEFAULT_EXCLUDE`] when
/// the file or the key is absent). A malformed file or glob is `CONFIG_INVALID`.
pub fn code_exclude(repo: &Path) -> Result<Vec<String>, CliError> {
    let bad = |why: String| crate::read_cause::config_error(why);
    let defaults = || {
        DEFAULT_EXCLUDE
            .iter()
            .map(std::string::ToString::to_string)
            .collect()
    };
    let Ok(raw) = std::fs::read_to_string(repo.join("canon.yaml")) else {
        return Ok(defaults());
    };
    let doc: serde_yaml::Value =
        serde_yaml::from_str(&raw).map_err(|e| bad(format!("parsing `canon.yaml`: {e}")))?;
    let Some(code) = doc.get("code") else {
        return Ok(defaults());
    };
    let parsed: canon_model::files::canon_yaml::CodeSection = serde_yaml::from_value(code.clone())
        .map_err(|e| bad(format!("canon.yaml `code:` section is malformed: {e}")))?;
    let globs = parsed.exclude.unwrap_or_else(defaults);
    if let Some(empty) = globs.iter().find(|g| g.trim_matches('/').is_empty()) {
        return Err(bad(format!(
            "canon.yaml `code.exclude` has an empty glob `{empty}`"
        )));
    }
    Ok(globs)
}

/// Every file of the working tree, repo-relative with `/` separators: the tracked ones that are still there and the
/// untracked ones `.gitignore` does not hide. `None` when git cannot list them.
pub fn worktree_files(repo: &Path) -> Option<Vec<String>> {
    let listed = |extra: &[&str]| {
        GitCall::new(repo)
            .args(["ls-files", "-z"])
            .args(extra)
            .tree_listing()
            .run()
            .ok()
            .map(|out| out.stdout)
    };
    let names = |bytes: &[u8]| -> Vec<String> {
        bytes
            .split(|&b| b == 0)
            .filter(|name| !name.is_empty())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect()
    };
    let present = names(&listed(&["--cached", "--others", "--exclude-standard"])?);
    let gone: HashSet<String> = names(&listed(&["--deleted"])?).into_iter().collect();
    Some(
        present
            .into_iter()
            .filter(|name| !gone.contains(name))
            .collect(),
    )
}

/// A temporary index file, removed when dropped (also on error paths).
#[derive(Debug)]
struct TempIndex(PathBuf);

impl TempIndex {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "canon-index-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        Self(dir)
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Repo-relative directories (no trailing slash) of every configured spec root inside the repo.
fn spec_root_prefixes(repo: &Path) -> Result<Vec<String>, CliError> {
    let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    Ok(roots
        .iter()
        .filter_map(|r| r.root.strip_prefix(repo).ok())
        .filter(|rel| {
            rel.components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        })
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !rel.is_empty())
        .collect())
}

/// Write the tree of the temporary index after dropping everything that is not code.
/// Returns the tree id and whether any code file is left.
fn filtered_tree(
    repo: &Path,
    index: &ScratchIndex,
    exclude: &[String],
    roots: &[String],
) -> Result<(String, bool), String> {
    let listing = git(repo, Some(index), &["ls-files", "-z"], None)?.stdout;
    let mut drop = Vec::new();
    let mut kept = false;
    let exclude: Vec<Glob> = exclude
        .iter()
        .map(|glob| Glob::new(glob, Anchor::Anywhere))
        .collect();
    for path in listing.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        let name = String::from_utf8_lossy(path);
        let under = |dir: &str| {
            name.strip_prefix(dir)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        if under(".canon")
            || roots.iter().any(|r| under(r))
            || exclude.iter().any(|glob| glob.matches(&name))
        {
            drop.extend_from_slice(path);
            drop.push(0);
        } else {
            kept = true;
        }
    }
    if !drop.is_empty() {
        git(
            repo,
            Some(index),
            &["update-index", "--force-remove", "-z", "--stdin"],
            Some(&drop),
        )?;
    }
    Ok((text(git(repo, Some(index), &["write-tree"], None)?), kept))
}

/// One call on the seeded index. It never fetches an object from a remote: what a partial clone lacks is unknown here.
fn on_index(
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Times {
    /// Always zero where the system has none.
    changed: (u32, u32),
    modified: (u32, u32),
}

impl Times {
    /// The times of the file at `path` now; `None` when there is none.
    #[cfg(unix)]
    fn of(path: &Path) -> Option<Self> {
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
    fn of(path: &Path) -> Option<Self> {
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
fn os_path(bytes: &[u8]) -> Option<&Path> {
    use std::os::unix::ffi::OsStrExt as _;
    Some(Path::new(std::ffi::OsStr::from_bytes(bytes)))
}

#[cfg(not(unix))]
fn os_path(bytes: &[u8]) -> Option<&Path> {
    std::str::from_utf8(bytes).ok().map(Path::new)
}

/// An entry of the seeded index, from one record of `git ls-files -s -z --debug`.
struct Entry<'a> {
    /// `<mode> <object> <stage>`, as `git update-index --index-info` takes it.
    head: &'a str,
    /// Relative to the directory git ran in.
    path: &'a [u8],
    /// When the file changed and when it was modified, as its stat was cached.
    times: Times,
    /// The size of the file when its stat was cached; zero for an entry git itself no longer trusts.
    size: u64,
    /// No flag is set: not assumed unchanged, not left out of the work tree, not an intent to add.
    plain: bool,
}

/// The records of `git ls-files -s -z --debug`: `<mode> <object> <stage>\t<path>\0`, then the cached stat on lines of
/// `name: value` pairs that end with the flags. `None` when the listing reads otherwise.
fn entries(listing: &[u8]) -> Option<Vec<Entry<'_>>> {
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

/// The size of every file of commit `sha` that is in the object store, by path.
fn blob_sizes(listing: &[u8]) -> HashMap<&[u8], u64> {
    listing
        .split(|&b| b == 0)
        .filter_map(|record| {
            let tab = record.iter().position(|&b| b == b'\t')?;
            let head = std::str::from_utf8(&record[..tab]).ok()?;
            Some((&record[tab + 1..], head.rsplit(' ').next()?.parse().ok()?))
        })
        .collect()
}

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
fn seed_index(repo: &Path, index: &ScratchIndex, sha: &str) -> Result<(), String> {
    use std::io::Read as _;
    let own = PathBuf::from(text(git(
        repo,
        None,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        None,
    )?));
    let copy = || -> std::io::Result<()> {
        let mut source = std::fs::File::open(&own)?;
        let written = source.metadata()?.modified()?;
        let mut bytes = Vec::new();
        source.read_to_end(&mut bytes)?;
        std::fs::write(index.index_file(), bytes)?;
        let target = std::fs::File::options()
            .write(true)
            .open(index.index_file())?;
        target.set_modified(written)?;
        if target.metadata()?.modified()? > written {
            return Err(std::io::Error::other(
                "the copy of the index reads as younger than the index",
            ));
        }
        Ok(())
    };
    copy().map_err(|e| e.to_string())?;
    on_index(repo, index, &["read-tree", "--reset", sha], None)?;

    let listing = on_index(repo, index, &["ls-files", "-s", "-z", "--debug"], None)?;
    let entries = entries(&listing).ok_or("the index listing does not read")?;
    let blobs = on_index(repo, index, &["ls-tree", "-r", "-l", "-z", sha], None)?;
    let sizes = blob_sizes(&blobs);
    // An entry the listing leaves out would keep a stat, and a flag, that nothing here looked at.
    let committed = blobs
        .split(|&b| b == 0)
        .filter(|record| !record.is_empty())
        .count();
    if entries.len() != committed {
        return Err(format!(
            "the index listing holds {} of {committed} entries",
            entries.len()
        ));
    }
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

    let prefix = on_index(repo, index, &["rev-parse", "--show-prefix"], None)?;
    let prefix = prefix.strip_suffix(b"\n").unwrap_or(&prefix);
    let mut unproven = Vec::new();
    for entry in &entries {
        if entry.plain
            && sizes.get(entry.path) == Some(&entry.size)
            && !converted.contains(entry.path)
            && os_path(entry.path).and_then(|path| Times::of(&repo.join(path))) == Some(entry.times)
        {
            continue;
        }
        unproven.extend_from_slice(entry.head.as_bytes());
        unproven.push(b'\t');
        unproven.extend_from_slice(prefix);
        unproven.extend_from_slice(entry.path);
        unproven.push(0);
    }
    if !unproven.is_empty() {
        // The same entry given again is stored with no stat and no flag.
        on_index(
            repo,
            index,
            &["update-index", "-z", "--index-info"],
            Some(&unproven),
        )?;
    }
    Ok(())
}

/// Where the code trees of one repository are computed: what is not code in it, and a temporary index and object directory.
#[derive(Debug)]
struct Scratch {
    repo: PathBuf,
    exclude: Vec<String>,
    roots: Vec<String>,
    _tmp: TempIndex,
    index: ScratchIndex,
}

/// The refusal of a code tree git could not compute.
fn uncomputed(why: String) -> CliError {
    no_commit(format!("git could not compute the code tree: {why}"))
}

impl Scratch {
    /// `COMMIT_REQUIRED` when `repo` is not a git work tree.
    fn open(repo: &Path) -> Result<Self, CliError> {
        let exclude = code_exclude(repo)?;
        let roots = spec_root_prefixes(repo)?;
        require_work_tree(repo)?;
        let tmp = TempIndex::new();
        std::fs::create_dir_all(&tmp.0).map_err(|e| uncomputed(e.to_string()))?;
        let index = ScratchIndex::open(repo, &tmp.0).map_err(|e| uncomputed(why(&e)))?;
        Ok(Self {
            repo: repo.to_path_buf(),
            exclude,
            roots,
            _tmp: tmp,
            index,
        })
    }

    /// The tree of what the index holds less what is not code, and whether any code file is left.
    fn filtered(&self) -> Result<(String, bool), String> {
        filtered_tree(&self.repo, &self.index, &self.exclude, &self.roots)
    }

    fn read_commit(&self, sha: &str) -> Result<(), String> {
        let _ = std::fs::remove_file(self.index.index_file());
        git(&self.repo, Some(&self.index), &["read-tree", sha], None).map(drop)
    }

    /// The code tree of commit `sha`.
    fn commit(&self, sha: &str) -> Result<(String, bool), String> {
        self.read_commit(sha)?;
        self.filtered()
    }

    /// The code tree of the working tree over commit `head`: the one place that reads the working tree into an index.
    fn worktree(&self, head: Option<&str>) -> Result<(String, bool), String> {
        let _ = std::fs::remove_file(self.index.index_file());
        if let Some(sha) = head {
            if seed_index(&self.repo, &self.index, sha).is_err() {
                self.read_commit(sha)?;
            }
        }
        git(
            &self.repo,
            Some(&self.index),
            &["add", "-A", "--", "."],
            None,
        )?;
        self.filtered()
    }
}

/// The code tree of the working tree (`rev` is `None`) or of a commit.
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
/// `dirty` takes [`TreeDiffer::tree`], which computes one tree, not two.
pub fn code_tree(repo: &Path, rev: Option<&str>) -> Result<CodeTree, CliError> {
    let scratch = Scratch::open(repo)?;
    if let Some(rev) = rev {
        let sha = resolve_rev(repo, rev)?;
        let (tree, _) = scratch.commit(&sha).map_err(uncomputed)?;
        return Ok(CodeTree { tree, dirty: false });
    }
    let head = resolve_rev(repo, DEFAULT_REV).ok();
    let (tree, any) = scratch.worktree(head.as_deref()).map_err(uncomputed)?;
    let dirty = match &head {
        Some(sha) => scratch.commit(sha).map_err(uncomputed)?.0 != tree,
        None => any,
    };
    Ok(CodeTree { tree, dirty })
}

/// The code of the working tree as it is now, held in a scratch object directory so that the code tree
/// of a commit can be compared with it (0.38): the paths that differ, and the files there are. A code tree is
/// never an object of the repository (it is the commit's tree with `.canon/`, the spec roots and the
/// `code.exclude` globs removed), so the old tree is recomputed from the commit an evidence record names and
/// trusted only when it comes out as the id the record carries.
#[derive(Debug)]
pub struct TreeDiffer {
    scratch: Scratch,
    now: String,
}

impl TreeDiffer {
    /// The working tree's code, as [`code_tree`] reads it. Outside a git work tree the answer is `COMMIT_REQUIRED`.
    pub fn new(repo: &Path) -> Result<Self, CliError> {
        let scratch = Scratch::open(repo)?;
        let head = resolve_rev(repo, DEFAULT_REV).ok();
        let (now, _) = scratch.worktree(head.as_deref()).map_err(uncomputed)?;
        Ok(Self { scratch, now })
    }

    /// The tree id of the working tree's code.
    pub fn tree(&self) -> &str {
        &self.now
    }

    /// Every code file of the working tree, repo-relative with `/` separators.
    pub fn files(&self) -> Option<Vec<String>> {
        let listing = git(
            &self.scratch.repo,
            Some(&self.scratch.index),
            &["ls-tree", "-r", "-z", "--name-only", &self.now],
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
        let (old, _) = self.scratch.commit(sha).ok()?;
        if old != recorded {
            return None;
        }
        if old == self.now {
            return Some(Vec::new());
        }
        let listing = git(
            &self.scratch.repo,
            Some(&self.scratch.index),
            &[
                "diff-tree",
                "-r",
                "-z",
                "--no-renames",
                "--name-only",
                &old,
                &self.now,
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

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
        seed_index(repo, &scratch.index, &head).unwrap();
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
        assert!(seed_index(r, &scratch.index, &head).is_err());
    }
}
