//! 0.18 #29: `canon report` reads the sqlite progress store. `canon init`
//! routes `task` to a sqlite `progress` rung, and before 0.18 the report read
//! only the git ledger and local parquet, so every `Task` column of a
//! fresh repo's report was empty. These tests drive the actually-built
//! `canon` binary through the loop a fresh repo runs.

#[path = "support/hermetic.rs"]
mod hermetic;
mod support;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run_canon(args: &[&str], cwd: &Path) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(cwd)
        .env("CANON_ACTOR", "canon")
        .output()
        .expect("spawn canon binary")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn duckdb_available() -> bool {
    Command::new("duckdb").arg("--version").output().is_ok()
}

fn ok(output: Output, what: &str) -> Output {
    assert!(
        output.status.success(),
        "{what}: stdout: {} stderr: {}",
        stdout(&output),
        stderr(&output)
    );
    output
}

/// A fresh `canon init` repo with one subject, one change `add-login`
/// carrying two tasks, its brief approved.
fn fresh_repo_with_tasks() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        assert!(Command::new("git")
            .args(args)
            .current_dir(repo)
            .status()
            .unwrap()
            .success());
    }
    ok(
        run_canon(&["init", "--no-agents-md", "--no-policy"], repo),
        "init",
    );
    ok(
        run_canon(
            &[
                "subjects", "create", "--id", "auth", "--domain", "dev", "--title", "Auth",
            ],
            repo,
        ),
        "subjects create",
    );
    ok(
        run_canon(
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
                "auth",
                "--title",
                "Add login",
            ],
            repo,
        ),
        "changes create",
    );
    let tasks = repo.join(".canon/changes/add-login/tasks.md");
    fs::write(
        &tasks,
        "- [ ] 1 Write the login scenarios\n- [ ] 2 Implement login\n",
    )
    .unwrap();
    let brief = repo.join(".canon/changes/add-login/brief.md");
    let mut text = fs::read_to_string(&brief).unwrap();
    text.push_str("\nApproved: journey 2026-10-12 — \"go\"\n");
    fs::write(&brief, &text).unwrap();
    support::seed_approved_change_state(repo, "add-login", &text);
    ok(run_canon(&["ingest-plans"], repo), "ingest-plans");
    dir
}

/// report.generation.10: in a fresh `canon init` repo — `task` routed
/// to the sqlite progress store — the trust matrix carries each task's title
/// and status, the flipped one `done`, and nothing is named as not read
/// directly.
#[test]
fn report_generation_10_task_columns_fill_from_the_sqlite_progress_tier() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = fresh_repo_with_tasks();
    let repo = dir.path();

    ok(
        run_canon(
            &[
                "evidence",
                "add",
                "--task",
                "add-login#1",
                "--class",
                "test-run",
                "--ref",
                "cargo test login",
                "--role",
                "implementer",
                "--summary",
                "login scenarios written",
            ],
            repo,
        ),
        "evidence add",
    );
    ok(
        run_canon(&["tasks", "done", "1", "--parent", "add-login"], repo),
        "tasks done",
    );
    assert!(
        repo.join(".canon/progress.db").is_file(),
        "tasks live in the sqlite progress store"
    );
    assert!(
        !repo.join(".canon/ledger/kind=task").exists(),
        "no task reached the git ledger, so the report can only have read sqlite"
    );

    let report = ok(run_canon(&["report", "build"], repo), "report");
    assert!(!stderr(&report).contains("WARN"), "{}", stderr(&report));
    let content = fs::read_to_string(repo.join(".canon/REPORT.md")).unwrap();
    assert!(
        content.contains(
            "| add-login | add-login#1 | Write the login scenarios | done | ✓ | ✓ | canon | 1 |"
        ),
        "{content}"
    );
    assert!(
        content.contains("| add-login | add-login#2 | Implement login | open | · | · | — | 0 |"),
        "{content}"
    );

    let check = run_canon(&["report", "check"], repo);
    assert_eq!(
        check.status.code(),
        Some(0),
        "the progress store reads the same twice: {}",
        stderr(&check)
    );
}

/// report.generation.11: a progress db that does not exist yet is no rows —
/// the report succeeds and does not create it; a progress db that is not a
/// sqlite database fails the report naming the file, rather than
/// rendering a report that silently drops its tasks.
#[test]
fn report_generation_11_a_missing_progress_db_is_no_rows_and_an_unreadable_one_fails_loud() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    fs::write(
        repo.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();

    let report = ok(
        run_canon(&["report", "build"], repo),
        "report over a missing progress db",
    );
    assert!(!stderr(&report).contains("WARN"), "{}", stderr(&report));
    assert!(
        !repo.join(".canon/progress.db").exists(),
        "reading never creates the progress db"
    );

    fs::create_dir_all(repo.join(".canon")).unwrap();
    fs::write(repo.join(".canon/format"), "0.58\n").unwrap();
    fs::write(
        repo.join(".canon/progress.db"),
        "not a sqlite database, just text\n".repeat(64),
    )
    .unwrap();
    let report = run_canon(&["report", "build"], repo);
    assert_eq!(
        report.status.code(),
        Some(1),
        "stdout: {} stderr: {}",
        stdout(&report),
        stderr(&report)
    );
    let err = stderr(&report);
    assert!(err.contains(".canon/progress.db"), "{err}");
}

/// report.generation.12: one record held by both the git ledger and the
/// sqlite progress store is counted once — the task's evidence count stays 1.
#[test]
fn report_generation_12_a_record_in_both_tiers_counts_once() {
    use canon_store::tier::{RawWrite, Tier as _};
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = fresh_repo_with_tasks();
    let repo = dir.path();
    ok(
        run_canon(
            &[
                "evidence",
                "add",
                "--task",
                "add-login#1",
                "--class",
                "test-run",
                "--ref",
                "cargo test login",
                "--role",
                "implementer",
                "--summary",
                "login scenarios written",
            ],
            repo,
        ),
        "evidence add",
    );
    ok(
        run_canon(&["tasks", "done", "1", "--parent", "add-login"], repo),
        "tasks done",
    );
    let evidence_dir = repo.join(".canon/ledger/kind=evidence");
    let files: Vec<_> = fs::read_dir(&evidence_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let body: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&files[0]).unwrap()).unwrap();
    let progress =
        canon_store::sqlite_tier::SqliteTier::connect(&repo.join(".canon/progress.db")).unwrap();
    let receipt = progress
        .write(&RawWrite(canon_model::RawRecord(body)))
        .unwrap();
    assert!(!receipt.deduped, "the copy landed in sqlite");
    drop(progress);

    ok(run_canon(&["report", "build"], repo), "report");
    let content = fs::read_to_string(repo.join(".canon/REPORT.md")).unwrap();
    assert!(
        content.contains(
            "| add-login | add-login#1 | Write the login scenarios | done | ✓ | ✓ | canon | 1 |"
        ),
        "{content}"
    );
}

/// A repo with the default `storage:` block, the 0.58 format marker, and no `.canon/progress.db` yet.
fn repo_with_progress_path() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join(".canon")).unwrap();
    fs::write(dir.path().join(".canon/format"), "0.58\n").unwrap();
    dir
}

/// report.generation.15: a directory at the progress path, or a file that is no
/// database, makes report build, check and snapshot exit 1 naming the path.
#[test]
fn report_generation_15_a_directory_or_junk_at_the_progress_path_fails_build_check_and_snapshot() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    for (case, make) in [
        (
            "a directory",
            (|path: &Path| fs::create_dir_all(path.join("nested")).unwrap()) as fn(&Path),
        ),
        ("a file that is no database", |path: &Path| {
            fs::write(path, "not a sqlite database, just text\n".repeat(64)).unwrap();
        }),
    ] {
        let dir = repo_with_progress_path();
        let repo = dir.path();
        let progress = repo.join(".canon/progress.db");
        fs::create_dir_all(repo.join(".canon")).unwrap();
        make(&progress);
        let snapshot = repo.join("out");
        for args in [
            &["report", "build"][..],
            &["report", "check"],
            &["report", "snapshot", snapshot.to_str().unwrap()],
        ] {
            let out = run_canon(args, repo);
            assert_eq!(
                out.status.code(),
                Some(1),
                "{case}: {args:?}: stdout: {} stderr: {}",
                stdout(&out),
                stderr(&out)
            );
            let err = stderr(&out);
            assert!(
                err.contains(".canon/progress.db"),
                "{case}: {args:?}: {err}"
            );
        }
        assert!(
            !repo.join(".canon/REPORT.md").exists(),
            "{case}: no report was written"
        );
        assert_eq!(
            progress.is_dir(),
            case == "a directory",
            "{case}: the progress path is left as it was found"
        );
    }
}

/// report.generation.16: nothing at the progress path reads as no progress records, and
/// the path is never created, by build, check or snapshot.
#[test]
fn report_generation_16_nothing_at_the_progress_path_is_no_rows_and_creates_nothing() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = repo_with_progress_path();
    let repo = dir.path();
    let snapshot = repo.join("out");
    for args in [
        &["report", "build"][..],
        &["report", "check"],
        &["report", "snapshot", snapshot.to_str().unwrap()],
    ] {
        let out = run_canon(args, repo);
        assert!(
            out.status.success(),
            "{args:?}: stdout: {} stderr: {}",
            stdout(&out),
            stderr(&out)
        );
    }
    assert!(
        !repo.join(".canon/progress.db").exists(),
        "reading never creates the progress db"
    );
}
