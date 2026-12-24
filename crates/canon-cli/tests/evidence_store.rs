//! 0.14 D4/D5 through the real binary: bound evidence stays provable
//! (the artifact store, `canon artifacts store`, the gate's re-hash), and
//! evidence is not shaped by tasks (scenario-only summaries, repeatable
//! report cases, aggregated task rows, task status in the record store,
//! and one task+scenario record answering both joins).

#[path = "support/hermetic.rs"]
mod hermetic;
mod support;
use std::path::Path;
use std::process::{Command, Output};

use sha2::{Digest, Sha256};

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    out
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn blob(repo: &Path, bytes: &[u8]) -> std::path::PathBuf {
    repo.join(".canon/artifacts/sha256").join(sha(bytes))
}

/// `git init` + `canon init --no-policy` + one scenario, synced. These
/// tests pin the artifact store and cell keying, so they opt out of the
/// starter policy (0.14 D2) whose require_review would gate their
/// status moves; a test that needs a policy writes its own. With `plan`,
/// the repo also gets change `cats` with one open task in canon's own
/// `.canon/changes/`, read with no `plans:` entry.
fn setup(plan: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(repo)
        .status()
        .unwrap()
        .success());
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    commit_all(repo);
    if plan {
        let change = repo.join(".canon/changes/cats");
        std::fs::create_dir_all(&change).unwrap();
        std::fs::write(
            change.join("brief.md"),
            "# cats\n\n## Why\n\nA cat-themed run.\n",
        )
        .unwrap();
        std::fs::write(
            change.join("tasks.md"),
            "## 1. Run\n\n- [ ] 1 Ship the run\n",
        )
        .unwrap();
    }
    dir
}

fn scenario(repo: &Path, id: &str, subject: Option<&str>) {
    let mut args = vec![
        "scenarios",
        "create",
        "--id",
        id,
        "--title",
        "A run ends at zero health",
        "--case",
        "failure",
    ];
    if let Some(subject) = subject {
        args.extend(["--subject", subject]);
    }
    ok(repo, &args);
    ok(repo, &["inventory", "sync"]);
}

/// Record the human's approval of `subject`'s brief, which `verifying →
/// shipped` requires (0.16 D1): a change adopted into it whose
/// `.canon/changes/<change>/brief.md` carries an `Approved:` line.
fn approve_brief(repo: &Path, subject: &str) {
    let change = format!("c-{subject}");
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
            &change,
            "--subject",
            subject,
            "--title",
            "The brief",
        ],
    );
    let brief = repo.join(".canon/changes").join(&change).join("brief.md");
    let brief_text =
        "# The brief\n\n## Why\n\nThe brief.\n\nApproved: Journey 2026-10-12 — \"승인\"\n";
    std::fs::write(brief, brief_text).unwrap();
    support::seed_approved_change_state(repo, &change, brief_text);
}

fn attest(repo: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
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
    ];
    args.extend_from_slice(extra);
    let out = canon(repo, &args);
    if out.status.success() {
        ok(repo, &["gate", "promote"]);
    }
    out
}

fn committed_records(repo: &Path) -> Vec<serde_json::Value> {
    let dir = repo.join(".canon/ledger/kind=evidence");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map_or_default(|d| d.filter_map(Result::ok).map(|e| e.path()).collect());
    paths.sort();
    paths
        .iter()
        .map(|p| serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap())
        .collect()
}

/// Dogfood F9: a smoke script rewrote `reports/smoke.json` after it was
/// bound, and the gate stayed clean on bytes nobody could produce. Now
/// the bound bytes are stored, so a rewrite costs nothing; when the
/// stored blob is lost too, the record is `stale-evidence`.
#[test]
fn a_stored_blob_keeps_a_rewritten_report_provable_and_a_lost_one_is_stale_evidence() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    let v1 = br#"{"at":"2026-10-10T14:00:00Z","checks":16}"#;
    std::fs::write(repo.join("reports/smoke.json"), v1).unwrap();

    let added = attest(repo, &["--artifact", "reports/smoke.json"]);
    assert!(added.status.success(), "{}", text(&added));
    assert!(
        text(&added).contains(".canon/artifacts/sha256/"),
        "the add names the store: {}",
        text(&added)
    );
    assert_eq!(
        std::fs::read(blob(repo, v1)).unwrap(),
        v1,
        "the bound bytes are stored under their digest"
    );

    // The smoke script runs again: the working tree changes, the gate
    // still proves the record from the store.
    std::fs::write(
        repo.join("reports/smoke.json"),
        br#"{"at":"2026-10-10T14:30:00Z","checks":16}"#,
    )
    .unwrap();
    let clean = canon(repo, &["gate", "check"]);
    assert!(clean.status.success(), "{}", text(&clean));
    assert!(
        !text(&clean).contains("stale-evidence") && !text(&clean).contains("unstored"),
        "{}",
        text(&clean)
    );

    // The blob is lost as well: the bytes are gone.
    std::fs::remove_file(blob(repo, v1)).unwrap();
    let v3 = br#"{"at":"2026-10-10T15:00:00Z","checks":15}"#;
    std::fs::write(repo.join("reports/smoke.json"), v3).unwrap();
    let stale = canon(repo, &["gate", "check"]);
    assert_eq!(stale.status.code(), Some(1), "{}", text(&stale));
    let out = text(&stale);
    assert!(
        out.contains("stale-evidence game.run.01") && out.contains("`reports/smoke.json`"),
        "{out}"
    );
    assert!(
        out.contains(&sha(v1)[..8]) && out.contains(&sha(v3)[..8]),
        "names the path and both digests: {out}"
    );
}

/// gate.check.24: a stored blob whose bytes were changed while the
/// working-tree report still matches is `stale-evidence` naming the blob's
/// actual digest.
#[test]
fn gate_check_24_an_altered_stored_blob_is_stale_evidence_naming_the_blobs_actual_digest() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    let v1 = br#"{"at":"2026-10-10T14:00:00Z","checks":16}"#;
    std::fs::write(repo.join("reports/smoke.json"), v1).unwrap();
    let added = attest(repo, &["--artifact", "reports/smoke.json"]);
    assert!(added.status.success(), "{}", text(&added));
    commit_all(repo);
    assert!(canon(repo, &["gate", "check"]).status.success());

    let tampered = b"someone else's bytes";
    std::fs::write(blob(repo, v1), tampered).unwrap();
    let gate = canon(repo, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(1), "{}", text(&gate));
    let out = text(&gate);
    let line = out
        .lines()
        .find(|l| l.contains("stale-evidence game.run.01"))
        .unwrap_or_else(|| panic!("no stale-evidence line:\n{out}"));
    assert!(
        line.contains(&sha(tampered)[..8]),
        "names the blob's actual digest: {line}"
    );
}

/// A record written before the store existed (0.11–0.13) is proven
/// from the working tree, with an advisory; `canon artifacts store`
/// stores its bytes and the advisory goes away.
#[test]
fn an_unstored_binding_is_an_advisory_until_canon_evidence_vault_stores_it() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    let bytes = b"<testsuite><testcase name=\"game.run.01 ends the run\"/></testsuite>";
    std::fs::write(repo.join("reports/junit.xml"), bytes).unwrap();
    assert!(attest(repo, &["--report", "junit:reports/junit.xml"])
        .status
        .success());
    std::fs::remove_dir_all(repo.join(".canon/artifacts")).unwrap();

    let advisory = canon(repo, &["gate", "check"]);
    assert!(advisory.status.success(), "{}", text(&advisory));
    assert!(
        text(&advisory).contains("canon artifacts store")
            && text(&advisory).contains("unstored game.run.01 reports/junit.xml"),
        "{}",
        text(&advisory)
    );

    ok(repo, &["artifacts", "store"]);
    assert_eq!(std::fs::read(blob(repo, bytes)).unwrap(), bytes);
    let quiet = canon(repo, &["gate", "check"]);
    assert!(
        quiet.status.success() && !text(&quiet).contains("unstored"),
        "{}",
        text(&quiet)
    );
    ok(repo, &["artifacts", "store"]);
}

#[test]
fn evidence_add_refuses_a_bound_file_over_the_size_limit_and_names_the_override() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    let big = vec![b'x'; 1024 * 1024 + 1];
    std::fs::write(repo.join("trace.bin"), &big).unwrap();

    let refused = attest(
        repo,
        &["--artifact", "trace.bin", "--max-artifact-mib", "1"],
    );
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert!(
        text(&refused).contains("--max-artifact-mib"),
        "{}",
        text(&refused)
    );
    assert!(
        committed_records(repo).is_empty() && !repo.join(".canon/artifacts").exists(),
        "a refused add writes nothing"
    );
    let staged = repo.join(".canon/ledger/_staging");
    assert!(
        !staged.exists() || std::fs::read_dir(&staged).unwrap().next().is_none(),
        "a refused add stages nothing"
    );

    let raised = attest(
        repo,
        &["--artifact", "trace.bin", "--max-artifact-mib", "2"],
    );
    assert!(raised.status.success(), "{}", text(&raised));
    assert!(blob(repo, &big).exists());
}

/// `canon init` must never ignore the store: the bytes are authored
/// evidence, committed with the ledger.
#[test]
fn canon_init_never_gitignores_the_artifact_store() {
    let dir = setup(false);
    let ignored = Command::new("git")
        .args(["check-ignore", "-q", ".canon/artifacts/sha256/0000"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    assert_eq!(
        ignored.code(),
        Some(1),
        "`.canon/artifacts/` must be tracked"
    );
}

/// Dogfood F8: a summary on scenario-only evidence was refused, so the
/// agent invented a scenario→task mapping to keep its notes.
#[test]
fn a_summary_is_kept_on_scenario_only_evidence_and_still_scanned_for_fabrication() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    let added = attest(
        repo,
        &["--summary", "3 vitest cases and 1 smoke check passed"],
    );
    assert!(added.status.success(), "{}", text(&added));
    assert_eq!(
        committed_records(repo)[0]["evidence_note"]["summary"],
        "3 vitest cases and 1 smoke check passed"
    );

    let fabricated = attest(repo, &["--summary", "TBD after the review"]);
    assert_eq!(fabricated.status.code(), Some(2), "{}", text(&fabricated));
    assert!(
        text(&fabricated).contains("fabricated-evidence game.run.01"),
        "{}",
        text(&fabricated)
    );
}

/// evidence.add.90 (0.18 D5, #32, FINDINGS-3 H6): a marker inside a path,
/// a file name, a URL or a longer word is no fabrication marker, so the
/// eval's `pack.json/atlas` summary is kept; the same marker standing on
/// its own is still refused.
#[test]
fn evidence_add_90_a_marker_inside_a_path_a_file_name_a_url_or_a_longer_word_is_not_a_fabrication_marker(
) {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    let summary = "error screen names pack.json/atlas JSON as unreadable; notes in tbd_notes.md and https://example.com/tbd";
    let added = attest(repo, &["--summary", summary]);
    assert!(added.status.success(), "{}", text(&added));
    assert_eq!(
        committed_records(repo)[0]["evidence_note"]["summary"],
        summary
    );

    let standalone = attest(repo, &["--summary", "atlas check: n/a"]);
    assert_eq!(standalone.status.code(), Some(2), "{}", text(&standalone));
    assert!(
        text(&standalone).contains("EVIDENCE_NOTE_INVALID"),
        "{}",
        text(&standalone)
    );
    assert_eq!(
        committed_records(repo).len(),
        1,
        "a refused add writes nothing"
    );
}

/// evidence.add.91 (0.18 D5, #32): a fabrication marker is refused the
/// way every other gate-red refusal of `evidence add` is — one line per
/// finding, exit 2, nothing staged or committed.
#[test]
fn a_fabrication_marker_refusal_exits_2_and_writes_nothing() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    let refused = attest(
        repo,
        &[
            "--summary",
            "TBD after the review",
            "--command-result",
            "n/a",
        ],
    );
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    let stderr = String::from_utf8_lossy(&refused.stderr).into_owned();
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines.len(),
        3,
        "one line per finding, then the hint: {stderr}"
    );
    assert!(
        lines[0].starts_with("canon: EVIDENCE_NOTE_INVALID: fabricated-evidence game.run.01")
            && lines[1].starts_with("fabricated-evidence game.run.01")
            && lines[2].starts_with("  hint: "),
        "{stderr}"
    );
    assert!(
        lines[0].contains("summary")
            && lines[0].contains("\"tbd\"")
            && lines[1].contains("command_result")
            && lines[1].contains("\"n/a\""),
        "{stderr}"
    );
    assert!(
        committed_records(repo).is_empty(),
        "a refused add writes nothing"
    );
    let staged = repo.join(".canon/ledger/_staging/kind=evidence");
    assert!(
        std::fs::read_dir(&staged).map_or(true, |mut entries| entries.next().is_none()),
        "a refused add stages nothing"
    );
}

/// Dogfood F15: one `--report-case` hid the other cases for the same
/// scenario. Every case carrying the id is bound, named cases are added,
/// and a failed one refuses `faithful`.
#[test]
fn every_report_case_carrying_the_scenario_id_is_bound_and_any_failure_refuses_faithful() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(
        repo.join("reports/junit.xml"),
        r#"<testsuite><testcase name="game.run.01: hp hits zero"/><testcase name="game.run.01: result screen shows"/><testcase name="hud_survives_restart"/></testsuite>"#,
    )
    .unwrap();
    let added = attest(
        repo,
        &[
            "--report",
            "junit:reports/junit.xml",
            "--report-case",
            "hud_survives_restart",
        ],
    );
    assert!(added.status.success(), "{}", text(&added));
    let bound: Vec<(String, String)> = committed_records(repo)[0]["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["case"].as_str().unwrap().to_string(),
                a["outcome"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        bound,
        [
            (
                "game.run.01: hp hits zero".to_string(),
                "passed".to_string()
            ),
            (
                "game.run.01: result screen shows".to_string(),
                "passed".to_string()
            ),
            ("hud_survives_restart".to_string(), "passed".to_string()),
        ],
        "every bound case is recorded with its own outcome"
    );

    std::fs::write(
        repo.join("reports/junit.xml"),
        r#"<testsuite><testcase name="game.run.01: hp hits zero"/><testcase name="game.run.01: result screen shows"><failure/></testcase><testcase name="hud_survives_restart"/></testsuite>"#,
    )
    .unwrap();
    let refused = attest(
        repo,
        &[
            "--report",
            "junit:reports/junit.xml",
            "--report-case",
            "hud_survives_restart",
            "--verification",
            "faithful",
        ],
    );
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert!(
        text(&refused).contains("EVIDENCE_REPORT_CONFLICT")
            && text(&refused).contains("`game.run.01: result screen shows`"),
        "{}",
        text(&refused)
    );
    assert_eq!(
        committed_records(repo).len(),
        1,
        "a refused faithful claim stages nothing"
    );

    // An honest divergent verdict over the same report records each
    // case's own outcome: the failed one as failed, the rest as passed.
    let honest = attest(
        repo,
        &[
            "--report",
            "junit:reports/junit.xml",
            "--report-case",
            "hud_survives_restart",
            "--verification",
            "divergent",
        ],
    );
    assert!(honest.status.success(), "{}", text(&honest));
    let records = committed_records(repo);
    let divergent = records
        .iter()
        .find(|r| r["verification"] == "divergent")
        .expect("the divergent record is committed");
    let outcomes: Vec<(&str, &str)> = divergent["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["case"].as_str().unwrap(), a["outcome"].as_str().unwrap()))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("game.run.01: hp hits zero", "passed"),
            ("game.run.01: result screen shows", "failed"),
            ("hud_survives_restart", "passed")
        ]
    );
}

/// 0.14 acceptance rerun G7: report cases bound by substring, so a
/// failing case for `game.run.02` that mentions `game.run.01` refused a
/// faithful `game.run.01` record. A case binds only to its own leading
/// scenario id; `--report-case` still binds any case by name.
#[test]
fn a_case_that_mentions_another_scenario_id_binds_only_to_its_own() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(
        repo.join("reports/junit.xml"),
        r#"<testsuite><testcase name="game.run.01: hp hits zero"/><testcase name="game.run.02: restarting resets hp as in game.run.01"><failure/></testcase></testsuite>"#,
    )
    .unwrap();
    let added = attest(repo, &["--report", "junit:reports/junit.xml"]);
    assert!(
        added.status.success(),
        "the failed .02 case is not .01's: {}",
        text(&added)
    );
    let cases: Vec<String> = committed_records(repo)[0]["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["case"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(cases, ["game.run.01: hp hits zero"]);

    let named = attest(
        repo,
        &[
            "--report",
            "junit:reports/junit.xml",
            "--report-case",
            "game.run.02: restarting resets hp as in game.run.01",
            "--verification",
            "faithful",
        ],
    );
    assert_eq!(
        named.status.code(),
        Some(2),
        "a case named with --report-case is bound, and its failure refuses faithful: {}",
        text(&named)
    );
}

fn task_records(repo: &Path) -> serde_json::Value {
    let out = ok(repo, &["query", "--kind", "task", "--json"]);
    serde_json::from_slice(&out.stdout).unwrap()
}

/// Dogfood F8/F14: the flipped row named one of nine records, and the
/// record store still said the task was open.
#[test]
fn a_flipped_row_aggregates_every_record_and_the_task_store_agrees() {
    let dir = setup(true);
    let repo = dir.path();
    ok(repo, &["ingest-plans"]);
    assert_eq!(task_records(repo)["data"]["records"][0]["status"], "open");

    for (verdict, summary) in [
        ("faithful", "1 vitest case"),
        ("not-applicable", "9 vitest cases and 2 smoke checks"),
    ] {
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--task",
                "cats#1",
                "--class",
                "test-run",
                "--ref",
                "npm test",
                "--role",
                "implementer",
                "--verification",
                verdict,
                "--summary",
                summary,
            ],
        );
        ok(repo, &["gate", "promote"]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ok(repo, &["tasks", "done", "1", "--parent", "cats"]);
    let tasks = std::fs::read_to_string(repo.join(".canon/changes/cats/tasks.md")).unwrap();
    assert!(
        tasks.contains("- [x] 1 Ship the run")
            && tasks.contains("9 vitest cases and 2 smoke checks"),
        "{tasks}"
    );
    assert_eq!(
        task_records(repo)["data"]["records"][0]["status"],
        "done",
        "`canon query --kind task` agrees with the flipped checkbox"
    );
}

/// Dogfood nyan-omp: every record carried a task AND a scenario key, so
/// the task key shadowed the scenario and `verifying → shipped` saw no
/// verdict. One attestation answers both joins.
#[test]
fn a_task_and_scenario_keyed_record_ships_its_scenario_and_still_flips_its_task() {
    let dir = setup(true);
    let repo = dir.path();
    ok(
        repo,
        &[
            "subjects", "create", "--id", "cat-run", "--domain", "game", "--title", "Cat run",
        ],
    );
    scenario(repo, "game.run.01", Some("cat-run"));
    for state in ["specced", "building", "verifying"] {
        ok(repo, &["subjects", "move", "cat-run", "--to", state]);
    }
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--task",
            "cats#1",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
        ],
    );
    ok(repo, &["gate", "promote"]);

    approve_brief(repo, "cat-run");
    let shipped = canon(repo, &["subjects", "move", "cat-run", "--to", "shipped"]);
    assert!(
        shipped.status.success(),
        "the scenario cell has the record's faithful verdict: {}",
        text(&shipped)
    );
    ok(repo, &["tasks", "done", "1", "--parent", "cats"]);
    assert!(
        std::fs::read_to_string(repo.join(".canon/changes/cats/tasks.md"))
            .unwrap()
            .contains("- [x] 1 Ship the run")
    );
}

/// 0.14 review: the gate judges the same cells the ship gate credits. A
/// task+scenario record missing a policy-required role fails the
/// scenario cell in `canon gate check`, not only the task cell.
#[test]
fn a_task_and_scenario_keyed_record_missing_a_required_role_fails_its_scenario_cell() {
    let dir = setup(true);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    ok(
        repo,
        &[
            "evidence",
            "add",
            "--task",
            "cats#1",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
        ],
    );
    ok(repo, &["gate", "promote"]);
    std::fs::write(
        repo.join(".canon/policy.yaml"),
        "risk_routing:\n  reviewer: true\n",
    )
    .unwrap();

    let red = canon(repo, &["gate", "check"]);
    assert_eq!(red.status.code(), Some(1), "{}", text(&red));
    let out = text(&red);
    for cell in ["cats#1", "game.run.01"] {
        assert!(
            out.contains(&format!("uncovered-cell {cell}")),
            "the {cell} cell is judged: {out}"
        );
    }
}

/// Commit the fixture so revision-taking commands have a commit to bind.
fn commit_all(repo: &std::path::Path) {
    for args in [
        &["config", "user.name", "t"][..],
        &["config", "user.email", "t@example.com"],
        &["add", "-A"],
        &["commit", "-q", "-m", "x"],
    ] {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .status()
            .unwrap()
            .success());
    }
}

/// evidence.add.138 (#411): the stored copy of a JUnit report does not name the machine, the digest on the record is of
/// that copy, and the gate and `artifacts verify` accept it while the file on disk still names it.
#[test]
fn evidence_add_138_a_stored_junit_report_carries_no_hostname_and_verifies() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    let report = "<testsuites><testsuite name=\"run\" hostname=\"runner-7\"><testcase name=\"game_run_01_hostname\"/></testsuite></testsuites>\n";
    let stored =
        b"<testsuites><testsuite name=\"run\"><testcase name=\"game_run_01_hostname\"/></testsuite></testsuites>\n";
    std::fs::write(repo.join("reports/junit.xml"), report).unwrap();

    let added = attest(repo, &["--report", "junit:reports/junit.xml"]);
    assert!(added.status.success(), "{}", text(&added));
    assert_eq!(std::fs::read(blob(repo, stored)).unwrap(), stored);
    assert!(!blob(repo, report.as_bytes()).exists());
    assert_eq!(
        committed_records(repo)[0]["attachments"][0]["sha256"],
        sha(stored).as_str()
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("reports/junit.xml")).unwrap(),
        report,
        "the file on disk is not touched"
    );
    ok(repo, &["artifacts", "verify"]);
    let gate = canon(repo, &["gate", "check"]);
    assert!(
        gate.status.success() && !text(&gate).contains("stale-evidence"),
        "{}",
        text(&gate)
    );
    // Recorded again, it is a repeat of the record that stands.
    let again = attest(repo, &["--report", "junit:reports/junit.xml"]);
    assert!(text(&again).contains("unchanged"), "{}", text(&again));
    assert_eq!(committed_records(repo).len(), 1);

    // The file on disk is no copy of what was stored: with the blob lost, both commands say to record again.
    std::fs::remove_file(blob(repo, stored)).unwrap();
    for command in [["gate", "check"], ["artifacts", "store"]] {
        let said = text(&canon(repo, &command));
        assert!(said.contains("canon evidence add"), "{command:?}: {said}");
    }
}

/// evidence.add.140 (#411): a report that names no machine is not rewritten.
#[test]
fn evidence_add_140_a_report_naming_no_machine_is_stored_byte_for_byte() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    let report =
        "<testsuite  name='run' >\r\n  <testcase name=\"game_run_01 ends\"/>\r\n</testsuite>";
    std::fs::write(repo.join("reports/junit.xml"), report).unwrap();

    let added = attest(repo, &["--report", "junit:reports/junit.xml"]);
    assert!(added.status.success(), "{}", text(&added));
    assert_eq!(
        std::fs::read(blob(repo, report.as_bytes())).unwrap(),
        report.as_bytes()
    );
    assert_eq!(
        committed_records(repo)[0]["attachments"][0]["sha256"],
        sha(report.as_bytes()).as_str()
    );
}

/// evidence.add.141 (#411): `evidence audit` takes a report too, and stores the same copy `evidence add` does.
#[test]
fn evidence_add_141_an_audit_stores_its_report_without_the_machine_name() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(
        repo.join("reports/junit.xml"),
        "<testsuite><testcase name=\"game_run_01 ends\"/></testsuite>",
    )
    .unwrap();
    let added = attest(repo, &["--report", "junit:reports/junit.xml"]);
    assert!(added.status.success(), "{}", text(&added));
    let report =
        "<testsuite hostname=\"runner-7\"><testcase name=\"game_run_01 audited\"/></testsuite>";
    let stored = b"<testsuite><testcase name=\"game_run_01 audited\"/></testsuite>";
    std::fs::write(repo.join("reports/audit.xml"), report).unwrap();

    let digest = "a".repeat(64);
    ok(
        repo,
        &[
            "evidence",
            "audit",
            "game.run.01",
            "--project",
            "root",
            "--ref",
            "npm run smoke",
            "--evaluator",
            "ev",
            "--evaluator-version",
            "1",
            "--evaluator-digest",
            &digest,
            "--audit-result",
            "confirmed",
            "--actor",
            "auditor",
            "--role",
            "reviewer",
            "--session",
            "auditor-session",
            "--report",
            "junit:reports/audit.xml",
        ],
    );
    ok(repo, &["gate", "promote"]);
    assert_eq!(std::fs::read(blob(repo, stored)).unwrap(), stored);
    assert!(!blob(repo, report.as_bytes()).exists());
    let bound: Vec<_> = committed_records(repo)
        .iter()
        .filter(|record| record["attachments"][0]["path"] == "reports/audit.xml")
        .map(|record| record["attachments"][0]["sha256"].clone())
        .collect();
    assert_eq!(bound, [sha(stored)], "the audit's record is of the copy");
}

/// evidence.add.142 (#411): an `--artifact` is stored as it is, so the same report bound both ways keeps the name in
/// that copy, and the command says so.
#[test]
fn evidence_add_142_a_report_bound_as_an_artifact_too_keeps_the_name_there_and_says_so() {
    let dir = setup(false);
    let repo = dir.path();
    scenario(repo, "game.run.01", None);
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    let report =
        "<testsuite hostname=\"runner-7\"><testcase name=\"game_run_01 ends\"/></testsuite>";
    let stored = b"<testsuite><testcase name=\"game_run_01 ends\"/></testsuite>";
    std::fs::write(repo.join("reports/junit.xml"), report).unwrap();

    let both = attest(
        repo,
        &[
            "--report",
            "junit:reports/junit.xml",
            "--artifact",
            "reports/junit.xml",
        ],
    );
    assert!(both.status.success(), "{}", text(&both));
    assert_eq!(std::fs::read(blob(repo, stored)).unwrap(), stored);
    assert_eq!(
        std::fs::read(blob(repo, report.as_bytes())).unwrap(),
        report.as_bytes()
    );
    assert!(
        text(&both).contains("with the name of the machine"),
        "{}",
        text(&both)
    );
}
