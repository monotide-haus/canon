//! `mart_scope_status` (task-scenario-join spec, design D3): one query
//! answers "is this scope DONE (checkbox), VERIFIED (evidence-covered),
//! and SPEC-COVERED (scenario-covered)" for a declared `(task_id,
//! scenario_id)` pair — unifying `mart_trust_matrix`'s evidence-
//! PRESENCE `covered` against `porting.coverage`'s spec-AUTHORSHIP
//! `covered`, joined structurally through `Task.scenario_refs` /
//! `int_task_scenario_refs`.
//!
//! Shape: (write via a real `canon-store` `GitTier`, then open
//! `sql/views.sql` through the real `duckdb` CLI against the same
//! fixture root). Skips cleanly (never fails) when the `duckdb` CLI is
//! absent, matching that same established convention.

use canon_model::envelope::{Actor, Envelope, RecordKind};
use canon_model::evidence::RawRecord;
use canon_model::ids::{RoleId, ScenarioId, TaskId};
use canon_model::records::{EvidenceRecord, EvidenceVerdict, Task, TaskStatus};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;

fn actor() -> Actor {
    Actor::new("e2e-test", RoleId::parse("implementer").unwrap())
}

fn duckdb_available() -> bool {
    std::process::Command::new("duckdb")
        .arg("--version")
        .output()
        .is_ok()
}

/// A well-formed `porting.coverage`-shaped overlay body — this crate's
/// own tests never depend on `canon-plugin`, so this is a plain
/// hand-built JSON body, exactly mirroring `git_tier/tests.rs`'s own
/// private test helper of the same name/shape.
fn overlay_body(project_id: &str, scenario_id: &str, covered: bool) -> RawRecord {
    RawRecord(serde_json::json!({
        "schema": 1,
        "kind": "porting.coverage",
        "at": Utc::now().to_rfc3339(),
        "actor": {"agent_id": "porting-sync", "role": "implementer"},
        "project_id": project_id,
        "scenario_id": scenario_id,
        "covered": covered,
    }))
}

#[test]
fn a_declared_covered_evidenced_scenario_resolves_fully_green_in_one_query() {
    if !duckdb_available() {
        eprintln!("skipping: `duckdb` CLI not found on PATH");
        return;
    }

    let git_dir = tempfile::tempdir().unwrap();
    let git = GitTier::new(git_dir.path());

    // A Task declaring TWO scenario refs: one with both evidence AND a
    // porting.coverage overlay row (fully green), one with NO overlay
    // row at all (the "unauthored scenario" gap case).
    let task_id = TaskId::parse("e2e-join-change#1.1").unwrap();
    let covered_scenario = ScenarioId::parse("e2e.join.01").unwrap();
    let uncovered_scenario = ScenarioId::parse("e2e.join.02").unwrap();
    let task = Task::new(
        Envelope::current(RecordKind::Task, Utc::now(), actor()),
        task_id.clone(),
        "wire the join fixture",
        TaskStatus::Done,
        None,
    )
    .with_scenario_refs(vec![covered_scenario.clone(), uncovered_scenario.clone()]);
    git.write(&task).expect("persist task");

    // s45: `mart_scope_status` is driven by the SPEC corpus, so each
    // declared ref needs its authored `Scenario` record — under the
    // SAME project the coverage overlay is keyed by, or the full-pair
    // coverage join cannot resolve.
    for scenario_id in [&covered_scenario, &uncovered_scenario] {
        git.write(&canon_model::Scenario::new(
            Envelope::current(RecordKind::Scenario, Utc::now(), actor()),
            canon_model::ProjectId::parse("e2e-join-project").unwrap(),
            scenario_id.clone(),
            "e2e scenario",
            "",
            canon_model::SpecDigest::of(scenario_id.as_str().as_bytes()),
        ))
        .expect("persist scenario");
    }

    // Evidence-VERIFIED half: a Faithful EvidenceRecord for the task_id
    // — the exact `mart_trust_matrix` half this view reuses verbatim.
    let evidence = EvidenceRecord::new(
        Envelope::new(1, RecordKind::Evidence, Utc::now(), actor()),
        Some(task_id.clone()),
        None,
        None,
        EvidenceVerdict::Faithful,
    );
    git.write(&evidence).expect("persist evidence");

    // Spec-COVERED half: a `porting.coverage` overlay row for ONLY the
    // covered scenario — the uncovered scenario deliberately has none.
    let overlay = overlay_body("e2e-join-project", covered_scenario.as_str(), true);
    git.write_namespaced(
        "porting.coverage",
        &[
            "e2e-join-project".to_string(),
            covered_scenario.as_str().to_string(),
        ],
        overlay,
    )
    .expect("persist porting.coverage overlay");

    let views_sql = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sql/views.sql");
    let learn_dir = tempfile::tempdir().unwrap();
    seed_empty_learn_root(learn_dir.path());

    let run_query = |query: &str| -> String {
        let output = std::process::Command::new("duckdb")
            .arg("-init")
            .arg(&views_sql)
            .arg("-csv")
            .arg("-c")
            .arg(query)
            .env("CANON_GIT_ROOT", git_dir.path())
            .env("CANON_LEARN_ROOT", learn_dir.path())
            .output()
            .expect("run duckdb -init sql/views.sql");
        assert!(
            output.status.success(),
            "duckdb exited non-zero: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).to_string()
    };

    // ── the fully-green row: DONE + VERIFIED + SPEC-COVERED, one query ──
    let covered_row = run_query(&format!(
        "SELECT task_status, evidence_covered, green, spec_covered FROM mart_scope_status WHERE task_id = '{task_id}' AND scenario_id = '{covered_scenario}';"
    ));
    assert!(
        covered_row.contains("done,true,true,true"),
        "expected a fully-green scope-status row, got:\n{covered_row}"
    );

    // ── the unauthored-scenario row: spec_covered is honestly NULL, never a dropped row or invented false ──
    let uncovered_present = run_query(&format!(
        "SELECT count(*) FROM mart_scope_status WHERE task_id = '{task_id}' AND scenario_id = '{uncovered_scenario}';"
    ));
    assert!(
        uncovered_present.trim_end().ends_with('1'),
        "the declared-but-unauthored scenario must still surface a row, got:\n{uncovered_present}"
    );
    let uncovered_spec_covered = run_query(&format!(
        "SELECT spec_covered IS NULL FROM mart_scope_status WHERE task_id = '{task_id}' AND scenario_id = '{uncovered_scenario}';"
    ));
    assert!(
        uncovered_spec_covered.contains("true"),
        "spec_covered must be honestly NULL for an unauthored scenario, got:\n{uncovered_spec_covered}"
    );

    // ── a Task with no scenario_refs is absent from the join mart but unaffected in mart_trust_matrix ──
    let unrelated_task_id = TaskId::parse("e2e-join-change#1.2").unwrap();
    let unrelated_task = Task::new(
        Envelope::current(RecordKind::Task, Utc::now(), actor()),
        unrelated_task_id.clone(),
        "an ordinary covers-free task",
        TaskStatus::Open,
        None,
    );
    git.write(&unrelated_task)
        .expect("persist covers-free task");
    let join_mart_absent = run_query(&format!(
        "SELECT count(*) FROM mart_scope_status WHERE task_id = '{unrelated_task_id}';"
    ));
    assert!(
        join_mart_absent.trim_end().ends_with('0'),
        "a covers-free task must produce zero rows in mart_scope_status, got:\n{join_mart_absent}"
    );
    let trust_matrix_present = run_query(&format!(
        "SELECT count(*) FROM mart_trust_matrix WHERE task_id = '{unrelated_task_id}';"
    ));
    assert!(
        trust_matrix_present.trim_end().ends_with('1'),
        "the covers-free task must still be unaffected in mart_trust_matrix, got:\n{trust_matrix_present}"
    );
}

/// Seeds a zero-row placeholder parquet file under `<learn_root>/
/// {strategies,trajectories}` so `sql/views.sql`'s `stg_strategy_items`/
/// `stg_trajectories` (`read_parquet`-backed, which hard-errors on a
/// zero-file glob) never abort loading the init script. The `duckdb` CLI
/// writes them, so this crate needs no parquet writer of its own.
fn seed_empty_learn_root(learn_root: &std::path::Path) {
    for sub in ["strategies", "trajectories"] {
        let path = learn_root
            .join(sub)
            .join("_seed")
            .join("_seed")
            .join("_seed")
            .join("_seed")
            .join("_seed.parquet");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let copy = format!(
            "COPY (SELECT ''::VARCHAR AS id, ''::VARCHAR AS regime_key, ''::VARCHAR AS role, ''::VARCHAR AS recorded_at, ''::VARCHAR AS body WHERE false) TO '{}' (FORMAT parquet);",
            path.display()
        );
        let output = std::process::Command::new("duckdb")
            .arg("-c")
            .arg(copy)
            .output()
            .expect("run duckdb");
        assert!(
            output.status.success(),
            "duckdb could not write the placeholder: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
