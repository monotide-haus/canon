//! `canon-staleness-off` through the real binary: the level of `evidence-stale` turns the commit-based staleness check off, to a
//! report (`warn`), or back to the default (`require`), and a wrong value or key is refused (F1-F3 of the brief).
//! The risk-tier scenarios (`gate.staleness-off.05` and `.06`) are in `gate.rs`, where the signed-approval fixture is.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

// ── The binary and git ──

fn canon_at(dir: &Path, args: &[&str], path: Option<&std::ffi::OsStr>) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .env("CANON_ACTOR", "canon");
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command.output().expect("spawn canon")
}

fn canon(dir: &Path, args: &[&str]) -> Output {
    canon_at(dir, args, None)
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not one JSON document ({e}): {}", text(out)))
}

fn ok(dir: &Path, args: &[&str]) -> Value {
    let out = canon(dir, args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {}", text(&out));
    body(&out)
}

fn git(dir: &Path, args: &[&str]) {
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
        .current_dir(dir)
        .output()
        .expect("git must be on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

fn write(dir: &Path, relative: &str, content: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

const SCENARIO: &str = "game.run.01";

/// A committed canon project with one scenario, `src/main.rs`, and `policy` as its `.canon/policy.yaml` (none for an empty string).
fn project(policy: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    ok(repo, &["init", "--repo", ".", "--no-policy"]);
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            SCENARIO,
            "--title",
            "A run ends",
            "--case",
            "failure",
        ],
    );
    ok(repo, &["inventory", "sync"]);
    write(repo, "src/main.rs", "1");
    if !policy.is_empty() {
        policy::put(repo, policy);
    }
    commit_all(repo, "project");
    dir
}

fn add_evidence(repo: &Path, extra: &[&str]) {
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        SCENARIO,
        "--project",
        "root",
        "--class",
        "test-run",
        "--ref",
        "run-1",
        "--role",
        "implementer",
    ];
    args.extend_from_slice(extra);
    let out = canon(repo, &args);
    assert_eq!(out.status.code(), Some(0), "evidence add: {}", text(&out));
}

/// A project with its evidence recorded (surface `src/`), then the code changed, over three commits: the evidence is
/// two commits behind HEAD with a changed path in its surface, and `evidence-stale` is at `level` with `max_commits_behind` 1.
fn stale_project(level: &str) -> TempDir {
    let dir = project(&format!(
        "lint: {{ rules: {{ evidence-stale: {{ level: {level}, options: {{ max_commits_behind: 1 }} }} }} }}\n"
    ));
    let repo = dir.path();
    add_evidence(repo, &["--surface-ref", "src/"]);
    commit_all(repo, "evidence");
    write(repo, "src/main.rs", "2");
    commit_all(repo, "code moved");
    dir
}

/// The violations of `canon gate check`, as `(class, subject, message)`, and its exit status.
fn gate(
    repo: &Path,
    path: Option<&std::ffi::OsStr>,
) -> (Option<i32>, Vec<(String, String, String)>, Value) {
    let out = canon_at(repo, &["gate", "check"], path);
    let document = body(&out);
    let violations = document["data"]["violations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|v| {
            (
                v["class"].as_str().unwrap().to_string(),
                v["subject"].as_str().unwrap().to_string(),
                v["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let advisories = document["data"]["advisories"].clone();
    (out.status.code(), violations, advisories)
}

fn stale_subjects(violations: &[(String, String, String)]) -> Vec<&str> {
    violations
        .iter()
        .filter(|(class, _, _)| class == "stale-evidence")
        .map(|(_, subject, _)| subject.as_str())
        .collect()
}

fn advisories_of_kind<'a>(advisories: &'a Value, kind: &str) -> Vec<&'a Value> {
    advisories
        .as_array()
        .map_or_default(|list| list.iter().filter(|a| a["kind"] == kind).collect())
}

fn status_warnings(repo: &Path) -> Vec<String> {
    body(&canon(repo, &["status"]))["meta"]["warnings"]
        .as_array()
        .map_or_default(|list| {
            list.iter()
                .map(|w| w["code"].as_str().unwrap().to_string())
                .collect()
        })
}

fn clone_of(origin: &Path, shallow: bool) -> TempDir {
    let dir = TempDir::new().unwrap();
    let url = format!("file://{}", origin.display());
    let mut args = vec!["clone", "-q"];
    if shallow {
        args.extend(["--depth", "1"]);
    }
    args.extend([url.as_str(), "."]);
    git(dir.path(), &args);
    dir
}

// ── F1: off ──

/// gate.staleness-off.01 (F1): green evidence two commits behind HEAD with `max_commits_behind: 1` and a matching surface change is not `stale-evidence`
/// under `evidence-stale: off`, and the gate passes with no `git` on the `PATH` (no other history reader is configured).
#[test]
fn gate_staleness_off_01_mode_off_reports_no_stale_evidence_and_needs_no_git() {
    let dir = stale_project("off");
    let repo = dir.path();
    let (status, violations, advisories) = gate(repo, None);
    assert_eq!(
        (status, stale_subjects(&violations)),
        (Some(0), Vec::<&str>::new()),
        "{violations:?}"
    );
    assert!(advisories_of_kind(&advisories, "stale_evidence").is_empty());

    let empty = TempDir::new().unwrap();
    let (status, violations, advisories) = gate(repo, Some(empty.path().as_os_str()));
    assert_eq!(
        (status, stale_subjects(&violations)),
        (Some(0), Vec::<&str>::new()),
        "with no git on the PATH: {violations:?}"
    );
    assert!(
        advisories_of_kind(&advisories, "staleness_unresolvable").is_empty(),
        "git was not asked, so nothing is unread: {advisories}"
    );
}

/// gate.staleness-off.02 (F1, failure path): the same repository with `evidence-stale` at `error`, and with no `lint` section at all when a declared surface changed, reports `stale-evidence` and exits 1.
#[test]
fn gate_staleness_off_02_the_same_repository_with_mode_absent_or_require_reports_stale_evidence() {
    let dir = stale_project("error");
    for policy in [None, Some("trust_required: { p1: human }\n")] {
        if let Some(policy) = policy {
            policy::put(dir.path(), policy);
        }
        let (status, violations, _) = gate(dir.path(), None);
        assert_eq!(
            (status, stale_subjects(&violations)),
            (Some(1), vec![SCENARIO]),
            "{policy:?}: {violations:?}"
        );
    }
}

fn sha(bytes: &[u8]) -> String {
    canon_model::sha256_hex(bytes)
}

/// A project under `policy` whose evidence binds `reports/smoke.json`, and whose stored blob is then lost and the report rewritten.
fn project_with_a_lost_bound_file(policy: &str) -> TempDir {
    let dir = project(policy);
    let repo = dir.path();
    let v1 = br#"{"checks":16}"#;
    write(repo, "reports/smoke.json", std::str::from_utf8(v1).unwrap());
    add_evidence(repo, &["--artifact", "reports/smoke.json"]);
    ok(repo, &["gate", "promote"]);
    std::fs::remove_file(repo.join(".canon/artifacts/sha256").join(sha(v1))).unwrap();
    write(repo, "reports/smoke.json", r#"{"checks":15}"#);
    dir
}

fn assert_lost_file_is_stale(repo: &Path, what: &str) {
    let (status, violations, _) = gate(repo, None);
    assert_eq!(status, Some(1), "{what}: {violations:?}");
    let stale: Vec<_> = violations
        .iter()
        .filter(|(class, subject, message)| {
            class == "stale-evidence"
                && subject == SCENARIO
                && message.contains("reports/smoke.json")
        })
        .collect();
    assert_eq!(stale.len(), 1, "{what}: {violations:?}");
}

/// gate.staleness-off.03 (F1, failure path): under `evidence-stale: off` a bound file whose bytes are gone is still `stale-evidence`.
#[test]
fn gate_staleness_off_03_a_bound_file_whose_bytes_are_gone_is_still_stale_evidence_under_off() {
    let dir = project_with_a_lost_bound_file("lint:\n  rules:\n    evidence-stale: off\n");
    assert_lost_file_is_stale(dir.path(), "mode off");
}

/// gate.staleness-off.08 (F2, failure path): under `evidence-stale: warn` a bound file whose bytes are gone still fails the gate.
#[test]
fn gate_staleness_off_08_a_bound_file_whose_bytes_are_gone_still_fails_the_gate_under_warn() {
    let dir = project_with_a_lost_bound_file("lint:\n  rules:\n    evidence-stale: warn\n");
    assert_lost_file_is_stale(dir.path(), "mode warn");
}

/// gate.staleness-off.04 (F1): in a depth-1 clone under `evidence-stale: off`, `status` prints no `STALENESS_UNRESOLVABLE`; with `error` the same clone prints it.
#[test]
fn gate_staleness_off_04_status_in_a_shallow_clone_prints_no_unresolvable_warning_under_off() {
    let origin = stale_project("off");
    let shallow = clone_of(origin.path(), true);
    assert!(
        !status_warnings(shallow.path()).contains(&"STALENESS_UNRESOLVABLE".to_string()),
        "mode off asks git nothing"
    );

    policy::put(
        shallow.path(),
        "lint:\n  rules:\n    evidence-stale: { level: error, options: { max_commits_behind: 1 } }\n",
    );
    assert!(
        status_warnings(shallow.path()).contains(&"STALENESS_UNRESOLVABLE".to_string()),
        "the same clone without the mode says the base commit is missing"
    );
}

// ── F2: warn ──

/// gate.staleness-off.07 (F2): under `evidence-stale: warn` the gate exits 0 and `advisories[]` holds one `stale_evidence` item for the cell, with the detail a violation has at `error`.
#[test]
fn gate_staleness_off_07_mode_warn_lists_the_stale_cell_in_one_advisory_and_exits_zero() {
    let dir = stale_project("warn");
    let repo = dir.path();
    let (status, violations, advisories) = gate(repo, None);
    assert_eq!(
        (status, stale_subjects(&violations)),
        (Some(0), Vec::<&str>::new()),
        "{violations:?}"
    );
    let advisory = advisories_of_kind(&advisories, "stale_evidence");
    assert_eq!(advisory.len(), 1, "{advisories}");
    let items = advisory[0]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{advisory:?}");
    let item = items[0].as_str().unwrap();
    assert!(item.starts_with(SCENARIO), "{item}");

    policy::put(
        repo,
        "lint:\n  rules:\n    evidence-stale: { level: error, options: { max_commits_behind: 1 } }\n",
    );
    let (_, violations, _) = gate(repo, None);
    let detail = &violations
        .iter()
        .find(|(class, _, _)| class == "stale-evidence")
        .expect("require reports it")
        .2;
    assert!(
        item.ends_with(detail.as_str()),
        "the item carries the violation's own detail: {item} vs {detail}"
    );
}

// ── F3: require and wrong values ──

/// gate.staleness-off.09 (F3, failure path): a level that is none and an option that is none each fail the gate with an `uncovered-cell` violation naming the allowed levels or options; the check stays on.
#[test]
fn gate_staleness_off_09_a_wrong_mode_and_an_unknown_key_fail_the_gate_as_uncovered_cell() {
    for (rule, entry, named) in [
        (
            "sometimes",
            "",
            vec!["sometimes", "off, hint, info, warn, error"],
        ),
        (
            "{ level: off, options: { enabled: false } }",
            ".options.enabled",
            vec!["max_commits_behind, surface_scoped"],
        ),
    ] {
        let dir = project(&format!("lint:\n  rules:\n    evidence-stale: {rule}\n"));
        let repo = dir.path();
        add_evidence(repo, &["--surface-ref", "src/"]);
        commit_all(repo, "evidence");
        write(repo, "src/main.rs", "2");
        commit_all(repo, "code moved");
        let (status, violations, _) = gate(repo, None);
        assert_eq!(status, Some(1), "{rule}: {violations:?}");
        let subject_of_rule = format!("lint.rules.evidence-stale{entry}");
        let refused: Vec<_> = violations
            .iter()
            .filter(|(class, subject, _)| class == "uncovered-cell" && *subject == subject_of_rule)
            .collect();
        assert_eq!(refused.len(), 1, "{rule}: {violations:?}");
        for name in &named {
            assert!(refused[0].2.contains(name), "{rule}: {}", refused[0].2);
        }
        assert_eq!(
            stale_subjects(&violations),
            vec![SCENARIO],
            "{rule}: the check stays on, so a typo never reads as off"
        );
    }
}

/// gate.staleness-off.10 (F3): `canon context` says the mode of `staleness`: the level of `evidence-stale` with its options. Absent, it is `error` in JSON, and the text says that the rule is at its default.
#[test]
fn gate_staleness_off_10_canon_context_prints_the_staleness_mode() {
    for (policy, mode, line) in [
        (
            "lint:\n  rules:\n    evidence-stale: warn\n",
            "warn",
            "    evidence-stale: warn (max_commits_behind: ",
        ),
        (
            "lint:\n  rules:\n    evidence-stale: off\n",
            "off",
            "    evidence-stale: off",
        ),
        (
            "",
            "error",
            "  lint (0 rules set, the others at their default;",
        ),
    ] {
        let dir = project(policy);
        let repo = dir.path();
        let json = ok(repo, &["context"]);
        let rules = json["data"]["policy"]["lint"]["rules"].as_array().unwrap();
        let rule = rules.iter().find(|line| line["rule"] == "evidence-stale");
        assert_eq!(rule.unwrap()["level"], mode, "{json}");
        let out = hermetic::canon()
            .args(["context"])
            .current_dir(repo)
            .env("CANON_ACTOR", "canon")
            .output()
            .expect("spawn canon");
        let printed = text(&out);
        assert!(printed.contains(line), "{line:?} is not in {printed}");
    }
}
