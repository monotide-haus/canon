//! The commit whose code canon judges, and the ref that holds the history of the records (0.63).
//!
//! A canon server keeps the records of a repository in a folder with none of the product's files in it, so what local
//! mode reads from the working tree is read from git there:
//!
//! - `CANON_CODE_COMMIT`, a full commit id, stands for the working tree and for `HEAD` wherever canon reads product
//!   code: code trees, staleness, cited files and lines, test files;
//! - `CANON_RECORDS_REF`, a full ref name, is where the history of `.canon/` is read.
//!
//! Neither is set in local mode, where the working tree, `HEAD` and the checked out branch are read. The records, the
//! settings and every other file under `.canon/` come from the disk in both modes.

use std::borrow::Cow;
use std::io;
use std::path::Path;
use std::sync::{LazyLock, OnceLock};

use crate::git::{GitCall, GitError};

/// The environment variable that names the commit whose code is judged.
pub const CODE_COMMIT_ENV: &str = "CANON_CODE_COMMIT";
/// The environment variable that names the ref with the history of `.canon/`.
pub const RECORDS_REF_ENV: &str = "CANON_RECORDS_REF";

/// A commit no repository has: what a value that is no commit id stands for, so that it is refused as missing and
/// never read as a branch name or as `HEAD`.
const NO_COMMIT: &str = "0000000000000000000000000000000000000000";

/// The commit an argument named ([`name`]).
static GIVEN: OnceLock<String> = OnceLock::new();

/// The commit that stands for the working tree and `HEAD`; `None` in local mode. It need not be in the repository.
pub fn named() -> Option<&'static str> {
    static SET: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::var_os(CODE_COMMIT_ENV).map(|value| {
            value
                .to_str()
                .and_then(commit_id)
                .unwrap_or_else(|| NO_COMMIT.to_string())
        })
    });
    GIVEN.get().map(String::as_str).or_else(|| SET.as_deref())
}

/// Let `commit`, a full id, stand for the working tree and `HEAD` from here on: for an argument that names it, before
/// anything reads code. `Err` with the commit that is named already when that is another one.
pub fn name(commit: &str) -> Result<(), &'static str> {
    match named() {
        Some(other) if other != commit => Err(other),
        Some(_) => Ok(()),
        None => {
            let _ = GIVEN.set(commit.to_string());
            Ok(())
        }
    }
}

/// `text` as a full commit id in lower case; `None` when it is none.
pub fn commit_id(text: &str) -> Option<String> {
    (matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| text.to_ascii_lowercase())
}

/// The revision that stands for the code as it is now: the named commit, else `HEAD`.
pub fn head() -> &'static str {
    named().unwrap_or("HEAD")
}

/// `rev` with the named commit in the place of `HEAD` (`HEAD`, `@`, `HEAD~2`, `HEAD^`); any other revision, and every
/// one in local mode, as it is.
pub fn rev(rev: &str) -> Cow<'_, str> {
    named().map_or(Cow::Borrowed(rev), |commit| at_commit(rev, commit))
}

fn at_commit<'a>(rev: &'a str, commit: &str) -> Cow<'a, str> {
    ["HEAD", "@"]
        .iter()
        .find_map(|head| rev.strip_prefix(head))
        .filter(|rest| rest.is_empty() || rest.starts_with(['~', '^']))
        .map_or(Cow::Borrowed(rev), |rest| {
            Cow::Owned(format!("{commit}{rest}"))
        })
}

/// `range` (`<a>..<b>`, `<a>...<b>` or one revision, which `git diff` compares with the working tree) with the named
/// commit in the place of `HEAD` and of the working tree; as it is in local mode.
pub fn range(range: &str) -> Cow<'_, str> {
    named().map_or(Cow::Borrowed(range), |commit| {
        Cow::Owned(range_at(range, commit))
    })
}

fn range_at(range: &str, commit: &str) -> String {
    let side = |rev: &str| {
        if rev.is_empty() {
            commit.to_string()
        } else {
            at_commit(rev, commit).into_owned()
        }
    };
    let split = ["...", ".."]
        .iter()
        .find_map(|dots| range.split_once(dots).map(|(a, b)| (a, *dots, b)));
    match split {
        Some((from, dots, to)) => format!("{}{dots}{}", side(from), side(to)),
        None => format!("{}..{commit}", side(range)),
    }
}

/// The ref whose history holds the records; `None` in local mode, where the checked out branch does.
pub fn records_ref() -> Option<&'static str> {
    static SET: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::var_os(RECORDS_REF_ENV).map(|value| value.to_string_lossy().into_owned())
    });
    SET.as_deref()
}

/// The bytes `commit` holds at `path`, relative to `repo` with `/` separators, following links inside
/// the commit. Returns `Ok(None)` when `path` is empty, contains control characters, is missing, is a
/// directory (`tree`), or is a symlink escaping the commit.
pub fn committed_at(repo: &Path, commit: &str, path: &str) -> io::Result<Option<Vec<u8>>> {
    read_at(GitCall::new(repo), commit, path)
}

/// [`committed_at`] of what the clone holds: a partial clone fetches nothing for it, and the read fails.
pub fn held_at(repo: &Path, commit: &str, path: &str) -> io::Result<Option<Vec<u8>>> {
    read_at(GitCall::new(repo).no_lazy_fetch(), commit, path)
}

fn read_at(git: GitCall<'_>, commit: &str, path: &str) -> io::Result<Option<Vec<u8>>> {
    if path.is_empty() || path.contains(['\n', '\r', '\0']) {
        return Ok(None);
    }
    let asked = format!("{commit}:./{path}\n");
    let answer = git
        .args(["cat-file", "--batch", "--follow-symlinks"])
        .stdin(asked.as_bytes())
        .tree_listing()
        .run()
        .map_err(|error| match error {
            // Git ends on a path that leaves the repository.
            GitError::Exit { .. } => io::Error::new(io::ErrorKind::InvalidInput, error.to_string()),
            _ => io::Error::other(error),
        })?
        .stdout;
    Ok(blob(&answer))
}

/// The bytes the named commit holds at `path`, relative to `repo` with `/` separators, following links inside the
/// commit. `None` in local mode, for a file under `.canon/` (the records on disk are the ones that count), and when the
/// commit has no such file: the caller then reads the disk, where a file that came with a request lies.
pub fn committed(repo: &Path, path: &str) -> io::Result<Option<Vec<u8>>> {
    let Some(commit) = named() else {
        return Ok(None);
    };
    if is_record(path) {
        return Ok(None);
    }
    committed_at(repo, commit, path)
}

fn is_record(path: &str) -> bool {
    let path = path.trim_start_matches("./");
    path == ".canon" || path.starts_with(".canon/")
}

/// The file in an answer of `git cat-file --batch`: `<id> blob <size>`, then the bytes. Any other answer (`missing`, a
/// directory, a link that leaves the commit) is no file.
fn blob(answer: &[u8]) -> Option<Vec<u8>> {
    let end = answer.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&answer[..end]).ok()?;
    let (rest, size) = header.rsplit_once(' ')?;
    let size: usize = size.parse().ok()?;
    if !rest.ends_with(" blob") {
        return None;
    }
    answer.get(end + 1..end + 1 + size).map(<[u8]>::to_vec)
}

/// Give `read` what the named commit holds at each of `paths` that is a file there, in their order, as a slice of git's
/// answer. The paths are asked a few hundred at a time, so no more than their bytes are held at once. A link is not
/// followed: the file it points at is listed under its own path. `false` in local mode, where `read` is not called.
pub fn read_committed<'p>(
    repo: &Path,
    paths: &[&'p str],
    mut read: impl FnMut(&'p str, &[u8]),
) -> io::Result<bool> {
    let Some(commit) = named() else {
        return Ok(false);
    };
    let askable = |path: &str| !path.is_empty() && !path.contains(['\n', '\r', '\0']);
    for some in paths.chunks(256) {
        let mut asked = String::new();
        for path in some.iter().filter(|path| askable(path)) {
            asked.push_str(commit);
            asked.push_str(":./");
            asked.push_str(path);
            asked.push('\n');
        }
        let answer = GitCall::new(repo)
            .args(["cat-file", "--batch"])
            .stdin(asked.as_bytes())
            .tree_listing()
            .run()
            .map_err(io::Error::other)?
            .stdout;
        let mut rest = answer.as_slice();
        for &path in some.iter().filter(|path| askable(path)) {
            if let Some(bytes) = next_object(&mut rest) {
                read(path, bytes);
            }
        }
    }
    Ok(true)
}

/// The first object of an answer of `git cat-file --batch` over several names, taken off `rest`; `None` when it is no
/// file.
fn next_object<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let answer = std::mem::take(rest);
    let end = answer.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&answer[..end]).ok()?;
    let after = &answer[end + 1..];
    // `<id> <type> <size>`, then the bytes and a line feed; `<name> missing` has neither.
    let Some((head, size)) = header
        .rsplit_once(' ')
        .and_then(|(head, size)| Some((head, size.parse::<usize>().ok()?)))
    else {
        *rest = after;
        return None;
    };
    let bytes = after.get(..size)?;
    *rest = after.get(size + 1..).unwrap_or_default();
    head.ends_with(" blob").then_some(bytes)
}

/// Every file of the named commit, relative to `repo` with `/` separators, its `.canon/` left out. `None` in local mode
/// and when git cannot list them.
pub fn files(repo: &Path) -> Option<Vec<String>> {
    let listed = GitCall::new(repo)
        .args(["ls-tree", "-r", "-z", "--name-only", named()?])
        .tree_listing()
        .run()
        .ok()?;
    Some(
        listed
            .stdout
            .split(|&b| b == 0)
            .filter(|name| !name.is_empty())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .filter(|name| !is_record(name))
            .collect(),
    )
}

/// The symbolic links of the named commit, relative to `repo` with `/` separators. `None` in local mode and when git cannot
/// list them.
pub fn links(repo: &Path) -> Option<Vec<String>> {
    Some(links_in(&listing(repo)?))
}

/// [`files`], each with whether it is a symbolic link, whose bytes in git are the path it points at and no file's.
pub fn files_and_links(repo: &Path) -> Option<Vec<(String, bool)>> {
    Some(
        entries(&listing(repo)?)
            .map(|(path, link)| (String::from_utf8_lossy(path).into_owned(), link))
            .filter(|(path, _)| !is_record(path))
            .collect(),
    )
}

/// What `git ls-tree -r -z` says of the named commit.
fn listing(repo: &Path) -> Option<Vec<u8>> {
    let listed = GitCall::new(repo)
        .args(["ls-tree", "-r", "-z", named()?])
        .tree_listing()
        .run()
        .ok()?;
    Some(listed.stdout)
}

/// The entries of `git ls-tree -r -z`: each path, with whether its mode is a symbolic link's.
fn entries(listed: &[u8]) -> impl Iterator<Item = (&[u8], bool)> {
    listed.split(|&b| b == 0).filter_map(|entry| {
        let tab = entry.iter().position(|&b| b == b'\t')?;
        Some((&entry[tab + 1..], entry.starts_with(b"120000 ")))
    })
}

/// The paths of the links among [`entries`].
fn links_in(listed: &[u8]) -> Vec<String> {
    entries(listed)
        .filter(|&(_, link)| link)
        .map(|(path, _)| String::from_utf8_lossy(path).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "1111111111111111111111111111111111111111";

    #[test]
    fn head_and_what_hangs_from_it_is_the_named_commit() {
        for (rev, wanted) in [
            ("HEAD", COMMIT.to_string()),
            ("@", COMMIT.to_string()),
            ("HEAD~2", format!("{COMMIT}~2")),
            ("HEAD^", format!("{COMMIT}^")),
            ("HEADER", "HEADER".to_string()),
            ("@{upstream}", "@{upstream}".to_string()),
            ("main", "main".to_string()),
        ] {
            assert_eq!(at_commit(rev, COMMIT), wanted, "{rev}");
        }
    }

    #[test]
    fn a_range_ends_at_the_named_commit() {
        for (range, wanted) in [
            ("main..HEAD", format!("main..{COMMIT}")),
            ("main...", format!("main...{COMMIT}")),
            ("main", format!("main..{COMMIT}")),
            ("a..b", "a..b".to_string()),
        ] {
            assert_eq!(range_at(range, COMMIT), wanted, "{range}");
        }
    }

    #[test]
    fn a_short_id_or_a_name_is_no_commit_id() {
        assert_eq!(commit_id("ABCDEF0123").as_deref(), None);
        assert_eq!(commit_id("main"), None);
        assert_eq!(
            commit_id(&"AB".repeat(20)).as_deref(),
            Some("ab".repeat(20).as_str())
        );
    }

    #[test]
    fn only_the_links_of_a_tree_are_listed() {
        let listed = b"100644 blob 45b983be\tdocs/a.md\x00120000 blob 78166ad4\tdocs/link to.md\0";
        assert_eq!(links_in(listed), ["docs/link to.md"]);
    }

    #[test]
    fn only_a_file_is_read_from_an_answer() {
        assert_eq!(
            blob(b"45b983be blob 3\nhi\n\n").as_deref(),
            Some(&b"hi\n"[..])
        );
        for none in [
            &b"x:./no missing\n"[..],
            b"78166ad4 tree 2\nab\n",
            b"symlink 11\n/etc/passwd\n",
            b"",
        ] {
            assert_eq!(blob(none), None);
        }
    }
}
