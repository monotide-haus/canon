//! End-to-end integration test for `canon ingest plans [--dialect <id>
//! --source <path>] [--repo <dir>] [--json]` (s17 P3
//! `s17-plan-import`), invoking the actually-built `canon` binary
//! (`env!("CARGO_BIN_EXE_canon")`) against offline change-dir and plan-doc
//! fixtures — zero network, no credentials.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::Output;

use canon_model::{Actor, Envelope, EvidenceRecord, EvidenceVerdict, RecordKind, RoleId, TaskId};
use canon_store::git_tier::GitTier;
use canon_store::tier::{Tier, TierQuery};
use serde_json::Value;

/// `data` of an `ingest plans --json` document (`{ "data", "meta" }`; a failed pass adds `error`).
fn data_of(stdout: &str) -> Value {
    let body: Value = serde_json::from_str(stdout)
        .unwrap_or_else(|e| panic!("invalid JSON: {e}\nstdout: {stdout}"));
    assert_eq!(body["meta"]["operation"], "ingest-plans", "{body}");
    body["data"].clone()
}

/// `data` of a `canon query --json` document.
fn query_data(stdout: &str) -> Value {
    let body: Value = serde_json::from_str(stdout)
        .unwrap_or_else(|e| panic!("invalid JSON: {e}\nstdout: {stdout}"));
    assert_eq!(body["ok"], true, "{body}");
    body["data"].clone()
}

/// `meta.warnings` of a `--json` document.
fn warnings_of(output: &Output) -> Vec<Value> {
    let body: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("invalid JSON: {e}\nstdout: {}", stdout(output)));
    body["meta"]["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn run_canon(args: &[&str], cwd: &Path) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn canon binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_canon_yaml(root: &Path, body: &str) {
    std::fs::write(root.join("canon.yaml"), body).unwrap();
    let canon_dir = root.join(".canon");
    std::fs::create_dir_all(&canon_dir).unwrap();
    std::fs::write(canon_dir.join("format"), "0.58\n").unwrap();
}

/// canon's own changes directory of `repo`, the plan source every plan reader reads first.
fn changes_root(repo: &Path) -> std::path::PathBuf {
    repo.join(".canon/changes")
}

/// One change dir: `<changes_root>/<change_id>/` with `brief.md` (a `## Why`
/// paragraph, task 2.2's mapping) and `tasks.md` (`rows` pasted verbatim as
/// `- [ ]`/`- [x]` lines under one heading).
fn write_change_dir(changes_root: &Path, change_id: &str, why: &str, rows: &[&str]) {
    let dir = changes_root.join(change_id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("brief.md"),
        format!("## Why\n\n{why}\n\n## What Changes\n\n- does the thing\n"),
    )
    .unwrap();
    let mut tasks = String::from("## 1. Work\n\n");
    for row in rows {
        tasks.push_str(row);
        tasks.push('\n');
    }
    std::fs::write(dir.join("tasks.md"), tasks).unwrap();
}

/// One superpowers plan doc (s30 D1: the `writing-plans` skill's
/// grammar) at `<plans_root>/<filename>` -- an H1, a `**Goal:**
/// <goal>` line, then each `(heading, checkbox_rows)` pair rendered
/// as a `### <heading>` section with its rows pasted verbatim. The
/// skill's `**Step N:**` bolding is deliberately omitted from these
/// rows -- D1 pins it as NOT load-bearing, so a plain `- [ ]`/`- [x]`
/// row must still count.
fn write_plan_doc(
    plans_root: &Path,
    filename: &str,
    goal: &str,
    task_sections: &[(&str, &[&str])],
) {
    std::fs::create_dir_all(plans_root).unwrap();
    let mut body = String::from("# Demo Feature Implementation Plan\n\n");
    body.push_str(&format!("**Goal:** {goal}\n\n"));
    for (heading, rows) in task_sections {
        body.push_str(&format!("### {heading}\n\n"));
        for row in *rows {
            body.push_str(row);
            body.push('\n');
        }
        body.push('\n');
    }
    std::fs::write(plans_root.join(filename), body).unwrap();
}

fn ingest_json(dir: &Path, args: &[&str]) -> Value {
    let mut full = vec!["ingest-plans", "--json"];
    full.extend_from_slice(args);
    let output = run_canon(&full, dir);
    assert!(
        output.status.success(),
        "canon ingest-plans --json failed: stderr={} stdout={}",
        stderr(&output),
        stdout(&output)
    );
    data_of(&stdout(&output))
}

// ── task 3.2: canon.yaml `plans:` config ──

#[test]
fn absent_plans_section_is_a_clean_noop() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");

    let output = run_canon(&["ingest-plans"], dir.path());
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    let json = ingest_json(dir.path(), &[]);
    assert_eq!(
        json["sources"].as_array().unwrap().len(),
        0,
        "no `plans:` section -> zero sources, never a hardcoded default root: {json}"
    );
}

#[test]
fn a_typod_plans_key_fails_loud() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  source: []\n",
    );

    let output = run_canon(&["ingest-plans"], dir.path());
    assert!(
        !output.status.success(),
        "a typo'd `plans:` key must fail loud, never silently scan zero sources"
    );
    let err = stderr(&output);
    assert!(
        err.contains("plans"),
        "error should name the malformed section: {err}"
    );
}

#[test]
fn an_unregistered_dialect_in_config_fails_loud_naming_registered_ids() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - dialect: no-such-dialect\n      root: .\n",
    );

    let output = run_canon(&["ingest-plans"], dir.path());
    assert!(
        !output.status.success(),
        "an unregistered dialect id must fail loud, never a silent zero-source pass"
    );
    let err = stderr(&output);
    assert!(
        err.contains("no-such-dialect"),
        "error should name the unknown id: {err}"
    );
    assert!(
        err.contains("superpowers"),
        "error should name the registered ids: {err}"
    );
}

#[test]
fn a_nonexistent_configured_source_root_fails_loud_naming_the_source() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - dialect: superpowers\n      root: does-not-exist\n",
    );

    let output = run_canon(&["ingest-plans"], dir.path());
    assert!(
        !output.status.success(),
        "a nonexistent source root must fail loud before any scan"
    );
    let err = stderr(&output);
    assert!(
        err.contains("does-not-exist"),
        "error should name the missing root: {err}"
    );
}

// ── task 3.3: one-shot `--dialect`/`--source` override ──

#[test]
fn one_shot_override_requires_both_flags_dialect_alone_fails() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");

    let before = std::fs::read_dir(dir.path()).unwrap().count();
    let output = run_canon(&["ingest-plans", "--dialect", "superpowers"], dir.path());
    assert_eq!(
        output.status.code(),
        Some(2),
        "`--dialect` without `--plan-source` is a usage error"
    );
    let err = stderr(&output);
    assert!(
        err.contains("/planSource"),
        "the error names the missing half: {err}"
    );
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        before,
        "nothing was written (no ledger, no .canon)"
    );
}

#[test]
fn one_shot_override_requires_both_flags_source_alone_fails() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");

    let output = run_canon(&["ingest-plans", "--plan-source", "."], dir.path());
    assert_eq!(
        output.status.code(),
        Some(2),
        "`--plan-source` without `--dialect` is a usage error"
    );
    assert!(
        stderr(&output).contains("/dialect"),
        "the error names the missing half: {}",
        stderr(&output)
    );
}

#[test]
fn one_shot_override_with_an_unknown_dialect_fails_loud() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");

    let output = run_canon(
        &[
            "ingest-plans",
            "--dialect",
            "no-such-dialect",
            "--plan-source",
            ".",
        ],
        dir.path(),
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(
        err.contains("no-such-dialect") && err.contains("superpowers"),
        "stderr: {err}"
    );
}

#[test]
fn one_shot_override_bypasses_config_and_imports_the_given_source() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_plan_doc(
        dir.path(),
        "add-widget.md",
        "Adds a widget.",
        &[
            ("Task 1: Wire it", &["- [x] wire it"]),
            ("Task 2: Ship it", &["- [ ] ship it"]),
        ],
    );

    let json = ingest_json(
        dir.path(),
        &["--dialect", "superpowers", "--plan-source", "."],
    );
    assert_eq!(json["changesPersisted"], 1, "{json}");
    assert_eq!(json["tasksPersisted"], 2, "{json}");
}

// ── task 3.4/3.6: watermark cursor gate ──

// ── task 3.7 / design D8: cross-source `change_id` collision ──

// ── design R1: plan import is never an authority ──

fn write_evidence(ledger_root: &Path, task_id: &str) {
    let envelope = Envelope::current(
        RecordKind::Evidence,
        chrono::Utc::now(),
        Actor::new("it-agent", RoleId::parse("implementer").unwrap()),
    )
    .with_activity(canon_model::RecordActivity::Verification);
    let record = EvidenceRecord::new(
        envelope,
        Some(TaskId::parse(task_id).unwrap()),
        None,
        None,
        EvidenceVerdict::Faithful,
    );
    GitTier::new(ledger_root)
        .write(&record)
        .expect("write evidence record");
}

// ── smoke ──

#[test]
fn ingest_plans_help_smoke() {
    let dir = tempfile::tempdir().unwrap();
    let output = run_canon(&["ingest-plans", "--help"], dir.path());
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("--dialect"));
    assert!(text.contains("--plan-source"));
    assert!(text.contains("--repo"));
    assert!(text.contains("--json"));
}

// ── s18 `loud-plan-import-diagnostics` (B1) ──

// ── s30 plan-dialect-superpowers task 2.1: the `superpowers` dialect ──

#[test]
fn superpowers_dialect_end_to_end_import_via_one_shot_override() {
    // s30 spec.md "End-to-end CLI import of a fixture plan corpus": a
    // `--dialect superpowers --source <fixture-root>` run against a
    // local-routed canon.yaml and a fixture plan doc with one done and
    // one open task exits 0, and `canon query --kind change`/`--kind
    // task` return the imported records with the derived statuses.
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_plan_doc(
        &dir.path().join("plans"),
        "2026-07-14-demo-feature.md",
        "Demo goal.",
        &[
            ("Task 1: Adapter", &["- [x] step one", "- [x] step two"]),
            ("Task 2: Docs", &["- [x] step one", "- [ ] step two"]),
        ],
    );

    let json = ingest_json(
        dir.path(),
        &["--dialect", "superpowers", "--plan-source", "plans"],
    );
    assert_eq!(json["changesPersisted"], 1, "{json}");
    assert_eq!(json["tasksPersisted"], 2, "{json}");

    let change_output = run_canon(&["query", "--kind", "change", "--json"], dir.path());
    assert!(
        change_output.status.success(),
        "stderr: {}",
        stderr(&change_output)
    );
    let change_payload = query_data(&stdout(&change_output));
    let change_records = change_payload["records"].as_array().unwrap();
    assert_eq!(change_records.len(), 1, "{change_records:?}");
    assert_eq!(change_records[0]["change_id"], "2026-07-14-demo-feature");
    assert_eq!(change_records[0]["summary"], "Demo goal.");
    assert_eq!(
        change_records[0]["status"], "in_progress",
        "one done + one open task -> in_progress: {change_records:?}"
    );

    let task_output = run_canon(&["query", "--kind", "task", "--json"], dir.path());
    assert!(
        task_output.status.success(),
        "stderr: {}",
        stderr(&task_output)
    );
    let task_payload = query_data(&stdout(&task_output));
    let mut task_records: Vec<Value> = task_payload["records"].as_array().unwrap().clone();
    task_records.sort_by(|a, b| a["task_id"].as_str().cmp(&b["task_id"].as_str()));
    assert_eq!(task_records.len(), 2, "{task_records:?}");
    assert_eq!(task_records[0]["task_id"], "2026-07-14-demo-feature#1");
    assert_eq!(task_records[0]["title"], "Adapter");
    assert_eq!(task_records[0]["status"], "done");
    assert_eq!(task_records[1]["task_id"], "2026-07-14-demo-feature#2");
    assert_eq!(task_records[1]["title"], "Docs");
    assert_eq!(task_records[1]["status"], "open");
}

#[test]
fn superpowers_dialect_resolves_through_the_canon_yaml_plans_config_path() {
    // s30 spec.md "The dialect registers through the one-entry seam and
    // the CLI resolves it": `plans.sources[].dialect: superpowers`
    // resolves through the SAME `plan_registry::find` lookup the
    // one-shot override uses above -- bare `canon ingest plans`, no
    // `--dialect`/`--source` flags.
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - dialect: superpowers\n      root: plans\n",
    );
    write_plan_doc(
        &dir.path().join("plans"),
        "2026-07-14-config-path.md",
        "Config-path goal.",
        &[("Task 1: Only", &["- [x] step one"])],
    );

    let output = run_canon(&["ingest-plans"], dir.path());
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    let change_output = run_canon(&["query", "--kind", "change", "--json"], dir.path());
    assert!(
        change_output.status.success(),
        "stderr: {}",
        stderr(&change_output)
    );
    let change_payload = query_data(&stdout(&change_output));
    let change_records = change_payload["records"].as_array().unwrap();
    assert_eq!(change_records.len(), 1, "{change_records:?}");
    assert_eq!(change_records[0]["change_id"], "2026-07-14-config-path");
    assert_eq!(
        change_records[0]["status"], "completed",
        "the lone task is done -> completed: {change_records:?}"
    );

    let task_output = run_canon(&["query", "--kind", "task", "--json"], dir.path());
    assert!(
        task_output.status.success(),
        "stderr: {}",
        stderr(&task_output)
    );
    let task_payload = query_data(&stdout(&task_output));
    let task_records = task_payload["records"].as_array().unwrap();
    assert_eq!(task_records.len(), 1, "{task_records:?}");
    assert_eq!(task_records[0]["task_id"], "2026-07-14-config-path#1");
    assert_eq!(task_records[0]["status"], "done");
}

/// ingest.plans.12 (0.17 D2): `plans.sources` lists only external plans;
/// an entry naming `canon`, canon's own source, fails loud naming
/// `.canon/changes`, and nothing is imported.
#[test]
fn ingest_plans_12_a_plans_source_naming_canon_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "plans:\n  sources:\n    - { dialect: canon, root: .canon/changes }\n",
    );
    let out = run_canon(&["ingest-plans"], dir.path());
    assert!(!out.status.success());
    assert!(stderr(&out).contains(".canon/changes"), "{}", stderr(&out));
    assert!(
        !dir.path().join(".canon/ledger").exists(),
        "nothing is imported"
    );
}

// ── canon's own change source, read with no `plans:` entry ──

#[test]
fn an_unchanged_source_rerun_writes_zero_records() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    let src = changes_root(dir.path());
    let rows = ["- [x] 1.1 wire it — ✅ done", "- [ ] 1.2 ship it"];
    write_change_dir(&src, "add-widget", "Adds a widget.", &rows);

    let first = ingest_json(dir.path(), &[]);
    assert_eq!(first["changesPersisted"], 1, "{first}");
    assert_eq!(first["tasksPersisted"], 2, "{first}");
    assert_eq!(first["sources"][0]["cursorAdvanced"], true, "{first}");

    let second = ingest_json(dir.path(), &[]);
    assert_eq!(
        second["changesPersisted"], 0,
        "an unchanged source must write zero new records: {second}"
    );
    assert_eq!(second["tasksPersisted"], 0, "{second}");
    assert_eq!(second["sources"][0]["skippedUnchanged"], true, "{second}");

    // mtime churn without byte churn (a `touch`/`git checkout`-alike):
    // re-write byte-IDENTICAL content — the digest-only gate must still
    // skip wholesale.
    write_change_dir(&src, "add-widget", "Adds a widget.", &rows);
    let third = ingest_json(dir.path(), &[]);
    assert_eq!(
        third["changesPersisted"], 0,
        "byte-identical mtime churn must still be skipped: {third}"
    );
    assert_eq!(third["tasksPersisted"], 0, "{third}");
    assert_eq!(third["sources"][0]["skippedUnchanged"], true, "{third}");
}

#[test]
fn a_checkbox_flip_appends_refreshed_records() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    let src = changes_root(dir.path());
    write_change_dir(
        &src,
        "add-widget",
        "Adds a widget.",
        &["- [ ] 1.1 wire it", "- [ ] 1.2 ship it"],
    );

    let first = ingest_json(dir.path(), &[]);
    assert_eq!(first["tasksPersisted"], 2, "{first}");

    // Flip one checkbox -- tasks.md's bytes (and mtime) change.
    write_change_dir(
        &src,
        "add-widget",
        "Adds a widget.",
        &["- [x] 1.1 wire it — ✅ done", "- [ ] 1.2 ship it"],
    );
    let second = ingest_json(dir.path(), &[]);
    assert_eq!(second["sources"][0]["skippedUnchanged"], false, "{second}");
    assert!(
        second["tasksPersisted"].as_u64().unwrap() > 0,
        "the refreshed tasks must be appended, never silently skipped: {second}"
    );
    assert_eq!(second["sources"][0]["cursorAdvanced"], true, "{second}");
}

#[test]
fn one_shot_source_dot_at_repo_root_excludes_its_own_ledger_and_cursor_output_from_the_digest() {
    // `--plan-source .` (root == repo root, F2's "a source root that
    // CONTAINS the importer's own repo-local write surface" case): the
    // git ledger (`tiers.git.root`) and the `.canon/ingest` cursor tree
    // both land INSIDE the scanned source tree. Without the exclusion
    // this self-churns forever -- pass 1's own writes shift pass 2's
    // digest before `source_unchanged` ever sees a match.
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_plan_doc(
        dir.path(),
        "add-widget.md",
        "Adds a widget.",
        &[
            ("Task 1: Wire it", &["- [x] wire it"]),
            ("Task 2: Ship it", &["- [ ] ship it"]),
        ],
    );
    let args = ["--dialect", "superpowers", "--plan-source", "."];

    let first = ingest_json(dir.path(), &args);
    assert_eq!(first["changesPersisted"], 1, "{first}");
    assert_eq!(first["tasksPersisted"], 2, "{first}");
    let source = |json: &Value| {
        json["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["dialect"] == "superpowers")
            .unwrap_or_else(|| panic!("the one-shot source is reported: {json}"))
            .clone()
    };
    assert_eq!(source(&first)["cursorAdvanced"], true, "{first}");

    let second = ingest_json(dir.path(), &args);
    assert_eq!(
        second["changesPersisted"], 0,
        "the importer's own ledger+cursor output must be excluded from its own digest, or a `--plan-source .` root self-churns forever: {second}"
    );
    assert_eq!(second["tasksPersisted"], 0, "{second}");
    assert_eq!(source(&second)["skippedUnchanged"], true, "{second}");
}

/// 0.14 acceptance rerun G1: `canon init` writes `root: .`, and the
/// import digested every file under it — in a JS repo, all of
/// `node_modules`, ~10 s per `canon tasks done`. The digest covers only
/// what the dialect reads: editing, adding or making unreadable a file
/// under `node_modules` (or any other tree beside the plan docs) leaves
/// the source skipped unchanged, while an edit to a plan doc still
/// re-imports it.
#[test]
fn a_repository_root_source_ignores_trees_outside_the_plan_docs() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    write_canon_yaml(
        repo,
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - dialect: superpowers\n      root: .\n",
    );
    write_plan_doc(
        repo,
        "add-widget.md",
        "Adds a widget.",
        &[
            ("Task 1: Wire it", &["- [ ] wire it"]),
            ("Task 2: Ship it", &["- [ ] ship it"]),
        ],
    );
    for pkg in 0..50 {
        let lib = repo.join(format!("node_modules/pkg-{pkg}/lib/deep"));
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("index.js"), "module.exports = 1;\n").unwrap();
    }
    std::fs::write(
        repo.join("node_modules/pkg-0/tasks.md"),
        "- [ ] 1 not a task\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/main.ts"), "export {}\n").unwrap();

    let source = |json: &Value| {
        json["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["dialect"] == "superpowers")
            .unwrap_or_else(|| panic!("the configured source is reported: {json}"))
            .clone()
    };
    let first = ingest_json(repo, &[]);
    assert_eq!(first["changesPersisted"], 1, "{first}");
    assert_eq!(first["tasksPersisted"], 2, "{first}");
    assert_eq!(source(&first)["cursorAdvanced"], true, "{first}");
    let cursor_dir = repo.join(".canon/ingest/cursors");
    let cursor = std::fs::read_dir(&cursor_dir)
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(
        cursor.contains("add-widget.md"),
        "the cursor records the plan files: {cursor}"
    );
    assert!(
        !cursor.contains("node_modules") && !cursor.contains("src/main.ts"),
        "the cursor never records a file outside the plan docs: {cursor}"
    );

    std::fs::write(
        repo.join("node_modules/pkg-1/lib/deep/index.js"),
        "module.exports = 2;\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("node_modules/pkg-0/tasks.md"),
        "- [x] 1 still not a task\n",
    )
    .unwrap();
    std::fs::write(repo.join("node_modules/pkg-2/new.js"), "x\n").unwrap();
    std::fs::write(repo.join("src/main.ts"), "export const x = 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            repo.join("node_modules/pkg-3/lib/deep/index.js"),
            std::fs::Permissions::from_mode(0o000),
        )
        .unwrap();
    };
    let second = ingest_json(repo, &[]);
    assert_eq!(
        source(&second)["skippedUnchanged"],
        true,
        "nothing the dialect reads changed: {second}"
    );

    write_plan_doc(
        repo,
        "add-widget.md",
        "Adds a widget.",
        &[
            ("Task 1: Wire it", &["- [x] wire it"]),
            ("Task 2: Ship it", &["- [ ] ship it"]),
        ],
    );
    let third = ingest_json(repo, &[]);
    assert_eq!(
        source(&third)["skippedUnchanged"],
        false,
        "a plan edit still re-imports: {third}"
    );
    assert_eq!(source(&third)["cursorAdvanced"], true, "{third}");
}

// ── task 3.7 / design D8: cross-source `change_id` collision ──

/// canon's own source and one configured `superpowers` source both carry `add-widget`: canon's, read first, owns it.
fn collision_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - dialect: superpowers\n      root: source-b\n",
    );
    write_change_dir(
        &changes_root(dir.path()),
        "add-widget",
        "Source A's widget proposal.",
        &["- [x] 1.1 wire it — ✅ done"],
    );
    write_plan_doc(
        &dir.path().join("source-b"),
        "add-widget.md",
        "Source B's widget proposal.",
        &[
            ("Task 1: Wire it", &["- [ ] wire it"]),
            ("Task 2: Ship it", &["- [ ] ship it"]),
        ],
    );
    dir
}

#[test]
fn cross_source_change_id_collision_first_configured_source_wins() {
    let dir = collision_repo();

    let json = ingest_json(dir.path(), &[]);
    assert_eq!(
        json["changesPersisted"], 1,
        "only the FIRST source's `add-widget` Change is ever imported: {json}"
    );
    assert_eq!(
        json["tasksPersisted"], 1,
        "only source A's single task, never source B's two: {json}"
    );
    assert_eq!(json["duplicateChangeId"], 1, "{json}");
    assert_eq!(
        json["sources"][0]["duplicateChangeId"], 0,
        "the FIRST source never loses a collision: {json}"
    );
    assert_eq!(
        json["sources"][1]["duplicateChangeId"], 1,
        "the SECOND source's `add-widget` is the one skipped: {json}"
    );

    // Only ONE `Change` record actually landed in the git tier, and it
    // carries source A's content -- never two competing histories from
    // one pass.
    let ledger_root = dir.path().join(".canon/ledger");
    let read = GitTier::new(&ledger_root)
        .read(&TierQuery::kind(RecordKind::Change))
        .expect("read the git tier");
    assert_eq!(
        read.records.len(),
        1,
        "exactly one Change record, never two competing add-widget histories: {:?}",
        read.records
    );
    assert_eq!(
        read.records[0].0["summary"], "Source A's widget proposal.",
        "the FIRST source's content is the one that landed: {:?}",
        read.records[0]
    );
}

#[test]
fn cross_source_change_id_collision_is_visible_in_the_default_human_summary() {
    let dir = collision_repo();

    let json = ingest_json(dir.path(), &[]);
    assert_eq!(
        (
            json["changesPersisted"].as_u64(),
            json["tasksPersisted"].as_u64(),
            json["duplicateChangeId"].as_u64()
        ),
        (Some(1), Some(1), Some(1)),
        "{json}"
    );
}

#[test]
fn canon_gate_check_verdicts_are_byte_identical_with_and_without_a_prior_plan_import() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_evidence(&dir.path().join(".canon/ledger"), "unrelated-change#1");
    write_change_dir(
        &changes_root(dir.path()),
        "add-widget",
        "Adds a widget.",
        &["- [x] 1.1 wire it — ✅ done", "- [ ] 1.2 ship it"],
    );

    let before = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert!(before.status.success(), "stderr: {}", stderr(&before));
    let before_text = stdout(&before);

    let ingest = run_canon(&["ingest-plans"], dir.path());
    assert!(ingest.status.success(), "stderr: {}", stderr(&ingest));

    let after = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert!(after.status.success(), "stderr: {}", stderr(&after));
    let after_text = stdout(&after);

    assert_eq!(
        before_text, after_text,
        "canon gate check verdicts must be byte-identical with and without a prior `canon ingest plans` run"
    );
}

// ── s18 `loud-plan-import-diagnostics` (B1) ──

/// A change dir holding tasks and no `brief.md` under canon's own source: the construct the importer cannot read.
fn write_unbriefed_change(repo: &Path, change_id: &str) {
    let dir = changes_root(repo).join(change_id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("tasks.md"),
        "## 1. Work\n\n- [x] 1.1 wire it — ✅ done\n",
    )
    .unwrap();
}

#[test]
fn a_change_dir_with_no_brief_exits_non_zero_with_a_named_diagnostic() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_unbriefed_change(dir.path(), "widget-feature");

    // s23 durable-import-diagnostics: a malformed-only pass must stay
    // loud on EVERY run against the same unfixed tree, not just run
    // #1 -- the cursor is never written for a wholly-unproductive
    // pass, so `source_unchanged` has nothing to compare against and
    // the full parse + diagnostic path re-runs from scratch each time.
    for run_number in 1..=3 {
        let output = run_canon(&["ingest-plans", "--json"], dir.path());
        assert!(
            !output.status.success(),
            "run #{run_number}: a change with no brief must exit non-zero, never a silent 0"
        );

        let failure: Value = serde_json::from_slice(&output.stdout)
            .expect("--json failure prints one JSON document");
        assert_eq!(failure["ok"], false, "run #{run_number}: {failure}");
        assert_eq!(
            failure["error"]["code"], "INGEST_SOURCE_INVALID",
            "run #{run_number}: {failure}"
        );
        assert_eq!(
            stderr(&output),
            "",
            "run #{run_number}: --json writes nothing to stderr"
        );
        assert!(
            failure.get("data").is_none(),
            "run #{run_number}: a refusal carries no data: {failure}"
        );
        assert_eq!(
            output.status.code(),
            Some(2),
            "run #{run_number}: {failure}"
        );
        let message = failure["error"]["message"]
            .as_str()
            .expect("the refusal names the malformed construct");
        assert!(
            message.contains("missing-brief-md") && message.contains("widget-feature"),
            "run #{run_number}: the flagged change and construct are named: {message}"
        );
        assert!(
            failure["error"].get("details").is_none(),
            "run #{run_number}: one cause is the error itself, no details: {failure}"
        );
        assert!(
            !dir.path().join(".canon/ledger/kind=change").exists(),
            "run #{run_number}: nothing was persisted, so a malformed-only source is never skipped and no cursor advanced"
        );
    }
}

#[test]
fn a_malformed_only_source_becomes_quiet_once_the_brief_is_written() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_unbriefed_change(dir.path(), "widget-feature");

    // Run #1: malformed-only, zero-persisted, loud, no cursor written (s23).
    let first = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        !first.status.success(),
        "run #1 must fail loud: stdout={}",
        stdout(&first)
    );
    assert_eq!(first.status.code(), Some(2), "run #1: {}", stdout(&first));
    let first_json: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(
        first_json["error"]["code"], "INGEST_SOURCE_INVALID",
        "{first_json}"
    );
    assert!(first_json.get("data").is_none(), "{first_json}");
    assert!(
        !dir.path().join(".canon/ledger/kind=change").exists(),
        "run #1 persists nothing and writes no cursor"
    );

    // Fix: the change gets the brief.md it lacked -- the SAME source/cursor
    // id run #1's withheld cursor never wrote to.
    std::fs::write(
        changes_root(dir.path()).join("widget-feature/brief.md"),
        "## Why\n\nFixed at last.\n\n## What Changes\n\n- does the thing\n",
    )
    .unwrap();

    // Run #2: a normal fully-durable pass -- real records persist, a
    // cursor is finally earned, no manual reset step needed.
    let second = ingest_json(dir.path(), &[]);
    assert_eq!(second["changesPersisted"], 1, "{second}");
    assert_eq!(second["tasksPersisted"], 1, "{second}");
    assert_eq!(second["sources"][0]["skippedUnchanged"], false, "{second}");
    assert_eq!(
        second["sources"][0]["cursorAdvanced"], true,
        "a clean pass must finally earn a cursor: {second}"
    );

    // Run #3: the fixed tree is now unchanged -- quiet, exit 0.
    let third_output = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        third_output.status.success(),
        "run #3 must be a quiet no-op once fixed: stderr={}",
        stderr(&third_output)
    );
    assert!(
        warnings_of(&third_output).is_empty(),
        "a clean pass carries no meta.warnings: {}",
        stdout(&third_output)
    );
    let third = data_of(&stdout(&third_output));
    assert_eq!(third["sources"][0]["skippedUnchanged"], true, "{third}");
    assert_eq!(third["changesPersisted"], 0, "{third}");
}

#[test]
fn a_legitimately_empty_source_stays_a_clean_silent_no_op() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    // A well-formed, genuinely empty source: `.canon/changes` exists
    // but has zero change dirs yet -- `malformed == 0`.
    std::fs::create_dir_all(changes_root(dir.path())).unwrap();

    let first_output = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        first_output.status.success(),
        "a legitimately empty source must stay a clean 0-exit no-op: stderr={}",
        stderr(&first_output)
    );
    assert!(
        warnings_of(&first_output).is_empty(),
        "a clean pass carries no meta.warnings: {}",
        stdout(&first_output)
    );
    let first = data_of(&stdout(&first_output));
    assert_eq!(
        first["sources"][0]["cursorAdvanced"], true,
        "a genuinely empty, well-formed source must still earn a cursor (s23 targets `malformed > 0`, never `changes_parsed == 0` alone): {first}"
    );

    // Run #2: unchanged and still empty -- must be a silent skip, not
    // a re-scan on every run (s23's exclusion is scoped to `malformed
    // > 0`, never a bare empty source).
    let second_output = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        second_output.status.success(),
        "run #2 must stay a clean 0-exit no-op: stderr={}",
        stderr(&second_output)
    );
    assert!(
        warnings_of(&second_output).is_empty(),
        "a clean pass carries no meta.warnings: {}",
        stdout(&second_output)
    );
    let second = data_of(&stdout(&second_output));
    assert_eq!(second["sources"][0]["skippedUnchanged"], true, "{second}");
}

#[test]
fn a_source_with_some_malformed_dirs_but_at_least_one_persisted_record_stays_clean() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_change_dir(
        &changes_root(dir.path()),
        "add-widget",
        "Adds a widget.",
        &["- [x] 1.1 wire it — ✅ done"],
    );
    // A sibling malformed dir (basename fails ChangeId's grammar) sits
    // alongside the well-formed one -- a partial success, not the
    // targeted near-miss.
    std::fs::create_dir_all(changes_root(dir.path()).join("Bad_Slug!")).unwrap();
    std::fs::write(
        changes_root(dir.path()).join("Bad_Slug!/brief.md"),
        "## Why\n\nirrelevant\n",
    )
    .unwrap();

    let first_output = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        first_output.status.success(),
        "a source with SOME malformed dirs but at least one persisted record must stay clean: stderr={}",
        stderr(&first_output)
    );
    assert!(
        warnings_of(&first_output).is_empty(),
        "a clean pass carries no meta.warnings: {}",
        stdout(&first_output)
    );
    let first = data_of(&stdout(&first_output));
    assert_eq!(
        first["sources"][0]["cursorAdvanced"], true,
        "partial success must still advance its cursor -- s23 does not widen the exclusion to ANY malformed entry: {first}"
    );

    // Run #2: unchanged partial-success source -- s23's exclusion must
    // NOT widen to "any malformed entry blocks the cursor" -- the
    // cursor written on run #1 gates the whole re-scan away.
    let second_output = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        second_output.status.success(),
        "run #2 must stay a clean, silent no-op: stderr={}",
        stderr(&second_output)
    );
    assert!(
        warnings_of(&second_output).is_empty(),
        "a clean pass carries no meta.warnings: {}",
        stdout(&second_output)
    );
    let second = data_of(&stdout(&second_output));
    assert_eq!(second["sources"][0]["skippedUnchanged"], true, "{second}");
    assert_eq!(second["changesPersisted"], 0, "{second}");
}

#[test]
fn one_flagged_source_among_several_makes_the_whole_pass_non_zero() {
    let dir = tempfile::tempdir().unwrap();
    // canon's own source holds the flagged change (no brief); the
    // configured `superpowers` source is well-formed.
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - dialect: superpowers\n      root: good\n",
    );
    write_plan_doc(
        &dir.path().join("good"),
        "add-widget.md",
        "Adds a widget.",
        &[("Task 1: Wire it", &["- [x] wire it"])],
    );
    write_unbriefed_change(dir.path(), "widget-feature");

    let output = run_canon(&["ingest-plans", "--json"], dir.path());
    assert!(
        !output.status.success(),
        "one flagged source among several must make the whole pass non-zero"
    );

    assert_eq!(output.status.code(), Some(2), "{}", stdout(&output));
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["error"]["code"], "INGEST_SOURCE_INVALID", "{doc}");
    assert!(doc.get("data").is_none(), "{doc}");
    assert!(
        doc["error"]["message"]
            .as_str()
            .unwrap()
            .contains("widget-feature"),
        "the flagged source is named: {doc}"
    );
    assert!(
        !dir.path().join(".canon/ledger/kind=change").exists(),
        "the well-formed source's records are not persisted either: the run writes nothing"
    );
    assert!(
        !dir.path().join(".canon/ledger/kind=task").exists(),
        "{doc}"
    );
}

/// ingest.plans.11 (0.17 D2): canon's own `.canon/changes` is read with
/// no `plans:` entry, ahead of the configured sources: it owns a change id
/// an external source also carries, a pointer brief (a `brief.md` with a
/// `Source:` line) is not a change, and its records carry canon's own
/// provenance.
#[test]
fn ingest_plans_11_canon_changes_are_read_first_with_no_plans_entry() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - { dialect: superpowers, root: plans }\n",
    );
    let own = changes_root(dir.path()).join("shared");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("brief.md"), "## Why\n\nCanon's own.\n").unwrap();
    std::fs::write(own.join("tasks.md"), "- [ ] 1 Own task\n").unwrap();
    let pointer = changes_root(dir.path()).join("ext-only");
    std::fs::create_dir_all(&pointer).unwrap();
    std::fs::write(
        pointer.join("brief.md"),
        "Source: plans/ext-only.md\n\nApproved: ana 2026-10-12 — \"go\"\n",
    )
    .unwrap();
    write_plan_doc(
        &dir.path().join("plans"),
        "shared.md",
        "The external copy.",
        &[("Task 1: External task", &["- [ ] step"])],
    );
    write_plan_doc(
        &dir.path().join("plans"),
        "ext-only.md",
        "External only.",
        &[("Task 1: Ext task", &["- [ ] step"])],
    );

    let payload = ingest_json(dir.path(), &[]);
    let sources = payload["sources"].as_array().unwrap();
    assert_eq!(sources[0]["dialect"], "canon", "{payload}");
    assert_eq!(
        sources[0]["changesParsed"], 1,
        "the pointer brief is not a change: {payload}"
    );
    assert_eq!(sources[1]["dialect"], "superpowers");
    assert_eq!(
        sources[1]["duplicateChangeId"], 1,
        "canon's own source owns `shared`: {payload}"
    );

    let out = run_canon(&["query", "--kind", "change", "--json"], dir.path());
    let records = query_data(&stdout(&out));
    let records = records["records"].as_array().unwrap();
    let find = |id: &str| {
        records
            .iter()
            .find(|c| c["change_id"] == id)
            .unwrap_or_else(|| panic!("{id} missing: {records:?}"))
    };
    assert_eq!(find("shared")["summary"], "Canon's own.");
    assert_eq!(
        find("shared")["actor"]["agent_id"],
        "canon-plan-import-canon"
    );
    assert_eq!(
        find("ext-only")["actor"]["agent_id"],
        "canon-plan-import-superpowers"
    );
}

/// ingest.removal.15 (F2 failure path): a plans source that holds no readable change (a change dir with no brief) is refused as in 0.38: exit 2,
/// `INGEST_SOURCE_INVALID`, no data, no record and no plan cursor file.
#[test]
fn ingest_removal_15_a_source_with_no_readable_change_is_refused_and_writes_no_record_and_no_cursor_file()
 {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    write_unbriefed_change(dir.path(), "widget-feature");
    let out = run_canon(&["ingest-plans", "--json"], dir.path());
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(body["error"]["code"], "INGEST_SOURCE_INVALID", "{body}");
    assert!(body.get("data").is_none(), "{body}");
    assert!(
        !dir.path().join(".canon/ledger/kind=change").exists()
            && !dir.path().join(".canon/ledger/kind=task").exists(),
        "no record is written"
    );
    let cursors = dir.path().join(".canon/ingest/cursors");
    let plan_cursors = std::fs::read_dir(&cursors).map_or(0, |rd| {
        rd.flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("plan-"))
            .count()
    });
    assert_eq!(plan_cursors, 0, "no plan cursor file exists");
}

// ── a brief's Source line (0.69, #451) ──

/// `canon.yaml` with no plan source, and the subject `s`.
fn repo_with_subject() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path(), "storage:\n  mode: local\n  attachments: git\n");
    let out = run_canon(
        &[
            "subjects", "create", "--id", "s", "--domain", "d", "--title", "S",
        ],
        dir.path(),
    );
    assert!(out.status.success(), "{}", stderr(&out));
    dir
}

/// A feature brief of `change` with the line `Source: <source>`.
fn write_sourced_brief(repo: &Path, change: &str, source: &str) {
    let dir = changes_root(repo).join(change);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("brief.md"),
        format!("# Drafts\n\nSource: {source}\n\n## Intent\n\nKeep drafts.\n"),
    )
    .unwrap();
}

fn adopt(repo: &Path, change: &str) -> Output {
    run_canon(
        &["subjects", "adopt", "s", "--change", change, "--json"],
        repo,
    )
}

/// The `error` of an adoption refused with `CHANGE_NOT_FOUND`.
fn refused_adoption(repo: &Path, change: &str) -> Value {
    let out = adopt(repo, change);
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    let body: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(body["error"]["code"], "CHANGE_NOT_FOUND", "{body}");
    body["error"].clone()
}

/// ingest.plans.15: a `Source:` line that is a sentence leaves the brief canon's own: it is ingested and adopted.
#[test]
fn ingest_plans_15_a_brief_with_a_prose_source_line_is_ingested_and_adopted() {
    let dir = repo_with_subject();
    write_sourced_brief(dir.path(), "demo", "a note in our tracker");

    let payload = ingest_json(dir.path(), &[]);
    assert_eq!(payload["changesPersisted"], 1, "{payload}");
    assert!(payload.get("leftToExternalPlans").is_none(), "{payload}");
    let out = adopt(dir.path(), "demo");
    assert!(out.status.success(), "{}", stdout(&out));
}

/// ingest.plans.16: a brief that points at a plan is left to it and named, on a pass that skips the unchanged source too, and
/// the step the refused adoption names imports the change from the plan.
#[test]
fn ingest_plans_16_a_pointer_brief_is_left_to_its_plan_and_named() {
    let dir = repo_with_subject();
    write_plan_doc(
        &dir.path().join("plans"),
        "ext.md",
        "External.",
        &[("Task 1: Ext task", &["- [ ] step"])],
    );
    write_sourced_brief(dir.path(), "ext", "plans/ext.md");
    let left = serde_json::json!([{
        "change": "ext", "brief": ".canon/changes/ext/brief.md", "plan": "plans/ext.md", "planExists": true
    }]);

    for skipped in [false, true] {
        let payload = ingest_json(dir.path(), &[]);
        assert_eq!(
            payload["sources"][0]["skippedUnchanged"], skipped,
            "{payload}"
        );
        assert_eq!(payload["changesPersisted"], 0, "{payload}");
        assert_eq!(payload["leftToExternalPlans"], left, "{payload}");
    }
    let text = stdout(&run_canon(&["ingest-plans"], dir.path()));
    assert!(
        text.contains(".canon/changes/ext/brief.md points at plans/ext.md"),
        "{text}"
    );

    let error = refused_adoption(dir.path(), "ext");
    assert!(error.to_string().contains("plans/ext.md"), "{error}");
    assert!(error.to_string().contains("plans.sources"), "{error}");
    write_canon_yaml(
        dir.path(),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources:\n    - { dialect: superpowers, root: plans }\n",
    );
    ingest_json(dir.path(), &[]);
    let out = adopt(dir.path(), "ext");
    assert!(out.status.success(), "{}", stdout(&out));
}

/// ingest.plans.17: a pointer whose plan is not there does not become a change of its own and does not vanish: it is named
/// as missing, and the refused adoption says how to get the change.
#[test]
fn ingest_plans_17_a_pointer_to_a_missing_plan_is_named_and_the_adoption_says_how_on() {
    let dir = repo_with_subject();
    write_sourced_brief(dir.path(), "demo", "plans/gone.md");

    let payload = ingest_json(dir.path(), &[]);
    assert_eq!(payload["changesPersisted"], 0, "{payload}");
    assert_eq!(
        payload["leftToExternalPlans"][0]["planExists"], false,
        "{payload}"
    );
    let text = stdout(&run_canon(&["ingest-plans"], dir.path()));
    assert!(text.contains("where nothing is"), "{text}");

    let error = refused_adoption(dir.path(), "demo");
    assert!(error.to_string().contains("plans/gone.md"), "{error}");
    assert!(error.to_string().contains("as a sentence"), "{error}");
    write_sourced_brief(dir.path(), "demo", "the plan we dropped, kept here");
    ingest_json(dir.path(), &[]);
    let out = adopt(dir.path(), "demo");
    assert!(out.status.success(), "{}", stdout(&out));
}

/// ingest.plans.18: an adoption before the import is refused, and the step it names gets the change.
#[test]
fn ingest_plans_18_an_adoption_before_the_import_names_a_step_that_works() {
    let dir = repo_with_subject();
    write_sourced_brief(dir.path(), "demo", "a note in our tracker");

    let error = refused_adoption(dir.path(), "demo");
    assert!(error.to_string().contains("canon ingest-plans"), "{error}");
    ingest_json(dir.path(), &[]);
    let out = adopt(dir.path(), "demo");
    assert!(out.status.success(), "{}", stdout(&out));
}
