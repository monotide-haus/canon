//! `canon-0-39-session-kinds-removal`: the record kinds `session` and `event` are gone and the rows an older canon stored are read by no command,
//! through the real binary.
//!
//! F2 a `kind=session/` file named the 0.29 way does not make `canon migrate` refuse, F3 `canon purge --kind` takes `run` and `trajectory` only, F7 a `kind=session/` directory in the ledger breaks nothing.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// The repo and what it is run with.

/// A git work tree and the `HOME` every spawn gets.
struct Repo {
    dir: TempDir,
    home: TempDir,
}

impl Repo {
    fn bare() -> Self {
        let repo = Self {
            dir: TempDir::new().unwrap(),
            home: TempDir::new().unwrap(),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        repo
    }

    /// A `canon init` repo with one commit.
    fn init() -> Self {
        let repo = Self::bare();
        let out = repo.run(&[
            "init",
            "--no-agents-md",
            "--policy",
            "light",
            "--no-harness",
        ]);
        assert!(out.status.success(), "canon init: {}", combined(&out));
        repo.commit_all("init");
        repo
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "gc.auto=0", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.path())
            .env("HOME", self.home.path())
            .env("GIT_AUTHOR_NAME", "kinds-tests")
            .env("GIT_AUTHOR_EMAIL", "kinds-tests@example.com")
            .env("GIT_COMMITTER_NAME", "kinds-tests")
            .env("GIT_COMMITTER_EMAIL", "kinds-tests@example.com")
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    fn run(&self, args: &[&str]) -> Output {
        hermetic::canon()
            .args(args)
            .current_dir(self.path())
            .env("HOME", self.home.path())
            .env("CANON_ACTOR", "kinds-tests")
            .output()
            .expect("spawn canon binary")
    }

    /// `canon <args> --json`: the document and the process output.
    fn json(&self, args: &[&str]) -> (Value, Output) {
        let mut all = args.to_vec();
        all.push("--json");
        let out = self.run(&all);
        let doc = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "`canon {all:?}` printed no JSON document ({e}):\nstdout: {}\nstderr: {}",
                text(&out.stdout),
                text(&out.stderr)
            )
        });
        (doc, out)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn exists(&self, relative: &str) -> bool {
        self.path().join(relative).exists()
    }

    /// Every file under the repo but `.git` and the SQLite sidecars, with its bytes.
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if name == ".git" || name.ends_with("-wal") || name.ends_with("-shm") {
                    continue;
                }
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        fs::read(&path).unwrap(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(self.path(), self.path(), &mut out);
        out
    }

    /// The `planDigest` of the preview `canon <args>` prints; the preview must succeed and commit nothing.
    fn preview_digest(&self, args: &[&str]) -> String {
        let (doc, out) = self.json(args);
        assert!(
            out.status.success() && doc["ok"] == true,
            "`canon {args:?}` preview failed: {doc}"
        );
        assert_eq!(
            doc["data"]["committed"], false,
            "a bare run must not commit: {doc}"
        );
        doc["data"]["planDigest"]
            .as_str()
            .unwrap_or_else(|| panic!("the preview prints a planDigest: {doc}"))
            .to_string()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn combined(out: &Output) -> String {
    format!("{}{}", text(&out.stdout), text(&out.stderr))
}

fn error_code(doc: &Value) -> &str {
    doc["error"]["code"].as_str().unwrap_or_default()
}

/// `canon <args>` read the repo: it succeeded, or, for `gate check` on a repo with no spec corpus, said it had examined nothing (`UNVERIFIABLE`), with no
/// violation and no config error.
fn assert_reads(args: &[&str], doc: &Value, out: &Output, what: &str) {
    if args == ["gate", "check"] {
        assert_eq!(
            doc["data"]["violations"],
            serde_json::json!([]),
            "`canon gate check` with {what}: {doc}"
        );
        assert!(
            doc["error"].is_null() || error_code(doc) == "UNVERIFIABLE",
            "`canon gate check` with {what}: {doc}"
        );
        assert!(
            out.status.success() || error_code(doc) == "UNVERIFIABLE",
            "`canon gate check` with {what}: {doc}"
        );
    } else {
        assert!(
            out.status.success() && doc["ok"] == true,
            "`canon {args:?}` with {what}: {doc}"
        );
    }
}

// ---------------------------------------------------------------------------
// F2: `canon migrate` and a retired kind's files.

/// tier.retired.06 (F2, failure path):
/// F2: a file under `kind=session/` named the 0.29 way (a `__<digest12>` stem) is not a file `canon migrate` renames or refuses, even when it
/// is no JSON at all; the step for the retired kinds deletes it with the rest (0.49).
#[test]
fn tier_retired_06_a_0_29_named_file_under_kind_session_does_not_make_migrate_refuse() {
    let repo = Repo::init();
    repo.write(
        ".canon/ledger/kind=session/legacy-session__0123456789ab.json",
        "this is not json",
    );
    repo.write(
        ".canon/ledger/kind=session/area=x/another__abcdef012345.json",
        "{\"kind\":\"session\"}",
    );
    repo.commit_all("0.29-named rows of a retired kind");

    let (preview, out) = repo.json(&["migrate"]);
    assert!(
        out.status.success() && preview["ok"] == true,
        "migrate refused a retired kind's file: {preview}"
    );
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let effects = preview["data"]["effects"].as_array().unwrap();
    assert!(
        effects
            .iter()
            .all(|e| e["action"] != "move" && e["action"] != "rename"
                || !e["path"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("kind=session")),
        "the plan renames a retired kind's file: {preview}"
    );
    assert!(
        effects.iter().any(|e| e["action"] == "delete"
            && e["path"] == ".canon/ledger/kind=session/legacy-session__0123456789ab.json"),
        "{preview}"
    );
    let (done, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
    assert!(out.status.success() && done["ok"] == true, "{done}");
    assert!(
        !repo.exists(".canon/ledger/kind=session/legacy-session__0123456789ab.json"),
        "the file stays"
    );
    assert!(
        !repo
            .snapshot()
            .keys()
            .any(|path| path.to_string_lossy().contains("another__")
                && !path.starts_with(".canon/migrate-backup")),
        "a renamed copy is left"
    );
}

// ---------------------------------------------------------------------------
// F3: `canon purge --kind` takes `run` and `trajectory` only.

/// The `records_history` row of a retired kind: what the sqlite hot tier of an older canon stored.
fn hot_row(repo: &Repo, kind: &str, id: &str, at: &str) {
    let path = repo.path().join(".canon/hot.db");
    // The tier makes the table; the row is then written as an older canon wrote it.
    drop(canon_store::sqlite_tier::SqliteTier::connect(&path).unwrap());
    let db = rusqlite::Connection::open(&path).unwrap();
    let body = serde_json::json!({"kind": kind, "at": at, "id": id}).to_string();
    db.execute(
        "INSERT INTO records_history (kind, id, at, digest, body) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![kind, id, at, "d0000001", body],
    )
    .unwrap();
}

fn hot_ids(repo: &Repo, kind: &str) -> Vec<String> {
    let db = rusqlite::Connection::open(repo.path().join(".canon/hot.db")).unwrap();
    let mut statement = db
        .prepare("SELECT id FROM records_history WHERE kind = ?1 ORDER BY id")
        .unwrap();
    let rows = statement
        .query_map([kind], |row| row.get::<_, String>(0))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// A hand-written git-tier row of a retired kind: a JSON file whose body carries an `at`.
fn git_row(repo: &Repo, kind: &str, name: &str, at: &str) {
    repo.write(
        &format!(".canon/ledger/kind={kind}/{name}.json"),
        &serde_json::json!({"kind": kind, "at": at, "note": "stored by an older canon"})
            .to_string(),
    );
}

fn plant_rows(repo: &Repo) {
    git_row(repo, "session", "old-session", "2026-01-01T00:00:00Z");
    git_row(repo, "session", "new-session", "2027-06-01T00:00:00Z");
    git_row(repo, "event", "old-event", "2026-01-01T00:00:00Z");
    hot_row(
        repo,
        "session",
        "old-hot-session",
        "2026-01-01T00:00:00+00:00",
    );
    hot_row(
        repo,
        "session",
        "new-hot-session",
        "2027-06-01T00:00:00+00:00",
    );
    hot_row(repo, "event", "old-hot-event", "2026-01-01T00:00:00+00:00");
    repo.commit_all("rows of the retired kinds");
}

/// tier.retired.08 (F3, failure path):
/// F3: only the two names are purgeable; every other kind keeps its closed-value refusal, and the rows stay.
#[test]
fn tier_retired_08_purge_of_another_kind_is_refused_and_deletes_nothing() {
    let repo = Repo::init();
    plant_rows(&repo);
    let before = repo.snapshot();
    for kind in ["change", "task", "evidence"] {
        let (refused, out) = repo.json(&["purge", "--kind", kind, "--before", "2026-06-01"]);
        assert_eq!(out.status.code(), Some(2), "{kind}: {refused}");
        assert_eq!(
            refused["error"]["expected"],
            serde_json::json!(["run", "trajectory"]),
            "{kind}: {refused}"
        );
    }
    // The same refusal for a kind named in an `--input` document lists the same two values.
    let doc = serde_json::json!({"kind": "change", "before": "2026-06-01T00:00:00Z"}).to_string();
    let (refused, out) = repo.json(&["purge", "--input", &doc]);
    assert_eq!(out.status.code(), Some(2), "{refused}");
    assert_eq!(error_code(&refused), "INPUT_INVALID", "{refused}");
    assert_eq!(
        refused["error"]["expected"],
        serde_json::json!(["run", "trajectory"]),
        "{refused}"
    );
    assert_eq!(repo.snapshot(), before, "a refused purge changed the tree");
    assert_eq!(hot_ids(&repo, "session").len(), 2);
}

// ---------------------------------------------------------------------------
// F7: a `kind=session/` directory in the ledger.

/// tier.retired.15 (F7):
/// F7: rows of a retired kind sit in the git tier, whatever their body (even none that parses): `status`, `gate check` and `ledger compact` succeed and
/// leave the files as they were.
#[test]
fn tier_retired_15_a_kind_session_directory_in_the_ledger_breaks_no_command_and_is_left_alone() {
    let repo = Repo::init();
    repo.write(
        ".canon/ledger/kind=session/parseable.json",
        "{\"kind\":\"session\",\"at\":\"2026-01-01T00:00:00Z\"}",
    );
    repo.write(
        ".canon/ledger/kind=session/garbage.json",
        "this is not json {",
    );
    repo.write(".canon/ledger/kind=session/legacy__0123456789ab.json", "");
    repo.write(".canon/ledger/kind=event/area=x/old.json", "[1, 2");
    repo.commit_all("rows of the retired kinds");
    let planted: BTreeMap<PathBuf, Vec<u8>> = repo
        .snapshot()
        .into_iter()
        .filter(|(path, _)| {
            path.starts_with(".canon/ledger/kind=session")
                || path.starts_with(".canon/ledger/kind=event")
        })
        .collect();
    assert_eq!(planted.len(), 4);

    for args in [&["status"][..], &["gate", "check"]] {
        let (doc, out) = repo.json(args);
        assert_reads(args, &doc, &out, "a kind=session/ directory");
        assert!(
            !doc.to_string().contains("kind=session"),
            "`canon {args:?}` names a retired kind's file: {doc}"
        );
    }
    let digest = repo.preview_digest(&["ledger", "compact"]);
    let (done, out) = repo.json(&["ledger", "compact", "--commit", "--plan-digest", &digest]);
    assert!(
        out.status.success() && done["ok"] == true,
        "`ledger compact` with a kind=session/ directory: {done}"
    );

    let after = repo.snapshot();
    for (path, bytes) in &planted {
        assert_eq!(
            after.get(path),
            Some(bytes),
            "{} was touched",
            path.display()
        );
    }
}

/// What `canon <args>` says that a retired directory could change: the exit status, the error code, the violations and the warning codes.
fn verdict_of(repo: &Repo, args: &[&str]) -> (Option<i32>, String, Value, Vec<String>) {
    let (doc, out) = repo.json(args);
    let warnings = doc["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| w["code"].as_str().unwrap_or_default().to_string())
        .collect();
    (
        out.status.code(),
        error_code(&doc).to_string(),
        doc["data"]["violations"].clone(),
        warnings,
    )
}

/// tier.retired.20 (F7, failure path):
/// F7: files of `kind=session/` and `kind=event/` whose bodies cannot be read (not UTF-8, empty, truncated, the wrong shape) add no violation, warning or error to `status`,
/// `gate check`, `inventory sync` and `ledger compact`: each says what it says without them, and the files are as they were. The same truncated body under a live kind is named.
#[test]
fn tier_retired_20_unreadable_bodies_in_the_retired_directories_change_nothing_and_under_a_live_kind_are_named(
) {
    let repo = Repo::init();
    let commands: [&[&str]; 4] = [
        &["status"],
        &["gate", "check"],
        &["inventory", "sync"],
        &["ledger", "compact"],
    ];
    let before: Vec<_> = commands
        .iter()
        .map(|args| verdict_of(&repo, args))
        .collect();

    let bodies: [(&str, &[u8]); 4] = [
        ("binary", b"\xff\xfe\x00\x80"),
        ("empty", b""),
        ("truncated", b"{\"kind\":\"session\",\"at\":"),
        ("array", b"[1, 2"),
    ];
    for (kind, dir) in [("session", "kind=session"), ("event", "kind=event/area=x")] {
        for (name, body) in bodies {
            let path = repo
                .path()
                .join(format!(".canon/ledger/{dir}/{kind}-{name}.json"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
    }
    repo.commit_all("unreadable rows of the retired kinds");
    let planted: BTreeMap<PathBuf, Vec<u8>> = repo
        .snapshot()
        .into_iter()
        .filter(|(path, _)| {
            path.starts_with(".canon/ledger/kind=session")
                || path.starts_with(".canon/ledger/kind=event")
        })
        .collect();
    assert_eq!(planted.len(), 8);

    for (args, was) in commands.iter().zip(&before) {
        let (doc, _) = repo.json(args);
        assert_eq!(
            &verdict_of(&repo, args),
            was,
            "`canon {args:?}` says something else with unreadable rows of the retired kinds"
        );
        let said = doc.to_string();
        assert!(
            !said.contains("kind=session") && !said.contains("kind=event"),
            "`canon {args:?}` names a retired directory: {doc}"
        );
    }
    let after = repo.snapshot();
    for (path, bytes) in &planted {
        assert_eq!(
            after.get(path),
            Some(bytes),
            "{} was touched",
            path.display()
        );
    }

    // The same truncated body under a live kind is not ignored: the reading above is not a reader that reads nothing.
    repo.write(
        ".canon/ledger/kind=evidence/month=2026-10/20261010t000000000z_00000000.jsonl",
        "{\"kind\":\"evidence\",\"at\":",
    );
    let (doc, out) = repo.json(&["gate", "check"]);
    assert_eq!(out.status.code(), Some(1), "{doc}");
    let named: Vec<String> = doc["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["subject"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        named
            .iter()
            .any(|subject| subject.contains("kind=evidence"))
            && !named
                .iter()
                .any(|subject| subject.contains("kind=session") || subject.contains("kind=event")),
        "{named:?}"
    );
}
