//! A write that reads only the records it turns on answers, and writes, as one that reads every record does (#374).
//!
//! Each case runs the same commands in two copies of one repository. In one of them a debug build is told to read every
//! record (`CANON_TEST_WHOLE_READ`); what the two print and leave behind has to be the same, byte for byte, but for
//! times, ids and the digests that follow from them.
//!
//! The repository: change `a` belongs to subjects `s` and `t`, change `d` to subject `u`, and there are two spec roots.
//! One blocker of `a` names no scenario and was looked at by a review of `t`'s scenario that is in the archive by now.
//! One names `t`'s scenario. A blocker of `d` names a scenario of `s`. A merge of two branches left a superseded
//! evidence line in the ledger, and one record waits in staging.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;

use std::path::{Path, PathBuf};
use std::process::Command;

use canon_store::git_tier::{reads_under, FileStamp};
use clap::Parser as _;
use regex::Regex;
use tempfile::TempDir;

const WHOLE_READ: &str = "CANON_TEST_WHOLE_READ";
/// Stands in a command for the `--digest` of the brief of change `e`.
const DIGEST_OF_E: &str = "<digest of e>";

const YAML: &str = "storage:\n  mode: local\n  attachments: git\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\n    - id: web\n      root: web/specs\nwrite:\n  promote: auto\n";
const POLICY: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";

const BRIEF: &str = "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n";

const CHORE: &str = "---\nkind: chore\n---\n\n# Bump the client\n\n## Intent\n\nBump the client\n\nThe client is two versions behind.\n\n## Category\n\ndependency\n\n## Invariants\n\n- Nothing changes. ==**No behavior changes.**==\n\n## Checks\n\n- The suite runs again. ==**The suite is the check.**==\n\n## Out of scope\n\nNone.\n";

/// Scenario, spec root, owning subject.
const SCENARIOS: [(&str, &str, &str); 5] = [
    ("shop.cart.01", "root", "s"),
    ("shop.cart.02", "root", "s"),
    ("desk.till.01", "root", "t"),
    ("levy.vat.01", "root", "u"),
    ("web.page.01", "web", "s"),
];

struct Ran {
    code: Option<i32>,
    out: String,
    err: String,
}

fn run(repo: &Path, whole: bool, args: &[&str]) -> Ran {
    let mut command = hermetic::canon();
    command.args(args).current_dir(repo);
    if whole {
        command.env(WHOLE_READ, "1");
    }
    let done = command.output().expect("spawn canon binary");
    Ran {
        code: done.status.code(),
        out: String::from_utf8_lossy(&done.stdout).into_owned(),
        err: String::from_utf8_lossy(&done.stderr).into_owned(),
    }
}

fn ok(repo: &Path, args: &[&str]) -> Ran {
    let ran = run(repo, true, args);
    assert_eq!(ran.code, Some(0), "{args:?}: {}{}", ran.out, ran.err);
    ran
}

fn git(repo: &Path, args: &[&str]) {
    let done = Command::new("git").args(args).current_dir(repo).output();
    let done = done.expect("spawn git");
    assert!(done.status.success(), "git {args:?}");
}

fn commit(repo: &Path, content: &str) {
    std::fs::write(repo.join("lib.rs"), content).unwrap();
    git(repo, &["add", "lib.rs"]);
    git(repo, &["commit", "-q", "-m", content]);
}

fn add<'a>(
    scenario: &'a str,
    project: &'a str,
    reference: &'a str,
    actor: &'a str,
) -> Vec<&'a str> {
    vec![
        "evidence",
        "add",
        "--scenario",
        scenario,
        "--project",
        project,
        "--class",
        "test-run",
        "--ref",
        reference,
        "--role",
        "implementer",
        "--actor",
        actor,
        "--session",
        actor,
        "--promote",
        "--json",
    ]
}

fn review<'a>(scenario: &'a str, project: &'a str, reviewer: &'a str) -> Vec<&'a str> {
    vec![
        "reviews",
        "scenario",
        scenario,
        "--project",
        project,
        "--original-spec-ref",
        "specs/cart.feature",
        "--actor",
        reviewer,
        "--session",
        reviewer,
        "--role",
        "reviewer",
        "--json",
    ]
}

fn raise<'a>(
    change: &'a str,
    round: &'a str,
    seq: &'a str,
    scenario: Option<&'a str>,
) -> Vec<&'a str> {
    let mut args = vec![
        "findings",
        "create",
        "--change",
        change,
        "--round",
        round,
        "--seq",
        seq,
        "--severity",
        "blocker",
        "--introduced-unknown",
        "--actor",
        "rev-0",
        "--session",
        "rev-0",
        "--summary",
        "the cart drops an item",
        "--json",
    ];
    if let Some(scenario) = scenario {
        args.extend(["--scenario", scenario]);
    }
    args
}

fn close(id: &str) -> Vec<&str> {
    vec![
        "findings",
        "close",
        id,
        "--disposition",
        "fixed",
        "--actor",
        "impl",
        "--session",
        "impl",
        "--json",
    ]
}

/// Writes the record in `file` of the ledger again as `edit` says, under the name its new content gives it.
fn rewrite(
    repo: &Path,
    kind: canon_model::RecordKind,
    file: &Path,
    edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) -> PathBuf {
    let held = std::fs::read_to_string(file).unwrap();
    let mut body: serde_json::Value = serde_json::from_str(&held).unwrap();
    edit(body.as_object_mut().unwrap());
    canon_model::envelope_check::seal_record(kind, &mut body).unwrap();
    let relative = canon_store::partition::expected_relative_path(kind, &body).unwrap();
    std::fs::remove_file(file).unwrap();
    let written = repo.join(".canon/ledger").join(relative);
    std::fs::write(&written, serde_json::to_string_pretty(&body).unwrap()).unwrap();
    written
}

/// Rewrites, as `edit` says, the record of the finding of `change` that `wanted` picks.
fn rewrite_finding(
    repo: &Path,
    change: &str,
    wanted: impl Fn(&serde_json::Value) -> bool,
    edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) {
    let folder = repo.join(format!(".canon/ledger/kind=finding/change={change}"));
    let file = records::files_below(&folder)
        .into_iter()
        .find(|file| records::records_in(file).first().is_some_and(&wanted))
        .expect("the finding");
    rewrite(repo, canon_model::RecordKind::Finding, &file, edit);
}

/// Raises the blocker `seq` of `change` and rewrites it as a canon before 0.61 wrote it: without a stage, naming the
/// review `id`.
fn raise_as_before_stages(repo: &Path, change: &str, seq: &str, id: &serde_json::Value) {
    ok(repo, &raise(change, "1", seq, Some("levy.vat.01")));
    rewrite_finding(
        repo,
        change,
        |body| body["seq"] == seq.parse::<u32>().unwrap(),
        |body| {
            body.remove("stage");
            body.insert("review_id".to_string(), id.clone());
        },
    );
}

/// Moves the record in `file` of the ledger to the archive.
fn archive(repo: &Path, file: &Path) {
    let below = file.strip_prefix(repo.join(".canon/ledger")).unwrap();
    let archived = repo.join(".canon/archive").join(below);
    std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
    std::fs::rename(file, archived).unwrap();
}

/// Rewrites the closing record of the one blocker of `change` as a canon before 0.68 wrote it: without the mark of who
/// looked at the fix.
fn unmark(repo: &Path, change: &str) {
    rewrite_finding(
        repo,
        change,
        |body| body["disposition"] == "fixed",
        |body| {
            body.remove("first_fixed")
                .expect("this canon marks a close");
        },
    );
}

/// The plan review of `change`, written now.
fn plan_review(repo: &Path, change: &str) -> PathBuf {
    ok(
        repo,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            "author",
            "--session",
            "author",
        ],
    );
    let shown = ok(repo, &["briefs", "get", change, "--body", "--json"]);
    let shown: serde_json::Value = serde_json::from_str(&shown.out).unwrap();
    let digest = format!("{change}={}", shown["data"]["digest"].as_str().unwrap());
    ok(
        repo,
        &[
            "reviews",
            "brief",
            change,
            "--round",
            "1",
            "--verdict",
            "revise",
            "--digest",
            &digest,
            "--actor",
            "rev-0",
            "--session",
            "rev-0",
            "--project",
            "root",
        ],
    );
    records::files_below(&repo.join(".canon/ledger/kind=review"))
        .into_iter()
        .find(|file| {
            records::records_in(file)
                .iter()
                .any(|body| body["change_id"] == change && !body["plan"].is_null())
        })
        .expect("the plan review")
}

/// A finding written before 0.61 states no stage and takes it from the review it names: here the plan review of its
/// change, archived by now, and the plan review of a change of another subject.
#[test]
fn an_old_finding_takes_its_stage_from_a_superseded_or_another_changes_review() {
    let dir = fixture();
    let r = dir.path();
    let superseded = plan_review(r, "a");
    let foreign = plan_review(r, "e");
    for (seq, review) in [("7", &superseded), ("8", &foreign)] {
        let id = records::records_in(review)[0]["review_id"].clone();
        raise_as_before_stages(r, "d", seq, &id);
    }
    archive(r, &superseded);
    writes_answer_as_a_whole_read_does(&dir);
}

/// Two reviews go by one id, a current review of a scenario and an archived plan review of another change.
#[test]
fn two_reviews_of_one_id_give_an_old_finding_the_stage_a_whole_read_gives() {
    let dir = fixture();
    let r = dir.path();
    ok(r, &review("levy.vat.01", "root", "rev-9"));
    let current = records::files_below(&r.join(".canon/ledger/kind=review"))
        .into_iter()
        .find(|file| records::records_in(file)[0]["scenario_id"] == "levy.vat.01")
        .expect("the review of the scenario");
    let id = records::records_in(&current)[0]["review_id"].clone();
    let plan = plan_review(r, "e");
    let plan = rewrite(r, canon_model::RecordKind::Review, &plan, |body| {
        body.insert("review_id".to_string(), id.clone());
    });
    archive(r, &plan);
    raise_as_before_stages(r, "d", "7", &id);
    writes_answer_as_a_whole_read_does(&dir);
}

/// The named review is on neither side, so the stage cannot be told from a part of the reviews.
#[test]
fn an_old_finding_naming_no_review_is_answered_as_a_whole_read_answers_it() {
    let dir = fixture();
    let r = dir.path();
    let id = serde_json::json!("01JZZZZZZZZZZZZZZZZZZZZZZZ");
    raise_as_before_stages(r, "d", "7", &id);
    writes_answer_as_a_whole_read_does(&dir);
}

/// Evidence and a review of the subject of `d`, and evidence of another, answered as text, which also lists the steps
/// that need a word of the caller's.
fn writes_answer_as_a_whole_read_does(dir: &TempDir) {
    let mut commands = [
        add("levy.vat.01", "root", "after the findings", "impl"),
        review("levy.vat.01", "root", "rev-1"),
        add("shop.cart.01", "root", "once more", "impl"),
    ];
    for command in &mut commands {
        assert_eq!(command.pop(), Some("--json"));
    }
    same_as_a_whole_read_of(dir, &commands);
}

/// Change `g`, of `s` and `u`, with one blocker closed `fixed` without the mark.
fn share_an_unmarked_fix(repo: &Path) {
    ok(
        repo,
        &[
            "changes",
            "create",
            "--id",
            "g",
            "--subject",
            "s",
            "--title",
            "g",
            "--actor",
            "author",
            "--session",
            "author",
        ],
    );
    std::fs::write(repo.join(".canon/changes/g/brief.md"), BRIEF).unwrap();
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "g",
            "--approver",
            "Ana",
            "--note",
            "Go",
        ],
    );
    ok(repo, &["subjects", "adopt", "u", "--change", "g"]);
    ok(repo, &raise("g", "1", "1", None));
    commit(repo, "fixed g");
    ok(repo, &close("g_1_1"));
    unmark(repo, "g");
    // a scenario no subject owns is the one step `status` says of the whole repository, before any other
    let feature = records::files_below(&repo.join(".canon/specs"))
        .into_iter()
        .find(|file| {
            std::fs::read_to_string(file)
                .unwrap()
                .contains("@misc.note.01")
        })
        .expect("the feature of the scenario no subject owns");
    let tagged = std::fs::read_to_string(&feature)
        .unwrap()
        .replace("  @misc.note.01", "  @subject:t\n  @misc.note.01");
    std::fs::write(feature, tagged).unwrap();
    ok(repo, &["status", "--json"]);
    // the steps of a blocker are said of a subject that is being built
    for subject in ["s", "u"] {
        for status in ["specced", "building"] {
            ok(repo, &["subjects", "move", subject, "--to", status]);
        }
    }
    let policy = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
    policy::put(repo, policy);
    ok(
        repo,
        &["policy", "approve", "--approver", "Ana", "--note", "Go"],
    );
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Every file of the records, the index and the progress store aside.
fn record_files(repo: &Path) -> Vec<PathBuf> {
    let mut files = records::files_below(&repo.join(".canon"));
    let (index, store) = (repo.join(".canon/index"), repo.join(".canon/progress.db"));
    files.retain(|file| {
        !file.starts_with(&index)
            && !file
                .to_string_lossy()
                .starts_with(&*store.to_string_lossy())
    });
    files
}

/// The files get the age they have in a repository in use, so that the index holds what it reads of them.
fn settle(repo: &Path) {
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    for file in record_files(repo) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
}

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    commit(r, "first");
    ok(
        r,
        &["init", "--no-harness", "--no-agents-md", "--no-policy"],
    );
    std::fs::write(r.join("canon.yaml"), YAML).unwrap();
    std::fs::create_dir_all(r.join("web/specs")).unwrap();
    for subject in ["s", "t", "u"] {
        ok(
            r,
            &[
                "subjects", "create", "--id", subject, "--domain", "dev", "--title", subject,
            ],
        );
    }
    for (scenario, project, _) in SCENARIOS {
        let feature = scenario.rsplit_once('.').unwrap().0;
        if scenario.ends_with("01") {
            ok(
                r,
                &[
                    "features",
                    "create",
                    "--id",
                    feature,
                    "--title",
                    feature,
                    "--project",
                    project,
                    "--actor",
                    "u",
                ],
            );
        }
    }
    for (change, subject) in [("a", "s"), ("d", "u"), ("e", "s")] {
        ok(
            r,
            &[
                "changes",
                "create",
                "--id",
                change,
                "--subject",
                subject,
                "--title",
                change,
                "--actor",
                "author",
                "--session",
                "author",
            ],
        );
        let brief = if change == "e" { CHORE } else { BRIEF };
        std::fs::write(r.join(format!(".canon/changes/{change}/brief.md")), brief).unwrap();
        ok(
            r,
            &[
                "briefs",
                "approve",
                change,
                "--approver",
                "Ana",
                "--note",
                "Go",
            ],
        );
    }
    ok(r, &["subjects", "adopt", "t", "--change", "a"]);
    for (scenario, project, subject) in SCENARIOS {
        ok(
            r,
            &[
                "scenarios",
                "create",
                "--id",
                scenario,
                "--title",
                scenario,
                "--subject",
                subject,
                "--case",
                "happy",
                "--project",
                project,
            ],
        );
    }
    // one that no subject owns
    ok(
        r,
        &[
            "features",
            "create",
            "--id",
            "misc.note",
            "--title",
            "note",
            "--project",
            "root",
            "--actor",
            "u",
        ],
    );
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "misc.note.01",
            "--title",
            "noted",
            "--case",
            "happy",
            "--project",
            "root",
        ],
    );
    policy::put(r, POLICY);
    std::fs::write(r.join(".canon/changes/a/tasks.md"), "- [ ] 1 Do it\n").unwrap();
    for (scenario, project, _) in SCENARIOS {
        ok(r, &add(scenario, project, "first run", "impl"));
    }
    for (scenario, project, _) in &SCENARIOS[..3] {
        ok(r, &review(scenario, project, "rev-0"));
    }

    // A blocker of `a` that names no scenario, fixed, and looked at by a review of `t`'s scenario; an older canon moved
    // that review to the archive since.
    ok(r, &raise("a", "1", "2", None));
    commit(r, "fixed the first");
    ok(r, &close("a_1_2"));
    ok(r, &review("desk.till.01", "root", "rev-2"));
    let looked = records::files_below(&r.join(".canon/ledger/kind=review"))
        .into_iter()
        .find(|file| {
            std::fs::read_to_string(file)
                .unwrap()
                .contains("fixes_seen")
        })
        .expect("the review is the look");
    let below = looked.strip_prefix(r.join(".canon/ledger")).unwrap();
    let archived = r.join(".canon/archive").join(below);
    std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
    std::fs::rename(&looked, archived).unwrap();

    // One that names `t`'s scenario, and one of `d` that names a scenario of `s`.
    ok(r, &raise("a", "1", "3", Some("desk.till.01")));
    ok(r, &raise("d", "1", "1", Some("shop.cart.02")));
    commit(r, "fixed the others");
    ok(r, &close("a_1_3"));
    ok(r, &close("d_1_1"));

    // Two branches recorded evidence of one scenario: the lines the merge superseded stay in the ledger until a write
    // moves them, and hold higher numbers than the line in force.
    let other = TempDir::new().unwrap();
    copy_tree(r, other.path());
    for run in ["second", "third", "fourth", "fifth"] {
        ok(r, &add("levy.vat.01", "root", run, "impl"));
    }
    let before = records::files_below(&other.path().join(".canon/ledger/kind=evidence"));
    ok(
        other.path(),
        &add("levy.vat.01", "root", "on a branch", "impl"),
    );
    for file in records::files_below(&other.path().join(".canon/ledger/kind=evidence")) {
        if !before.contains(&file) {
            let target = r.join(file.strip_prefix(other.path()).unwrap());
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(&file, target).unwrap();
        }
    }
    let mut staged = add("web.page.01", "web", "waits", "impl");
    staged.retain(|arg| *arg != "--promote");
    staged.push("--no-promote");
    ok(r, &staged);
    std::fs::write(
        r.join("junit.xml"),
        r#"<testsuite><testcase classname="c" name="shop.cart.01 keeps it"/><testcase classname="c" name="desk.till.01 counts"/><testcase classname="c" name="no.such.99 is named by none"/></testsuite>"#,
    )
    .unwrap();
    dir
}

/// What two sides have to agree on: `text` without what differs between two runs of one command.
fn masked(text: &str, repo: &Path) -> String {
    let mut text = text.replace(repo.to_str().unwrap(), "REPO");
    for (pattern, with) in [
        (
            r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?(Z|\+00(:00)?)?",
            "TIME",
        ),
        (r"\d{8}t\d{9}z(_[0-9a-f]{8})?", "STAMP"),
        (r"_[0-9a-f]{8}\.json", "_DIGEST.json"),
        (r"\b01[0-9A-HJKMNP-TV-Z]{24}\b", "ULID"),
        (r"review id [0-9a-f]{8}", "review id ID"),
        (r"\b[0-9a-f]{64}\b", "SHA"),
        (r#""staging_id":"[0-9a-f]{8}""#, "STAGING"),
    ] {
        text = Regex::new(pattern)
            .unwrap()
            .replace_all(&text, with)
            .into_owned();
    }
    text
}

/// The record files of `repo`, each with what it holds, masked. The lines of an evidence file stand in the order of
/// their digests, which follow from their times, so they are compared as a set.
fn left(repo: &Path) -> Vec<(String, String)> {
    let mut left: Vec<(String, String)> = record_files(repo)
        .iter()
        .map(|file| {
            let name = file.strip_prefix(repo).unwrap().to_str().unwrap();
            let held = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
            let held = masked(&held, repo);
            let mut lines: Vec<&str> = held.lines().collect();
            lines.sort_unstable();
            (masked(name, repo), lines.join("\n"))
        })
        .collect();
    left.sort();
    left
}

/// Runs each command in a copy that reads what it turns on and in one that reads every record, and names every
/// difference.
fn same_as_a_whole_read(commands: &[Vec<&str>]) {
    same_as_a_whole_read_of(&fixture(), commands);
}

/// [`same_as_a_whole_read`] of the repository `fixture`; what each command printed.
fn same_as_a_whole_read_of(fixture: &TempDir, commands: &[Vec<&str>]) -> Vec<String> {
    let (picked, whole) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    for side in [picked.path(), whole.path()] {
        copy_tree(fixture.path(), side);
        let _ = std::fs::remove_dir_all(side.join(".canon/index"));
        settle(side);
    }
    let shown = ok(picked.path(), &["briefs", "get", "e", "--body", "--json"]);
    let shown: serde_json::Value = serde_json::from_str(&shown.out).unwrap();
    let digest = format!("e={}", shown["data"]["digest"].as_str().unwrap());
    let mut differences = String::new();
    let mut printed = Vec::new();
    for args in commands {
        let args: Vec<&str> = args
            .iter()
            .map(|arg| if *arg == DIGEST_OF_E { &digest } else { *arg })
            .collect();
        let one = run(picked.path(), false, &args);
        let all = run(whole.path(), true, &args);
        printed.push(all.out.clone());
        let said = |ran: &Ran, repo: &Path| {
            format!(
                "exit {:?}\n{}\n{}",
                ran.code,
                masked(&ran.out, repo),
                masked(&ran.err, repo)
            )
        };
        let (one, all) = (said(&one, picked.path()), said(&all, whole.path()));
        let command = args.join(" ");
        if one != all {
            differences.push_str(&format!(
                "\n== {command}\n-- picked:\n{one}\n-- whole:\n{all}"
            ));
        }
        let (one, all) = (left(picked.path()), left(whole.path()));
        if one != all {
            let only = |of: &[(String, String)], than: &[(String, String)]| {
                of.iter()
                    .filter(|file| !than.contains(file))
                    .map(|(name, held)| format!("{name}: {held}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            differences.push_str(&format!(
                "\n== {command}\n-- left by the picked read only:\n{}\n-- by the whole read only:\n{}",
                only(&one, &all),
                only(&all, &one)
            ));
            break;
        }
    }
    assert!(differences.is_empty(), "{differences}");
    printed
}

/// A change `u` shares with `s` and that no fixed finding asks about widens nothing: a review of `s`'s scenario opens
/// none of `u`'s reviews.
#[test]
fn a_shared_change_with_no_fixed_finding_widens_nothing() {
    let dir = fixture();
    let r = dir.path();
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "g",
            "--subject",
            "s",
            "--title",
            "g",
            "--actor",
            "author",
            "--session",
            "author",
        ],
    );
    ok(r, &["subjects", "adopt", "u", "--change", "g"]);
    ok(r, &raise("g", "1", "1", None));
    ok(r, &review("levy.vat.01", "root", "rev-9"));
    settle(r);
    // the index reads each new record once
    assert_eq!(
        run(r, false, &["changes", "get", "a", "--json"]).code,
        Some(0)
    );
    let others = r.join(".canon/ledger/kind=review/area=levy");
    assert!(!records::files_below(&others).is_empty());
    let before = reads_under(&others).files;

    let line = ["canon"]
        .into_iter()
        .chain(review("shop.cart.01", "root", "rev-1"))
        .chain(["--repo", r.to_str().unwrap()]);
    let _answer = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());

    assert_eq!(reads_under(&others).files, before);
    assert!(!records::files_below(&r.join(".canon/ledger/kind=review/area=shop")).is_empty());
}

/// A blocker closed before looks were asked for, on a change `s` shares with `u`: `u`'s scenario has no evidence since
/// the close. A write about `s` asks only for what `s` waits on and one about `u` for what `u` does, as a whole read says,
/// so neither has to read the other holder's records.
#[test]
fn a_blocker_without_a_mark_asks_each_holder_for_its_own_evidence() {
    let dir = fixture();
    let r = dir.path();
    share_an_unmarked_fix(r);
    // `s` is verified again since; `u` is not
    for (scenario, project, subject) in SCENARIOS {
        if subject == "s" {
            ok(r, &add(scenario, project, "after the fix", "impl"));
        }
    }
    // as text, which also lists the steps that need a word of the caller's
    let mut commands = [
        add("shop.cart.01", "root", "once more", "impl"),
        review("levy.vat.01", "root", "rev-1"),
    ];
    for command in &mut commands {
        assert_eq!(command.pop(), Some("--json"));
    }
    let printed = same_as_a_whole_read_of(&dir, &commands);
    assert!(!printed[0].contains("g#1.1"), "{}", printed[0]);
    assert!(printed[1].contains("g#1.1"), "{}", printed[1]);
}

/// The blocker names another holder's scenario, so a review of `s`'s scenario is no look at its fix.
#[test]
fn a_review_beside_the_scenario_a_blocker_names_is_no_look() {
    same_as_a_whole_read(&[review("shop.cart.01", "root", "rev-1")]);
}

/// A blocker of a change of another subject names the reviewed scenario: the review is its look, and a second one says
/// nothing new.
#[test]
fn a_review_of_a_scenario_a_foreign_blocker_names_is_its_look() {
    same_as_a_whole_read(&[
        review("shop.cart.02", "root", "rev-1"),
        review("shop.cart.02", "root", "rev-1"),
    ]);
}

/// The look of the reader of `t`'s scenario is in the archive: it still keeps that reader from recording the first new
/// evidence, and nobody takes a second look.
#[test]
fn an_archived_look_of_another_holders_scenario_is_still_the_look() {
    same_as_a_whole_read(&[
        add("shop.cart.01", "root", "read it first", "rev-2"),
        review("shop.cart.01", "root", "rev-3"),
    ]);
}

/// The number of a new record is taken beside the lines in force, not beside superseded ones the ledger still holds.
#[test]
fn a_superseded_line_still_in_the_ledger_gives_no_number() {
    same_as_a_whole_read(&[add("levy.vat.01", "root", "after the merge", "impl")]);
}

#[test]
fn every_write_answers_and_leaves_what_a_whole_read_does() {
    let attest = |class: &'static str| {
        vec![
            "evidence",
            "audit",
            "shop.cart.01",
            "--project",
            "root",
            "--ref",
            class,
            "--role",
            "auditor",
            "--actor",
            "auditor",
            "--evaluator",
            "e",
            "--evaluator-version",
            "1",
            "--evaluator-digest",
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--audit-result",
            "confirmed",
            "--json",
        ]
    };
    let batch = |reference: &'static str| {
        vec![
            "evidence",
            "add-all",
            "--project",
            "root",
            "--report",
            "junit:junit.xml",
            "--role",
            "implementer",
            "--actor",
            reference,
            "--session",
            reference,
            "--promote",
            "--json",
        ]
    };
    let mut of_a_task = add("shop.cart.01", "root", "of the task", "impl");
    of_a_task.splice(2..6, ["--task", "a#1"]);
    let chore = vec![
        "reviews",
        "change",
        "e",
        "--project",
        "root",
        "--original-spec-ref",
        ".canon/changes/e/brief.md",
        "--actor",
        "rev-1",
        "--session",
        "rev-1",
        "--role",
        "reviewer",
        "--json",
    ];
    let mut rejected = close("a_2_1");
    rejected[4] = "rejected";
    rejected.extend(["--as", "reviewer", "--reason", "not a defect"]);
    same_as_a_whole_read(&[
        add("desk.till.01", "root", "again", "impl"),
        add("shop.cart.01", "root", "again", "impl"),
        add("shop.cart.01", "root", "again", "impl"),
        add("shop.cart.09", "root", "of no scenario", "impl"),
        add("web.page.01", "web", "again", "impl"),
        of_a_task,
        vec!["tasks", "done", "1", "--parent", "a", "--json"],
        add("misc.note.01", "root", "of no subject", "impl"),
        review("misc.note.01", "root", "rev-1"),
        add("none.such.01", "root", "of nothing", "impl"),
        review("none.such.01", "root", "rev-1"),
        attest("first audit"),
        batch("impl"),
        batch("rev-2"),
        review("desk.till.01", "root", "rev-1"),
        review("web.page.01", "web", "rev-1"),
        review("levy.vat.01", "root", "impl"),
        chore,
        vec![
            "reviews",
            "brief",
            "e",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            DIGEST_OF_E,
            "--actor",
            "rev-5",
            "--session",
            "rev-5",
            "--role",
            "reviewer",
            "--json",
        ],
        raise("a", "2", "1", Some("shop.cart.01")),
        rejected,
        raise("a", "2", "2", Some("desk.till.01")),
        close("a_2_2"),
        review("desk.till.01", "root", "rev-4"),
        add("desk.till.01", "root", "after the review", "rev-4"),
    ]);
}
