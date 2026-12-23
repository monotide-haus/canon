//! 0.49 (단두대 #159): `canon migrate` deletes the records of the retired `session` and `event` kinds: the files under
//! `kind=session/` and `kind=event/` of the ledger, the archive and the staging area, and the rows of those kinds in
//! `.canon/hot.db`. Scenarios `tier.retired.21` and `tier.retired.22`, through the real binary on temporary repositories.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::RawRecord;
use canon_store::tier::{RawWrite, Tier};
use serde_json::Value;
use tempfile::TempDir;

struct Repo {
    dir: TempDir,
    home: TempDir,
}

impl Repo {
    /// A `canon init` repo, migrated once, with one commit.
    fn init() -> Self {
        let repo = Self {
            dir: TempDir::new().unwrap(),
            home: TempDir::new().unwrap(),
        };
        repo.git(&["init", "-q", "-b", "main"]);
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

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "gc.auto=0", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.path())
            .env("HOME", self.home.path())
            .env("GIT_AUTHOR_NAME", "retired-tests")
            .env("GIT_AUTHOR_EMAIL", "retired-tests@example.com")
            .env("GIT_COMMITTER_NAME", "retired-tests")
            .env("GIT_COMMITTER_EMAIL", "retired-tests@example.com")
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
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
            .env("CANON_ACTOR", "retired-tests")
            .output()
            .expect("spawn canon binary")
    }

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

    /// Every file under the repo but `.git`, the SQLite file and its sidecars, with its bytes.
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if name == ".git" || name.starts_with("hot.db") || name.starts_with("progress.db") {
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

    /// `(kind, id)` of every row of the progress database, and the body of each, in key order: `.canon/hot.db` until the
    /// migrate moves it to `.canon/progress.db` (0.51).
    fn rows(&self) -> Vec<(String, String, String)> {
        let moved = self.path().join(".canon/progress.db");
        let db = rusqlite::Connection::open(if moved.is_file() {
            moved
        } else {
            self.path().join(".canon/hot.db")
        })
        .unwrap();
        let mut statement = db
            .prepare("SELECT kind, id, body FROM records_history ORDER BY kind, id, digest")
            .unwrap();
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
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

const RETIRED_FILES: [&str; 7] = [
    // The 0.30 layout, in the ledger, the archive and the staging area.
    ".canon/ledger/kind=session/s-one.json",
    ".canon/ledger/kind=event/e-one.json",
    ".canon/archive/kind=session/s-old.json",
    ".canon/ledger/_staging/kind=event/e-staged.json",
    // The 0.29 layout: an `area=` level and a 12-hex digest stem, whatever the body.
    ".canon/ledger/kind=session/area=x/legacy__0123456789ab.json",
    ".canon/archive/kind=event/area=y/legacy__abcdef012345.json",
    ".canon/ledger/kind=event/area=y/no-json__fedcba987654.json",
];

/// The rows of the two retired kinds, and a `run` row that must survive.
fn plant_hot_db(repo: &Repo) {
    let path = repo.path().join(".canon/hot.db");
    let run: Value = serde_json::from_slice(
        &fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../canon-model/fixtures/well-formed/run.json"),
        )
        .unwrap(),
    )
    .unwrap();
    canon_store::sqlite_tier::SqliteTier::connect(&path)
        .unwrap()
        .write(&RawWrite(RawRecord(run)))
        .unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    for (kind, id) in [("session", "s-1"), ("session", "s-2"), ("event", "e-1")] {
        let body = serde_json::json!({"kind": kind, "at": "2026-01-01T00:00:00+00:00", "id": id})
            .to_string();
        db.execute(
            "INSERT INTO records_history (kind, id, at, digest, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![kind, id, "2026-01-01T00:00:00+00:00", "d0000001", body],
        )
        .unwrap();
    }
}

fn plant(repo: &Repo) {
    for (i, file) in RETIRED_FILES.iter().enumerate() {
        let body = if file.contains("no-json") {
            "this is not json".to_string()
        } else {
            format!("{{\"kind\":\"retired\",\"n\":{i}}}")
        };
        repo.write(file, &body);
    }
    plant_hot_db(repo);
    repo.commit_all("records of the retired kinds");
}

fn is_retired(path: &Path) -> bool {
    let shown = path.to_string_lossy();
    shown.contains("/kind=session/") || shown.contains("/kind=event/")
}

/// tier.retired.21: the preview lists, the commit deletes and nothing else changes, the revert restores, a second run has nothing to do.
#[test]
fn tier_retired_21_migrate_deletes_the_retired_kinds_and_a_second_run_has_nothing_to_do() {
    let repo = Repo::init();
    // The repo is migrated first, so the run under test has no other work.
    let (first, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{first}");
    plant(&repo);
    let rows_before = repo.rows();
    assert_eq!(
        rows_before
            .iter()
            .filter(|(kind, _, _)| kind == "run")
            .count(),
        1,
        "{rows_before:?}"
    );
    let before = repo.snapshot();

    let (preview, out) = repo.json(&["migrate"]);
    assert!(
        out.status.success() && preview["ok"] == true && preview["data"]["committed"] == false,
        "{preview}"
    );
    let effects = preview["data"]["effects"].as_array().unwrap();
    let deleted_files: Vec<&str> = effects
        .iter()
        .filter(|e| e["action"] == "delete" && e["path"].is_string())
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    for file in RETIRED_FILES {
        assert!(
            deleted_files.contains(&file),
            "the preview does not list {file}: {preview}"
        );
    }
    assert_eq!(deleted_files.len(), RETIRED_FILES.len(), "{preview}");
    let counts: Vec<String> = effects
        .iter()
        .filter(|e| e["action"] == "delete" && e["record"].is_string())
        .map(|e| {
            format!(
                "{} {}",
                e["record"].as_str().unwrap(),
                e["detail"].as_str().unwrap()
            )
        })
        .collect();
    assert!(
        counts
            .iter()
            .any(|c| c.contains("sqlite:.canon/progress.db:session") && c.contains("2 row(s)")),
        "{counts:?}"
    );
    assert!(
        counts
            .iter()
            .any(|c| c.contains("sqlite:.canon/progress.db:event") && c.contains("1 row(s)")),
        "{counts:?}"
    );
    assert!(
        preview["data"]["steps"]
            .to_string()
            .contains("`canon migrate-revert` restores them"),
        "the preview says how the rows come back: {preview}"
    );
    assert_eq!(repo.snapshot(), before, "the preview wrote something");
    assert_eq!(repo.rows(), rows_before, "the preview deleted a row");
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();

    let (done, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
    assert!(out.status.success() && done["ok"] == true, "{done}");
    for file in RETIRED_FILES {
        assert!(!repo.exists(file), "{file} is still there");
    }
    for dir in [
        ".canon/ledger/kind=session",
        ".canon/ledger/kind=event",
        ".canon/archive/kind=session",
        ".canon/archive/kind=event",
        ".canon/ledger/_staging/kind=event",
    ] {
        assert!(!repo.exists(dir), "{dir} is still there");
    }
    // Every file outside the retired kinds and the backup this run took is byte for byte as it was; so is the run row.
    let after = repo.snapshot();
    for (path, bytes) in &before {
        if is_retired(path) {
            continue;
        }
        assert_eq!(after.get(path), Some(bytes), "{} changed", path.display());
    }
    for path in after.keys() {
        // The backup this run took, and the lock the scenario index rebuild holds, are what a run adds.
        assert!(
            before.contains_key(path)
                || path.starts_with(".canon/migrate-backup")
                || path.ends_with("scenario-index.lock"),
            "{} is new",
            path.display()
        );
    }
    let rows_after = repo.rows();
    let survivors: Vec<_> = rows_before
        .iter()
        .filter(|(kind, _, _)| kind != "session" && kind != "event")
        .cloned()
        .collect();
    assert_eq!(rows_after, survivors, "only the retired rows went");
    assert!(rows_after.iter().any(|(kind, _, _)| kind == "run"));

    // A second run has nothing to do for this step.
    let (again, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{again}");
    let effects = again["data"]["effects"].as_array().unwrap();
    assert!(effects.iter().all(|e| e["action"] != "delete"), "{again}");
    assert!(
        again["data"]["steps"]
            .to_string()
            .contains("nothing to migrate"),
        "{again}"
    );

    // The revert brings back what the snapshot held: the files and the rows.
    let (revert_preview, out) = repo.json(&["migrate-revert"]);
    assert!(out.status.success(), "{revert_preview}");
    let revert_digest = revert_preview["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let (reverted, out) = repo.json(&[
        "migrate-revert",
        "--commit",
        "--plan-digest",
        &revert_digest,
    ]);
    assert!(out.status.success() && reverted["ok"] == true, "{reverted}");
    for file in RETIRED_FILES {
        assert!(repo.exists(file), "{file} was not restored");
    }
    assert_eq!(
        repo.rows(),
        rows_before,
        "the revert restores the rows from the backup"
    );
}

/// tier.retired.22: a change after the preview is `PLAN_STALE` and nothing is deleted.
#[test]
fn tier_retired_22_a_change_after_the_preview_makes_the_commit_stale_and_deletes_nothing() {
    type RepoChange = (&'static str, fn(&Repo));
    let repo = Repo::init();
    let (first, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{first}");
    plant(&repo);
    let before = repo.snapshot();
    let rows_before = repo.rows();
    // A commit with no digest carries out only the preview made here before the changes, which is stale now.
    let out = repo.run(&["migrate", "--commit", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", combined(&out));
    assert_eq!(repo.snapshot(), before);
    assert_eq!(repo.rows(), rows_before);

    let (preview, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{preview}");
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();

    // Each change lands after the preview, and the preview's digest then deletes nothing.
    let changes: [RepoChange; 3] = [
        ("a new kind=session file", |r| {
            r.write(".canon/ledger/kind=session/late.json", "{}");
        }),
        ("a changed kind=event file", |r| {
            r.write(".canon/ledger/kind=event/e-one.json", "{\"changed\":true}");
        }),
        ("a new session row", |r| {
            let db = rusqlite::Connection::open(r.path().join(".canon/hot.db")).unwrap();
            db.execute("INSERT INTO records_history (kind, id, at, digest, body) VALUES ('session', 'late', '2026-02-01T00:00:00+00:00', 'd0000002', '{}')", []).unwrap();
        }),
    ];
    for (what, change) in changes {
        change(&repo);
        let snapshot = repo.snapshot();
        let rows = repo.rows();
        let (stale, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
        assert_eq!(out.status.code(), Some(2), "{what}: {stale}");
        assert_eq!(error_code(&stale), "PLAN_STALE", "{what}: {stale}");
        assert_eq!(
            repo.snapshot(),
            snapshot,
            "{what}: a stale digest changed a file"
        );
        assert_eq!(repo.rows(), rows, "{what}: a stale digest deleted a row");
        for file in RETIRED_FILES {
            assert!(repo.exists(file), "{what}: {file} was deleted");
        }
    }
}
