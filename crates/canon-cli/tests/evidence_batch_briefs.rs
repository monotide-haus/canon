//! 0.48, through the real binary: a batch (`canon evidence add-all`) skips only the scenarios whose own
//! brief refuses them and records the rest; `canon status` counts the scenarios a brief holds.
//!
//! The repository: subject `s` (building) adopts `current` (approved) and `old` (its brief is edited per test).
//! `shop.cart.01` and `.02` are tagged `@flow:old.F1` and answer to `old`; `.03`..`.06` have no tag and answer to
//! `current`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const TAGGED: [&str; 2] = ["shop.cart.01", "shop.cart.02"];
const UNTAGGED: [&str; 4] = [
    "shop.cart.03",
    "shop.cart.04",
    "shop.cart.05",
    "shop.cart.06",
];

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .output()
        .expect("spawn canon binary")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        stdout(&out),
        stderr(&out)
    );
    out
}

fn json(out: &Output) -> Value {
    serde_json::from_str(&stdout(out)).unwrap_or_else(|e| {
        panic!(
            "not one JSON document ({e}): {}{}",
            stdout(out),
            stderr(out)
        )
    })
}

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

/// A complete English brief, so `canon brief approve` accepts it.
fn brief() -> String {
    "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n\n"
        .to_string()
}

fn write(repo: &Path, path: &str, text: &str) {
    let path = repo.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn files_under(root: &Path, needle: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, needle: &str, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, needle, out);
            } else if path.to_string_lossy().contains(needle) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, needle, &mut out);
    out.sort();
    out
}

/// The evidence files of the ledger and the staging area, and the stored blobs: what a refused batch leaves as it was.
fn tree_state(repo: &Path) -> (Vec<PathBuf>, usize) {
    (
        files_under(&repo.join(".canon"), "evidence"),
        std::fs::read_dir(repo.join(".canon/artifacts/sha256"))
            .map_or(0, std::iter::Iterator::count),
    )
}

/// The committed evidence records.
fn committed(repo: &Path) -> Vec<Value> {
    records::records_below(&repo.join(".canon/ledger/kind=evidence"))
}

fn recorded_ids(repo: &Path) -> Vec<String> {
    let mut ids: Vec<String> = committed(repo)
        .iter()
        .map(|r| r["scenario_id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    ok(
        repo,
        &["init", "--no-harness", "--no-agents-md", "--no-policy"],
    );
    ok(
        repo,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    ok(
        repo,
        &[
            "features",
            "create",
            "--id",
            "shop.cart",
            "--title",
            "Cart",
            "--actor",
            "u",
        ],
    );
    for step in ["specced", "building"] {
        ok(repo, &["subjects", "move", "s", "--to", step]);
    }
    for change in ["current", "old"] {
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
                change,
                "--subject",
                "s",
                "--title",
                change,
            ],
        );
        write(repo, &format!(".canon/changes/{change}/brief.md"), &brief());
    }
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "current",
            "--approver",
            "Ana",
            "--note",
            "Go",
        ],
    );
    for n in 1..=6 {
        let id = format!("shop.cart.0{n}");
        ok(
            repo,
            &[
                "scenarios",
                "create",
                "--id",
                &id,
                "--title",
                &id,
                "--subject",
                "s",
                "--case",
                "happy",
            ],
        );
    }
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "shop.cart.07",
            "--title",
            "unowned",
            "--case",
            "happy",
        ],
    );
    let path = repo.join(".canon/specs/kind=feature/area=shop/cart.feature");
    let mut text = std::fs::read_to_string(&path).unwrap();
    for id in TAGGED {
        text = text.replace(&format!("  @{id}\n"), &format!("  @flow:old.F1\n  @{id}\n"));
    }
    std::fs::write(&path, text).unwrap();
    ok(repo, &["inventory", "sync"]);
    dir
}

/// A report with one passing case for each of `ids`.
fn report(repo: &Path, ids: &[&str]) {
    let cases: String = ids
        .iter()
        .map(|id| format!("<testcase classname=\"cart\" name=\"{id} works\"/>"))
        .collect();
    write(
        repo,
        "reports/junit.xml",
        &format!("<testsuite>{cases}</testsuite>"),
    );
}

fn all_six(repo: &Path) {
    report(
        repo,
        &[
            TAGGED[0],
            TAGGED[1],
            UNTAGGED[0],
            UNTAGGED[1],
            UNTAGGED[2],
            UNTAGGED[3],
        ],
    );
}

fn batch(repo: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "evidence",
        "add-all",
        "--project",
        "root",
        "--report",
        "junit:reports/junit.xml",
        "--class",
        "test-run",
        "--ref",
        "npm test",
        "--role",
        "implementer",
        "--actor",
        "impl",
        "--promote",
        "--json",
    ];
    args.extend_from_slice(extra);
    run(repo, &args)
}

fn warnings(doc: &Value, code: &str) -> usize {
    doc["meta"]
        .get("warnings")
        .and_then(Value::as_array)
        .map_or(0, |all| all.iter().filter(|w| w["code"] == code).count())
}

fn skipped(doc: &Value) -> Vec<Value> {
    doc["data"]["briefSkipped"]
        .as_array()
        .expect("briefSkipped is in a batch's report")
        .clone()
}

fn approve_old(repo: &Path) {
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "old",
            "--approver",
            "Ana",
            "--note",
            "Go",
        ],
    );
}

/// evidence.add.126: a batch records the scenarios whose briefs let them through and names the ones a brief stops.
#[test]
fn evidence_add_126_a_batch_records_what_its_briefs_allow_and_reports_the_rest() {
    let dir = repo();
    let repo = dir.path();
    all_six(repo);
    let before = ok(repo, &["status", "--json"]);
    assert_eq!(json(&before)["data"]["subjects"][0]["evidenced"], 0);

    let out = batch(repo, &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    let doc = json(&out);
    let mut subjects: Vec<&str> = doc["data"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["subject"].as_str().unwrap())
        .collect();
    subjects.sort_unstable();
    assert_eq!(subjects, UNTAGGED);
    assert_eq!(recorded_ids(repo), UNTAGGED);

    let held = skipped(&doc);
    assert_eq!(held.len(), 2, "{held:?}");
    for (entry, id) in held.iter().zip(TAGGED) {
        assert_eq!(entry["scenarioId"], id);
        assert_eq!(
            entry["briefs"],
            serde_json::json!([{ "change": "old", "subject": "s", "code": "BRIEF_APPROVAL_REQUIRED" }])
        );
    }
    assert_eq!(warnings(&doc, "BRIEF_SCENARIO_SKIPPED"), 2);
    assert_eq!(doc["meta"]["schemaVersion"], "1.5");
    assert_eq!(tree_state(repo).1, 1, "the report is stored once");

    let after = json(&ok(repo, &["status", "--json"]));
    let subject = &after["data"]["subjects"][0];
    assert_eq!(
        (subject["scenarios"].as_u64(), subject["evidenced"].as_u64()),
        (Some(6), Some(4)),
        "the skipped two stay without evidence"
    );

    // One scenario on its own is refused exactly as before.
    let single = run(
        repo,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            TAGGED[0],
            "--class",
            "test-run",
            "--ref",
            "x",
            "--role",
            "implementer",
            "--actor",
            "impl",
            "--json",
        ],
    );
    assert_eq!(
        single.status.code(),
        Some(2),
        "{}{}",
        stdout(&single),
        stderr(&single)
    );
    assert_eq!(json(&single)["error"]["code"], "BRIEF_APPROVAL_REQUIRED");
}

/// evidence.add.127: a batch in which every scenario is skipped is refused as before and writes nothing; a repeat of
/// a batch that has nothing new to write still reports what it skipped.
#[test]
fn evidence_add_127_a_batch_with_nothing_left_to_record_is_refused() {
    let dir = repo();
    let repo = dir.path();
    report(repo, &TAGGED);
    let before = tree_state(repo);
    let out = batch(repo, &[]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    let doc = json(&out);
    assert_eq!(doc["error"]["code"], "BRIEF_APPROVAL_REQUIRED");
    assert!(
        doc.get("data")
            .is_none_or(|data| data.get("briefSkipped").is_none()),
        "{doc}"
    );
    assert_eq!(tree_state(repo), before, "nothing written, nothing stored");

    all_six(repo);
    assert_eq!(batch(repo, &[]).status.code(), Some(0));
    let again = batch(repo, &[]);
    assert_eq!(
        again.status.code(),
        Some(0),
        "{}{}",
        stdout(&again),
        stderr(&again)
    );
    let doc = json(&again);
    assert_eq!(
        doc["data"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["unchanged"] == true)
            .count(),
        4
    );
    assert_eq!(skipped(&doc).len(), 2);
    assert_eq!(warnings(&doc, "BRIEF_SCENARIO_SKIPPED"), 2);
}

/// evidence.add.128: `--override-reason` records every scenario and skips none; the refusals of the whole batch hold
/// whatever a brief says.
#[test]
fn evidence_add_128_an_override_skips_nothing_and_whole_batch_refusals_still_hold() {
    let dir = repo();
    let repo = dir.path();
    all_six(repo);
    write(
        repo,
        "reports/junit.xml",
        "<testsuite><testcase classname=\"cart\" name=\"shop.cart.03 works\"/><testcase classname=\"cart\" name=\"shop.cart.01 fails\"><failure/></testcase></testsuite>",
    );
    let refused = batch(repo, &["--verification", "faithful"]);
    assert_eq!(
        refused.status.code(),
        Some(2),
        "{}{}",
        stdout(&refused),
        stderr(&refused)
    );
    assert_eq!(json(&refused)["error"]["code"], "EVIDENCE_REPORT_CONFLICT");
    let fabricated = batch(repo, &["--summary", "would pass"]);
    assert_eq!(json(&fabricated)["error"]["code"], "EVIDENCE_NOTE_INVALID");
    assert_eq!(recorded_ids(repo), Vec::<String>::new());
    assert_eq!(
        tree_state(repo),
        (Vec::new(), 0),
        "a refused batch writes and stores nothing"
    );

    all_six(repo);
    let out = batch(repo, &["--override-reason", "the owner is away"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    let doc = json(&out);
    assert_eq!(doc["data"]["records"].as_array().unwrap().len(), 6);
    assert_eq!(skipped(&doc), Vec::<Value>::new());
    assert!(!doc["data"]["overrides"].as_array().unwrap().is_empty());
    let records = committed(repo);
    assert_eq!(
        records
            .iter()
            .filter(|r| r.get("brief_override").is_some_and(|o| !o.is_null()))
            .count(),
        2,
        "the two that answered to `old` carry the waiver"
    );

    let single = run(
        repo,
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            TAGGED[0],
            "--class",
            "test-run",
            "--ref",
            "x",
            "--role",
            "implementer",
            "--actor",
            "impl",
            "--override-reason",
            "away",
            "--json",
        ],
    );
    assert_eq!(
        json(&single)["data"]["overrides"][0]["code"],
        "BRIEF_APPROVAL_REQUIRED"
    );
}

/// evidence.add.129: the reason a scenario is skipped is the code a single add would refuse it with, and once the brief is
/// answered the same batch records what it skipped. (`shop.cart.07` has no subject, so a brief never stops it and the
/// batch always has something to record.)
#[test]
fn evidence_add_129_the_reason_follows_the_brief_and_a_rerun_after_approval_records_the_rest() {
    let dir = repo();
    let repo = dir.path();
    let all_seven = |repo: &Path| {
        report(
            repo,
            &[
                TAGGED[0],
                TAGGED[1],
                UNTAGGED[0],
                UNTAGGED[1],
                UNTAGGED[2],
                UNTAGGED[3],
                "shop.cart.07",
            ],
        );
    };
    let codes = |out: &Output| -> Vec<(String, String)> {
        assert_eq!(out.status.code(), Some(0), "{}{}", stdout(out), stderr(out));
        skipped(&json(out))
            .iter()
            .flat_map(|e| {
                e["briefs"].as_array().unwrap().iter().map(|b| {
                    (
                        e["scenarioId"].as_str().unwrap().to_string(),
                        b["code"].as_str().unwrap().to_string(),
                    )
                })
            })
            .collect()
    };
    let only = |code: &str, ids: &[&str]| -> Vec<(String, String)> {
        ids.iter()
            .map(|id| ((*id).to_string(), code.to_string()))
            .collect()
    };
    let every = [
        TAGGED[0],
        TAGGED[1],
        UNTAGGED[0],
        UNTAGGED[1],
        UNTAGGED[2],
        UNTAGGED[3],
    ];
    all_seven(repo);

    // Edited after its approval: `old` has an `Approved:` line, so the untagged scenarios answer to it as well.
    approve_old(repo);
    let path = brief_path(repo, "old");
    let approved = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        approved.replace("Social sign-in.", "Social sign-in and SSO."),
    )
    .unwrap();
    let out = batch(repo, &[]);
    assert_eq!(codes(&out), only("BRIEF_APPROVAL_STALE", &every));
    // The skip names what of the contract changed.
    assert!(
        format!("{}{}", stdout(&out), stderr(&out))
            .contains("(BRIEF_APPROVAL_STALE): Out of scope"),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    assert_eq!(recorded_ids(repo), ["shop.cart.07"]);

    // Reopened: the approval is void.
    std::fs::write(&path, &approved).unwrap();
    ok(
        repo,
        &[
            "changes",
            "defer",
            "old",
            "--reason",
            "later",
            "--ref",
            "r1",
            "--approver",
            "Ana",
        ],
    );
    ok(
        repo,
        &[
            "changes",
            "reopen",
            "old",
            "--reason",
            "scope grew",
            "--approver",
            "Ana",
        ],
    );
    assert_eq!(
        codes(&batch(repo, &[])),
        only("BRIEF_APPROVAL_REQUIRED", &every)
    );

    // In the 0.30 format and never approved, only the tagged scenarios answer to it: an override does not waive it,
    // and the scenarios that answer to `current` alone are recorded. Clear `old`'s ledger approval history so it
    // represents a never-approved 0.30 brief under 0.58b ledger-backed change_state approvals.
    let cs_dir = repo.join(".canon/ledger/kind=change_state");
    if let Ok(rd) = std::fs::read_dir(&cs_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("old_"))
            {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let old_format = brief().replace(
        "## Intent",
        "<!-- canon:section intent role=context -->\n## Intent",
    );
    std::fs::write(&path, &old_format).unwrap();
    for extra in [&[][..], &["--override-reason", "away"]] {
        assert_eq!(
            codes(&batch(repo, extra)),
            only("BRIEF_MIGRATION_REQUIRED", &TAGGED),
            "{extra:?}"
        );
        assert_eq!(
            recorded_ids(repo),
            [
                "shop.cart.03",
                "shop.cart.04",
                "shop.cart.05",
                "shop.cart.06",
                "shop.cart.07"
            ],
            "{extra:?}"
        );
    }
    // Only those in the report: refused with the migration code, an override or not.
    report(repo, &TAGGED);
    let refused = batch(repo, &["--override-reason", "away"]);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(json(&refused)["error"]["code"], "BRIEF_MIGRATION_REQUIRED");

    // Answered: the batch records the two it skipped; the five already recorded are unchanged.
    std::fs::write(&path, &approved).unwrap();
    approve_old(repo);
    all_seven(repo);
    let out = batch(repo, &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    let doc = json(&out);
    assert_eq!(skipped(&doc), Vec::<Value>::new());
    let records = doc["data"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 7);
    assert_eq!(records.iter().filter(|r| r["unchanged"] == true).count(), 5);
    assert_eq!(warnings(&doc, "BRIEF_SCENARIO_SKIPPED"), 0);
}

/// context.status.88: `canon status` says how many scenarios a brief holds, for the briefs that hold any.
#[test]
fn context_status_88_status_counts_the_scenarios_a_brief_holds() {
    let dir = repo();
    let repo = dir.path();
    all_six(repo);
    let held = skipped(&json(&batch(repo, &[]))).len();
    let briefs = |repo: &Path| -> Vec<Value> {
        json(&ok(repo, &["status", "--json"]))["data"]["subjects"][0]["briefs"]
            .as_array()
            .unwrap()
            .clone()
    };
    let found = briefs(repo);
    let old = found.iter().find(|b| b["change"] == "old").unwrap();
    assert_eq!(
        (
            old["status"].as_str(),
            old["enforced"].as_bool(),
            old["heldScenarios"].as_u64()
        ),
        (Some("unapproved"), Some(true), Some(held as u64))
    );
    assert_eq!(held, 2);
    assert!(
        found
            .iter()
            .find(|b| b["change"] == "current")
            .unwrap()
            .get("heldScenarios")
            .is_none()
    );
    assert_eq!(
        json(&ok(repo, &["status", "--json"]))["data"]["statusVersion"],
        6
    );

    // An approved brief in the 0.30 format holds scenarios too (every scenario answers to an approved change); a plain approved one holds none.
    approve_old(repo);
    assert!(
        briefs(repo)
            .iter()
            .all(|b| b.get("heldScenarios").is_none())
    );
    let path = brief_path(repo, "old");
    let old_format = brief().replace(
        "## Intent",
        "<!-- canon:section intent role=context -->\n## Intent",
    );
    std::fs::write(
        &path,
        format!("{old_format}Approved: Ana 2026-10-12 — \"go\"\n"),
    )
    .unwrap();
    let found = briefs(repo);
    assert_eq!(
        found.iter().find(|b| b["change"] == "old").unwrap()["heldScenarios"],
        6,
        "an approved brief in the 0.30 format holds every scenario that answers to it"
    );
}

/// evidence.add.126: a `--from-ci` record names every report of the batch, so each of them is stored even when only
/// skipped scenarios bind it.
#[test]
fn evidence_add_126_a_ci_record_never_names_a_report_that_is_not_stored() {
    let dir = repo();
    let repo = dir.path();
    write(repo, ".gitignore", "target/\n");
    for args in [&["add", "-A"][..], &["commit", "-q", "-m", "seed"]] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(repo)
                .status()
                .unwrap()
                .success()
        );
    }
    let case = |id: &str| {
        format!("<testsuite><testcase classname=\"cart\" name=\"{id} works\"/></testsuite>")
    };
    write(repo, "target/ci/a.xml", &case(TAGGED[0]));
    write(repo, "target/ci/b.xml", &case(UNTAGGED[0]));
    let mut command = hermetic::canon();
    command
        .args([
            "evidence",
            "add-all",
            "--project",
            "root",
            "--report",
            "junit:target/ci/a.xml",
            "--report",
            "junit:target/ci/b.xml",
            "--class",
            "test-run",
            "--ref",
            "ci",
            "--role",
            "implementer",
            "--actor",
            "ci-bot",
            "--from-ci",
            "--json",
        ])
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env("GITHUB_ACTIONS", "true")
        .env("GITHUB_RUN_ID", "7001")
        .env("GITHUB_RUN_ATTEMPT", "1")
        .env("GITHUB_SERVER_URL", "https://github.com")
        .env("GITHUB_REPOSITORY", "acme/shop")
        .env("GITHUB_SHA", "0123456789abcdef0123456789abcdef01234567")
        .env("GITHUB_WORKFLOW", "test")
        .env("GITHUB_JOB", "offline");
    let out = command.output().expect("spawn canon");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    assert_eq!(skipped(&json(&out)).len(), 1);
    let stored: Vec<String> = std::fs::read_dir(repo.join(".canon/artifacts/sha256"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let records = committed(repo);
    assert_eq!(records.len(), 1);
    let named = records[0]["ci"]["reports"].as_array().unwrap();
    assert_eq!(named.len(), 2);
    for report in named {
        let digest = report["sha256"].as_str().unwrap();
        assert!(
            stored.iter().any(|name| name.starts_with(digest)),
            "{digest} is named by the record and not stored: {stored:?}"
        );
    }
}
