//! The code tree of a working tree, computed from the stat the repository's own index caches
//! (`canon-0-61-2-write-cost`): the id is the one plain git gives when it reads every file, in every state of the index
//! and the work tree, and the repository's index is neither written nor locked.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use canon_cli::git_rev::{code_tree, keep_code_index, TreeDiffer};
use tempfile::TempDir;

/// The name of a state and the step that makes it.
type Named = (&'static str, fn(&Path));
/// A conversion rule, and the file's bytes on disk, as committed, and after an edit.
type Conversion<'a> = (&'a str, &'a [u8], &'a [u8], &'a [u8]);

fn run<S: AsRef<OsStr>>(
    repo: &Path,
    envs: &[(&str, &Path)],
    args: &[S],
) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .current_dir(repo)
        .envs(envs.iter().copied())
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .output()
        .unwrap();
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = run(repo, &[], args).unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    String::from_utf8_lossy(&out).trim().to_string()
}

fn write(repo: &Path, rel: &str, body: impl AsRef<[u8]>) {
    let path = repo.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn set_mtime(repo: &Path, rel: &str, at: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(repo.join(rel))
        .unwrap()
        .set_modified(at)
        .unwrap();
}

/// An hour ago, to the second: older than any index the test writes, so its stat is no racy one.
fn settled() -> SystemTime {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(now - 3600)
}

/// Every tracked file is settled and the index caches its stat.
fn settle(repo: &Path) {
    for path in git(repo, &["ls-files"]).lines() {
        if repo.join(path).is_file() {
            set_mtime(repo, path, settled());
        }
    }
    git(repo, &["update-index", "-q", "--refresh"]);
}

fn commit_all(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
}

fn init(repo: &Path) {
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
}

/// A committed, settled repository with code in `in/` and `out/`, a file that is not code and an ignored directory.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    init(r);
    for name in ["in/a.rs", "in/b.rs", "in/c.rs", "out/x.rs", "out/y.rs"] {
        write(r, name, format!("// {name}\n"));
    }
    write(r, "README.md", "readme\n");
    write(r, ".gitignore", "target/\n*.local\n");
    commit_all(r, "one");
    settle(r);
    dir
}

/// The file name of these bytes, as git lists it.
fn name(bytes: &[u8]) -> &OsStr {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStrExt::from_bytes(bytes);
    #[cfg(not(unix))]
    return OsStr::new(std::str::from_utf8(bytes).unwrap());
}

/// [`plain_without`] what is not code by default: `*.md`, `docs/`, `.canon/`.
fn plain_git(repo: &Path) -> Result<String, String> {
    plain_without(repo, |path| {
        path.ends_with(".md") || path.starts_with("docs/") || path.starts_with(".canon/")
    })
}

/// What canon computed before it read the repository's index: `HEAD` in an empty index, `git add -A`, less the paths
/// `not_code` names. Its objects go to a directory of its own. Split indexes are off: with them these steps put
/// a shared index into `.git` and may expire the repository's.
fn plain_without(repo: &Path, not_code: impl Fn(&str) -> bool) -> Result<String, String> {
    let tmp = TempDir::new().unwrap();
    let index = tmp.path().join("index");
    let objects = tmp.path().join("objects");
    std::fs::create_dir_all(&objects).unwrap();
    let own = PathBuf::from(git(
        repo,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ],
    ));
    let envs: [(&str, &Path); 3] = [
        ("GIT_INDEX_FILE", &index),
        ("GIT_OBJECT_DIRECTORY", &objects),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", &own),
    ];
    let call = |args: &[&str]| {
        let whole = [&["-c", "core.splitIndex=false"], args].concat();
        run(repo, &envs, &whole)
    };
    if run(repo, &[], &["rev-parse", "--verify", "-q", "HEAD"]).is_ok() {
        call(&["read-tree", "HEAD"])?;
    }
    call(&["add", "-A", "--", "."])?;
    let listing = call(&["ls-files", "-z"])?;
    for path in listing.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        if not_code(&String::from_utf8_lossy(path)) {
            let step = ["-c", "core.splitIndex=false", "update-index"].map(OsStr::new);
            let path = [OsStr::new("--force-remove"), OsStr::new("--"), name(path)];
            run(repo, &envs, &[step, path].concat())?;
        }
    }
    let tree = call(&["write-tree"])?;
    Ok(String::from_utf8(tree).unwrap().trim().to_string())
}

/// Every file of the repository's git directory with its content, and when the index was written. The time of other files
/// is left out: git sets that of the objects it uses, so that they are not pruned.
fn git_state(repo: &Path) -> (Vec<(PathBuf, Vec<u8>)>, Option<SystemTime>) {
    let dir = PathBuf::from(git(repo, &["rev-parse", "--absolute-git-dir"]));
    let mut files = Vec::new();
    let written = std::fs::metadata(dir.join("index"))
        .and_then(|index| index.modified())
        .ok();
    let mut dirs = vec![dir];
    while let Some(at) = dirs.pop() {
        for entry in std::fs::read_dir(at).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(entry.path());
            } else {
                files.push((entry.path(), std::fs::read(entry.path()).unwrap()));
            }
        }
    }
    files.sort();
    (files, written)
}

/// Both ways canon computes the working tree's code give plain git's answer, a refusal included, and leave `.git` alone:
/// as a call of its own, and as an item of a batch, whose index this thread keeps from one call to the next
/// ([`keep_code_index`]). `worktreeDirty` says whether the tree is another one than `HEAD`'s. Returns the id, or `None`
/// for a refusal.
fn same(repo: &Path) -> Option<String> {
    thread_local!(static BATCH: () = std::mem::forget(keep_code_index()));
    let want = plain_git(repo);
    let before = git_state(repo);
    let alone =
        std::thread::scope(|scope| scope.spawn(|| code_tree(repo, None).ok()).join().unwrap());
    BATCH.with(|()| {});
    let item = code_tree(repo, None).ok();
    let differ = TreeDiffer::new(repo)
        .map(|code| code.tree().to_string())
        .ok();
    let head = code_tree(repo, Some("HEAD")).ok().map(|code| code.tree);
    assert!(git_state(repo) == before, "computing the tree changed .git");
    assert_eq!(item, alone, "as an item of a batch");
    match want {
        Ok(want) => {
            let code = alone.expect("a code tree");
            assert_eq!(code.tree, want, "code_tree");
            assert_eq!(differ.expect("a TreeDiffer"), want, "TreeDiffer");
            if let Some(head) = head {
                assert_eq!(code.dirty, head != want, "worktreeDirty");
            }
            Some(want)
        }
        Err(why) => {
            assert!(
                alone.is_none() && differ.is_none(),
                "plain git refuses: {why}"
            );
            None
        }
    }
}

/// Between two items of a batch anything may change: each item reads what a call of its own reads, its settings and `HEAD`
/// included.
#[cfg(unix)]
#[test]
fn what_changes_between_two_items_of_a_batch() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo();
    let r = dir.path();
    write(r, "in/dos.rs", "one\r\n");
    commit_all(r, "crlf");
    settle(r);
    as_committed(r);
    // a file the item before saw untracked is ignored now
    write(r, "in/new.rs", "new\n");
    differs(r);
    write(r, ".gitignore", "target/\n*.local\nin/new.rs\n");
    differs(r);
    write(r, ".gitignore", "target/\n*.local\n");
    std::fs::remove_file(r.join("in/new.rs")).unwrap();
    as_committed(r);
    std::fs::set_permissions(r.join("out/x.rs"), std::fs::Permissions::from_mode(0o755)).unwrap();
    differs(r);
    std::os::unix::fs::symlink("a.rs", r.join("in/link.rs")).unwrap();
    differs(r);
    write(r, "in/a.rs", "staged\n");
    git(r, &["add", "in/a.rs"]);
    differs(r);
    // an attribute now rewrites a file whose stat the index was seeded with
    write(r, ".gitattributes", "in/dos.rs text eol=lf\n");
    differs(r);
    // another process commits
    // the file whose stat stood still is committed as the attribute writes it
    git(r, &["add", "--renormalize", "."]);
    commit_all(r, "by another");
    as_committed(r);
    settle(r);
    as_committed(r);
    std::fs::remove_file(r.join(".gitattributes")).unwrap();
    differs(r);

    // the settings that say what code is
    let item = |not_code: fn(&str) -> bool| {
        let now = code_tree(r, None).unwrap().tree;
        assert_eq!(now, plain_without(r, not_code).unwrap());
    };
    write(r, "canon.yaml", excluding("\"out/**\""));
    item(|path| path.starts_with("out/") || path.starts_with(".canon/"));
    write(
        r,
        "canon.yaml",
        "specs:\n  roots:\n    - id: x\n      root: in\n",
    );
    item(|path| {
        path.starts_with("in/")
            || path.starts_with(".canon/")
            || path.starts_with("docs/")
            || path.ends_with(".md")
    });
}

/// A file edited at the same size, with its modification time put back, right after an item read it. Only its change time
/// differs, and `git add` compares that to the second.
#[test]
fn an_edit_of_the_same_size_between_two_items_of_a_batch() {
    let dir = repo();
    let r = dir.path();
    let at = settled();
    // the second in which the kept index was seeded may end between two steps, so more than one edit is made
    for _ in 0..3 {
        write(r, "in/a.rs", "// in/a.rs\n");
        set_mtime(r, "in/a.rs", at);
        git(r, &["update-index", "-q", "--refresh"]);
        as_committed(r);
        write(r, "in/a.rs", "// in/A.rs\n");
        set_mtime(r, "in/a.rs", at);
        differs(r);
    }
}

/// A clean filter that changes between two items: what git would store now is what is named.
#[cfg(unix)]
#[test]
fn a_filter_that_changes_between_two_items_of_a_batch() {
    let dir = repo();
    let r = dir.path();
    git(r, &["config", "filter.up.clean", "tr a-z A-Z"]);
    write(r, ".git/info/attributes", "in/a.rs filter=up\n");
    write(r, "in/a.rs", "// filtered\n");
    commit_all(r, "filtered");
    settle(r);
    as_committed(r);
    git(r, &["config", "filter.up.clean", "tr a-z 0-9"]);
    differs(r);
    git(r, &["config", "filter.up.clean", "tr a-z A-Z"]);
    as_committed(r);
    git(r, &["config", "--unset", "filter.up.clean"]);
    differs(r);
}

/// `core.autocrlf` turned off and on again between items.
#[test]
fn a_line_ending_setting_that_changes_between_two_items_of_a_batch() {
    let dir = repo();
    let r = dir.path();
    git(r, &["config", "core.safecrlf", "false"]);
    git(r, &["config", "core.autocrlf", "true"]);
    write(r, "in/a.rs", "one\r\ntwo\r\n");
    commit_all(r, "converted");
    settle(r);
    as_committed(r);
    git(r, &["config", "core.autocrlf", "false"]);
    differs(r);
    git(r, &["config", "core.autocrlf", "true"]);
    as_committed(r);
}

/// [`same`], and the tree is another one than `HEAD`'s: the case is not vacuous.
fn differs(repo: &Path) {
    let now = same(repo).expect("a tree");
    assert_ne!(now, code_tree(repo, Some("HEAD")).unwrap().tree);
}

/// [`same`], and the tree is `HEAD`'s.
fn as_committed(repo: &Path) {
    let now = same(repo).expect("a tree");
    assert_eq!(now, code_tree(repo, Some("HEAD")).unwrap().tree);
}

#[test]
fn a_clean_work_tree() {
    let dir = repo();
    as_committed(dir.path());
}

#[test]
fn modified_untracked_ignored_and_deleted_files() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/a.rs", "changed\n");
    differs(r);
    write(r, "in/new.rs", "untracked\n");
    differs(r);
    std::fs::remove_file(r.join("out/x.rs")).unwrap();
    differs(r);

    let dir = repo();
    let r = dir.path();
    write(r, "target/out.rs", "ignored\n");
    write(r, "in/x.local", "ignored\n");
    as_committed(r);
}

#[test]
fn a_change_that_is_only_staged_and_one_changed_again_after_staging() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/a.rs", "staged\n");
    git(r, &["add", "in/a.rs"]);
    differs(r);
    write(r, "in/a.rs", "staged, then changed\n");
    differs(r);
    write(r, "in/a.rs", "// in/a.rs\n");
    as_committed(r);
}

#[test]
fn staged_new_removed_and_renamed_files() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/new.rs", "new\n");
    git(r, &["add", "in/new.rs"]);
    git(r, &["rm", "-q", "in/b.rs"]);
    git(r, &["mv", "in/c.rs", "in/moved.rs"]);
    differs(r);
    std::fs::remove_file(r.join("in/new.rs")).unwrap();
    differs(r);
}

/// The two states in which the index and `HEAD` disagree about whether an ignored file is tracked.
#[test]
fn an_ignored_file_that_only_the_index_or_only_head_tracks() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/forced.local", "forced\n");
    git(r, &["add", "-f", "in/forced.local"]);
    as_committed(r);

    git(r, &["commit", "-q", "-m", "forced"]);
    git(r, &["rm", "-q", "--cached", "in/forced.local"]);
    as_committed(r);
}

#[cfg(unix)]
#[test]
fn a_mode_change_and_a_file_that_became_a_link() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo();
    let r = dir.path();
    std::fs::set_permissions(r.join("in/a.rs"), std::fs::Permissions::from_mode(0o755)).unwrap();
    differs(r);
    // The mode is read from the entry, not from the file: the staged one is not `HEAD`'s.
    git(r, &["config", "core.fileMode", "false"]);
    as_committed(r);
    git(r, &["update-index", "--chmod=+x", "in/b.rs"]);
    as_committed(r);

    let dir = repo();
    let r = dir.path();
    std::fs::remove_file(r.join("in/a.rs")).unwrap();
    std::os::unix::fs::symlink("b.rs", r.join("in/a.rs")).unwrap();
    differs(r);
}

/// The flags that tell git to believe the index about a file. The code tree reads the file.
#[test]
fn an_assumed_unchanged_and_a_skipped_file_that_differ_on_disk() {
    for flag in ["--assume-unchanged", "--skip-worktree"] {
        let dir = repo();
        let r = dir.path();
        git(r, &["update-index", flag, "in/a.rs"]);
        as_committed(r);
        write(r, "in/a.rs", "hidden change\n");
        assert_eq!(git(r, &["status", "--porcelain"]), "", "{flag} hides it");
        differs(r);
        std::fs::remove_file(r.join("in/a.rs")).unwrap();
        differs(r);
    }
}

#[test]
fn a_sparse_checkout() {
    for sparse_index in ["false", "true"] {
        let dir = repo();
        let r = dir.path();
        git(r, &["config", "index.sparse", sparse_index]);
        git(r, &["sparse-checkout", "set", "--cone", "in"]);
        assert!(!r.join("out").exists());
        as_committed(r);
        write(r, "in/a.rs", "changed\n");
        std::fs::remove_file(r.join("in/b.rs")).unwrap();
        differs(r);
        // A tracked file outside the cone that is there again, and changed.
        write(r, "out/x.rs", "changed outside\n");
        same(r);
        // Git refuses to add an untracked file outside the cone.
        write(r, "out/new.rs", "untracked outside\n");
        assert_eq!(same(r), None);
    }
}

#[test]
fn a_sparse_checkout_without_a_cone() {
    let dir = repo();
    let r = dir.path();
    git(
        r,
        &["sparse-checkout", "set", "--no-cone", "/*", "!/out/x.rs"],
    );
    assert!(!r.join("out/x.rs").exists());
    as_committed(r);
    write(r, "out/y.rs", "changed\n");
    differs(r);
}

#[test]
fn an_intent_to_add() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/new.rs", "new\n");
    git(r, &["add", "-N", "in/new.rs"]);
    differs(r);
    std::fs::remove_file(r.join("in/new.rs")).unwrap();
    as_committed(r);
    git(r, &["reset", "-q"]);
    git(r, &["rm", "-q", "--cached", "in/a.rs"]);
    git(r, &["add", "-N", "in/a.rs"]);
    as_committed(r);
}

#[test]
fn a_submodule_moved_staged_and_absent() {
    let module = repo();
    let dir = repo();
    let r = dir.path();
    let source = module.path().to_str().unwrap();
    git(
        r,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            source,
            "sub",
        ],
    );
    commit_all(r, "submodule");
    settle(r);
    as_committed(r);
    let sub = r.join("sub");
    git(&sub, &["config", "user.name", "t"]);
    git(&sub, &["config", "user.email", "t@example.com"]);
    write(&sub, "in/a.rs", "dirty inside\n");
    as_committed(r);
    commit_all(&sub, "moved");
    differs(r);
    git(r, &["add", "sub"]);
    differs(r);
    git(r, &["submodule", "deinit", "-q", "-f", "sub"]);
    same(r);
}

/// An edit right after the commit that keeps the size, in the same tick as the write of the index: the cached stat is the
/// edited file's, and only the time of the index says that it proves nothing. The tick is made, not waited for: the
/// times are set, and the change time, which cannot be, is written into the index entry.
#[cfg(unix)]
#[test]
fn a_same_size_edit_in_the_tick_the_index_was_written() {
    use std::os::unix::fs::MetadataExt as _;
    /// Where the path starts in an entry of the index file; the change time is the entry's first eight bytes.
    const PATH_AT: usize = 62;
    let dir = repo();
    let r = dir.path();
    let at = settled();
    write(r, "in/a.rs", "aaaa\n");
    set_mtime(r, "in/a.rs", at);
    commit_all(r, "racy");
    write(r, "in/a.rs", "bbbb\n");
    set_mtime(r, "in/a.rs", at);

    let file = std::fs::metadata(r.join("in/a.rs")).unwrap();
    let index = r.join(".git/index");
    let cache_change_time = |nanos: i64| {
        let mut bytes = std::fs::read(&index).unwrap();
        let name = b"in/a.rs\0";
        let found = bytes.windows(name.len()).position(|w| w == name).unwrap();
        let entry = found - PATH_AT;
        let seconds = u32::try_from(file.ctime()).unwrap().to_be_bytes();
        let nanos = u32::try_from(nanos).unwrap().to_be_bytes();
        bytes[entry..entry + 4].copy_from_slice(&seconds);
        bytes[entry + 4..entry + 8].copy_from_slice(&nanos);
        std::fs::write(&index, bytes).unwrap();
    };
    cache_change_time(file.ctime_nsec());
    set_mtime(r, ".git/index", at);
    differs(r);

    // An index one second younger vouches for the file: git's own status misses the edit.
    set_mtime(r, ".git/index", at + Duration::from_secs(1));
    assert_eq!(git(r, &["diff-files", "--name-only"]), "");
    // The stat was cached in the same second as the edit, before it: git still misses it, canon does not.
    cache_change_time((file.ctime_nsec() + 1) % 1_000_000_000);
    set_mtime(r, ".git/index", at + Duration::from_secs(1));
    assert_eq!(git(r, &["diff-files", "--name-only"]), "");
    differs(r);
}

/// A rewrite that keeps the size and puts the time back, under a configuration that makes git's own check weaker.
#[test]
fn a_same_size_edit_with_its_time_put_back() {
    for (key, value) in [
        ("core.trustctime", "true"),
        ("core.trustctime", "false"),
        ("core.checkStat", "minimal"),
    ] {
        let dir = repo();
        let r = dir.path();
        git(r, &["config", key, value]);
        write(r, "in/a.rs", "// in/A.rs\n");
        set_mtime(r, "in/a.rs", settled());
        differs(r);
    }
}

/// Attributes and settings that convert a file on its way into git, given after the index cached its stat.
#[test]
fn a_conversion_that_the_index_does_not_know() {
    // A line ending rule over files committed with CRLF.
    for rule in ["*.rs text\n", "*.rs eol=lf\n", "*.rs text eol=crlf\n"] {
        let dir = repo();
        let r = dir.path();
        write(r, "in/a.rs", "one\r\ntwo\r\n");
        commit_all(r, "crlf");
        settle(r);
        as_committed(r);
        write(r, ".gitattributes", rule);
        settle(r);
        differs(r);
    }
    // `auto` converts nothing in a file whose blob has the same line endings.
    let dir = repo();
    let r = dir.path();
    write(r, "in/a.rs", "one\r\ntwo\r\n");
    write(r, ".gitattributes", "* text=auto eol=lf\n");
    git(r, &["-c", "core.safecrlf=false", "add", "-A"]);
    git(r, &["commit", "-q", "-m", "auto"]);
    settle(r);
    same(r);

    // A filter named by a tracked file, by an ignored one, by `.git/info` and by the user's file.
    let filter = |r: &Path| git(r, &["config", "filter.up.clean", "tr a-z A-Z"]);
    let named: [Named; 4] = [
        ("tracked", |r| {
            write(r, ".gitattributes", "in/*.rs filter=up\n");
        }),
        ("ignored", |r| {
            write(r, ".gitignore", ".gitattributes\n");
            write(r, "in/.gitattributes", "*.rs filter=up\n");
        }),
        ("info", |r| {
            write(r, ".git/info/attributes", "*.rs filter=up\n");
        }),
        ("user", |r| {
            write(r, ".git/user-attributes", "*.rs filter=up\n");
            let file = r.join(".git/user-attributes");
            git(
                r,
                &["config", "core.attributesFile", file.to_str().unwrap()],
            );
        }),
    ];
    for (which, name) in named {
        let dir = repo();
        let r = dir.path();
        filter(r);
        name(r);
        let now = same(r).unwrap_or_else(|| panic!("{which}: a tree"));
        assert_ne!(now, code_tree(r, Some("HEAD")).unwrap().tree, "{which}");
    }
}

/// `core.autocrlf` turned on and off again: the file keeps its CRLF, the blob has LF, and git's own status is clean.
#[test]
fn a_line_ending_setting_that_is_gone() {
    let dir = repo();
    let r = dir.path();
    git(r, &["config", "core.autocrlf", "true"]);
    git(r, &["config", "core.safecrlf", "false"]);
    write(r, "in/a.rs", "one\r\ntwo\r\n");
    commit_all(r, "converted");
    settle(r);
    as_committed(r);
    git(r, &["config", "core.autocrlf", "false"]);
    differs(r);
}

/// The one known difference from plain git: a conversion that kept the size of the file, whose rule is gone. The index and
/// the size say the file is as committed, as `git status` does, and the committed blob is named; plain git names the bytes
/// on disk. An edit is seen as ever.
#[test]
fn a_conversion_that_kept_the_size_and_is_gone_names_the_committed_blob() {
    // Two letters of two bytes each, in UTF-16LE and in UTF-8.
    let utf16 = [0x36_u8, 0x04, 0x36, 0x04];
    let cases: [Conversion; 2] = [
        (
            "filter=up",
            b"// filtered\n",
            b"// FILTERED\n",
            b"// an edit \n",
        ),
        (
            "working-tree-encoding=UTF-16LE",
            &utf16,
            "жж".as_bytes(),
            b"edit",
        ),
    ];
    for (rule, on_disk, committed, edit) in cases {
        let holding = |body: &[u8]| {
            let dir = repo();
            write(dir.path(), "in/a.rs", body);
            commit_all(dir.path(), "not converted");
            code_tree(dir.path(), Some("HEAD")).unwrap().tree
        };
        let dir = repo();
        let r = dir.path();
        git(r, &["config", "filter.up.clean", "tr a-z A-Z"]);
        write(r, ".git/info/attributes", format!("in/a.rs {rule}\n"));
        write(r, "in/a.rs", on_disk);
        commit_all(r, "converted");
        settle(r);
        as_committed(r);
        std::fs::remove_file(r.join(".git/info/attributes")).unwrap();
        assert_eq!(git(r, &["status", "--porcelain"]), "", "{rule}");
        assert_eq!(
            code_tree(r, None).unwrap().tree,
            holding(committed),
            "{rule}"
        );
        assert_eq!(plain_git(r).unwrap(), holding(on_disk), "{rule}");
        write(r, "in/a.rs", committed);
        set_mtime(r, "in/a.rs", settled());
        as_committed(r);
        write(r, "in/a.rs", edit);
        set_mtime(r, "in/a.rs", settled());
        differs(r);
    }
}

/// Git converts no line ending of a file whose blob in the index has CRLF. The blob that counts is `HEAD`'s, not the
/// staged one.
#[test]
fn a_staged_blob_with_other_line_endings_than_the_committed_one() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/a.rs", "one\ntwo\n");
    commit_all(r, "lf");
    for name in ["in/a.rs", "in/new.rs"] {
        write(r, name, "one\r\ntwo\r\n");
        let blob = git(r, &["hash-object", "-w", "--no-filters", name]);
        let entry = format!("100644,{blob},{name}");
        git(r, &["update-index", "--add", "--cacheinfo", &entry]);
        settle(r);
        git(r, &["config", "core.autocrlf", "true"]);
        if name == "in/a.rs" {
            as_committed(r);
        } else {
            differs(r);
        }
        git(r, &["config", "core.autocrlf", "false"]);
        differs(r);
    }
}

#[test]
fn a_rename_of_letter_case_alone() {
    for ignore_case in ["true", "false"] {
        let dir = repo();
        let r = dir.path();
        git(r, &["config", "core.ignoreCase", ignore_case]);
        git(r, &["mv", "in/a.rs", "in/A.rs"]);
        same(r).expect("a tree");
        write(r, "in/A.rs", "changed\n");
        differs(r);
    }
}

/// Git reads the attributes a missing `.gitattributes` had from the index: `HEAD`'s, not the staged ones.
#[test]
fn an_attributes_file_that_is_not_on_disk() {
    let dir = repo();
    let r = dir.path();
    git(r, &["config", "filter.up.clean", "tr a-z A-Z"]);
    write(r, ".gitattributes", "in/*.rs filter=up\n");
    git(r, &["add", ".gitattributes"]);
    std::fs::remove_file(r.join(".gitattributes")).unwrap();
    as_committed(r);
    write(r, "in/a.rs", "changed\n");
    differs(r);

    write(r, ".gitattributes", "in/*.rs filter=up\n");
    commit_all(r, "attributes");
    settle(r);
    std::fs::remove_file(r.join(".gitattributes")).unwrap();
    differs(r);
}

/// A clone without its blobs, whose remote is gone: a fetch would fail, and today's steps need none.
#[test]
fn a_partial_clone_that_lacks_the_blobs() {
    let source = repo();
    let home = TempDir::new().unwrap();
    git(source.path(), &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", source.path().display());
    let r = home.path().join("clone");
    git(
        home.path(),
        &[
            "clone",
            "-q",
            "--no-checkout",
            "--filter=blob:none",
            &url,
            r.to_str().unwrap(),
        ],
    );
    for name in git(source.path(), &["ls-files"]).lines() {
        write(&r, name, std::fs::read(source.path().join(name)).unwrap());
        set_mtime(&r, name, settled());
    }
    let committed = code_tree(source.path(), Some("HEAD")).unwrap().tree;
    drop(source);
    git(&r, &["read-tree", "HEAD"]);
    git(&r, &["update-index", "-q", "--refresh"]);
    let missing = git(&r, &["rev-list", "--objects", "--missing=print", "HEAD"]);
    assert!(missing.contains("\n?"), "a blob is missing: {missing}");
    assert_eq!(same(&r), Some(committed.clone()));
    // Whether the code differs from `HEAD`'s takes the blob of the changed file, as before: only the tree is asked for.
    write(&r, "in/a.rs", "changed\n");
    let now = TreeDiffer::new(&r).unwrap().tree().to_string();
    assert_eq!(now, plain_git(&r).unwrap());
    assert_ne!(now, committed);
}

#[test]
fn an_unmerged_index() {
    let dir = repo();
    let r = dir.path();
    git(r, &["checkout", "-q", "-b", "side"]);
    write(r, "in/a.rs", "side\n");
    commit_all(r, "side");
    git(r, &["checkout", "-q", "main"]);
    write(r, "in/a.rs", "main\n");
    commit_all(r, "main");
    run(r, &[], &["merge", "side"]).expect_err("a conflict");
    differs(r);
    std::fs::remove_file(r.join("in/a.rs")).unwrap();
    differs(r);
    write(r, "in/a.rs", "solved\n");
    differs(r);
}

/// A split index keeps most entries in a second file of `.git`; no call may write or remove one.
#[test]
fn a_split_index() {
    let dir = repo();
    let r = dir.path();
    git(r, &["config", "core.splitIndex", "true"]);
    git(r, &["config", "splitIndex.sharedIndexExpire", "now"]);
    git(r, &["config", "splitIndex.maxPercentChange", "1"]);
    git(r, &["update-index", "--split-index"]);
    let shared = |r: &Path| {
        git_state(r)
            .0
            .into_iter()
            .map(|(file, _)| file)
            .find(|f| f.to_string_lossy().contains("sharedindex."))
    };
    assert!(shared(r).is_some(), "the index is split");
    as_committed(r);
    write(r, "in/a.rs", "changed\n");
    write(r, "in/new.rs", "new\n");
    differs(r);
    git(r, &["status"]);
    // Its shared file is gone: the index does not read, and git's own commands fail.
    std::fs::remove_file(shared(r).unwrap()).unwrap();
    let want = {
        let index = r.join(".git/index");
        let kept = std::fs::read(&index).unwrap();
        std::fs::remove_file(&index).unwrap();
        let want = plain_git(r).unwrap();
        std::fs::write(&index, kept).unwrap();
        want
    };
    assert_eq!(code_tree(r, None).unwrap().tree, want);
}

/// What git caches beside the entries: files a monitor vouches for, and the list of untracked files.
#[test]
fn an_index_with_a_monitor_and_an_untracked_cache() {
    let dir = repo();
    let r = dir.path();
    git(r, &["config", "core.untrackedCache", "true"]);
    git(r, &["update-index", "--untracked-cache"]);
    git(r, &["status"]);
    git(r, &["update-index", "--fsmonitor"]);
    for path in ["in/a.rs", "in/b.rs", "out/x.rs"] {
        git(r, &["update-index", "--fsmonitor-valid", path]);
    }
    git(r, &["config", "core.fsmonitor", "true"]);
    as_committed(r);
    write(r, "in/a.rs", "changed\n");
    write(r, "in/new.rs", "new\n");
    differs(r);
    git(r, &["config", "core.fsmonitor", "false"]);
    differs(r);
}

#[test]
fn an_index_that_is_missing_empty_cut_or_locked() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/a.rs", "changed\n");
    let index = r.join(".git/index");
    let whole = std::fs::read(&index).unwrap();
    // Another git holds the lock: the index is read as it stands.
    write(r, ".git/index.lock", "");
    differs(r);
    std::fs::remove_file(r.join(".git/index.lock")).unwrap();

    std::fs::remove_file(&index).unwrap();
    differs(r);
    for broken in [&b""[..], &whole[..whole.len() / 2], &b"not an index"[..]] {
        std::fs::write(&index, broken).unwrap();
        differs(r);
    }
}

/// `git ls-files --debug` has no stable format. A git that lists another shape, or not every entry, gives no stat: the
/// commit is read without it and the id is the same. The hidden change is the one a stat taken on trust would lose.
#[cfg(unix)]
#[test]
fn an_index_listing_in_another_shape() {
    use std::os::unix::fs::PermissionsExt as _;
    const NAME: &str = "an_index_listing_in_another_shape";
    const REPO: &str = "CODE_TREE_INDEX_REPO";
    // The child of this test: git is found on `PATH`, which only a process of its own can change.
    if let Some(repo) = std::env::var_os(REPO) {
        let code = code_tree(Path::new(&repo), None).unwrap();
        println!("tree={} dirty={}", code.tree, code.dirty);
        return;
    }
    let dir = repo();
    let r = dir.path();
    git(r, &["update-index", "--assume-unchanged", "in/a.rs"]);
    write(r, "in/a.rs", "hidden change\n");
    let want = plain_git(r).unwrap();
    assert_ne!(want, code_tree(r, Some("HEAD")).unwrap().tree);

    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let real = real.display();
    for (shape, listing) in [
        ("as it is", format!("'{real}' \"$@\"")),
        ("empty", ":".to_string()),
        ("not a listing", "echo 'usage: git ls-files'".to_string()),
        ("cut", format!("'{real}' \"$@\" | head -c 150")),
        ("without an entry", format!("'{real}' \"$@\" ':!in/a.rs'")),
        (
            "with another name for the flags",
            format!("'{real}' \"$@\" | sed 's/flags: /state: /'"),
        ),
    ] {
        let bin = TempDir::new().unwrap();
        let asked = bin.path().join("asked");
        let shim = bin.path().join("git");
        let script = format!(
            "#!/bin/sh\nfor arg; do\n  if [ \"$arg\" = --debug ]; then\n    echo >> '{}'\n    {listing}\n    exit 0\n  fi\ndone\nexec '{real}' \"$@\"\n",
            asked.display()
        );
        std::fs::write(&shim, script).unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut dirs = vec![bin.path().to_path_buf()];
        dirs.extend(std::env::split_paths(&path));
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .env(REPO, r)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            asked.exists(),
            "{shape}: the listing was not asked for: {said}"
        );
        assert!(
            said.contains(&format!("tree={want} dirty=true")),
            "{shape}: not {want}: {said}"
        );
    }
}

/// Git moves every later entry of an index for each one it removes, so what is not code is never removed from the scratch
/// index (#374). This git refuses to.
#[cfg(unix)]
#[test]
fn no_record_is_removed_from_an_index() {
    use std::os::unix::fs::PermissionsExt as _;
    const NAME: &str = "no_record_is_removed_from_an_index";
    const REPO: &str = "CODE_TREE_REMOVES_REPO";
    if let Some(repo) = std::env::var_os(REPO) {
        for rev in [None, Some("HEAD")] {
            println!("tree={}", code_tree(Path::new(&repo), rev).unwrap().tree);
        }
        return;
    }
    let dir = repo();
    let r = dir.path();
    write(r, ".canon/r.json", "one\n");
    commit_all(r, "a record");
    let want = plain_git(r).unwrap();

    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let bin = TempDir::new().unwrap();
    let shim = bin.path().join("git");
    let script = format!(
        "#!/bin/sh\nfor arg; do\n  [ \"$arg\" = --force-remove ] && exit 1\ndone\nexec '{}' \"$@\"\n",
        real.display()
    );
    std::fs::write(&shim, script).unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dirs = std::iter::once(bin.path().to_path_buf()).chain(std::env::split_paths(&path));
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--nocapture"])
        .env("PATH", std::env::join_paths(dirs).unwrap())
        .env(REPO, r)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(said.matches(&format!("tree={want}")).count(), 2, "{said}");
}

/// While another git rewrites the index as fast as it can, every answer is still the one of the work tree.
#[test]
fn an_index_that_another_git_rewrites_meanwhile() {
    let dir = repo();
    let r = dir.path();
    write(r, "in/a.rs", "changed\n");
    let want = plain_git(r).unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                git(r, &["add", "in/a.rs"]);
                git(r, &["reset", "-q"]);
            }
        });
        let got: Vec<String> = (0..15).map(|_| code_tree(r, None).unwrap().tree).collect();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(
            got.iter().all(|tree| *tree == want),
            "{got:?} is not {want}"
        );
    });
}

#[test]
fn a_linked_work_tree_reads_its_own_index() {
    let dir = repo();
    let r = dir.path();
    let home = TempDir::new().unwrap();
    let linked = home.path().join("linked");
    git(
        r,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );
    write(r, "in/a.rs", "staged in the main work tree\n");
    git(r, &["add", "in/a.rs"]);
    as_committed(&linked);
    write(&linked, "in/b.rs", "changed in the linked one\n");
    differs(&linked);
}

/// A repository of canon below the top of the git work tree: names are relative to it, objects are not.
#[test]
fn a_directory_below_the_top_of_the_work_tree() {
    let dir = repo();
    let r = dir.path();
    git(r, &["update-index", "--assume-unchanged", "in/a.rs"]);
    write(r, "in/a.rs", "hidden change\n");
    write(r, "out/x.rs", "outside the directory\n");
    differs(&r.join("in"));
}

#[test]
fn a_repository_with_no_commit() {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    init(r);
    write(r, "in/a.rs", "a\n");
    same(r);
    git(r, &["add", "in/a.rs"]);
    write(r, "in/b.rs", "b\n");
    same(r);
}

#[test]
fn names_with_spaces_quotes_and_line_breaks() {
    let dir = repo();
    let r = dir.path();
    for name in ["in/a b.rs", "in/\"q\".rs", "in/é.rs", "in/tab\tname.rs"] {
        write(r, name, "x\n");
    }
    #[cfg(unix)]
    write(r, "in/line\nbreak.rs", "x\n");
    commit_all(r, "names");
    git(
        r,
        &["update-index", "--assume-unchanged", "in/tab\tname.rs"],
    );
    as_committed(r);
    write(r, "in/tab\tname.rs", "changed\n");
    differs(r);
}

/// Linux alone takes any bytes for a name.
#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_utf_8() {
    let dir = repo();
    let r = dir.path();
    std::fs::create_dir_all(r.join("docs")).unwrap();
    for file in [&b"in/\xff\xfe.rs"[..], b"in/\xff\n.rs", b"docs/\xff.rs"] {
        std::fs::write(r.join(name(file)), "x\n").unwrap();
    }
    commit_all(r, "names");
    as_committed(r);
    std::fs::write(r.join(name(b"in/\xff\xfe.rs")), "changed\n").unwrap();
    differs(r);
}

/// The files outside the directory of canon's repository stay in the id, whatever its settings say of their names.
#[test]
fn everything_excluded_leaves_what_is_outside_the_directory() {
    let dir = repo();
    let r = dir.path();
    let within = r.join("in");
    write(&within, "canon.yaml", excluding("\"**\""));
    commit_all(r, "excluded");
    settle(r);
    write(&within, "new.rs", "new\n");
    let now = code_tree(&within, None).unwrap();
    assert_eq!(now.tree, plain_without(&within, |_| true).unwrap());
    assert!(!now.dirty);
    // Git's empty tree, which the same settings give at the top.
    let empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    assert_ne!(now.tree, empty);

    write(r, "canon.yaml", excluding("\"**\""));
    let now = code_tree(r, None).unwrap().tree;
    assert_eq!(now, plain_without(r, |_| true).unwrap());
    assert_eq!(now, empty);
}

/// `canon.yaml`'s `code.exclude`, as a whole file.
fn excluding(globs: &str) -> String {
    format!("code:\n  exclude: [{globs}]\n")
}

/// Records are not looked at, whatever happened to them, and the answer is still the one that reads every file.
#[test]
fn records_that_changed_went_or_came() {
    let dir = repo();
    let r = dir.path();
    for name in [".canon/a.json", ".canon/b.json", "docs/g.txt", "notes.md"] {
        write(r, name, format!("{name}\n"));
    }
    commit_all(r, "records");
    settle(r);
    git(r, &["update-index", "--assume-unchanged", ".canon/a.json"]);
    write(r, ".canon/a.json", "changed\n");
    std::fs::remove_file(r.join(".canon/b.json")).unwrap();
    write(r, ".canon/c.json", "new\n");
    write(r, "docs/g.txt", "changed\n");
    write(r, "notes.md", "changed\n");
    as_committed(r);
    write(r, "in/a.rs", "changed\n");
    differs(r);
}

/// A directory that was not code and is now a code file or a link: its entries are still in the index when git adds it.
#[test]
fn an_excluded_directory_that_became_code() {
    let dir = repo();
    let r = dir.path();
    write(r, "docs/g.txt", "g\n");
    commit_all(r, "docs");
    settle(r);
    std::fs::remove_dir_all(r.join("docs")).unwrap();
    write(r, "docs", "a code file now\n");
    differs(r);
    #[cfg(unix)]
    {
        std::fs::remove_file(r.join("docs")).unwrap();
        std::os::unix::fs::symlink("in", r.join("docs")).unwrap();
        differs(r);
    }
}

/// Excluded paths and record folders set in `canon.yaml`, for a repository at the top of the git work tree and for one in a
/// folder of it.
#[test]
fn configured_excludes_and_spec_roots() {
    let config = format!(
        "specs:\n  roots:\n    - id: a\n      root: specs\n{}",
        excluding("\"gen/**\", \"*.log\"")
    );
    let not_code = |path: &str| {
        path.starts_with(".canon/")
            || path.starts_with("specs/")
            || path.starts_with("gen/")
            || path.ends_with(".log")
    };
    for below in ["", "in"] {
        let dir = repo();
        let r = dir.path();
        let at = r.join(below);
        write(&at, "canon.yaml", &config);
        let others = [".canon/r.json", "specs/s.feature", "gen/g.rs", "x.log"];
        for name in others {
            write(&at, name, format!("{name}\n"));
        }
        commit_all(r, "configured");
        settle(r);
        for name in others {
            write(&at, name, "changed\n");
        }
        write(&at, "gen/new.rs", "new\n");
        let committed = code_tree(&at, Some("HEAD")).unwrap().tree;
        let now = code_tree(&at, None).unwrap().tree;
        assert_eq!(now, plain_without(&at, not_code).unwrap(), "{below:?}");
        assert_eq!(now, committed, "{below:?}: no code changed");
        write(&at, "src/new.rs", "new\n");
        let now = code_tree(&at, None).unwrap().tree;
        assert_eq!(now, plain_without(&at, not_code).unwrap(), "{below:?}");
        assert_ne!(now, committed, "{below:?}");
    }
}

/// An ignore file that rules code, excluded from the id and not on disk: git reads one marked skip-worktree from the
/// index, so it may not be marked for being excluded.
#[test]
fn an_excluded_ignore_file_that_is_not_on_disk() {
    for skipped in [true, false] {
        let dir = repo();
        let r = dir.path();
        write(r, "canon.yaml", excluding("\".gitignore\""));
        write(r, "in/.gitignore", "*.tmp\n");
        commit_all(r, "ignore");
        settle(r);
        if skipped {
            git(r, &["update-index", "--skip-worktree", "in/.gitignore"]);
        }
        std::fs::remove_file(r.join("in/.gitignore")).unwrap();
        write(r, "in/x.tmp", "untracked\n");
        let now = code_tree(r, None).unwrap().tree;
        let not_code = |path: &str| path.ends_with(".gitignore");
        assert_eq!(now, plain_without(r, not_code).unwrap(), "{skipped}");
    }
}

/// An attributes file that is not on disk is read from the index until `git add` drops its entry, so a changed record that
/// git reads before that one decides what the rules convert. Excluded from the id or not, the answer is plain git's.
#[test]
fn a_gone_attributes_file_and_a_changed_record() {
    for (globs, excluded) in [("\"*.md\"", false), ("\"*.md\", \".gitattributes\"", true)] {
        for skipped in [true, false] {
            let dir = repo();
            let r = dir.path();
            git(r, &["config", "filter.up.clean", "tr a-z A-Z"]);
            write(r, "canon.yaml", excluding(globs));
            write(r, ".canon/r.json", "one\n");
            write(r, ".gitattributes", "in/*.rs filter=up\n");
            commit_all(r, "attributes");
            settle(r);
            if skipped {
                git(r, &["update-index", "--skip-worktree", ".gitattributes"]);
            }
            std::fs::remove_file(r.join(".gitattributes")).unwrap();
            write(r, ".canon/r.json", "two\n");
            write(r, "in/a.rs", "changed\n");
            let not_code = |path: &str| {
                path.ends_with(".md")
                    || path.starts_with(".canon/")
                    || (excluded && path.ends_with(".gitattributes"))
            };
            let now = code_tree(r, None).unwrap().tree;
            assert_eq!(
                now,
                plain_without(r, not_code).unwrap(),
                "excluded {excluded}, skipped {skipped}"
            );
        }
    }
}
