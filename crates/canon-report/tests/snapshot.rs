//! `canon report --snapshot <dir>` (design D3, tasks.md 3.3; s24
//! extended this to 6 marts, s36 to 7, s43 to 8, observability to 10):
//! asserts the SHARED CONTRACT both `canon-report` (the writer) and
//! `packages/dashboard` (the reader) build to — locked over IRC with the
//! dashboard's own fixture-owning sibling change, verified fresh against
//! `crates/canon-store/sql/views.sql` by both sides independently:
//! exactly 10 parquet files (filenames byte-identical to table names) +
//! one `manifest.json` declaring exactly those `{table, file}` pairs in
//! the report's own panel order, and each parquet file's own column set
//! matches the mart's `views.sql` `SELECT` list name-for-name, in
//! order. A schema drift between the writer and the dashboard's fixture
//! must fail HERE, not silently diverge.
mod support;

use canon_report::{snapshot, ReportInputs};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;

/// `(table, [declared columns in views.sql SELECT order])` — the
/// locked contract (Main's directive: "same column set per mart" is a
/// TEST FAILURE, not a local-only pass).
const EXPECTED_CONTRACT: &[(&str, &[&str])] = &[
    (
        "mart_trust_matrix",
        &[
            "task_id",
            "change_id",
            "title",
            "task_status",
            "covered",
            "green",
            "who",
            "evidence_count",
            "latest_at",
        ],
    ),
    (
        "mart_role_memory",
        &[
            "role",
            "regime_key",
            "strategy_count",
            "active_count",
            "demoted_count",
            "hit_rate",
            "avg_source_trajectories",
            "latest_recorded_at",
        ],
    ),
    (
        "mart_flywheel_funnel",
        &[
            "role",
            "verdicts",
            "distilled",
            "retrieved",
            "applied",
            "applied_attributed",
            "applied_proxy",
        ],
    ),
    (
        "mart_review_burndown",
        &[
            "day",
            "evidence_faithful",
            "evidence_divergent",
            "evidence_not_applicable",
            "divergence_opened",
            "divergence_resolved",
            "divergence_open_running_total",
        ],
    ),
    (
        "mart_scope_status",
        &[
            "project_id",
            "scenario_id",
            "title",
            "subject_id",
            "task_id",
            "declaring_task_count",
            "task_status",
            "evidence_covered",
            "green",
            "scenario_verdict",
            "spec_covered",
        ],
    ),
    (
        "mart_subjects",
        &[
            "domain",
            "subject_id",
            "title",
            "status",
            "scenario_count",
            "covered_scenarios",
        ],
    ),
    (
        "mart_review_rounds",
        &[
            "change_id",
            "round",
            "reviewed_sha",
            "findings",
            "severity_blocker",
            "severity_should_fix",
            "severity_note",
            "disposition_open",
            "disposition_fixed",
            "disposition_rejected",
            "disposition_deferred",
            "fix_of_fix",
            "introduced_by_sourced",
            "introduced_by_unsourced",
        ],
    ),
    // s43 round 5. Per-change totals over `mart_review_rounds` — the
    // release-note number, generated instead of added up by hand. No
    // `reviewed_sha`: `max()` over one round's findings is a
    // deterministic pick, over a change's it would stand for nothing.
    (
        "mart_review_totals",
        &[
            "change_id",
            "rounds_recorded",
            "highest_round",
            "findings",
            "severity_blocker",
            "severity_should_fix",
            "severity_note",
            "disposition_open",
            "disposition_fixed",
            "disposition_rejected",
            "disposition_deferred",
            "fix_of_fix",
            "introduced_by_sourced",
            "introduced_by_unsourced",
        ],
    ),
    (
        "mart_run_observability",
        &[
            "run_id",
            "session_id",
            "project_key",
            "task_id",
            "parent_run_id",
            "status",
            "started_at",
            "ended_at",
            "latency_ms",
            "child_run_count",
            "guidance_count",
            "provider",
            "model",
            "session_id_unknown",
            "project_key_unknown",
            "task_id_unknown",
            "parent_run_id_unknown",
            "ended_at_unknown",
            "provider_unknown",
            "model_unknown",
            "guidance_unknown",
        ],
    ),
];

fn parquet_columns(path: &std::path::Path) -> Vec<String> {
    let file = std::fs::File::open(path).unwrap();
    let reader = SerializedFileReader::new(file).unwrap();
    reader
        .metadata()
        .file_metadata()
        .schema()
        .get_fields()
        .iter()
        .map(|f| f.name().to_string())
        .collect()
}

#[test]
fn report_generation_07_snapshot_writes_nine_parquet_files_and_a_manifest_listing_exactly_them() {
    if !support::duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let roots = support::corpus::build(dir.path());
    let inputs = ReportInputs::new(dir.path(), roots);
    let out_dir = dir.path().join("snapshot-out");

    let manifest = snapshot(&inputs, &out_dir).unwrap();

    // Exactly the 9 contracted tables, in the report's declared order
    // — never a superset/subset, never reordered.
    assert_eq!(
        manifest.tables.len(),
        9,
        "manifest.tables must list exactly 9 marts, got {:?}",
        manifest.tables
    );
    for (entry, (table, _columns)) in manifest.tables.iter().zip(EXPECTED_CONTRACT) {
        assert_eq!(entry.table, *table);
        assert_eq!(
            entry.file,
            format!("{table}.parquet"),
            "filename must be byte-identical to the table name (design D3)"
        );
    }

    // "exactly them": no stray parquet files in the output dir beyond
    // the 9 declared ones.
    let parquet_files: Vec<_> = std::fs::read_dir(&out_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".parquet"))
        .collect();
    assert_eq!(
        parquet_files.len(),
        9,
        "expected exactly 9 parquet files, found {parquet_files:?}"
    );

    // manifest.json on disk round-trips to the identical declared shape.
    let manifest_path = out_dir.join("manifest.json");
    assert!(manifest_path.is_file());
    let text = std::fs::read_to_string(&manifest_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(parsed["generated_at"].is_string());
    assert!(parsed["source_git_sha"].is_string());
    assert!(parsed["source_digest"].is_string());
    let tables = parsed["tables"].as_array().unwrap();
    assert_eq!(tables.len(), 9);

    // The CONTRACT: per-mart column set (name + order) matches
    // views.sql's own SELECT list exactly — a writer/reader schema
    // drift is a test failure here, not a silent divergence discovered
    // only in the dashboard.
    for (table, expected_columns) in EXPECTED_CONTRACT {
        let path = out_dir.join(format!("{table}.parquet"));
        assert!(path.is_file(), "missing {table}.parquet");
        let columns = parquet_columns(&path);
        assert_eq!(
            &columns, expected_columns,
            "{table}'s exported parquet columns must match views.sql exactly (name + order)"
        );
    }
}

#[test]
fn report_generation_22_the_snapshot_keeps_its_digest_and_its_commits_as_long_as_before() {
    if !support::duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let roots = support::corpus::build(dir.path());
    let inputs = ReportInputs::new(dir.path(), roots);
    for args in [
        &["init", "-q"][..],
        &["config", "user.email", "s9-fixture@example.com"],
        &["config", "user.name", "S9 Fixture"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }
    let out_dir = dir.path().join("snapshot-out");

    let manifest = snapshot(&inputs, &out_dir).unwrap();

    assert_eq!(manifest.source_digest.len(), 12);
    assert_eq!(manifest.source_git_sha.len(), 40);
    let file = std::fs::File::open(out_dir.join("mart_review_rounds.parquet")).unwrap();
    let commits: Vec<String> = SerializedFileReader::new(file)
        .unwrap()
        .get_row_iter(None)
        .unwrap()
        .filter_map(|row| {
            let row = row.unwrap();
            let commit = row
                .get_column_iter()
                .find(|(name, _)| *name == "reviewed_sha")
                .and_then(|(_, value)| match value {
                    Field::Str(commit) => Some(commit.clone()),
                    _ => None,
                });
            commit
        })
        .collect();
    assert_eq!(
        commits,
        [support::corpus::review_rounds::ROUND_1_REVIEWED_SHA]
    );
}

/// Regression test for a `COPY "<table>" TO '<path>' (FORMAT parquet)`
/// SQL-injection-shaped bug: an unescaped single quote INSIDE the
/// destination path would terminate the `TO '<path>'` string literal
/// early and corrupt the statement. `snapshot::copy_statement`
/// SQL-escapes the path (doubling every `'`) before embedding it —
/// this proves the full `--snapshot` run still succeeds, writing all
/// 10 parquet files + manifest.json, when the destination directory
/// itself contains an apostrophe. All 10 `COPY`s go out as one pinned
/// batch, so the escape has to hold for every statement in the script,
/// not just the first.
#[test]
fn snapshot_into_a_directory_whose_path_contains_an_apostrophe_succeeds() {
    if !support::duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let roots = support::corpus::build(dir.path());
    let inputs = ReportInputs::new(dir.path(), roots);
    // The apostrophe-bearing path segment IS the point of this test.
    let out_dir = dir.path().join("s9'snap");

    let manifest = snapshot(&inputs, &out_dir).unwrap();

    assert_eq!(
        manifest.tables.len(),
        9,
        "manifest.tables must list exactly 9 marts, got {:?}",
        manifest.tables
    );
    for (entry, (table, _columns)) in manifest.tables.iter().zip(EXPECTED_CONTRACT) {
        assert_eq!(entry.table, *table);
        let parquet_path = out_dir.join(&entry.file);
        assert!(
            parquet_path.is_file(),
            "missing {} at {}",
            entry.file,
            parquet_path.display()
        );
    }
    let parquet_files: Vec<_> = std::fs::read_dir(&out_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".parquet"))
        .collect();
    assert_eq!(
        parquet_files.len(),
        9,
        "expected exactly 9 parquet files, found {parquet_files:?}"
    );
    assert!(out_dir.join("manifest.json").is_file());
}
