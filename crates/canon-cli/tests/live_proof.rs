//! `canon-0-56-live-proof` through the real binary (F1-F3 of the brief): a scenario tagged `@proof:live` (or `@proof:stack`) closes
//! only on evidence recorded with `--proof live` (or `stack`) under `proof-level`, and `canon evidence add`
//! records `--proof` and `--environment`.
//!
//! Each test is named by the id of the scenario it proves (`gate.proof.NN`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
mod support;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

/// What GitHub Actions sets, and what `--from-ci` reads.
const CI_VARIABLES: [&str; 8] = [
    "GITHUB_ACTIONS",
    "GITHUB_RUN_ID",
    "GITHUB_RUN_ATTEMPT",
    "GITHUB_SERVER_URL",
    "GITHUB_REPOSITORY",
    "GITHUB_SHA",
    "GITHUB_WORKFLOW",
    "GITHUB_JOB",
];
const CI_SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const REPORT: &str = "target/ci/junit.xml";
const ENVIRONMENT: &str = "gift-amd64b, serve image sha256:abc";
const REQUIRE: &str = "lint:\n  rules:\n    proof-level: error\n";

// ── The binary ──

fn canon_env(repo: &Path, args: &[&str], env: &[(&str, String)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .env("CANON_ACTOR", "canon")
        .current_dir(repo);
    for name in CI_VARIABLES {
        command.env_remove(name);
    }
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("spawn canon")
}

fn canon(repo: &Path, args: &[&str]) -> Output {
    canon_env(repo, args, &[])
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        stdout(output),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    out
}

fn json_of(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("stdout is not one JSON document ({e}): {}", text(output)))
}

/// The refusal `output` is: its `error` object (`code`, `field`, ...), with the exit code 2.
fn refusal(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(2), "{}", text(output));
    let body = json_of(output);
    assert_eq!(body["ok"], false, "{body}");
    body["error"].clone()
}

fn ci_env() -> Vec<(&'static str, String)> {
    vec![
        ("GITHUB_ACTIONS", "true".into()),
        ("GITHUB_RUN_ID", "7001".into()),
        ("GITHUB_RUN_ATTEMPT", "1".into()),
        ("GITHUB_SERVER_URL", "https://github.com".into()),
        ("GITHUB_REPOSITORY", "acme/game".into()),
        ("GITHUB_SHA", CI_SHA.into()),
        ("GITHUB_WORKFLOW", "test".into()),
        ("GITHUB_JOB", "live-host".into()),
    ]
}

// ── git and files ──

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git must be on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn commit_all(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "x"]);
}

fn write(repo: &Path, path: &str, text: &str) {
    let path = repo.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn files_under(root: &Path, needle: &str) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, needle: &str, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, needle, out);
            } else if path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .contains(needle)
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, needle, &mut out);
    out.sort();
    out
}

fn evidence_files(repo: &Path) -> Vec<PathBuf> {
    files_under(&repo.join(".canon"), "evidence")
}

/// The committed evidence records of `scenario`, oldest first.
fn records(repo: &Path, scenario: &str) -> Vec<Value> {
    let mut all = records::records_below(&repo.join(".canon/ledger/kind=evidence"));
    all.retain(|r| r["scenario_id"] == scenario);
    all.sort_by(|a, b| a["at"].as_str().cmp(&b["at"].as_str()));
    all
}

// ── The repo ──

const IDS: [&str; 2] = ["game.run.01", "game.run.02"];

/// A committed repo with the subject `run` at `verifying` owning `game.run.01` (tagged `proofs[0]`) and `game.run.02` (`proofs[1]`),
/// each `Some(level)` tagged `@proof:<level>` through `canon scenarios create --proof`, under `policy` (none when empty).
fn proof_repo(policy: &str, proofs: [Option<&str>; 2]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    write(repo, ".gitignore", "target/\n");
    write(repo, "src/lib.rs", "pub fn run() {}\n");
    commit_all(repo);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "run", "--domain", "dev", "--title", "A run", "--actor",
            "lead",
        ],
    );
    for step in ["specced", "building", "verifying"] {
        ok(
            repo,
            &["subjects", "move", "run", "--to", step, "--actor", "lead"],
        );
    }
    for (id, proof) in IDS.into_iter().zip(proofs) {
        let mut args = vec![
            "scenarios",
            "create",
            "--id",
            id,
            "--title",
            "A run ends at zero health",
            "--case",
            "failure",
            "--subject",
            "run",
        ];
        if let Some(proof) = proof {
            args.extend(["--proof", proof]);
        }
        ok(repo, &args);
    }
    ok(repo, &["inventory", "sync"]);
    if !policy.is_empty() {
        policy::put(repo, policy);
    }
    dir
}

/// `canon evidence add` for `scenario` with `extra` arguments, as a person.
fn evidence_args<'a>(scenario: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        scenario,
        "--project",
        "root",
        "--class",
        "test-run",
        "--ref",
        "cargo test",
        "--role",
        "implementer",
        "--actor",
        "impl-agent",
    ];
    args.extend_from_slice(extra);
    args
}

fn record(repo: &Path, scenario: &str, extra: &[&str]) {
    ok(repo, &evidence_args(scenario, extra));
}

fn record_live(repo: &Path, scenario: &str) {
    record(
        repo,
        scenario,
        &["--proof", "live", "--environment", ENVIRONMENT],
    );
}

fn gate(repo: &Path) -> Output {
    canon(repo, &["gate", "check"])
}

/// The violation line `gate check` prints for `scenario`, when it prints one.
fn gate_line(repo: &Path, scenario: &str) -> Option<String> {
    text(&gate(repo))
        .lines()
        .find(|l| {
            l.trim_start().starts_with("uncovered-cell") && l.contains(&format!(" {scenario} — "))
        })
        .map(|l| l.trim().to_string())
}

fn approve_brief(repo: &Path) {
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
            "c-run",
            "--subject",
            "run",
            "--title",
            "The brief",
        ],
    );
    let brief_text =
        "# The brief\n\n## Why\n\nThe brief.\n\nApproved: Journey 2026-10-12 — \"승인\"\n";
    write(repo, ".canon/changes/c-run/brief.md", brief_text);
    support::seed_approved_change_state(repo, "c-run", brief_text);
}

fn ship(repo: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "subjects", "move", "run", "--to", "shipped", "--actor", "lead",
    ];
    args.extend_from_slice(extra);
    canon(repo, &args)
}

fn status(repo: &Path) -> Value {
    json_of(&ok(repo, &["status", "--json"]))["data"].clone()
}

fn run_subject(report: &Value) -> Value {
    report["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "run")
        .unwrap()
        .clone()
}

/// `proof-level` among the rules a status report says the policy writes, or null.
fn proof_rule_in(report: &Value) -> Value {
    let rules = report["policy"]["lint"].as_array();
    rules
        .and_then(|rules| rules.iter().find(|line| line["rule"] == "proof-level"))
        .cloned()
        .unwrap_or_default()
}

// ── F1: tagging and the gate ──

/// gate.proof.01 (F1): with `proof-level: error` a verifying subject's `@proof:live` scenario on live evidence passes.
#[test]
fn gate_proof_01_live_evidence_closes_a_live_scenario() {
    let dir = proof_repo(REQUIRE, [Some("live"), None]);
    let repo = dir.path();
    record_live(repo, "game.run.01");
    record(repo, "game.run.02", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(!text(&out).contains("proof-level"), "{}", text(&out));
    assert!(proof_rule_in(&status(repo)).is_object(), "the policy is on");
}

/// gate.proof.02 (F1, failure path): the same scenario whose only evidence is package is `live_proof_missing`, in gate check and status.
#[test]
fn gate_proof_02_package_evidence_leaves_a_live_scenario_open() {
    let dir = proof_repo(REQUIRE, [Some("live"), None]);
    let repo = dir.path();
    record(repo, "game.run.01", &[]);
    record(repo, "game.run.02", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let line = gate_line(repo, "game.run.01")
        .unwrap_or_else(|| panic!("no violation line: {}", text(&out)));
    assert!(
        line.contains("proof-level: live_proof_missing")
            && line.contains("`package`")
            && line.contains("--proof live --environment"),
        "{line}"
    );
    assert!(
        gate_line(repo, "game.run.02").is_none(),
        "a package scenario is not judged: {}",
        text(&out)
    );
    let red = run_subject(&status(repo))["red"].clone();
    assert_eq!(
        red,
        json!(["1 uncovered-cell: live_proof_missing (first: game.run.01)"]),
        "status reads the same decision"
    );
}

/// gate.proof.03 (F1): `scenarios create --proof live` writes the tag and `inventory sync` reads it into the scenario record.
#[test]
fn gate_proof_03_the_scaffold_writes_the_tag_and_sync_reads_it() {
    let dir = proof_repo("", [Some("live"), Some("stack")]);
    let repo = dir.path();
    let feature =
        std::fs::read_to_string(repo.join(".canon/specs/kind=feature/area=game/run.feature"))
            .unwrap();
    assert!(
        feature.contains("  @proof:live\n  @game.run.01\n"),
        "{feature}"
    );
    assert!(
        feature.contains("  @proof:stack\n  @game.run.02\n"),
        "{feature}"
    );
    let scenarios = json_of(&ok(repo, &["query", "--kind", "scenario", "--json"]));
    let proof_of = |id: &str| {
        scenarios["data"]["records"]
            .as_array()
            .unwrap_or_else(|| panic!("{scenarios}"))
            .iter()
            .find(|r| r["scenario_id"] == id)
            .unwrap_or_else(|| panic!("{id} in {scenarios}"))
            .get("proof")
            .cloned()
    };
    assert_eq!(proof_of("game.run.01"), Some(json!("live")));
    assert_eq!(proof_of("game.run.02"), Some(json!("stack")));
}

/// gate.proof.04 (F1, failure path): a proof outside `package|stack|live` is refused at the scaffold and writes nothing; a hand-written bad tag is indexed without a proof, with a diagnostic.
#[test]
fn gate_proof_04_a_proof_outside_the_set_is_refused_at_the_scaffold() {
    let dir = proof_repo("", [None, None]);
    let repo = dir.path();
    let path = repo.join(".canon/specs/kind=feature/area=game/run.feature");
    let before = std::fs::read_to_string(&path).unwrap();
    let out = canon(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "game.run.03",
            "--title",
            "t",
            "--case",
            "failure",
            "--subject",
            "run",
            "--proof",
            "bogus",
            "--json",
        ],
    );
    let error = refusal(&out);
    assert_eq!(error["code"], "INPUT_INVALID", "{error}");
    assert!(
        text(&out).contains("package")
            && text(&out).contains("stack")
            && text(&out).contains("live"),
        "the refusal names the set: {}",
        text(&out)
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        before,
        "nothing is written"
    );

    // A tag written by hand is not refused at sync: it is indexed without a proof (read as package), and sync says so.
    let tagged = before.replacen("  @game.run.01\n", "  @proof:bogus\n  @game.run.01\n", 1);
    std::fs::write(&path, tagged).unwrap();
    let sync = ok(repo, &["inventory", "sync"]);
    assert!(
        text(&sync).contains("@proof:bogus")
            && text(&sync).contains("package|stack|live".replace('|', ", ").as_str()),
        "{}",
        text(&sync)
    );
}

/// gate.proof.05 (F1, failure path): under `proof-level: error` with `shipped` in scope the guard refuses a `live_proof_missing` scenario and `--override-reason` does not waive it.
#[test]
fn gate_proof_05_the_ship_guard_refuses_and_an_override_does_not_waive_it() {
    let dir = proof_repo(REQUIRE, [Some("live"), None]);
    let repo = dir.path();
    record(repo, "game.run.01", &[]);
    record(repo, "game.run.02", &[]);
    approve_brief(repo);
    for extra in [&[][..], &["--override-reason", "the human waived it"][..]] {
        let refused = ship(repo, extra);
        assert_eq!(
            refused.status.code(),
            Some(2),
            "{extra:?}: {}",
            text(&refused)
        );
        assert!(
            text(&refused).contains("uncovered-cell game.run.01")
                && text(&refused).contains("proof-level: live_proof_missing"),
            "{}",
            text(&refused)
        );
    }
    assert_eq!(
        run_subject(&status(repo))["status"],
        "verifying",
        "the subject did not move"
    );

    record_live(repo, "game.run.01");
    let shipped = ship(repo, &[]);
    assert_eq!(shipped.status.code(), Some(0), "{}", text(&shipped));
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));
}

/// gate.proof.06 (F1): a `@proof:stack` scenario on live evidence passes.
#[test]
fn gate_proof_06_live_evidence_also_closes_a_stack_scenario() {
    let dir = proof_repo(REQUIRE, [Some("stack"), None]);
    let repo = dir.path();
    record_live(repo, "game.run.01");
    record(repo, "game.run.02", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));

    // `--proof stack` closes it too.
    let dir = proof_repo(REQUIRE, [Some("stack"), None]);
    let repo = dir.path();
    record(repo, "game.run.01", &["--proof", "stack"]);
    record(repo, "game.run.02", &[]);
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));
}

/// gate.proof.07 (F1, failure path): a `@proof:stack` scenario on package evidence is `stack_proof_missing`.
#[test]
fn gate_proof_07_package_evidence_leaves_a_stack_scenario_open() {
    let dir = proof_repo(REQUIRE, [Some("stack"), None]);
    let repo = dir.path();
    record(repo, "game.run.01", &[]);
    record(repo, "game.run.02", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let line = gate_line(repo, "game.run.01").unwrap_or_else(|| panic!("{}", text(&out)));
    assert!(line.contains("proof-level: stack_proof_missing"), "{line}");
}

// ── F2: recording ──

/// gate.proof.08 (F2): `--proof live --environment` stores both fields; a record with no `--proof` is `package` with no environment.
#[test]
fn gate_proof_08_the_record_stores_proof_and_environment() {
    let dir = proof_repo("", [Some("live"), None]);
    let repo = dir.path();
    let out = canon(repo, &{
        let mut args = evidence_args(
            "game.run.01",
            &["--proof", "live", "--environment", ENVIRONMENT],
        );
        args.push("--json");
        args
    });
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let live = &records(repo, "game.run.01")[0];
    assert_eq!(live["proof"], "live", "{live}");
    assert_eq!(live["environment"], ENVIRONMENT, "{live}");

    // The environment is stored as one trimmed line (a newer record of a scenario takes the older one's place).
    record(
        repo,
        "game.run.01",
        &["--proof", "live", "--environment", "  gift-amd64b  "],
    );
    assert_eq!(
        records(repo, "game.run.01")[0]["environment"],
        "gift-amd64b"
    );

    record(repo, "game.run.02", &[]);
    let plain = &records(repo, "game.run.02")[0];
    assert_eq!(plain["proof"], "package", "{plain}");
    assert!(plain.get("environment").is_none(), "{plain}");
    record(repo, "game.run.02", &["--proof", "stack"]);
    let stack = &records(repo, "game.run.02")[0];
    assert_eq!(stack["proof"], "stack", "{stack}");
    assert!(stack.get("environment").is_none(), "{stack}");
}

/// gate.proof.09 (F2, failure path): `--proof live` with no `--environment` is `EVIDENCE_ARGUMENT_REQUIRED`, field `--environment`, and writes nothing.
#[test]
fn gate_proof_09_live_without_an_environment_is_refused() {
    let dir = proof_repo("", [Some("live"), None]);
    let repo = dir.path();
    let before = evidence_files(repo);
    let mut args = evidence_args("game.run.01", &["--proof", "live"]);
    args.push("--json");
    let error = refusal(&canon(repo, &args));
    assert_eq!(error["code"], "EVIDENCE_ARGUMENT_REQUIRED", "{error}");
    assert_eq!(error["field"], "/environment", "{error}");
    assert_eq!(evidence_files(repo), before, "nothing is written");
}

/// gate.proof.10 (F2, failure path): a blank or multi-line `--environment` is `EVIDENCE_ARGUMENT_INVALID`; `--proof sometimes` is outside the set.
#[test]
fn gate_proof_10_a_blank_or_multi_line_environment_and_an_unknown_proof_are_refused() {
    let dir = proof_repo("", [Some("live"), None]);
    let repo = dir.path();
    let before = evidence_files(repo);
    for environment in [
        "",
        "   ",
        "gift-amd64b\nsha256:abc",
        "gift\r\nabc",
        "a\u{2028}b",
    ] {
        let mut args = evidence_args(
            "game.run.01",
            &["--proof", "live", "--environment", environment],
        );
        args.push("--json");
        let error = refusal(&canon(repo, &args));
        assert_eq!(
            error["code"], "EVIDENCE_ARGUMENT_INVALID",
            "{environment:?}: {error}"
        );
        assert_eq!(error["field"], "/environment", "{error}");
    }
    let mut args = evidence_args("game.run.01", &["--proof", "sometimes"]);
    args.push("--json");
    let out = canon(repo, &args);
    let error = refusal(&out);
    assert_eq!(error["code"], "INPUT_INVALID", "{error}");
    assert!(
        text(&out).contains("package")
            && text(&out).contains("stack")
            && text(&out).contains("live"),
        "the refusal names the set: {}",
        text(&out)
    );
    assert_eq!(evidence_files(repo), before, "nothing is written");
}

/// gate.proof.11 (F2, failure path): `--environment` on a package or stack record, and either flag on `evidence audit`, is `EVIDENCE_ARGUMENT_CONFLICT`.
#[test]
fn gate_proof_11_an_environment_outside_live_and_either_flag_on_audit_are_refused() {
    let dir = proof_repo("", [Some("live"), None]);
    let repo = dir.path();
    record(repo, "game.run.01", &[]);
    let before = evidence_files(repo);
    for proof in [
        &["--proof", "package"][..],
        &["--proof", "stack"][..],
        &[][..],
    ] {
        let mut extra = proof.to_vec();
        extra.extend(["--environment", ENVIRONMENT]);
        let mut args = evidence_args("game.run.01", &extra);
        args.push("--json");
        let error = refusal(&canon(repo, &args));
        assert_eq!(
            error["code"], "EVIDENCE_ARGUMENT_CONFLICT",
            "{proof:?}: {error}"
        );
        assert_eq!(error["field"], "/environment", "{error}");
    }
    let digest = "0".repeat(64);
    let audit = |extra: &[&str]| {
        let mut args = vec![
            "evidence",
            "audit",
            "game.run.01",
            "--project",
            "root",
            "--ref",
            "audit.json",
            "--role",
            "implementer",
            "--evaluator",
            "eval-1",
            "--evaluator-version",
            "1",
            "--evaluator-digest",
            digest.as_str(),
            "--audit-result",
            "confirmed",
            "--json",
        ];
        args.extend_from_slice(extra);
        canon(repo, &args)
    };
    for (extra, field) in [
        (
            &["--proof", "live", "--environment", ENVIRONMENT][..],
            "/proof",
        ),
        (&["--proof", "package"][..], "/proof"),
        (&["--environment", ENVIRONMENT][..], "/environment"),
    ] {
        let error = refusal(&audit(extra));
        assert_eq!(
            error["code"], "EVIDENCE_ARGUMENT_CONFLICT",
            "{extra:?}: {error}"
        );
        assert_eq!(error["field"], field, "{error}");
    }
    assert_eq!(evidence_files(repo), before, "nothing is written");
    let recorded = audit(&[]);
    assert_eq!(recorded.status.code(), Some(0), "{}", text(&recorded));
    let audits: Vec<Value> = records::records_below(&repo.join(".canon/ledger/kind=evidence"))
        .into_iter()
        .filter(|r| r.get("audit").is_some())
        .collect();
    assert_eq!(audits.len(), 1);
    assert!(
        audits[0].get("proof").is_none(),
        "an audit carries no proof: {}",
        audits[0]
    );
}

fn suite() -> &'static str {
    "<testsuite>\n  <testcase name=\"game.run.01: health below zero keeps the run alive\"/>\n  <testcase name=\"game.run.02: a restart clears the score\"/>\n</testsuite>"
}

/// gate.proof.12 (F2): `add-all --from-ci` records `package` unless `--proof` is given.
#[test]
fn gate_proof_12_a_ci_batch_records_package_unless_told_otherwise() {
    let dir = proof_repo("", [Some("live"), None]);
    let repo = dir.path();
    write(repo, REPORT, suite());
    let report = format!("junit:{REPORT}");
    let batch = |extra: &[&str]| {
        let mut args = vec![
            "evidence",
            "add-all",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--actor",
            "ci-bot",
            "--report",
            report.as_str(),
            "--from-ci",
        ];
        args.extend_from_slice(extra);
        canon_env(repo, &args, &ci_env())
    };
    let out = batch(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    for id in IDS {
        let record = &records(repo, id)[0];
        assert_eq!(record["proof"], "package", "{record}");
        assert!(record.get("environment").is_none(), "{record}");
        assert!(record.get("ci").is_some(), "{record}");
    }

    // A CI job on the live host says so, and needs its environment.
    let refused = batch(&["--proof", "live", "--json"]);
    assert_eq!(refusal(&refused)["code"], "EVIDENCE_ARGUMENT_REQUIRED");
    let out = batch(&["--proof", "live", "--environment", ENVIRONMENT]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    for id in IDS {
        let record = records(repo, id).pop().unwrap();
        assert_eq!(record["proof"], "live", "{record}");
        assert_eq!(record["environment"], ENVIRONMENT, "{record}");
        assert!(record.get("ci").is_some(), "{record}");
    }
}

/// gate.proof.13 (F2, failure path): a newer package record after a live one reopens the scenario; recording live again closes it.
#[test]
fn gate_proof_13_a_newer_package_record_reopens_a_live_scenario() {
    let dir = proof_repo(REQUIRE, [Some("live"), None]);
    let repo = dir.path();
    record(repo, "game.run.02", &[]);
    record_live(repo, "game.run.01");
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));
    record(repo, "game.run.01", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        gate_line(repo, "game.run.01").is_some_and(|l| l.contains("live_proof_missing")),
        "{}",
        text(&out)
    );
    record_live(repo, "game.run.01");
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));
}

// ── F3: policy ──

/// gate.proof.14 (F3): `proof-level: warn` lists one `proof_missing` advisory per scenario and exits 0.
#[test]
fn gate_proof_14_warn_mode_lists_advisories_and_passes() {
    let dir = proof_repo(
        "lint:\n  rules:\n    proof-level: warn\n",
        [Some("live"), Some("stack")],
    );
    let repo = dir.path();
    record(repo, "game.run.01", &[]);
    record(repo, "game.run.02", &[]);
    let out = canon(repo, &["gate", "check", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let body = json_of(&out);
    let advisories: Vec<&Value> = body["data"]["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"] == "proof_missing")
        .collect();
    assert_eq!(advisories.len(), 2, "one per scenario: {body}");
    let item = |a: &Value| a["items"][0].as_str().unwrap().to_string();
    assert!(
        item(advisories[0]).contains("live_proof_missing")
            || item(advisories[1]).contains("live_proof_missing"),
        "{body}"
    );
    assert!(
        item(advisories[0]).contains("stack_proof_missing")
            || item(advisories[1]).contains("stack_proof_missing"),
        "{body}"
    );
    assert_eq!(body["data"]["violations"], json!([]), "{body}");
    let human = text(&gate(repo));
    assert!(
        human.contains("advisory:") && human.contains("proof_missing")
            || human.contains("live_proof_missing"),
        "{human}"
    );

    // The same repo under `proof-level: error` fails; the ship guard does not ask under `warn`.
    approve_brief(repo);
    let shipped = ship(repo, &[]);
    assert_eq!(
        shipped.status.code(),
        Some(0),
        "warn never blocks: {}",
        text(&shipped)
    );
}

/// gate.proof.15 (F3, failure path): a wrong `proof-level` fails the gate and names the entry with what is allowed there.
#[test]
fn gate_proof_15_a_malformed_proof_rule_fails_the_gate() {
    let levels = "off, hint, info, warn, error";
    for (rule, entry, allowed) in [
        ("maybe", "", levels),
        ("null", "", levels),
        ("3", "", levels),
        (
            "{ level: error, options: { scpoe: [verifying] } }",
            ".options.scpoe",
            "scope",
        ),
        (
            "{ level: error, options: { scope: [done] } }",
            ".options.scope",
            "verifying",
        ),
    ] {
        let dir = proof_repo(
            &format!("lint:\n  rules:\n    proof-level: {rule}\n"),
            [Some("live"), None],
        );
        let repo = dir.path();
        record_live(repo, "game.run.01");
        let out = gate(repo);
        assert_eq!(out.status.code(), Some(1), "{rule:?}: {}", text(&out));
        let named = format!("uncovered-cell lint.rules.proof-level{entry} — ");
        let line = text(&out)
            .lines()
            .find(|l| l.contains(&named))
            .unwrap_or_else(|| panic!("{rule:?}: {}", text(&out)))
            .to_string();
        assert!(line.contains(allowed), "{rule:?} names `{allowed}`: {line}");
    }
}

/// gate.proof.16 (F3): with no `proof-level` a `@proof:live` scenario on package evidence passes as in 0.55.
#[test]
fn gate_proof_16_without_the_section_nothing_changes() {
    for policy in [
        "",
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    ] {
        let dir = proof_repo(policy, [Some("live"), None]);
        let repo = dir.path();
        record(repo, "game.run.01", &[]);
        record(repo, "game.run.02", &[]);
        let out = gate(repo);
        assert_eq!(out.status.code(), Some(0), "{policy:?}: {}", text(&out));
        assert!(!text(&out).contains("proof"), "{}", text(&out));
        approve_brief(repo);
        let shipped = ship(repo, &[]);
        assert_eq!(shipped.status.code(), Some(0), "{}", text(&shipped));
        let report = status(repo);
        assert!(proof_rule_in(&report).is_null(), "{report}");
    }
}

// ── Counts, edges and the surface ──

/// gate.proof.17 (F1): `status` and `subjects get` count the subject's `@proof:live` scenarios still waiting for live evidence, whatever the policy.
#[test]
fn gate_proof_17_status_and_subjects_get_count_the_scenarios_waiting_for_live_evidence() {
    let dir = proof_repo("", [Some("live"), Some("live")]);
    let repo = dir.path();
    record_live(repo, "game.run.01");
    record(repo, "game.run.02", &[]);
    assert_eq!(run_subject(&status(repo))["liveProofWaiting"], 1);
    let human = text(&ok(repo, &["status"]));
    assert!(
        human.contains("1 @proof:live waiting for live evidence"),
        "{human}"
    );
    let got = json_of(&ok(repo, &["subjects", "get", "run", "--json"]));
    assert_eq!(got["data"]["live_proof_waiting"], 1, "{got}");
    assert!(
        text(&ok(repo, &["subjects", "get", "run"]))
            .contains("@proof:live waiting for live evidence: 1")
    );

    // A scenario with no evidence at all is waiting too; none waiting leaves no key.
    let dir = proof_repo("", [Some("live"), None]);
    let repo = dir.path();
    assert_eq!(run_subject(&status(repo))["liveProofWaiting"], 1);
    record_live(repo, "game.run.01");
    assert!(run_subject(&status(repo)).get("liveProofWaiting").is_none());
    assert!(
        json_of(&ok(repo, &["subjects", "get", "run", "--json"]))["data"]
            .get("live_proof_waiting")
            .is_none()
    );
    assert!(!text(&ok(repo, &["status"])).contains("@proof:live waiting"));
}

/// gate.proof.18 (edge): a scenario with no evidence, one in an excluded lane, one out of scope and an audit record are not `proof-level`'s violations.
#[test]
fn gate_proof_18_only_in_scope_scenarios_outside_excluded_lanes_with_declared_evidence_are_judged()
{
    // No evidence: `evidence-missing` says it, `proof-level` does not.
    let dir = proof_repo(REQUIRE, [Some("live"), None]);
    let repo = dir.path();
    record(repo, "game.run.02", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));

    // An audit record is ignored: the newest declared record is live.
    record_live(repo, "game.run.01");
    let digest = "0".repeat(64);
    ok(
        repo,
        &[
            "evidence",
            "audit",
            "game.run.01",
            "--project",
            "root",
            "--ref",
            "audit.json",
            "--role",
            "implementer",
            "--evaluator",
            "eval-1",
            "--evaluator-version",
            "1",
            "--evaluator-digest",
            digest.as_str(),
            "--audit-result",
            "confirmed",
        ],
    );
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));

    // `scope` keeps a building subject out; `exclude_lanes` keeps a lane out.
    let dir = proof_repo(
        "lint:\n  rules:\n    evidence-steps: { level: error, options: { scope: [verifying] } }\n    proof-level: { level: error, options: { scope: [shipped] } }\n",
        [Some("live"), None],
    );
    let repo = dir.path();
    record(repo, "game.run.01", &[]);
    record(repo, "game.run.02", &[]);
    assert_eq!(
        gate(repo).status.code(),
        Some(0),
        "a verifying subject is outside `scope: [shipped]`: {}",
        text(&gate(repo))
    );
    policy::put(
        repo,
        "lint:\n  exclude_lanes: [behavior]\n  rules:\n    proof-level: error\n",
    );
    ok(repo, &["inventory", "sync"]);
    let lanes =
        std::fs::read_to_string(repo.join(".canon/specs/kind=feature/area=game/run.feature"))
            .unwrap();
    assert!(
        !lanes.contains("@lane:behavior"),
        "the scenarios carry no lane: {lanes}"
    );
    let tagged = lanes.replace("  @case:failure\n", "  @lane:behavior\n  @case:failure\n");
    std::fs::write(
        repo.join(".canon/specs/kind=feature/area=game/run.feature"),
        tagged,
    )
    .unwrap();
    ok(repo, &["inventory", "sync"]);
    assert_eq!(
        gate(repo).status.code(),
        Some(0),
        "the behavior lane is excluded: {}",
        text(&gate(repo))
    );
    policy::put(repo, "lint:\n  rules:\n    proof-level: error\n");
    assert_eq!(
        gate(repo).status.code(),
        Some(1),
        "without `exclude_lanes` the same scenario is judged: {}",
        text(&gate(repo))
    );
}

/// gate.proof.19 (F1): `context` lists the proof levels and the rule `proof-level`, and `status` prints its line.
#[test]
fn gate_proof_19_context_and_status_name_the_levels_and_the_policy() {
    let dir = proof_repo(
        "lint:\n  rules:\n    proof-level: warn\n",
        [Some("live"), None],
    );
    let repo = dir.path();
    let context = json_of(&ok(repo, &["context", "--json"]));
    assert_eq!(
        context["data"]["enums"]["ProofLevel"],
        json!(["live", "package", "stack"]),
        "{context}"
    );
    let rules = context["data"]["policy"]["lint"]["rules"].as_array();
    let shown = rules
        .unwrap()
        .iter()
        .find(|line| line["rule"] == "proof-level");
    let shown = shown.unwrap();
    assert_eq!(shown["level"], "warn", "{context}");
    assert_eq!(shown["options"]["scope"], json!(["verifying", "shipped"]));
    let outline = text(&ok(repo, &["context"]));
    assert!(
        outline.contains("\n    proof-level: warn (scope: [\"verifying\",\"shipped\"])"),
        "{outline}"
    );
    assert!(
        outline.contains("ProofLevel: live, package, stack"),
        "{outline}"
    );
    let human = text(&ok(repo, &["status"]));
    assert!(
        human.contains("\n  proof-level: warn (scope: [\"verifying\",\"shipped\"])"),
        "{human}"
    );
    assert_eq!(&proof_rule_in(&status(repo)), shown);
}

/// gate.proof.20 (F1, failure path): a hand-written `@proof` tag outside the set fails closed under `proof-level`; the fixed tag on live evidence passes.
#[test]
fn gate_proof_20_a_mistyped_proof_tag_is_a_violation_not_package() {
    let dir = proof_repo(REQUIRE, [None, None]);
    let repo = dir.path();
    let path = repo.join(".canon/specs/kind=feature/area=game/run.feature");
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        original.replacen("  @game.run.01\n", "  @proof:lvie\n  @game.run.01\n", 1),
    )
    .unwrap();
    let sync = ok(repo, &["inventory", "sync"]);
    assert!(
        text(&sync).contains("@proof:lvie"),
        "sync still says so: {}",
        text(&sync)
    );
    record(repo, "game.run.01", &[]);
    record(repo, "game.run.02", &[]);
    let out = gate(repo);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let line = gate_line(repo, "game.run.01").unwrap_or_else(|| panic!("{}", text(&out)));
    assert!(
        line.contains("proof-level: proof_tag_invalid")
            && line.contains("@proof:lvie")
            && line.contains("package|stack|live"),
        "{line}"
    );

    // What a mistyped tag asks cannot be told, so it fails at `warn` too; without the rule nothing changes.
    policy::put(repo, "lint:\n  rules:\n    proof-level: warn\n");
    let line = gate_line(repo, "game.run.01").unwrap();
    assert!(line.contains("proof_tag_invalid"), "{line}");
    assert_eq!(gate(repo).status.code(), Some(1));
    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));

    // The fixed tag on live evidence passes.
    policy::put(repo, REQUIRE);
    std::fs::write(
        &path,
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("@proof:lvie", "@proof:live"),
    )
    .unwrap();
    ok(repo, &["inventory", "sync"]);
    assert_eq!(gate(repo).status.code(), Some(1), "live is still owed");
    record_live(repo, "game.run.01");
    assert_eq!(gate(repo).status.code(), Some(0), "{}", text(&gate(repo)));
}
