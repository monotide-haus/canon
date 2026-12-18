//! tier.local.09 and tier.local.10 (0.46 F5) through the real binary: with `storage.attachments: lfs` the filter file is written before the
//! bytes, git's LFS filter turns the blob into a pointer on `git add`, a blob that is a pointer is bytes not received (`lfs_pointer`), and without
//! git-lfs the three commands that store an attachment refuse before they write anything.
//!
//! The success test needs git-lfs and FAILS, never skips, where `git lfs version` does not run.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use sha2::{Digest, Sha256};

const FILTER_LINE: &str = "sha256/* filter=lfs diff=lfs merge=lfs -text";
const POINTER_VERSION: &str = "version https://git-lfs.github.com/spec/v1";
const SMOKE: &[u8] = br#"{"at":"2026-10-10T14:00:00Z","checks":16}"#;

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(output)))
}

fn git(repo: &Path, args: &[&str]) -> Output {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git on PATH");
    assert!(out.status.success(), "git {args:?}: {}", text(&out));
    out
}

/// `canon` in `repo`, with `path` as its `PATH` when given.
fn canon_with(repo: &Path, args: &[&str], path: Option<&OsString>) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command.output().expect("spawn canon")
}

fn canon(repo: &Path, args: &[&str]) -> Output {
    canon_with(repo, args, None)
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    out
}

fn blob(repo: &Path, bytes: &[u8]) -> PathBuf {
    repo.join(".canon/artifacts/sha256").join(sha(bytes))
}

fn attest(repo: &Path, artifact: &str) -> Output {
    canon(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "npm run smoke",
            "--role",
            "implementer",
            "--artifact",
            artifact,
            "--json",
        ],
    )
}

fn set_attachments(repo: &Path, value: &str) {
    let yaml = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    let (from, to) = if value == "lfs" {
        ("attachments: git", "attachments: lfs")
    } else {
        ("attachments: lfs", "attachments: git")
    };
    assert!(
        yaml.contains(from),
        "canon init writes the attachments key:\n{yaml}"
    );
    std::fs::write(repo.join("canon.yaml"), yaml.replace(from, to)).unwrap();
}

/// A repo with `canon init`, the scenario `game.run.01` and one commit; git's LFS filter is configured in the repo itself (`git lfs install --local`)
/// when `with_filter` is set.
fn new_repo(with_filter: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
    if with_filter {
        git(repo, &["lfs", "install", "--local"]);
    }
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "x"]);
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.01",
            "--title",
            "A run ends at zero health",
            "--case",
            "failure",
        ],
    );
    ok(repo, &["inventory", "sync"]);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(repo.join("reports/smoke.json"), SMOKE).unwrap();
    dir
}

/// Every entry under `.canon/artifacts`, directories included, with the bytes of each file.
fn artifacts_tree(repo: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if path.is_dir() {
                out.insert(name, None);
                walk(root, &path, out);
            } else {
                out.insert(name, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    let root = repo.join(".canon/artifacts");
    walk(&root, &root, &mut out);
    out
}

/// A `PATH` of one directory that holds `git` and nothing else: git-lfs is hidden.
fn path_without_git_lfs(dir: &Path) -> OsString {
    let search = std::env::var_os("PATH").unwrap_or_default();
    let git = std::env::split_paths(&search)
        .map(|entry| entry.join("git"))
        .find(|candidate| candidate.is_file())
        .expect("git on PATH");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(git, bin.join("git")).unwrap();
    bin.into_os_string()
}

fn violation_classes(gate: &Output) -> Vec<String> {
    json(gate)["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["class"].as_str().unwrap().to_string())
        .collect()
}

/// tier.local.09 (F5): `evidence add` writes the filter file before the bytes, `git add` makes the index blob an LFS pointer, `verify --full` passes; a
/// blob replaced by its pointer text is `lfs_pointer` (exit 1) and a gate violation, and the real bytes make both clean again.
#[test]
fn tier_local_09_lfs_attachments_get_the_filter_file_and_a_pointer_is_bytes_not_received() {
    let lfs = Command::new("git").args(["lfs", "version"]).output();
    assert!(
        lfs.is_ok_and(|out| out.status.success()),
        "this test needs git-lfs (`git lfs version` must succeed); it never skips"
    );
    let dir = new_repo(true);
    let repo = dir.path();
    set_attachments(repo, "lfs");
    let added = attest(repo, "reports/smoke.json");
    assert!(added.status.success(), "{}", text(&added));
    ok(repo, &["gate", "promote"]);

    let attributes = std::fs::read_to_string(repo.join(".canon/artifacts/.gitattributes")).unwrap();
    assert!(
        attributes.lines().any(|line| line == FILTER_LINE),
        "{attributes}"
    );
    assert_eq!(
        std::fs::read(blob(repo, SMOKE)).unwrap(),
        SMOKE,
        "the blob in the work tree holds the real bytes"
    );

    git(repo, &["add", "-A"]);
    let indexed = git(
        repo,
        &[
            "cat-file",
            "-p",
            &format!(":.canon/artifacts/sha256/{}", sha(SMOKE)),
        ],
    );
    assert!(
        String::from_utf8_lossy(&indexed.stdout).starts_with(POINTER_VERSION),
        "the index holds an LFS pointer: {}",
        text(&indexed)
    );

    let full = canon(repo, &["artifacts", "verify", "--json"]);
    assert_eq!(full.status.code(), Some(0), "{}", text(&full));
    assert_eq!(
        canon(repo, &["gate", "check", "--json"]).status.code(),
        Some(0)
    );

    let pointer = format!(
        "{POINTER_VERSION}\noid sha256:{}\nsize {}\n",
        sha(SMOKE),
        SMOKE.len()
    );
    std::fs::write(blob(repo, SMOKE), pointer).unwrap();
    let verify = canon(repo, &["artifacts", "verify", "--json"]);
    assert_eq!(verify.status.code(), Some(1), "{}", text(&verify));
    let body = json(&verify);
    assert_eq!(body["data"]["problems"][0]["blob"], "lfs_pointer", "{body}");
    let gate = canon(repo, &["gate", "check", "--json"]);
    assert_eq!(gate.status.code(), Some(1), "{}", text(&gate));
    assert_eq!(
        violation_classes(&gate),
        vec!["stale-evidence"],
        "{}",
        text(&gate)
    );

    std::fs::write(blob(repo, SMOKE), SMOKE).unwrap();
    assert_eq!(
        canon(repo, &["artifacts", "verify", "--json"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        canon(repo, &["gate", "check", "--json"]).status.code(),
        Some(0)
    );
}

/// tier.local.10 (F5 failure): with git-lfs hidden from `PATH`, `evidence add` (test-run and audit), `review scenario --artifact`, `review change --artifact` and
/// `artifacts store` exit 2 with `ARTIFACTS_STORE_REQUIRED`, and `.canon/artifacts` is as it was. Reads need no git-lfs.
#[test]
fn tier_local_10_without_git_lfs_every_attachment_writer_refuses_and_writes_nothing() {
    let dir = new_repo(true);
    let repo = dir.path();
    // A record whose blob is gone, so that `artifacts store` has a file to store.
    assert!(attest(repo, "reports/smoke.json").status.success());
    ok(repo, &["gate", "promote"]);
    std::fs::remove_file(blob(repo, SMOKE)).unwrap();
    set_attachments(repo, "lfs");
    std::fs::write(repo.join("reports/other.json"), b"another report").unwrap();
    std::fs::write(repo.join("reports/shot.png"), b"a screenshot").unwrap();
    std::fs::write(repo.join("reports/audit.json"), b"an audit report").unwrap();
    std::fs::write(repo.join("reports/change.png"), b"a change screenshot").unwrap();
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    std::fs::write(repo.join(".canon/changes/add-login/brief.md"), "---\nkind: chore\n---\n\n# Bump the client\n\n## Intent\n\nBump the client\n\n## Category\n\ndependency\n\n## Invariants\n\n- Nothing changes. ==**No behavior changes.**==\n\n## Checks\n\n- The suite runs again. ==**The suite is the check.**==\n\n## Out of scope\n\nNone.\n").unwrap();

    let hidden = path_without_git_lfs(dir.path());
    let before = artifacts_tree(repo);
    let attempts: [(&str, Vec<&str>); 5] = [
        (
            "evidence add",
            vec![
                "evidence",
                "add",
                "--scenario",
                "game.run.01",
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                "npm run smoke",
                "--role",
                "implementer",
                "--artifact",
                "reports/other.json",
                "--json",
            ],
        ),
        (
            "reviews scenario",
            vec![
                "reviews",
                "scenario",
                "game.run.01",
                "--project",
                "root",
                "--original-spec-ref",
                "specs/run.feature",
                "--actor",
                "reviewer-2",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--artifact",
                "reports/shot.png",
                "--json",
            ],
        ),
        (
            "evidence audit",
            vec![
                "evidence",
                "audit",
                "game.run.01",
                "--project",
                "root",
                "--ref",
                "audit.json",
                "--evaluator",
                "eval-1",
                "--evaluator-version",
                "2.1",
                "--evaluator-digest",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "--audit-result",
                "confirmed",
                "--role",
                "reviewer",
                "--artifact",
                "reports/audit.json",
                "--json",
            ],
        ),
        (
            "reviews change",
            vec![
                "reviews",
                "change",
                "add-login",
                "--actor",
                "reviewer-2",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
                "--original-spec-ref",
                ".canon/changes/add-login/brief.md",
                "--artifact",
                "reports/change.png",
                "--json",
            ],
        ),
        ("artifacts store", vec!["artifacts", "store", "--json"]),
    ];
    for (name, args) in &attempts {
        let out = canon_with(repo, args, Some(&hidden));
        assert_eq!(out.status.code(), Some(2), "{name}: {}", text(&out));
        assert_eq!(
            json(&out)["error"]["code"],
            "ARTIFACTS_STORE_REQUIRED",
            "{name}: {}",
            text(&out)
        );
        assert_eq!(
            artifacts_tree(repo),
            before,
            "{name} wrote under .canon/artifacts"
        );
    }

    // Reading needs no git-lfs: verify answers (the blob is gone) instead of refusing.
    let verify = canon_with(repo, &["artifacts", "verify", "--json"], Some(&hidden));
    assert_ne!(verify.status.code(), Some(2), "{}", text(&verify));
}
