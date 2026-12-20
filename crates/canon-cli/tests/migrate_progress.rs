//! 0.51 (F9 of `canon-0-51-remote-mode`): the progress database's name moves from `.canon/hot.db` to `.canon/progress.db`.
//! `canon migrate` moves the file (its write-ahead log folded in) and replaces the one `.gitignore` line, `migrate-revert` puts
//! it back, and every path that opens the progress database refuses the old name. Through the real binary on temporary
//! repositories shaped as canon 0.50 leaves them.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use canon_model::RawRecord;
use canon_store::tier::{RawWrite, Tier as _};
use serde_json::Value;
use tempfile::TempDir;

const OLD: &str = ".canon/hot.db";
const NEW: &str = ".canon/progress.db";
const OLD_LINE: &str = ".canon/hot.db*";
const NEW_LINE: &str = ".canon/progress.db*";

struct Repo {
    dir: TempDir,
    home: TempDir,
}

type Row = (String, String, String);

impl Repo {
    /// A repository as canon 0.50 leaves it: `canon init`, migrated, committed, with the old `.gitignore` line among others
    /// and no progress database yet.
    fn v050() -> Repo {
        let repo = Repo {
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
        let (first, out) = repo.json(&["migrate"]);
        assert!(out.status.success(), "{first}");
        let gitignore = fs::read_to_string(repo.path().join(".gitignore")).unwrap_or_default();
        assert!(
            gitignore.lines().any(|line| line == NEW_LINE),
            "{gitignore}"
        );
        repo.write(
            ".gitignore",
            &format!(
                "target/\n{}\nnode_modules/\n",
                gitignore.trim_end().replace(NEW_LINE, OLD_LINE)
            ),
        );
        let _ = fs::remove_file(repo.path().join(NEW));
        repo.commit_all("canon 0.50");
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
            .env("GIT_AUTHOR_NAME", "progress-tests")
            .env("GIT_AUTHOR_EMAIL", "progress-tests@example.com")
            .env("GIT_COMMITTER_NAME", "progress-tests")
            .env("GIT_COMMITTER_EMAIL", "progress-tests@example.com")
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
            .env("CANON_ACTOR", "progress-tests")
            .output()
            .expect("spawn canon binary")
    }

    fn json(&self, args: &[&str]) -> (Value, Output) {
        let mut all = args.to_vec();
        all.push("--json");
        let out = self.run(&all);
        let doc = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "`canon {all:?}` printed no JSON document ({e}): {}",
                combined(&out)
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

    fn gitignore(&self) -> String {
        fs::read_to_string(self.path().join(".gitignore")).unwrap()
    }

    /// `.canon/hot.db` in WAL mode with its sidecars, as a 0.50 process that had not checkpointed leaves it: two tasks, a
    /// handoff and a run as canon writes them (and with `retired`, the session and event rows of a 0.48 database) sit in
    /// the write-ahead log.
    fn plant_old_db(&self, retired: bool) {
        let scratch = self.home.path().join("build.db");
        let _ = fs::remove_file(&scratch);
        drop(canon_store::sqlite_tier::SqliteTier::connect(&scratch).unwrap());
        // this connection stays open while the files are copied, so that no close checkpoints the log into the file
        let db = rusqlite::Connection::open(&scratch).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        db.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        let tier = canon_store::sqlite_tier::SqliteTier::connect(&scratch).unwrap();
        for record in planted() {
            tier.write(&RawWrite(RawRecord(record))).unwrap();
        }
        drop(tier);
        if retired {
            for (kind, id) in RETIRED {
                let body =
                    serde_json::json!({"kind": kind, "at": "2026-01-01T00:00:00+00:00", "id": id})
                        .to_string();
                db.execute("INSERT INTO records_history (kind, id, at, digest, body) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![kind, id, "2026-01-01T00:00:00+00:00", "d0000001", body]).unwrap();
            }
        }
        for (from, to) in [
            ("build.db", OLD),
            ("build.db-wal", ".canon/hot.db-wal"),
            ("build.db-shm", ".canon/hot.db-shm"),
        ] {
            fs::copy(self.home.path().join(from), self.path().join(to)).unwrap();
        }
        drop(db);
        assert!(
            self.exists(".canon/hot.db-wal"),
            "the old file has its write-ahead log"
        );
    }

    /// Every row of the progress database at `relative`, in key order.
    fn rows(&self, relative: &str) -> Vec<Row> {
        let db = rusqlite::Connection::open_with_flags(
            self.path().join(relative),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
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

    /// `record` written to the progress database at `relative` as canon writes it.
    fn insert(&self, relative: &str, record: Value) {
        canon_store::sqlite_tier::SqliteTier::connect(&self.path().join(relative))
            .unwrap()
            .write(&RawWrite(RawRecord(record)))
            .unwrap();
    }

    fn migrate(&self) -> Value {
        let (preview, out) = self.json(&["migrate"]);
        assert!(out.status.success(), "{preview}");
        let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
        let (done, out) = self.json(&["migrate", "--commit", "--plan-digest", &digest]);
        assert!(out.status.success(), "{done}");
        done
    }

    fn revert(&self) -> Value {
        let (preview, out) = self.json(&["migrate-revert"]);
        assert!(out.status.success(), "{preview}");
        let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
        let (done, out) = self.json(&["migrate-revert", "--commit", "--plan-digest", &digest]);
        assert!(out.status.success(), "{done}");
        done
    }
}

fn combined(out: &Output) -> String {
    format!(
        "exit {:?}\n{}{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn effects(doc: &Value) -> Vec<Value> {
    doc["data"]["effects"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The well-formed `kind` record of canon-model's fixtures, with `field` set to `value`.
fn record(kind: &str, field: &str, value: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../canon-model/fixtures/well-formed/{kind}.json"));
    let mut record: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    record[field] = Value::String(value.to_string());
    record
}

/// The rows a 0.50 progress database holds: two tasks, a handoff and a run.
fn planted() -> Vec<Value> {
    vec![
        record("task", "task_id", "add-login#1"),
        record("task", "task_id", "add-login#2"),
        record("handoff", "id", "20260710-1432-ship-s1-a1b2"),
        record("run", "run_id", "01M5WJNYSXW7ZM26Q8ZJTF70C1"),
    ]
}

/// The rows of the kinds 0.48 retired that a database from before it still holds.
const RETIRED: [(&str, &str); 3] = [("session", "s-1"), ("session", "s-2"), ("event", "e-1")];

/// `canon.yaml` as a 0.45 `canon init` left it: the per-kind placement keys 0.46 replaced by `storage:`.
const TIERS_YAML: &str = "\
tiers:
  local:
    backend: git
    root: .canon/ledger
  hot:
    backend: sqlite
    path: .canon/hot.db
routing:
  change: local
  subject: local
  scenario: local
  evidence: local
  task: hot
  handoff: hot
  session: hot
  run: hot
  event: hot
";

/// `text` (a canon.yaml) without its top-level `storage:` block.
fn without_storage(text: &str) -> String {
    let mut inside = false;
    text.lines()
        .filter(|line| {
            if !line.starts_with([' ', '\t']) && !line.is_empty() {
                inside = line.starts_with("storage:");
            }
            !inside
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

/// F9: the preview counts the rows and writes nothing; the commit moves the file with every row, replaces the one line of
/// `.gitignore` and leaves no sidecar of the old name; a second run has nothing to do; after a new row `migrate-revert` moves the
/// file back with it and the old line returns.
#[test]
fn remote_release051_24_migrate_moves_the_progress_database_and_only_its_gitignore_line_and_revert_moves_it_back(
) {
    let repo = Repo::v050();
    repo.plant_old_db(false);
    repo.commit_all("0.50 state");
    let rows = repo.rows(OLD);
    let gitignore = repo.gitignore();
    let old_bytes = fs::read(repo.path().join(OLD)).unwrap();

    let (preview, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{preview}");
    let moves: Vec<Value> = effects(&preview)
        .into_iter()
        .filter(|e| e["action"] == "move" && e["path"] == OLD)
        .collect();
    assert_eq!(moves.len(), 1, "{preview}");
    assert!(
        moves[0]["detail"]
            .as_str()
            .unwrap()
            .contains("2 task, 1 handoff and 1 run row(s)"),
        "{preview}"
    );
    assert!(
        effects(&preview)
            .iter()
            .any(|e| e["action"] == "rewrite" && e["path"] == ".gitignore"),
        "{preview}"
    );
    assert!(
        !repo.exists(NEW)
            && fs::read(repo.path().join(OLD)).unwrap() == old_bytes
            && repo.gitignore() == gitignore,
        "the preview wrote nothing"
    );

    repo.migrate();
    assert!(
        !repo.exists(OLD) && !repo.exists(".canon/hot.db-wal") && !repo.exists(".canon/hot.db-shm"),
        "no file of the old name is left"
    );
    assert_eq!(
        repo.rows(NEW),
        rows,
        "every row moved, the write-ahead log's too"
    );
    assert_eq!(
        repo.gitignore(),
        gitignore.replace(OLD_LINE, NEW_LINE),
        "only the one line changed"
    );
    assert_eq!(
        repo.gitignore()
            .lines()
            .filter(|line| *line == NEW_LINE)
            .count(),
        1,
        "no second new line"
    );

    let (again, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{again}");
    assert!(
        !effects(&again)
            .iter()
            .any(|e| e["path"] == OLD || e["path"] == ".gitignore"),
        "a second run has nothing to do: {again}"
    );

    repo.insert(NEW, record("task", "task_id", "add-login#3"));
    let mut expected = repo.rows(NEW);
    repo.revert();
    assert!(!repo.exists(NEW), "the file moved back");
    expected.sort();
    assert_eq!(
        repo.rows(OLD),
        expected,
        "the row written after the migrate moved back with the file"
    );
    assert_eq!(repo.gitignore(), gitignore, "the old line is back");
}

/// F9 on a repository canon 0.48 left (F2 and F3 of the round-3 review): a WAL-mode `hot.db` with session and event rows
/// and a canon.yaml with the per-kind placement keys. One migrate rewrites the setting into `storage:`, deletes the
/// retired rows and moves the file, with one new `.gitignore` line; a second run has nothing to do. The revert with no
/// row written since restores the copy, retired rows included; with a row written since it keeps that row and says how
/// many deleted rows it cannot restore.
#[test]
fn remote_release051_25_one_migrate_takes_a_0_48_repository_to_0_51_and_the_revert_restores_what_it_can(
) {
    for write_after in [false, true] {
        let repo = Repo::v050();
        let yaml = fs::read_to_string(repo.path().join("canon.yaml")).unwrap();
        repo.write(
            "canon.yaml",
            &format!("{TIERS_YAML}{}", without_storage(&yaml)),
        );
        repo.plant_old_db(true);
        repo.commit_all("0.48 state");
        let before = repo.rows(OLD);
        let config = fs::read_to_string(repo.path().join("canon.yaml")).unwrap();
        assert!(
            before.iter().any(|(kind, _, _)| kind == "session"),
            "{before:?}"
        );

        repo.migrate();
        let migrated = fs::read_to_string(repo.path().join("canon.yaml")).unwrap();
        assert!(
            migrated.lines().any(|line| line == "storage:")
                && !migrated.contains("tiers:")
                && !migrated.contains("routing:"),
            "{migrated}"
        );
        assert!(
            !repo.exists(OLD) && !repo.exists(".canon/hot.db-wal"),
            "the file moved"
        );
        let after = repo.rows(NEW);
        assert!(
            after
                .iter()
                .all(|(kind, _, _)| kind != "session" && kind != "event"),
            "{after:?}"
        );
        assert_eq!(after.len(), planted().len(), "{after:?}");
        assert_eq!(
            repo.gitignore()
                .lines()
                .filter(|line| *line == NEW_LINE)
                .count(),
            1,
            "{}",
            repo.gitignore()
        );
        assert!(
            !repo.gitignore().lines().any(|line| line == OLD_LINE),
            "{}",
            repo.gitignore()
        );
        let (again, out) = repo.json(&["migrate"]);
        assert!(out.status.success(), "{again}");
        assert_eq!(
            effects(&again),
            Vec::<Value>::new(),
            "a second run has nothing to do: {again}"
        );

        if write_after {
            repo.insert(NEW, record("run", "run_id", "01M5WJNYSXW7ZM26Q8ZJTF70C2"));
            let (preview, out) = repo.json(&["migrate-revert"]);
            assert!(out.status.success(), "{preview}");
            let detail = effects(&preview)
                .iter()
                .find(|e| e["path"] == NEW)
                .map_or_default(|e| e["detail"].to_string());
            assert!(
                detail.contains("3 row(s) the retired-kinds step deleted"),
                "the revert says what it cannot restore: {preview}"
            );
            repo.revert();
            let rows = repo.rows(OLD);
            assert!(
                rows.iter()
                    .any(|(_, _, body)| body.contains("01M5WJNYSXW7ZM26Q8ZJTF70C2")),
                "the new row is kept: {rows:?}"
            );
            assert!(
                rows.iter()
                    .all(|(kind, _, _)| kind != "session" && kind != "event"),
                "{rows:?}"
            );
        } else {
            repo.revert();
            assert_eq!(
                repo.rows(OLD),
                before,
                "the copy comes back with the retired rows"
            );
        }
        assert!(!repo.exists(NEW));
        assert_eq!(
            fs::read_to_string(repo.path().join("canon.yaml")).unwrap(),
            config,
            "the setting is back as it was"
        );
    }
}

/// F9: every path that opens the progress database refuses the old name the same way and creates nothing; the commands that
/// do not open it answer.
#[test]
fn remote_release051_26_every_reader_of_the_progress_database_refuses_the_old_name_and_creates_nothing(
) {
    let repo = Repo::v050();
    repo.plant_old_db(false);
    for args in [
        &["query", "--kind", "task"][..],
        &["search", "login"][..],
        &["report", "build"][..],
        &["init-check"][..],
    ] {
        let (doc, out) = repo.json(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", combined(&out));
        assert_eq!(
            doc["error"]["code"], "STORAGE_MIGRATION_REQUIRED",
            "{args:?}: {doc}"
        );
        assert_eq!(doc["error"]["received"], OLD, "{doc}");
        assert_eq!(doc["error"]["expected"], serde_json::json!([NEW]), "{doc}");
        assert_eq!(doc["error"]["hint"]["operation"], "migrate", "{doc}");
        assert!(doc["error"].get("field").is_none(), "{doc}");
        assert!(!repo.exists(NEW), "{args:?} created the new file");
    }
    for args in [&["query", "--kind", "change"][..], &["schema"][..]] {
        let (doc, out) = repo.json(args);
        assert!(out.status.success(), "{args:?}: {doc}");
    }
    // the brief and spec checks read files, not the progress database: they answer on their own terms
    repo.write(".canon/changes/demo/brief.md", "# Demo\n");
    repo.write(
        ".canon/specs/kind=feature/area=demo/demo.feature",
        "Feature: Demo\n",
    );
    for args in [
        &["briefs", "check", "demo"][..],
        &["format", ".canon/specs"][..],
    ] {
        let (doc, out) = repo.json(args);
        assert_ne!(
            doc["error"]["code"], "STORAGE_MIGRATION_REQUIRED",
            "{args:?}: {doc}"
        );
        assert!(
            matches!(out.status.code(), Some(0 | 1)),
            "{args:?} runs: {}",
            combined(&out)
        );
        assert!(!repo.exists(NEW), "{args:?} created the new file");
    }
    let (preview, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "migrate does not refuse: {preview}");
    assert!(!repo.exists(NEW));
}

/// F9: the old file and the new one together, a file that is no database, and a file another connection holds.
#[test]
fn remote_release051_27_both_names_a_file_that_is_no_database_and_a_held_file_are_refused_and_nothing_moves(
) {
    let repo = Repo::v050();
    repo.plant_old_db(false);
    repo.commit_all("0.50 state");
    fs::copy(repo.path().join(OLD), repo.path().join(NEW)).unwrap();
    for args in [
        &["query", "--kind", "task"][..],
        &["migrate"][..],
        &["migrate-revert"][..],
    ] {
        let (doc, out) = repo.json(args);
        assert_eq!(
            (out.status.code(), doc["error"]["code"].as_str()),
            (Some(2), Some("STORAGE_FILE_CONFLICT")),
            "{args:?}: {doc}"
        );
        let message = doc["error"]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(OLD) && message.contains(NEW),
            "both are named: {doc}"
        );
    }
    fs::rename(repo.path().join(NEW), repo.home.path().join("aside.db")).unwrap();
    let (preview, out) = repo.json(&["migrate"]);
    assert!(
        out.status.success(),
        "with one put aside the migrate goes on: {preview}"
    );

    // Another connection holds the file: nothing moves.
    let holder = rusqlite::Connection::open(repo.path().join(OLD)).unwrap();
    holder
        .execute_batch("BEGIN; SELECT count(*) FROM records_history;")
        .unwrap();
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let (held, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
    assert_eq!(
        (out.status.code(), held["error"]["code"].as_str()),
        (Some(2), Some("STORAGE_UNAVAILABLE")),
        "{held}"
    );
    assert_eq!(held["error"]["retryable"], true, "{held}");
    assert!(repo.exists(OLD) && !repo.exists(NEW), "nothing moved");
    holder.execute_batch("COMMIT;").unwrap();
    drop(holder);

    // Once the file is free (the held connection's sidecars changed what the plan read: it is planned again), migrate moves
    // it, and no write-ahead log or shared memory file of either name is left.
    let (again, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{again}");
    let digest = again["data"]["planDigest"].as_str().unwrap().to_string();
    let (moved, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
    assert!(out.status.success(), "{moved}");
    assert!(repo.exists(NEW) && !repo.exists(OLD), "{moved}");
    for sidecar in [
        ".canon/hot.db-wal",
        ".canon/hot.db-shm",
        ".canon/progress.db-wal",
        ".canon/progress.db-shm",
    ] {
        assert!(!repo.exists(sidecar), "{sidecar} is left");
    }

    // A file of the old name that is no database, in a repository of its own: migrate is refused and makes no new file.
    let corrupt = Repo::v050();
    corrupt.write(OLD, "this is not a database\n");
    let (doc, out) = corrupt.json(&["migrate"]);
    assert_eq!(
        (out.status.code(), doc["error"]["code"].as_str()),
        (Some(2), Some("STORAGE_CORRUPT")),
        "{doc}"
    );
    assert!(!corrupt.exists(NEW));
}

/// F9: a second clone pulls the committed new line while its old file is still there: migrate moves only the file and is not
/// refused for a work tree that differs.
#[test]
fn remote_release051_28_a_clone_with_the_new_line_and_the_old_file_moves_only_the_file() {
    let repo = Repo::v050();
    repo.write(".gitignore", &repo.gitignore().replace(OLD_LINE, NEW_LINE));
    repo.commit_all("the new line, pulled from the folder that migrated first");
    repo.plant_old_db(false);
    let gitignore = repo.gitignore();
    let done = repo.migrate();
    assert!(
        effects(&done).iter().all(|e| e["path"] != ".gitignore"),
        "{done}"
    );
    assert!(repo.exists(NEW) && !repo.exists(OLD));
    assert_eq!(repo.gitignore(), gitignore);
}

/// F9 and F3 (round 3): in remote mode a work folder with the old file runs the progress step alone, touches no `.gitignore`
/// and sends nothing; without the old file migrate is `REMOTE_OPERATION_UNSUPPORTED`, and migrate-revert always is; a records
/// write with the old file is refused before it reaches the server.
#[test]
fn remote_release051_29_in_remote_mode_migrate_moves_only_the_progress_database_and_touches_no_gitignore(
) {
    let repo = Repo::v050();
    // a server nobody answers at: any request would be REMOTE_UNAVAILABLE
    repo.write(
        "canon.yaml",
        "storage:\n  mode: remote\n  attachments: git\nremote:\n  url: http://127.0.0.1:9\n",
    );
    repo.write(".gitignore", "target/\n.canon/\n");
    repo.commit_all("remote mode");
    repo.plant_old_db(false);
    let gitignore_bytes = fs::read(repo.path().join(".gitignore")).unwrap();
    let rows = repo.rows(OLD);

    let (write, out) = repo.json(&[
        "subjects", "create", "--id", "auth", "--domain", "dev", "--title", "Auth",
    ]);
    assert_eq!(
        (out.status.code(), write["error"]["code"].as_str()),
        (Some(2), Some("STORAGE_MIGRATION_REQUIRED")),
        "{write}"
    );
    let (sync, _) = repo.json(&["remote", "sync"]);
    assert_eq!(
        sync["error"]["code"], "STORAGE_MIGRATION_REQUIRED",
        "{sync}"
    );

    let done = repo.migrate();
    assert!(
        effects(&done).iter().all(|e| e["path"] == OLD),
        "the progress step alone: {done}"
    );
    assert_eq!(repo.rows(NEW), rows);
    assert_eq!(
        fs::read(repo.path().join(".gitignore")).unwrap(),
        gitignore_bytes,
        ".gitignore is byte for byte as it was"
    );
    assert!(
        !repo.exists(".canon/migrate-backup")
            || fs::read_dir(repo.path().join(".canon/migrate-backup"))
                .unwrap()
                .next()
                .is_none(),
        "no snapshot is taken"
    );

    let (again, out) = repo.json(&["migrate"]);
    assert_eq!(
        (out.status.code(), again["error"]["code"].as_str()),
        (Some(2), Some("REMOTE_OPERATION_UNSUPPORTED")),
        "{again}"
    );
    let (revert, out) = repo.json(&["migrate-revert"]);
    assert_eq!(
        (out.status.code(), revert["error"]["code"].as_str()),
        (Some(2), Some("REMOTE_OPERATION_UNSUPPORTED")),
        "{revert}"
    );
}

/// 0.60.1 `format.stages.01` (#314) in remote mode: a work folder whose `.canon/format` does not read the current
/// format runs the progress step, and both its preview and its commit say a second `canon migrate` follows.
#[test]
fn format_stages_01_remote_mode_progress_step_says_a_second_run_follows() {
    let repo = Repo::v050();
    repo.write(
        "canon.yaml",
        "storage:\n  mode: remote\n  attachments: git\nremote:\n  url: http://127.0.0.1:9\n",
    );
    repo.write(".gitignore", "target/\n.canon/\n");
    let _ = fs::remove_file(repo.path().join(".canon/format"));
    repo.commit_all("remote mode");
    repo.plant_old_db(false);

    let steps = |doc: &Value| {
        doc["data"]["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (preview, out) = repo.json(&["migrate"]);
    assert!(out.status.success(), "{preview}");
    assert!(
        steps(&preview).contains("run `canon migrate` again"),
        "{preview}"
    );
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    let (done, out) = repo.json(&["migrate", "--commit", "--plan-digest", &digest]);
    assert!(out.status.success(), "{done}");
    assert!(steps(&done).contains("run `canon migrate` again"), "{done}");
    assert_eq!(done["meta"]["next"][0]["operation"], "migrate", "{done}");
    assert_eq!(
        done["meta"]["next"][0]["reason"],
        "the earlier-format steps are done; a second `canon migrate` previews the ledger stage to format 0.58",
        "{done}"
    );
}

/// F9: `remote enable` of a repository that still has the old file is refused before it reads the server.
#[test]
fn remote_release051_30_remote_enable_with_the_old_file_is_refused() {
    let repo = Repo::v050();
    repo.plant_old_db(false);
    let (doc, out) = repo.json(&["remote", "enable", "--url", "http://127.0.0.1:9"]);
    assert_eq!(
        (out.status.code(), doc["error"]["code"].as_str()),
        (Some(2), Some("STORAGE_MIGRATION_REQUIRED")),
        "{doc}"
    );
}
