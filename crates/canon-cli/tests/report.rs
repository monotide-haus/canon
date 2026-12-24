//! Integration tests for `canon report [--repo <dir>] [--check]
//! [--snapshot <dir>]` (S9 part2, `s9-unified-surface`, tasks.md 3.1),
//! invoking the actually-built `canon` binary
//! (`env!("CARGO_BIN_EXE_canon")`) — matching `tests/retrieve.rs`/
//! `tests/context.rs`/`tests/gate.rs`'s own discipline: pure logic
//! (`--repo`/`Roots` resolution) is already unit-tested inside
//! `src/report.rs` itself; this file covers the real-process boundary
//! — exit codes and stdout/stderr against a repo the binary itself
//! writes to and re-reads.
//!
//! Every test runs against a completely fresh, empty repo (no
//! `canon.yaml`, no git/r2/learn roots pre-seeded) — `canon-report`'s
//! own `fresh_repo.rs` test already proves report generation over a
//! corpus this empty succeeds with all-empty panels, so this file
//! never needs to build a fixture corpus of its own to exercise the
//! CLI-arm wiring (repo resolution, exit codes, file placement).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::Output;

fn run_canon(args: &[&str], cwd: &Path) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(cwd)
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
    std::process::Command::new("duckdb")
        .arg("--version")
        .output()
        .is_ok()
}

#[test]
fn report_writes_canon_report_md_under_the_resolved_repo_root() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap(); // `canon report` refuses a directory canon was never set up in

    let output = run_canon(&["report", "build", "--repo", "."], dir.path());

    assert!(
        output.status.success(),
        "canon report must exit 0; stderr: {}",
        stderr(&output)
    );
    assert!(
        stdout(&output).contains(".canon/REPORT.md"),
        "{}",
        stdout(&output)
    );
    let report_path = dir.path().join(".canon/REPORT.md");
    assert!(report_path.is_file());
}

#[test]
fn check_exit_codes_track_missing_no_drift_and_drift_across_the_full_lifecycle() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap(); // `canon report` refuses a directory canon was never set up in

    // MISSING — no report has been written yet.
    let missing = run_canon(&["report", "check", "--repo", "."], dir.path());
    assert_eq!(
        missing.status.code(),
        Some(1),
        "MISSING must exit 1; stderr: {}",
        stderr(&missing)
    );
    assert!(stderr(&missing).contains("MISSING"), "{}", stderr(&missing));

    // Write it.
    let write = run_canon(&["report", "build", "--repo", "."], dir.path());
    assert!(write.status.success(), "stderr: {}", stderr(&write));

    // NoDrift — immediately after a write, over an unchanged corpus.
    let no_drift = run_canon(&["report", "check", "--repo", "."], dir.path());
    assert_eq!(
        no_drift.status.code(),
        Some(0),
        "no-drift must exit 0; stderr: {}",
        stderr(&no_drift)
    );

    // Drift — hand-edit the committed report.
    let report_path = dir.path().join(".canon/REPORT.md");
    let mut content = std::fs::read_to_string(&report_path).unwrap();
    content.push_str("\nhand-edited, never generated\n");
    std::fs::write(&report_path, content).unwrap();

    let drift = run_canon(&["report", "check", "--repo", "."], dir.path());
    assert_eq!(
        drift.status.code(),
        Some(1),
        "DRIFT must exit 1; stderr: {}",
        stderr(&drift)
    );
    assert!(stderr(&drift).contains("DRIFT"), "{}", stderr(&drift));
}

/// tier.retired.14 (F6, failure path): the report has no `## Session costs` and `## Run observability` names only the Run columns; a `REPORT.md` built by 0.38 (it has the
/// section) is DRIFT (exit 1) until `canon report build` writes it again (exit 0).
#[test]
fn tier_retired_14_a_0_38_report_with_the_session_costs_section_is_drift_until_it_is_rebuilt() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    let write = run_canon(&["report", "build", "--repo", "."], dir.path());
    assert!(write.status.success(), "stderr: {}", stderr(&write));
    let report_path = dir.path().join(".canon/REPORT.md");
    let report = std::fs::read_to_string(&report_path).unwrap();
    assert!(!report.contains("mart_session_costs"), "{report}");
    let observability = report
        .split("## Run observability")
        .nth(1)
        .expect("the section stays")
        .split("\n## ")
        .next()
        .unwrap();
    assert!(
        !observability.contains("event_count") && !observability.contains("total_cost"),
        "{observability}"
    );

    // What 0.38 wrote: the same report with the cost section after the trust matrix.
    let old = report.replacen("## Role memory", "## Session costs\n\nToken/cost grouped by session (`mart_session_costs`).\n\n_No rows._\n\n## Role memory", 1);
    std::fs::write(&report_path, old).unwrap();
    let check = run_canon(&["report", "check", "--repo", "."], dir.path());
    assert_eq!(
        check.status.code(),
        Some(1),
        "a 0.38 report is drift; stderr: {}",
        stderr(&check)
    );
    assert!(stderr(&check).contains("DRIFT"), "{}", stderr(&check));

    let rebuilt = run_canon(&["report", "build", "--repo", "."], dir.path());
    assert!(rebuilt.status.success(), "stderr: {}", stderr(&rebuilt));
    let check = run_canon(&["report", "check", "--repo", "."], dir.path());
    assert_eq!(
        check.status.code(),
        Some(0),
        "rebuilt, no drift; stderr: {}",
        stderr(&check)
    );
}

/// Every file (with its bytes) and every directory (with `None`) under `dir`.
fn files_under(dir: &Path) -> Vec<(std::path::PathBuf, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.push((path.clone(), None));
                stack.push(path);
            } else {
                out.push((path.clone(), Some(std::fs::read(&path).unwrap())));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn report_check_over_empty_sources_reports_no_drift_creates_nothing_and_leaves_no_scratch() {
    if !duckdb_available() {
        // Every CI job installs the pinned CLI (setup-duckdb, mise.toml), so there a missing one is a failure.
        assert!(
            std::env::var_os("CI").is_none(),
            "`duckdb` CLI not found on PATH in CI"
        );
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    let write = run_canon(&["report", "build", "--repo", "."], dir.path());
    assert!(write.status.success(), "stderr: {}", stderr(&write));
    // The check must work from a repo with no ledger directory at all, and leave it that way.
    let _ = std::fs::remove_dir_all(dir.path().join(".canon/ledger"));
    assert!(!dir.path().join(".canon/ledger").exists());
    let before = files_under(dir.path());

    // A private temp dir for the child: whatever scratch the run makes lands here.
    let scratch = tempfile::tempdir().unwrap();
    let check = hermetic::canon()
        .args(["report", "check", "--repo", "."])
        .current_dir(dir.path())
        .env("TMPDIR", scratch.path())
        .output()
        .expect("spawn canon binary");

    assert_eq!(
        check.status.code(),
        Some(0),
        "no drift must exit 0; stderr: {}",
        stderr(&check)
    );
    assert!(
        before == files_under(dir.path()),
        "report check must create or change nothing in the repo (seed files, directories, parquet)"
    );
    assert!(
        std::fs::read_dir(scratch.path()).unwrap().next().is_none(),
        "the seeded scratch must be gone when the run ends"
    );
}

/// tier.retired.13 (F6): the snapshot is nine tables with a manifest listing exactly those, none of them the session costs.
#[test]
fn tier_retired_13_snapshot_writes_nine_parquet_files_and_a_manifest_under_the_given_dir() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap(); // `canon report` refuses a directory canon was never set up in
    let snapshot_dir = dir.path().join("snap-out");

    let output = run_canon(
        &[
            "report",
            "snapshot",
            "--repo",
            ".",
            snapshot_dir.to_str().unwrap(),
        ],
        dir.path(),
    );

    assert!(
        output.status.success(),
        "canon report --snapshot must exit 0; stderr: {}",
        stderr(&output)
    );

    // New marts append; established table order never moves.
    let tables = [
        "mart_trust_matrix",
        "mart_role_memory",
        "mart_flywheel_funnel",
        "mart_review_burndown",
        "mart_scope_status",
        "mart_subjects",
        "mart_review_rounds",
        "mart_review_totals",
        "mart_run_observability",
    ];
    let mut parquet_files: Vec<String> = std::fs::read_dir(&snapshot_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".parquet"))
        .collect();
    parquet_files.sort();
    let mut expected_files: Vec<String> = tables
        .iter()
        .map(|table| format!("{table}.parquet"))
        .collect();
    expected_files.sort();
    assert_eq!(
        parquet_files, expected_files,
        "exactly one Parquet file per mart"
    );

    let manifest_path = snapshot_dir.join("manifest.json");
    assert!(manifest_path.is_file());
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let listed: Vec<(&str, &str)> = manifest["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["table"].as_str().unwrap(),
                entry["file"].as_str().unwrap(),
            )
        })
        .collect();
    let expected_listing: Vec<(&str, String)> = tables
        .iter()
        .map(|table| (*table, format!("{table}.parquet")))
        .collect();
    assert_eq!(
        listed,
        expected_listing
            .iter()
            .map(|(table, file)| (*table, file.as_str()))
            .collect::<Vec<_>>(),
        "the manifest lists exactly those nine tables"
    );

    // `--snapshot` never wrote/touched `.canon/REPORT.md` — it is a
    // distinct action from the default write mode.
    assert!(!dir.path().join(".canon/REPORT.md").exists());
}

/// A present but unparseable `canon.yaml` is a usage error naming the
/// file in every mode — the report never falls back to the default
/// ledger. Needs no `duckdb`: the refusal precedes any view build.
#[test]
fn report_refuses_an_unparseable_canon_yaml_in_every_mode() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("canon.yaml"), "storage:\n  mode: [local\n").unwrap();
    let snapshot = dir.path().join("snap");
    let snapshot_arg = snapshot.to_str().unwrap();
    for args in [
        &["report", "build"][..],
        &["report", "check"][..],
        &["report", "snapshot", snapshot_arg][..],
    ] {
        let output = run_canon(args, dir.path());
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: stdout: {}\nstderr: {}",
            stdout(&output),
            stderr(&output)
        );
        let err = stderr(&output);
        assert!(
            err.contains("CONFIG_INVALID") && err.contains("canon.yaml"),
            "{args:?} must name the file: {err}"
        );
        assert!(
            err.contains("line 2"),
            "{args:?} must carry the parse error: {err}"
        );
    }
    assert!(
        !dir.path().join(".canon/REPORT.md").exists(),
        "a refused report writes nothing"
    );
    assert!(!snapshot.exists(), "a refused snapshot writes nothing");
}
