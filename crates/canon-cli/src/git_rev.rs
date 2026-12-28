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
//!
//! # The commit a server judges (0.63)
//! Where `CANON_CODE_COMMIT` names a commit ([`canon_store::code_commit`]) it stands for `HEAD` and for the working
//! tree: the code tree is that commit's, never dirty, and nothing of the disk is read for it, so the settings the server
//! keeps in the folder are no code. The commit's own `canon.yaml` is code as in any checkout, which makes the id the one
//! local mode gives. What is not code is still said by the `canon.yaml` in force.
//!
//! # What reading the working tree costs (#362)
//! What is not code is most of a repository that keeps its records in git, so no
//! question is asked about it: the scratch index marks those entries skip-worktree,
//! and `git add` leaves their files alone. A command that records an answer about
//! the code computes the working tree's code once and holds it ([`hold_one_reading`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use canon_model::path_glob::{Anchor, Glob};
use canon_store::code_commit;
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
    crate::cli_error::refused("COMMIT_REQUIRED", message).hint(atip::Hint::text(crate::served::or(
        NO_COMMIT_HINT,
        "whoever runs the server checks its repository",
    )))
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
pub(crate) const INDEX_CONFIG: [&str; 12] = [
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

/// Whether the file at `path` (relative to the repository, as git lists it) is code, where `roots` are the spec roots
/// ([`spec_root_prefixes`]) and `exclude` the `code.exclude` globs ([`code_exclude`]).
pub(crate) fn is_code(path: &[u8], roots: &[String], exclude: &[Glob]) -> bool {
    let name = String::from_utf8_lossy(path);
    let under = |dir: &str| {
        name.strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    !(under(".canon")
        || roots.iter().any(|root| under(root))
        || exclude.iter().any(|glob| glob.matches(&name)))
}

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

/// Where `repo` is in its git work tree: empty at the top, else the directory with a `/` after it. `COMMIT_REQUIRED` when
/// it is in none.
pub(crate) fn work_tree_prefix(repo: &Path) -> Result<Vec<u8>, CliError> {
    GitCall::new(repo)
        .args(["rev-parse", "--show-prefix"])
        .run()
        .map(|out| {
            out.stdout
                .strip_suffix(b"\n")
                .unwrap_or(&out.stdout)
                .to_vec()
        })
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
    let rev = &*code_commit::rev(rev);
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
    /// A commit other than the working tree was named.
    pub named: bool,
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
    let CodeTree { tree, dirty } = if rev == DEFAULT_REV {
        kept_code_tree(repo, sha.as_str().to_string())?
    } else {
        code_tree(repo, Some(rev))?
    };
    Ok(Bound {
        sha,
        code_tree: tree,
        worktree_dirty: dirty,
        named: rev != DEFAULT_REV,
    })
}

/// The code tree an approval binds: that of the working tree as it is now. For a record that carries one only when there
/// is one (an approval, 0.37): `None` outside a git work tree and in one with no commit, where [`bind`] refuses with
/// `COMMIT_REQUIRED`; any other failure (a malformed `canon.yaml`) stays an error, and so does a commit that is named
/// ([`code_commit::named`]) and not there.
pub fn code_tree_if_committed(repo: &Path) -> Result<Option<String>, CliError> {
    if let Err(refusal) = resolve_rev(repo, DEFAULT_REV) {
        return if code_commit::named().is_some() {
            Err(refusal)
        } else {
            Ok(None)
        };
    }
    match worktree_tree(repo) {
        Ok(tree) => Ok(Some(tree)),
        Err(e) if e.code() == "COMMIT_REQUIRED" => Ok(None),
        Err(e) => Err(e),
    }
}

/// The `code.exclude` globs of `<repo>/canon.yaml` ([`DEFAULT_EXCLUDE`] when
/// the file or the key is absent). A file that cannot be read is refused by the
/// cause, before git is asked for anything; a malformed file or glob is `CONFIG_INVALID`.
pub fn code_exclude(repo: &Path) -> Result<Vec<String>, CliError> {
    let bad = |why: String| crate::read_cause::config_error(why);
    let defaults = || {
        DEFAULT_EXCLUDE
            .iter()
            .map(std::string::ToString::to_string)
            .collect()
    };
    let raw = match std::fs::read_to_string(repo.join("canon.yaml")) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(defaults()),
        Err(e) => return Err(bad(format!("reading `canon.yaml`: {e}"))),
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

/// The paths git tracks, one answer per repository asked about.
static TRACKED: Mutex<BTreeMap<PathBuf, Option<Arc<[String]>>>> = Mutex::new(BTreeMap::new());

/// Every path git tracks below `repo`, repo-relative with `/` separators, listed once per process and repository.
/// `None` when git cannot list them: no git, or outside a work tree.
pub fn tracked_files(repo: &Path) -> Option<Arc<[String]>> {
    TRACKED
        .lock()
        .expect("the tracked-files cache is not poisoned")
        .entry(repo.to_path_buf())
        .or_insert_with(|| {
            if code_commit::named().is_some() {
                return code_commit::files(repo).map(Into::into);
            }
            let listed = GitCall::new(repo)
                .args(["ls-files", "-z"])
                .tree_listing()
                .run()
                .ok()?;
            Some(
                listed
                    .stdout
                    .split(|&b| b == 0)
                    .filter(|name| !name.is_empty())
                    .map(|name| String::from_utf8_lossy(name).into_owned())
                    .collect(),
            )
        })
        .clone()
}

/// Every file of the working tree, repo-relative with `/` separators: the tracked ones that are still there and the
/// untracked ones `.gitignore` does not hide. `None` when git cannot list them.
pub fn worktree_files(repo: &Path) -> Option<Vec<String>> {
    if code_commit::named().is_some() {
        return code_commit::files(repo);
    }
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

/// The bytes of the product file at `path` (relative to `repo`, `/` separators) in the commit that is named; `None` for
/// what is read from the disk: everything in local mode, a file under `.canon/` or a spec root, which are records, and
/// one the commit does not have ([`code_commit::committed`]).
pub fn committed_file(repo: &Path, path: &str) -> std::io::Result<Option<Vec<u8>>> {
    if code_commit::named().is_none() {
        return Ok(None);
    }
    let own = path.trim_start_matches("./");
    let is_spec = spec_root_prefixes(repo).is_ok_and(|roots| {
        roots.iter().any(|root| {
            own.strip_prefix(root.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    });
    if is_spec {
        return Ok(None);
    }
    code_commit::committed(repo, path)
}

/// The text of the file at `path` (relative to `repo`, `/` separators) as the code that is judged holds it: the working
/// tree's, or the named commit's ([`committed_file`]).
pub fn read_text(repo: &Path, path: &str) -> std::io::Result<String> {
    match committed_file(repo, path)? {
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        None => std::fs::read_to_string(repo.join(path)),
    }
}

/// The directory at `path` (relative to `repo`) as the named commit holds it, written out for a reader that walks a
/// directory; removed when dropped. `None` in local mode, for a record, and when the commit has no such directory.
pub(crate) fn committed_dir(repo: &Path, path: &Path) -> Option<ExportedDir> {
    let commit = code_commit::named()?;
    if path.starts_with(canon_model::paths::CANON_DIR) {
        return None;
    }
    let scratch = Scratch::open(repo).ok()?;
    let top = format!("{commit}:./{}", path.to_string_lossy().replace('\\', "/"));
    let _ = std::fs::remove_file(scratch.index.index_file());
    git(repo, Some(&scratch.index), &["read-tree", &top], None).ok()?;
    let out = TempIndex::new();
    std::fs::create_dir_all(&out.0).ok()?;
    let prefix = format!("--prefix={}/", out.0.to_str()?);
    git(
        repo,
        Some(&scratch.index),
        &["checkout-index", "-a", &prefix],
        None,
    )
    .ok()?;
    Some(ExportedDir(out))
}

/// A directory of a commit on disk ([`committed_dir`]).
#[derive(Debug)]
pub(crate) struct ExportedDir(TempIndex);

impl ExportedDir {
    pub(crate) fn path(&self) -> &Path {
        &self.0 .0
    }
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
pub(crate) fn spec_root_prefixes(repo: &Path) -> Result<Vec<String>, CliError> {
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
fn gone_attributes(repo: &Path, path: &[u8]) -> bool {
    file_name(path) == ATTRIBUTES
        && os_path(path).is_some_and(|path| {
            let at = repo.join(path);
            std::fs::symlink_metadata(&at).is_err() && at.parent().is_some_and(Path::is_dir)
        })
}

/// The mode of a submodule's entry, as an [`Entry::head`] starts.
const GITLINK: &str = "160000 ";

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
fn seed_index(scratch: &Scratch, sha: &str) -> Result<Seed, String> {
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
struct Seed {
    /// The code entries of the commit, as [`Scratch::filtered`] lists the entries it keeps.
    code: Vec<u8>,
    /// The paths git was asked the attributes of, each with its NUL, and what it answered.
    asked: Vec<u8>,
    attributes: Vec<u8>,
    /// The committed attributes files, and whether one of them was gone ([`gone_attributes`]).
    rules: Vec<Vec<u8>>,
    gone: bool,
    /// The entries whose stat the seeding kept, each as `git update-index --index-info` takes it, and in the same order
    /// the times each file had then.
    proven: Vec<u8>,
    times: Vec<Times>,
}

/// Store the entries `records` again, as they are: with no stat and no flag, so `git add` reads their files.
fn unprove(repo: &Path, index: &ScratchIndex, records: &[u8]) -> Result<(), String> {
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
fn copy_index(from: &Path, to: &Path) -> std::io::Result<()> {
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

/// Where the code trees of one repository are computed: what is not code in it, and a temporary index and object directory.
#[derive(Debug)]
struct Scratch {
    repo: PathBuf,
    exclude: Vec<Glob>,
    roots: Vec<String>,
    /// `repo` as git names it from the top of the work tree: empty, or a directory with its `/`.
    prefix: Vec<u8>,
    tmp: TempIndex,
    index: ScratchIndex,
}

/// The refusal of a code tree git could not compute.
fn uncomputed(why: String) -> CliError {
    no_commit(format!("git could not compute the code tree: {why}"))
}

impl Scratch {
    /// `COMMIT_REQUIRED` when `repo` is not a git work tree.
    fn open(repo: &Path) -> Result<Self, CliError> {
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
    fn is_own_code(&self, path: &[u8]) -> bool {
        is_code(path, &self.roots, &self.exclude)
    }

    /// The entries of `records` (as [`Filtered::kept`] holds them) that lie in the repository's directory, each with
    /// its path from there; `None` when one of those paths is not UTF-8.
    fn own_records<'a>(&self, records: &'a [u8]) -> Option<Vec<(&'a str, &'a [u8])>> {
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
    fn blob_sizes(&self, entries: &[Entry<'_>]) -> Result<Vec<Option<u64>>, String> {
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
    fn filtered(&self, last: Option<Filtered>) -> Result<Filtered, String> {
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
    fn rewritten(&self, records: &[u8]) -> Result<String, String> {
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

    fn read_commit(&self, sha: &str) -> Result<(), String> {
        let _ = std::fs::remove_file(self.index.index_file());
        git(&self.repo, Some(&self.index), &["read-tree", sha], None).map(drop)
    }

    /// The code tree of commit `sha`.
    fn commit(&self, sha: &str) -> Result<String, String> {
        self.read_commit(sha)?;
        Ok(self.filtered(None)?.tree)
    }

    /// Read commit `head` into the temporary index: with the stat of the repository's own index, or, when that gives
    /// none, without it.
    fn seed(&self, head: Option<&str>) -> Result<Option<Seed>, String> {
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
    fn added(&self, only: Option<Named<'_>>, last: Option<Filtered>) -> Result<Filtered, String> {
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
struct Named<'a> {
    /// Those the index has an entry for.
    held: &'a [&'a str],
    new: &'a [&'a str],
}

/// The code entries of a temporary index and the tree they make.
#[derive(Debug)]
struct Filtered {
    tree: String,
    /// Whether any code file is there.
    any: bool,
    /// The entries of the tree, as `git ls-files -s -z --full-name` lists them.
    kept: Vec<u8>,
}

impl Filtered {
    /// Whether the code of this working tree differs from that of the commit `seed` was read from: the two trees differ
    /// exactly when the code entries do. What lies outside the repository's directory is the commit's in both.
    fn differs_from(&self, seed: &Seed, prefix: &[u8]) -> bool {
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

/// The code of one repository's working tree, read over its `HEAD`.
#[derive(Debug)]
struct Reading {
    /// The repository, its path resolved, and the commit the working tree was read over.
    of: (PathBuf, Option<String>),
    /// Whether the code is the commit's own, and nothing of the disk was read ([`code_commit::named`]).
    named: bool,
    scratch: Rc<Scratch>,
    tree: String,
    /// Whether any code file is there.
    any: bool,
    /// Whether the code differs from the commit's; `None` when the commit was not read in a way that tells.
    dirty: Option<bool>,
}

/// What a command holds of the code it has read.
#[derive(Debug, Default)]
struct HeldCode {
    readings: Vec<Rc<Reading>>,
    /// The code trees had from those kept between calls ([`kept_code_tree`]), by repository and commit.
    kept: Vec<((PathBuf, Option<String>), CodeTree)>,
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
    scratch: Rc<Scratch>,
    seed: Seed,
    /// The last reading of the working tree over it.
    last: Filtered,
}

impl Scratch {
    /// The copy of the temporary index as it was seeded.
    fn seeded(&self) -> PathBuf {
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
fn read_worktree(repo: &Path, head: Option<String>) -> Result<Rc<Reading>, CliError> {
    read_code(repo, head, code_commit::named().is_some())
}

/// What a reading of `repo` over `head` is held by.
fn of(repo: &Path, head: Option<String>) -> (PathBuf, Option<String>) {
    let repo = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    (repo, head)
}

/// [`worktree_code_tree`] over commit `head` for a write, which records the tree: from the trees kept between calls
/// ([`crate::code_kept`]) where they hold, else computed so that it can be kept, which happens once the write has landed
/// ([`keep_code_trees`]). A command that holds its reading asks once. A batch has its own kept index ([`keep_code_index`]).
fn kept_code_tree(repo: &Path, head: String) -> Result<CodeTree, CliError> {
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
fn read_code(repo: &Path, head: Option<String>, named: bool) -> Result<Rc<Reading>, CliError> {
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
