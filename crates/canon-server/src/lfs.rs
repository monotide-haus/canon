//! Files that lie in git LFS: with `storage.attachments: lfs` a commit holds a pointer where the folder holds the file.
//!
//! git and `git-lfs` do all of it. The attributes in the records say which files, git's filter writes the pointer when a
//! commit is made and the file when a folder is filled, and `git-lfs` moves the bytes between `.git/lfs` and a host. Two
//! rules are the server's:
//!
//! - **No commit goes to a host before its files** ([`send`]). The filter itself asks no host: a file that is not in
//!   `.git/lfs` stays a pointer in the folder, and only [`bring`] fetches.
//! - **The address is the git host's own** and never one a repository names in `.lfsconfig`, so the credential goes nowhere
//!   else. `git-lfs` gets it as `git push` does ([`crate::code::signed`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use canon_model::paths;
use ring::digest::{Context, SHA256};

use crate::code::{signed, Failed, Remote};
use crate::git::Git;
use crate::run::StoreError;
use crate::store::{at, entries, unavailable, Entry};

/// What `git-lfs` says in one line with the name of a file that its host does not have: the host's answer for that file when
/// asked for all of them, or when asked for the file; or its own for a host that is a folder.
const GONE: [&str; 4] = [
    "[404]",
    "[410]",
    "Repository or object not found",
    "remote missing object",
];
/// The most bytes a pointer has.
const POINTER_BYTES: u64 = 1024;
const VERSION: &str = "version https://git-lfs.github.com/spec/v1";

/// What a repository's folder is set to: the one filter an attribute in the records can name.
const SETTINGS: [(&str, &str); 6] = [
    ("filter.lfs.clean", "git-lfs clean -- %f"),
    ("filter.lfs.smudge", "git-lfs smudge -- %f"),
    ("filter.lfs.process", "git-lfs filter-process"),
    // no address at all: a file that is not here stays a pointer, and no host is asked
    ("lfs.url", "file:///dev/null"),
    ("lfs.skipdownloaderrors", "true"),
    // last, and what `set_up` asks for: with it the others are there
    ("filter.lfs.required", "true"),
];

/// What an attribute that gives files to git LFS says.
const FILTER: &str = "filter=lfs";

/// The git attributes of a repository's folder: the bytes of a file are never converted, and what else the records say of
/// their files holds.
pub(crate) const ATTRIBUTES: &str = "* -text -ident -working-tree-encoding\n";

/// Set the repository in `folder` up for files in git LFS; one that is set up stays as it is.
pub(crate) fn set_up(folder: &Path) -> Result<(), StoreError> {
    let last = SETTINGS[SETTINGS.len() - 1].0;
    if Git::new(folder, ["config", "--local", last])
        .answer()?
        .is_some()
    {
        return Ok(());
    }
    let info = folder.join(".git/info");
    at("make", &info, fs::create_dir_all(&info))?;
    let attributes = info.join("attributes");
    at("write", &attributes, fs::write(&attributes, ATTRIBUTES))?;
    for (key, value) in SETTINGS {
        Git::new(folder, ["config", key, value]).run()?;
    }
    Ok(())
}

/// Whether the attributes of the records in `folder` give attached files to git LFS.
pub(crate) fn takes_attached(folder: &Path) -> Result<bool, StoreError> {
    let path = folder
        .join(paths::ARTIFACTS_SHA256_DIR)
        .with_file_name(".gitattributes");
    match fs::read_to_string(&path) {
        Ok(text) => Ok(text.contains(FILTER)),
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(cause) => at("read", &path, Err(cause)),
    }
}

/// `git` with the filter of [`SETTINGS`] off: it takes a file as it is.
pub(crate) fn unfiltered(git: Git) -> Git {
    git.config("filter.lfs.clean", "")
        .config("filter.lfs.process", "")
        .config("filter.lfs.required", "false")
}

/// The file a pointer stands for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Pointer {
    pub sha256: String,
    pub size: u64,
}

impl Pointer {
    /// What `bytes` point to; `None` when they are no pointer.
    fn parse(bytes: &[u8]) -> Option<Pointer> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut lines = text.lines();
        if lines.next() != Some(VERSION) {
            return None;
        }
        let (mut sha256, mut size) = (None, None);
        for line in lines {
            if let Some(oid) = line.strip_prefix("oid sha256:") {
                sha256 = crate::uploads::is_sha256(oid).then(|| oid.to_string());
            } else if let Some(bytes) = line.strip_prefix("size ") {
                size = bytes.parse().ok();
            }
        }
        Some(Pointer {
            sha256: sha256?,
            size: size?,
        })
    }

    /// Where `git-lfs` keeps the file.
    fn place(&self, folder: &Path) -> PathBuf {
        folder
            .join(OBJECTS)
            .join(&self.sha256[..2])
            .join(&self.sha256[2..4])
            .join(&self.sha256)
    }

    /// Whether the folder's repository has the file.
    pub(crate) fn is_held(&self, folder: &Path) -> bool {
        self.place(folder)
            .metadata()
            .is_ok_and(|held| held.is_file() && held.len() == self.size)
    }

    /// Whether the file at `path` is the one the pointer names.
    pub(crate) fn is_at(&self, path: &Path) -> Result<bool, StoreError> {
        let mut file = at("read", path, File::open(path))?;
        let mut hash = Context::new(&SHA256);
        let mut chunk = vec![0; 64 * 1024];
        loop {
            let read = at("read", path, file.read(&mut chunk))?;
            if read == 0 {
                break;
            }
            hash.update(&chunk[..read]);
        }
        Ok(crate::uploads::hex(hash.finish().as_ref()) == self.sha256)
    }
}

/// Where `git-lfs` keeps the files of a repository.
pub(crate) const OBJECTS: &str = ".git/lfs/objects";

/// The bytes of a pointer that is still one in a folder, which means that its file is not here.
pub(crate) fn is_pointer(path: &Path) -> Result<bool, StoreError> {
    let file = at("read", path, File::open(path))?;
    if at("read", path, file.metadata())?.len() > POINTER_BYTES {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    at(
        "read",
        path,
        file.take(POINTER_BYTES).read_to_end(&mut bytes),
    )?;
    Ok(Pointer::parse(&bytes).is_some())
}

/// Those of `blobs` that are pointers, by blob.
pub(crate) fn pointers<'a>(
    folder: &Path,
    blobs: impl IntoIterator<Item = &'a str>,
) -> Result<BTreeMap<String, Pointer>, StoreError> {
    let lines = |blobs: &mut dyn Iterator<Item = &str>| -> String {
        blobs.flat_map(|blob| [blob, "\n"]).collect()
    };
    let asked = lines(&mut blobs.into_iter());
    if asked.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sizes = Git::new(
        folder,
        ["cat-file", "--batch-check=%(objectsize) %(objectname)"],
    )
    .stdin(asked)
    .text()?;
    let small = lines(&mut sizes.lines().filter_map(|line| {
        let (size, blob) = line.split_once(' ')?;
        let small = size.parse::<u64>().ok()? <= POINTER_BYTES;
        small.then_some(blob)
    }));
    if small.is_empty() {
        return Ok(BTreeMap::new());
    }
    let read = Git::new(folder, ["cat-file", "--batch=%(objectname) %(objectsize)"])
        .stdin(small)
        .run()?;
    let odd = || unavailable("git cat-file gave an answer of another form");
    let mut found = BTreeMap::new();
    let mut rest = read.as_slice();
    while !rest.is_empty() {
        let end = rest.iter().position(|b| *b == b'\n').ok_or_else(odd)?;
        let head = std::str::from_utf8(&rest[..end]).map_err(|_not_text| odd())?;
        let (blob, size) = head.split_once(' ').ok_or_else(odd)?;
        let size: usize = size.parse().map_err(|_not_a_number| odd())?;
        let from = end + 1;
        let bytes = rest.get(from..from + size).ok_or_else(odd)?;
        if let Some(pointer) = Pointer::parse(bytes) {
            found.insert(blob.to_string(), pointer);
        }
        // a line break ends each of them
        rest = rest.get(from + size + 1..).ok_or_else(odd)?;
    }
    Ok(found)
}

/// The pointers of the tree `treeish`, by path. One in a tree without an attribute for git LFS is a file like any other.
pub(crate) fn of_tree(folder: &Path, treeish: &str) -> Result<Vec<(String, Pointer)>, StoreError> {
    let files = entries(folder, treeish, &[])?;
    let mut uses = false;
    for file in files
        .iter()
        .filter(|file| file.path.rsplit('/').next() == Some(".gitattributes"))
    {
        let text = Git::new(folder, ["cat-file", "blob", &file.blob]).text()?;
        uses |= text.contains(FILTER);
    }
    if !uses {
        return Ok(Vec::new());
    }
    let pointers = pointers(folder, files.iter().map(|file| file.blob.as_str()))?;
    Ok(files
        .into_iter()
        .filter_map(|Entry { path, blob, .. }| Some((path, pointers.get(&blob)?.clone())))
        .collect())
}

/// The files the commits of `range` brought. No process runs in a repository that never had a file in git
/// LFS: its folder has no `.git/lfs`.
pub(crate) fn of_commits(folder: &Path, range: &[&str]) -> Result<Vec<Pointer>, StoreError> {
    if !folder.join(".git/lfs").is_dir() {
        return Ok(Vec::new());
    }
    let mut args = vec![
        "log",
        "--first-parent",
        "--format=",
        "--raw",
        "-r",
        "--no-renames",
        "--no-abbrev",
        "--diff-filter=AMT",
    ];
    args.extend(range);
    args.push("--");
    // `:<mode> <mode> <blob> <blob> <letter>`, a tab and the path
    let changed = Git::new(folder, args).text()?;
    let blobs = changed.lines().filter_map(|line| line.split(' ').nth(3));
    Ok(pointers(folder, blobs)?.into_values().collect())
}

/// Put the files of the commits of `range` on the disk for good, as git does with its own objects.
pub(crate) fn save(folder: &Path, range: &[&str]) -> Result<(), StoreError> {
    for pointer in of_commits(folder, range)? {
        let place = pointer.place(folder);
        let Ok(file) = File::open(&place) else {
            // a pointer somebody sent as a file of its own
            continue;
        };
        at("save", &place, file.sync_all())?;
        if let Some(dir) = place.parent() {
            at("save", dir, File::open(dir).and_then(|dir| dir.sync_all()))?;
        }
    }
    Ok(())
}

/// How many files one call of `git-lfs` names at most: they are arguments.
const AT_ONCE: usize = 500;

/// Put those of `files` that are here on the host. It says which of them it has, and only the others are sent.
pub(crate) fn send(
    folder: &Path,
    remote: &Remote,
    files: &[Pointer],
    limit: Duration,
) -> Result<(), Failed> {
    let held: BTreeSet<&Pointer> = files.iter().filter(|file| file.is_held(folder)).collect();
    let held: Vec<&Pointer> = held.into_iter().collect();
    for some in held.chunks(AT_ONCE) {
        let mut args = vec!["push", "--object-id", &remote.url];
        args.extend(some.iter().map(|file| file.sha256.as_str()));
        call(folder, remote, &args, limit)?;
    }
    Ok(())
}

/// Whether `said`, the errors of `git-lfs`, has a line that says its host does not have the file `sha256`.
fn is_gone(said: &str, sha256: &str) -> bool {
    said.lines()
        .any(|line| line.contains(sha256) && GONE.iter().any(|gone| line.contains(gone)))
}

/// `said` without the lines that call one of `files` gone: a look that failed names none as lost.
fn but_gone(said: &str, files: &[(String, Pointer)]) -> String {
    said.lines()
        .filter(|line| !files.iter().any(|(_, file)| is_gone(line, &file.sha256)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fetch the files the tree `treeish` names and the folder's repository does not have: the paths of those the host does not
/// have either. `git-lfs` compares the hash of each.
///
/// # Errors
/// [`Failed::Unreachable`] when a file is missing, also after a second try, and the host did not say that it has none.
pub(crate) fn bring(
    folder: &Path,
    remote: &Remote,
    treeish: &str,
    limit: Duration,
) -> Result<Vec<String>, Failed> {
    let own = |failure: StoreError| Failed::Unreachable(failure.to_string());
    let mut files = of_tree(folder, treeish).map_err(own)?;
    files.retain(|(_, file)| !file.is_held(folder));
    // the empty filters keep those of the product's `.lfsconfig` out
    let args = ["fetch", "-I", "", "-X", "", &remote.url, treeish];
    let mut left = None;
    // one file that is gone must not hide that another one only failed to arrive
    for _ in 0..2 {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let said = match call(folder, remote, &args, limit) {
            Ok(()) => "git-lfs ended well, and a file is not there".to_string(),
            Err(Failed::Unreachable(why)) => why,
            Err(other) => return Err(other),
        };
        files.retain(|(_, file)| !file.is_held(folder));
        if files.iter().all(|(_, file)| is_gone(&said, &file.sha256)) {
            left = None;
            break;
        }
        left = Some(but_gone(&said, &files));
    }
    match left {
        Some(why) => Err(Failed::Unreachable(why)),
        None => Ok(files.into_iter().map(|(path, _)| path).collect()),
    }
}

/// The address of the file store beside the repository at `url`, by the rule of git LFS.
fn store_of(url: &str) -> String {
    let url = url.trim_end_matches('/');
    if url.starts_with("file://") {
        url.to_string()
    } else if url.ends_with(".git") {
        format!("{url}/info/lfs")
    } else {
        format!("{url}.git/info/lfs")
    }
}

fn call(folder: &Path, remote: &Remote, args: &[&str], limit: Duration) -> Result<(), Failed> {
    let store = store_of(&remote.url);
    let git = Git::lfs(folder, args)
        // both, or an address in the product's `.lfsconfig` wins for what is sent
        .config("lfs.url", &store)
        .config("lfs.pushurl", &store)
        .config("lfs.locksverify", "false")
        .config("lfs.dialtimeout", "10")
        .config("lfs.activitytimeout", "20")
        // a call that fails is made again by whoever asked for it
        .config("lfs.transfer.maxretries", "1")
        .config("lfs.transfer.maxretrydelay", "1");
    signed(git, remote, limit).map(|_quiet| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_store_is_beside_the_repository() {
        for (url, store) in [
            (
                "https://git.example.com/a/b.git",
                "https://git.example.com/a/b.git/info/lfs",
            ),
            (
                "https://git.example.com/a/b/",
                "https://git.example.com/a/b.git/info/lfs",
            ),
            ("file:///hosts/a/b.git", "file:///hosts/a/b.git"),
        ] {
            assert_eq!(store_of(url), store);
        }
    }

    #[test]
    fn a_pointer_names_a_whole_hash_and_a_size() {
        let oid = "4".repeat(64);
        let text = format!("{VERSION}\noid sha256:{oid}\nsize 12\n");
        let pointer = Pointer::parse(text.as_bytes()).unwrap();
        assert_eq!((pointer.sha256.as_str(), pointer.size), (oid.as_str(), 12));
        for other in [
            format!("{VERSION}\noid sha256:../x\nsize 12\n"),
            format!("{VERSION}\noid sha256:{oid}\n"),
            format!("oid sha256:{oid}\nsize 12\n"),
        ] {
            assert_eq!(Pointer::parse(other.as_bytes()), None, "{other}");
        }
    }
}
