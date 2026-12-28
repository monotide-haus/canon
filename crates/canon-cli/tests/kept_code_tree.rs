//! What a write records as its code (`git_rev::bind`) comes from the trees kept between calls (`code_kept`, #374); it has
//! to be what a computation that keeps nothing says of the same work tree. One test, since naming a commit for the code
//! holds for the whole process.

use std::path::Path;
use std::time::{Duration, SystemTime};

use canon_cli::git_rev::{bind, code_tree, hold_one_reading, keep_code_trees, DEFAULT_REV};
use canon_store::git::GitCall;

fn git(repo: &Path, args: &[&str]) -> String {
    let out = GitCall::new(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .run()
        .unwrap_or_else(|error| panic!("{args:?}: {error}"));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Writes `text` with the time of an hour ago, so that the file counts as left alone.
fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, text).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
}

fn commit(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "x"]);
}

/// Binds twice, so that one answer is from what the other left, and compares both with the computed tree.
fn bound_as_computed(repo: &Path, state: &str) -> String {
    let computed = code_tree(repo, None).unwrap();
    for _ in 0..2 {
        // as a command that writes does it: bound, and kept once it has landed
        let _one = hold_one_reading();
        let bound = bind(repo, DEFAULT_REV).unwrap();
        keep_code_trees();
        assert_eq!(
            (bound.code_tree.as_str(), bound.worktree_dirty),
            (computed.tree.as_str(), computed.dirty),
            "{state}"
        );
    }
    computed.tree
}

#[test]
fn a_write_records_the_code_tree_a_computation_gives() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    write(r, "src/a.rs", "1\r\n");
    write(r, "src/b.rs", "1\n");
    commit(r);
    let first = git(r, &["rev-parse", "HEAD"]);

    let clean = bound_as_computed(r, "clean");
    assert!(
        r.join(".canon/index/code.json").is_file(),
        "the tree is kept"
    );

    // of another length: git tells a file of one length by the second of its time, which `write` sets back
    write(r, "src/b.rs", "22\n");
    assert_ne!(bound_as_computed(r, "dirty"), clean);

    commit(r);
    let committed = bound_as_computed(r, "new commit");

    write(r, "src/c.rs", "new\n");
    assert_ne!(bound_as_computed(r, "untracked file"), committed);
    std::fs::remove_file(r.join("src/c.rs")).unwrap();

    // the file committed with CRLF is stored with LF once an attribute says it is text
    write(r, ".gitattributes", "*.rs text eol=lf\n");
    write(r, "src/a.rs", "1\r\n\r\n");
    bound_as_computed(r, "changed .gitattributes");
    std::fs::remove_file(r.join(".gitattributes")).unwrap();
    bound_as_computed(r, "removed .gitattributes");

    // as a server's call with `--rev` names it
    canon_store::code_commit::name(&first).unwrap();
    assert_eq!(bound_as_computed(r, "--rev"), clean);
}
