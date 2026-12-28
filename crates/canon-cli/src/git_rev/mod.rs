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

use std::path::Path;

use canon_model::path_glob::Glob;
use canon_store::code_commit;
use canon_store::git::{GitCall, GitError, GitOutput, ScratchIndex};

use crate::cli_error::CliError;

mod differ;
mod files;
mod held;
mod scratch;
mod seed;

pub use differ::TreeDiffer;
pub(crate) use differ::{code_tree_from, code_tree_keeping};
pub(crate) use files::{committed_dir, spec_root_prefixes, ExportedDir};
pub use files::{committed_file, read_text, tracked_files, worktree_files};
use held::kept_code_tree;
pub use held::{
    code_tree, hold_one_reading, keep_code_index, keep_code_trees, kept_worktree_tree,
    worktree_tree, KeptIndex, OneReading,
};
pub(crate) use seed::{os_path, Times};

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
