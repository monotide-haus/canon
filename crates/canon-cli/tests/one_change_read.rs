//! A command about one change opens the record files of that change and no other change's (#374), and answers from the
//! records as they stand: what was added or damaged since an earlier call indexed them is in the answer.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::path::Path;
use std::process::Command;

use canon_cli::work_count;
use canon_gate::derived::records_stamped;
use canon_model::evidence::RawRecord;
use canon_model::{
    Actor, Envelope, EvidenceRecord, EvidenceVerdict, ProjectId, RecordKind, RoleId, Scenario,
    ScenarioId, Sha, SpecDigest, TaskId,
};
use canon_store::git_tier::{FileStamp, GitTier, reads_under};
use canon_store::tier::{RawWrite, Tier as _};
use clap::Parser as _;
use serde_json::Value;
use tempfile::TempDir;

const SAVE: &str = "cart-save";
const PAY: &str = "cart-pay";
const TAX: &str = "cart-tax";

fn canon(repo: &Path, args: &[&str]) -> Value {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", "dev-1")
        .env("CANON_SESSION", "s-dev")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary");
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn note(repo: &Path, change: &str, seq: &str) {
    canon(
        repo,
        &[
            "findings",
            "create",
            "--change",
            change,
            "--round",
            "1",
            "--seq",
            seq,
            "--severity",
            "note",
            "--summary",
            "a note",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--promote",
        ],
    );
}

/// Two changes, a finding on each, and every record old enough to be indexed.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let done = Command::new("git").args(args).current_dir(r).status();
        assert!(done.expect("spawn git").success(), "git {args:?}");
    }
    canon(r, &["init", "--no-harness", "--no-agents-md"]);
    canon(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "shop",
        ],
    );
    for change in [SAVE, PAY] {
        canon(
            r,
            &[
                "changes",
                "create",
                "--id",
                change,
                "--subject",
                "shop",
                "--title",
                change,
            ],
        );
        note(r, change, "1");
    }
    settle(r);
    dir
}

fn settle(repo: &Path) {
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    let records =
        [".canon/ledger", ".canon/archive"].map(|dir| records::files_below(&repo.join(dir)));
    for file in records.into_iter().flatten() {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
}

fn findings_of(answer: &Value) -> usize {
    answer["data"]["findings"]["items"]
        .as_array()
        .unwrap()
        .len()
}

#[test]
fn a_read_of_one_change_opens_no_other_changes_record_once_they_are_indexed() {
    let dir = repo();
    let r = dir.path();
    canon(r, &["changes", "get", SAVE]);

    // this process has read nothing yet, so what it counts is what the call opens
    let findings = r.join(".canon/ledger/kind=finding");
    let line = [
        "canon",
        "changes",
        "get",
        SAVE,
        "--json",
        "--repo",
        r.to_str().unwrap(),
    ];
    let _answer = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
    assert_eq!(
        reads_under(&findings.join(format!("change={PAY}"))).files,
        0
    );
    assert!(reads_under(&findings.join(format!("change={SAVE}"))).files > 0);
}

#[test]
fn a_record_added_or_damaged_after_the_index_was_built_is_in_the_next_answer() {
    let dir = repo();
    let r = dir.path();
    assert_eq!(findings_of(&canon(r, &["changes", "get", SAVE])), 1);

    note(r, SAVE, "2");
    assert_eq!(findings_of(&canon(r, &["changes", "get", SAVE])), 2);

    let damaged = records::record_files(&r.join(".canon/ledger/kind=finding/change=cart-save"));
    std::fs::write(&damaged[0], "{}\n").unwrap();
    let answer = canon(r, &["changes", "get", SAVE]);
    assert_eq!(answer["data"]["findings"]["state"], "unreadable");
    assert_eq!(findings_of(&answer), 1);
}

/// Runs a command in this process, so that [`reads_under`] counts what it opens.
fn here(repo: &Path, args: &[&str]) {
    let line = ["canon"].into_iter().chain(args.iter().copied()).chain([
        "--json",
        "--repo",
        repo.to_str().unwrap(),
    ]);
    let _answer = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
}

fn append(file: &Path, text: &str) {
    let mut held = std::fs::read_to_string(file).unwrap();
    held.push_str(text);
    std::fs::write(file, held).unwrap();
}

/// A task's row counts the records bound to the task, the archived ones among them, and opens no other subject's records.
#[test]
fn flipping_a_task_counts_its_archived_evidence_and_opens_no_other_subjects_record() {
    let dir = with_another_subject();
    let r = dir.path();
    let tasks = r.join(".canon/changes/cart-save/tasks.md");
    std::fs::write(&tasks, "- [ ] 1 Do it\n").unwrap();
    // the second attestation supersedes the first, which the archive then holds
    for hour in [1, 2] {
        let at = format!("2020-01-01T0{hour}:00:00Z").parse().unwrap();
        let actor = Actor::new("dev-2", RoleId::parse("implementer").unwrap());
        let record = EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, at, actor),
            Some(TaskId::parse("cart-save#1").unwrap()),
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        GitTier::new(r.join(".canon/ledger"))
            .write(&record)
            .unwrap();
    }
    assert!(!records::files_below(&r.join(".canon/archive/kind=evidence")).is_empty());
    settle(r);
    canon(r, &["changes", "get", SAVE]);

    here(r, &["tasks", "done", "1", "--parent", SAVE]);
    assert_eq!(
        reads_under(&r.join(".canon/ledger/kind=finding/change=cart-tax")).files,
        0
    );
    let flipped = std::fs::read_to_string(&tasks).unwrap();
    assert!(
        flipped.contains("2 evidence records (2 faithful)"),
        "{flipped}"
    );
}

/// [`with_another_subject`], with one scenario in each subject's feature, indexed.
fn with_scenarios() -> TempDir {
    let dir = with_another_subject();
    let r = dir.path();
    // two areas, so that each subject's reviews have a folder of their own
    for (feature, subject) in [("world.cart", "shop"), ("levy.vat", "tax")] {
        canon(
            r,
            &["features", "create", "--id", feature, "--title", feature],
        );
        let scenario = format!("{feature}.01");
        canon(
            r,
            &[
                "scenarios",
                "create",
                "--id",
                &scenario,
                "--title",
                "It is kept",
                "--subject",
                subject,
                "--case",
                "happy",
            ],
        );
    }
    canon(r, &["inventory", "sync"]);
    settle(r);
    dir
}

/// A review of one scenario is written from the records of the subject that owns it.
#[test]
fn reviewing_a_scenario_opens_no_other_subjects_record() {
    let dir = with_scenarios();
    let r = dir.path();
    let review = [
        "reviews",
        "scenario",
        "world.cart.01",
        "--project",
        "root",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--role",
        "reviewer",
        "--original-spec-ref",
        "cart.feature",
    ];
    let tax_review = [
        "reviews",
        "scenario",
        "levy.vat.01",
        "--project",
        "root",
        "--actor",
        "rev-2",
        "--session",
        "s-rev-2",
        "--role",
        "reviewer",
        "--original-spec-ref",
        "vat.feature",
    ];
    canon(r, &tax_review);
    settle(r);
    canon(r, &["changes", "get", SAVE]);

    here(r, &review);
    for others in ["kind=finding/change=cart-tax", "kind=review/area=levy"] {
        let folder = r.join(".canon/ledger").join(others);
        assert!(!records::files_below(&folder).is_empty(), "{others}");
        assert_eq!(reads_under(&folder).files, 0, "{others}");
    }
    assert!(!records::files_below(&r.join(".canon/ledger/kind=review/area=world")).is_empty());
}

/// A review of a chore change is written from the records of the change's subjects.
#[test]
fn reviewing_a_change_opens_no_other_subjects_record() {
    let dir = with_scenarios();
    let r = dir.path();
    let brief = ".canon/changes/cart-save/brief.md";
    std::fs::write(
        r.join(brief),
        "---\nkind: chore\n---\n\n# Bump the client\n",
    )
    .unwrap();
    note(r, TAX, "2");
    settle(r);
    canon(r, &["changes", "get", SAVE]);

    here(
        r,
        &[
            "reviews",
            "change",
            SAVE,
            "--project",
            "root",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--role",
            "reviewer",
            "--original-spec-ref",
            brief,
        ],
    );
    assert_eq!(
        reads_under(&r.join(".canon/ledger/kind=finding/change=cart-tax")).files,
        0
    );
    assert!(
        records::files_below(&r.join(".canon/ledger/kind=review"))
            .iter()
            .any(|file| std::fs::read_to_string(file).unwrap().contains(SAVE))
    );
}

/// Two records of `scenario` from January and February 2020, the first superseded by the second and so archived.
fn attested_long_ago(repo: &Path, scenario: &str) {
    for month in [1, 2] {
        let at = format!("2020-0{month}-01T00:00:00Z").parse().unwrap();
        let actor = Actor::new("dev-2", RoleId::parse("implementer").unwrap());
        let record = EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, at, actor),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("root").unwrap());
        GitTier::new(repo.join(".canon/ledger"))
            .write(&record)
            .unwrap();
    }
}

/// Whether a scenario was attested before its subject first had a change is told by the index: the steps after a write
/// open no archived evidence file and no archived subject or change record a second time.
#[test]
fn the_steps_after_a_write_open_no_archived_record_again() {
    let dir = with_scenarios();
    let r = dir.path();
    attested_long_ago(r, "world.cart.01");
    settle(r);
    note(r, SAVE, "2");
    let archive = r.join(".canon/archive");
    assert!(!records::files_below(&archive.join("kind=evidence")).is_empty());

    let before = reads_under(&archive).files;
    let line = [
        "findings",
        "create",
        "--change",
        SAVE,
        "--round",
        "1",
        "--seq",
        "3",
        "--severity",
        "note",
        "--summary",
        "a note",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--promote",
    ];
    here(r, &line);
    assert_eq!(reads_under(&archive).files, before);
}

/// Evidence of a scenario is added from the records of the subject that owns it: no evidence file that holds only another
/// subject's lines is opened, neither to number the new record nor to archive what it supersedes.
#[test]
fn adding_evidence_opens_no_other_subjects_evidence_file() {
    let dir = with_scenarios();
    let r = dir.path();
    for change in [SAVE, PAY, TAX] {
        std::fs::remove_file(r.join(format!(".canon/changes/{change}/brief.md"))).unwrap();
    }
    // the other subject's scenario, in months no other record stands in
    attested_long_ago(r, "levy.vat.01");
    let others = [
        r.join(".canon/archive/kind=evidence/month=2020-01"),
        r.join(".canon/ledger/kind=evidence/month=2020-02"),
    ];
    for folder in &others {
        assert!(!records::files_below(folder).is_empty(), "{folder:?}");
    }
    let add = |proof: &'static str| {
        [
            "evidence",
            "add",
            "--scenario",
            "world.cart.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            proof,
            "--actor",
            "dev-1",
            "--role",
            "implementer",
            "--promote",
        ]
    };
    // an earlier write indexed the records
    settle(r);
    canon(r, &add("first run"));

    let before = others.clone().map(|folder| reads_under(&folder).files);
    here(r, &add("second run"));
    assert_eq!(others.map(|folder| reads_under(&folder).files), before);
    let written = records::files_below(&r.join(".canon/ledger/kind=evidence"))
        .iter()
        .any(|file| {
            std::fs::read_to_string(file)
                .unwrap()
                .contains("second run")
        });
    assert!(written);
}

/// A batch from a report is judged from the records of the subjects that own the scenarios it names. Every evidenced
/// scenario it does not name is still listed, so the evidence itself is read; no other subject's review or finding is.
#[test]
fn adding_a_report_opens_no_other_subjects_review_or_finding() {
    let dir = with_scenarios();
    let r = dir.path();
    for change in [SAVE, PAY, TAX] {
        std::fs::remove_file(r.join(format!(".canon/changes/{change}/brief.md"))).unwrap();
    }
    attested_long_ago(r, "levy.vat.01");
    canon(
        r,
        &[
            "reviews",
            "scenario",
            "levy.vat.01",
            "--project",
            "root",
            "--actor",
            "rev-2",
            "--session",
            "s-rev-2",
            "--role",
            "reviewer",
            "--original-spec-ref",
            "vat.feature",
        ],
    );
    std::fs::write(
        r.join("junit.xml"),
        r#"<testsuite><testcase classname="cart" name="world.cart.01 keeps it"/></testsuite>"#,
    )
    .unwrap();
    settle(r);
    // an earlier write indexed the records
    canon(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "world.cart.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "first run",
            "--role",
            "implementer",
            "--promote",
        ],
    );

    let others = [
        r.join(".canon/ledger/kind=finding/change=cart-tax"),
        r.join(".canon/ledger/kind=review/area=levy"),
        r.join(".canon/archive/kind=evidence/month=2020-01"),
    ];
    for folder in &others {
        assert!(!records::files_below(folder).is_empty(), "{folder:?}");
    }
    // in this process a relative path would be resolved against the test's own directory
    let junit = format!("junit:{}", r.join("junit.xml").display());
    let before = others.clone().map(|folder| reads_under(&folder).files);
    here(
        r,
        &[
            "evidence",
            "add-all",
            "--project",
            "root",
            "--report",
            &junit,
            "--actor",
            "dev-1",
            "--role",
            "implementer",
            "--promote",
        ],
    );
    assert_eq!(others.map(|folder| reads_under(&folder).files), before);
    let written = records::files_below(&r.join(".canon/ledger/kind=evidence"))
        .iter()
        .any(|file| {
            std::fs::read_to_string(file)
                .unwrap()
                .contains("world.cart.01")
        });
    assert!(written);
}

/// What `briefs get` and `briefs check` open whatever the change, and [`reads_under`] does not count: the policy,
/// `canon.yaml`, and every change's `brief.md`, which `briefs get` reads for the warning about briefs in an old format
/// (they are no records, and few).
#[test]
fn a_brief_judged_for_one_change_opens_no_other_changes_record() {
    let dir = repo();
    let r = dir.path();
    // under a delegation `briefs get` asks the ledger about a brief that waits for its answer, and an `Approved:` line
    // makes every check ask it which subjects the change belongs to
    append(
        &r.join(".canon/policy.yaml"),
        "\ndelegation:\n  - approver: kim\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n",
    );
    canon(r, &["briefs", "get", SAVE]);
    let others = r.join(".canon/ledger/kind=finding/change=cart-pay");
    here(r, &["briefs", "get", SAVE]);
    assert_eq!(reads_under(&others).files, 0);

    append(
        &r.join(".canon/changes/cart-save/brief.md"),
        "\nApproved: kim 2026-01-01\n",
    );
    here(r, &["briefs", "check", SAVE]);
    here(r, &["briefs", "get", SAVE]);
    assert_eq!(reads_under(&others).files, 0);
    assert!(reads_under(&r.join(".canon/ledger/kind=finding/change=cart-save")).files > 0);
}

#[test]
fn a_brief_read_names_another_changes_old_brief_and_passes_its_damaged_record() {
    let dir = repo();
    let r = dir.path();
    let before = canon(r, &["briefs", "get", SAVE]);

    let other = records::record_files(&r.join(".canon/ledger/kind=finding/change=cart-pay"));
    std::fs::write(&other[0], "{}\n").unwrap();
    assert_eq!(canon(r, &["briefs", "get", SAVE])["data"], before["data"]);

    append(
        &r.join(".canon/changes/cart-pay/brief.md"),
        "\n<!-- canon:section intent -->\n",
    );
    let answer = canon(r, &["briefs", "get", SAVE]);
    let said = answer.to_string();
    assert!(
        said.contains("OLD_BRIEF_FORMAT_FOUND") && said.contains(PAY),
        "{answer}"
    );
}

/// The word after git's own options, each `-c` with the setting it takes.
#[cfg(unix)]
fn subcommand(line: &str) -> &str {
    let mut words = line.split_whitespace();
    while let Some(word) = words.next() {
        if word == "-c" {
            words.next();
        } else if !word.starts_with('-') {
            return word;
        }
    }
    ""
}

/// Runs canon with a `git` on the path that notes each call and runs the real one: what the command printed, and the
/// subcommands git was asked, in order.
#[cfg(unix)]
fn git_calls(repo: &Path, args: &[&str]) -> (Vec<u8>, Vec<String>) {
    use std::os::unix::fs::PermissionsExt as _;

    let tools = TempDir::new().unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path)
        .map(|folder| folder.join("git"))
        .find(|file| file.is_file())
        .expect("git on the path");
    let shim = tools.path().join("git");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> \"$CALLS\"\nexec '{}' \"$@\"\n",
        git.display()
    );
    std::fs::write(&shim, script).unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let calls = tools.path().join("calls");
    let shimmed = std::env::join_paths(
        std::iter::once(tools.path().to_path_buf()).chain(std::env::split_paths(&path)),
    )
    .unwrap();
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .env("PATH", shimmed)
        .env("CALLS", &calls)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary");

    let calls = std::fs::read_to_string(&calls).unwrap();
    let calls = calls
        .lines()
        .map(|line| subcommand(line).to_string())
        .collect();
    (out.stdout, calls)
}

/// Commits the records of `r` and ages every file: a code file written a moment ago is not vouched for yet.
#[cfg(unix)]
fn commit_and_age(r: &Path) {
    for args in [&["add", "-A"][..], &["commit", "-q", "-m", "records"]] {
        let done = Command::new("git").args(args).current_dir(r).status();
        assert!(done.expect("spawn git").success(), "git {args:?}");
    }
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    for file in records::files_below(r) {
        if !file.starts_with(r.join(".git")) {
            std::fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(written)
                .unwrap();
        }
    }
}

/// A warm read asks git for where the repository stands, its settings, its status and `HEAD`'s commit, and builds no tree.
#[cfg(unix)]
fn builds_no_tree_once_warm(args: &[&str]) {
    let dir = repo();
    let r = dir.path();
    commit_and_age(r);
    let first = canon(r, args);

    let (printed, calls) = git_calls(r, args);
    let answer: Value = serde_json::from_slice(&printed).unwrap();
    assert_eq!(answer["data"], first["data"]);
    assert_eq!(calls, ["rev-parse", "config", "status", "rev-parse"]);
}

/// The check of a pull request takes the code tree the call before it kept, and finding which parts of the linked
/// changes do not read asks nothing of the code.
#[cfg(unix)]
#[test]
fn a_warm_check_of_a_pull_request_builds_no_tree() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "changes",
            "link",
            SAVE,
            "--url",
            "https://github.com/acme/shop/pull/7",
        ],
    );
    commit_and_age(r);
    // a read of the change keeps the code trees
    canon(r, &["changes", "get", SAVE]);
    let (_, calls) = git_calls(r, &["gate", "check", "--pull-request", "7"]);
    let built = ["add", "read-tree", "write-tree"];
    assert!(
        !calls.iter().any(|call| built.contains(&call.as_str())),
        "{calls:?}"
    );
}

/// What this process has read of the files that lie in `.canon` itself: records lie in folders under it.
fn reads_of_settings(repo: &Path) -> usize {
    let canon = repo.join(".canon");
    let in_folders: usize = std::fs::read_dir(&canon)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .map(|folder| reads_under(&folder).files)
        .sum();
    reads_under(&canon).files - in_folders
}

/// A check that lays stale scenarios over the index reads the policy no more for six than for two.
#[test]
fn a_check_reads_the_policy_once_for_every_stale_scenario() {
    let reads = |scenarios: usize| {
        let dir = repo();
        let r = dir.path();
        canon(
            r,
            &["features", "create", "--id", "shop.cart", "--title", "cart"],
        );
        for number in 1..=scenarios {
            let id = format!("shop.cart.{number:02}");
            canon(
                r,
                &[
                    "scenarios",
                    "create",
                    "--id",
                    &id,
                    "--title",
                    &id,
                    "--subject",
                    "shop",
                    "--case",
                    "happy",
                ],
            );
        }
        let before = reads_of_settings(r);
        let line = ["canon", "gate", "check", "--repo", r.to_str().unwrap()];
        let _exit = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
        reads_of_settings(r) - before
    };
    assert_eq!(reads(6), reads(2));
}

/// How many files of `folder` the check of pull request 7 opens: the first, which builds the index and keeps no record it read
/// for that, and one after it.
fn opened_by_checks(repo: &Path, folder: &Path) -> [usize; 2] {
    let check = ["gate", "check", "--pull-request", "7"];
    let count = || {
        let before = reads_under(folder).files;
        here(repo, &check);
        reads_under(folder).files - before
    };
    settle(repo);
    let first = count();
    // stamped anew, so that this process remembers none of them, and indexed by another
    settle(repo);
    canon(repo, &check);
    [first, count()]
}

/// The check of a pull request reads each record of a change it does not judge once: finding which parts of the linked
/// changes do not read opens none of them.
#[test]
fn a_check_of_a_pull_request_opens_another_changes_record_once() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "changes",
            "link",
            SAVE,
            "--url",
            "https://github.com/acme/shop/pull/7",
        ],
    );
    let others = r.join(format!(".canon/ledger/kind=finding/change={PAY}"));
    let held = records::files_below(&others).len();
    assert_eq!(opened_by_checks(r, &others), [2 * held, held]);
}

/// The check of a pull request loads the ledger once: what of the linked change does not read is asked of that load.
#[test]
fn a_check_of_a_pull_request_opens_the_linked_changes_record_once() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "changes",
            "link",
            SAVE,
            "--url",
            "https://github.com/acme/shop/pull/7",
        ],
    );
    let own = r.join(format!(".canon/ledger/kind=finding/change={SAVE}"));
    let held = records::files_below(&own).len();
    assert_eq!(opened_by_checks(r, &own), [2 * held, held]);
}

/// A file only a judgement reads that cannot be listed stops the check as it did before the one load: after a diff that
/// does not read, and never as a change that does not.
#[cfg(unix)]
#[test]
fn a_damaged_event_file_stops_the_check_of_a_pull_request_after_its_diff() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "changes",
            "link",
            SAVE,
            "--url",
            "https://github.com/acme/shop/pull/7",
        ],
    );
    let events = r.join(".canon/ledger/kind=work_event");
    std::fs::create_dir_all(&events).unwrap();
    std::os::unix::fs::symlink("/nonexistent", events.join("bad.json")).unwrap();
    let asked = |more: &[&str]| {
        let out = hermetic::canon()
            .args(["gate", "check", "--pull-request", "7", "--json"])
            .args(more)
            .current_dir(r)
            .output()
            .expect("spawn canon binary");
        let body: Value = serde_json::from_slice(&out.stdout).unwrap();
        (out.status.code(), body["error"]["code"].clone())
    };
    assert_eq!(asked(&[]), (Some(2), Value::from("REPO_INVALID")));
    let diff = ["--diff", "no-such-rev..HEAD"];
    assert_eq!(asked(&diff), (Some(2), Value::from("GATE_DIFF_INVALID")));
}

#[cfg(unix)]
#[test]
fn a_warm_read_of_one_change_builds_no_tree() {
    builds_no_tree_once_warm(&["changes", "get", SAVE]);
}

#[cfg(unix)]
#[test]
fn a_warm_list_of_the_changes_builds_no_tree() {
    builds_no_tree_once_warm(&["changes", "list"]);
}

/// Evidence recorded on other code is judged against the code as it is, record by record. Each record more costs the reading
/// of itself: what is derived from the whole ledger, its 20 scenarios here, is not derived again for it.
#[test]
fn a_list_of_the_changes_derives_the_ledger_once_for_all_the_evidence_it_judges() {
    let stamped = |attested: usize| {
        let dir = repo();
        let r = dir.path();
        let project = ProjectId::parse("root").unwrap();
        let ids: Vec<ScenarioId> = (1..=20)
            .map(|number| ScenarioId::parse(format!("shop.cart.{number:02}")).unwrap())
            .collect();
        let tier = GitTier::new(r.join(".canon/ledger"));
        let by = |kind| {
            let actor = Actor::new("dev-2", RoleId::parse("implementer").unwrap());
            Envelope::current(kind, "2026-01-01T00:00:00Z".parse().unwrap(), actor)
        };
        for id in &ids {
            let scenario = Scenario::new(
                by(RecordKind::Scenario),
                project.clone(),
                id.clone(),
                "t",
                "",
                SpecDigest::of(id.as_str().as_bytes()),
            );
            tier.write(&scenario).unwrap();
        }
        let git = |args: &[&str]| {
            let out = Command::new("git").args(args).current_dir(r).output();
            let out = out.expect("spawn git");
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        let base = git(&["rev-parse", "HEAD"]);
        for id in &ids[..attested] {
            let record = EvidenceRecord::new(
                by(RecordKind::Evidence),
                Some(TaskId::parse("cart-save#1").unwrap()),
                Some(id.clone()),
                None,
                EvidenceVerdict::Faithful,
            )
            .with_project_id(project.clone())
            .with_evidence_sha(Sha::parse(&base).unwrap());
            tier.write(&record).unwrap();
        }
        std::fs::write(r.join("code.rs"), "fn main() {}\n").unwrap();
        git(&["add", "code.rs"]);
        git(&["commit", "-q", "-m", "code"]);
        settle(r);

        let answer = canon(r, &["changes", "list"]);
        let changes = answer["data"]["changes"].as_array().unwrap();
        let save = changes.iter().find(|view| view["change"] == SAVE).unwrap();
        let judged = save["evidence"]["items"].as_array().unwrap();
        assert_eq!(judged.len(), attested);
        for item in judged {
            assert_eq!(item["freshness"], "current", "{item}");
        }
        let before = records_stamped();
        here(r, &["changes", "list"]);
        records_stamped() - before
    };
    assert_eq!(stamped(6) - stamped(2), 4);
}

/// Reads the evidence of a change, recorded on a commit that no branch holds, in a full clone and in a partial one: both
/// say `unknown`, and the partial one does not ask its remote, whether that has the commit or not.
#[cfg(unix)]
fn a_partial_clone_answers_as_a_full_one(remote_has_it: bool) {
    use std::os::unix::fs::PermissionsExt as _;

    let git = |repo: &Path, args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(repo).output();
        let out = out.expect("spawn git");
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        out.status
            .success()
            .then(|| String::from_utf8(out.stdout).unwrap().trim().to_string())
            .ok_or(format!("git {args:?}: {said}"))
    };
    let dir = repo();
    let origin = dir.path();
    let commit = if remote_has_it {
        // held as the host holds the head of a pull request whose branch is gone
        let made = git(
            origin,
            &["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "y"],
        );
        let made = made.unwrap();
        git(origin, &["update-ref", "refs/pull/7/head", &made]).unwrap();
        made
    } else {
        "3".repeat(40)
    };
    let actor = Actor::new("dev-2", RoleId::parse("implementer").unwrap());
    let at = "2026-01-01T00:00:00Z".parse().unwrap();
    let record = EvidenceRecord::new(
        Envelope::current(RecordKind::Evidence, at, actor),
        Some(TaskId::parse("cart-save#1").unwrap()),
        None,
        None,
        EvidenceVerdict::Faithful,
    )
    .with_evidence_sha(Sha::parse(&commit).unwrap());
    let ledger = GitTier::new(origin.join(".canon/ledger"));
    ledger.write(&record).unwrap();
    for args in [
        &["add", "-A", "-f"][..],
        &["commit", "-q", "-m", "records"],
        &["config", "uploadpack.allowFilter", "true"],
        &["config", "uploadpack.allowAnySHA1InWant", "true"],
    ] {
        git(origin, args).unwrap();
    }

    let clones = TempDir::new().unwrap();
    let url = format!("file://{}", origin.display());
    let asked = clones.path().join("asked");
    let serve = clones.path().join("serve");
    let script = format!(
        "#!/bin/sh\necho x >> '{}'\nexec git-upload-pack \"$@\"\n",
        asked.display()
    );
    std::fs::write(&serve, script).unwrap();
    std::fs::set_permissions(&serve, std::fs::Permissions::from_mode(0o755)).unwrap();
    let evidence = |name: &str, flags: &[&str]| {
        let args = [&["clone", "-q"], flags, &[url.as_str(), name]].concat();
        git(clones.path(), &args).unwrap();
        let clone = clones.path().join(name);
        let serve = serve.to_str().unwrap();
        git(&clone, &["config", "remote.origin.uploadpack", serve]).unwrap();
        let answer = canon(&clone, &["changes", "list"]);
        let changes = answer["data"]["changes"].as_array().unwrap();
        let save = changes.iter().find(|view| view["change"] == SAVE).unwrap();
        save["evidence"].clone()
    };
    let full = evidence("full", &[]);
    assert_eq!(full["items"][0]["freshness"], "unknown", "{full}");
    assert_eq!(evidence("partial", &["--filter=blob:none"]), full);
    assert!(!asked.exists(), "the remote was asked");

    let partial = clones.path().join("partial");
    let fetched = git(&partial, &["fetch", "-q", "origin", &commit]);
    assert_eq!(fetched.is_ok(), remote_has_it, "{fetched:?}");
    assert!(asked.exists(), "a fetch leaves its mark");
}

#[cfg(unix)]
#[test]
fn a_partial_clone_asks_no_remote_for_a_commit_the_remote_has() {
    a_partial_clone_answers_as_a_full_one(true);
}

#[cfg(unix)]
#[test]
fn a_partial_clone_asks_no_remote_for_a_commit_nobody_has() {
    a_partial_clone_answers_as_a_full_one(false);
}

/// With a commit named for the code, as a server names one, that commit's tree is kept like any other.
#[test]
fn a_named_commits_tree_is_kept() {
    let dir = repo();
    let r = dir.path();
    // a commit no record names, so that only the code's own tree can put it among the kept ones
    let done = Command::new("git")
        .args(["commit", "-q", "--allow-empty", "-m", "y"])
        .current_dir(r)
        .status();
    assert!(done.expect("spawn git").success());
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(r)
        .output()
        .expect("spawn git");
    let head = String::from_utf8(head.stdout).unwrap().trim().to_string();
    let out = hermetic::canon()
        .args(["changes", "get", SAVE, "--json"])
        .env("CANON_CODE_COMMIT", &head)
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    assert!(out.status.success());
    let kept: Value =
        serde_json::from_slice(&std::fs::read(r.join(".canon/index/code.json")).unwrap()).unwrap();
    assert!(kept["commits"][&head].is_string(), "{kept}");
}

/// [`repo`], with a subject of its own for a third change, and that change's finding.
fn with_another_subject() -> TempDir {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "subjects", "create", "--id", "tax", "--domain", "dev", "--title", "tax",
        ],
    );
    canon(
        r,
        &[
            "changes",
            "create",
            "--id",
            TAX,
            "--subject",
            "tax",
            "--title",
            TAX,
        ],
    );
    note(r, TAX, "1");
    settle(r);
    dir
}

#[test]
fn a_write_about_one_change_opens_no_record_outside_its_subjects() {
    let dir = with_another_subject();
    let r = dir.path();
    // an earlier call indexed the records
    canon(r, &["changes", "get", SAVE]);
    let shown = canon(r, &["briefs", "get", SAVE, "--body"]);
    let digest = format!("{SAVE}={}", shown["data"]["digest"].as_str().unwrap());
    let others = r.join(".canon/ledger/kind=finding/change=cart-tax");
    let reviewer = ["--actor", "rev-1", "--session", "s-rev"];

    let finding = [
        "findings",
        "create",
        "--change",
        SAVE,
        "--round",
        "1",
        "--seq",
        "2",
        "--severity",
        "note",
        "--summary",
        "a note",
        "--promote",
    ];
    here(r, &[&finding[..], &reviewer[..]].concat());
    assert_eq!(reads_under(&others).files, 0);

    let review = [
        "reviews",
        "brief",
        SAVE,
        "--round",
        "1",
        "--verdict",
        "revise",
        "--digest",
        &digest,
    ];
    here(r, &[&review[..], &reviewer[..]].concat());
    assert_eq!(reads_under(&others).files, 0);
    // both wrote
    let change = canon(r, &["changes", "get", SAVE]);
    assert_eq!(findings_of(&change), 2);
    assert_eq!(
        change["data"]["reviews"]["items"].as_array().unwrap().len(),
        1
    );
}

/// The next steps worked out from the records of a change's subjects are those worked out from every record.
#[test]
fn next_steps_from_the_subjects_records_are_those_from_every_record() {
    use canon_cli::next::{Scope, scoped};
    use canon_cli::status::resolve_for_next;

    let dir = with_another_subject();
    let r = dir.path();
    // one change of two subjects, a subject of several changes, and a blocker on one of them
    canon(r, &["subjects", "adopt", "tax", "--change", SAVE]);
    canon(
        r,
        &[
            "findings",
            "create",
            "--change",
            PAY,
            "--round",
            "1",
            "--seq",
            "2",
            "--severity",
            "blocker",
            "--summary",
            "it loses the cart",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--promote",
        ],
    );
    canon(
        r,
        &[
            "features",
            "create",
            "--id",
            "world.cart",
            "--title",
            "Cart",
        ],
    );
    canon(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "world.cart.01",
            "--title",
            "It is saved",
            "--subject",
            "shop",
            "--case",
            "happy",
        ],
    );
    let spec = r.join(".canon/specs/kind=feature/area=world/cart.feature");
    let written = std::fs::read_to_string(&spec).unwrap();
    let tagged = written.replace("@subject:shop", "@subject:shop @flow:cart-save.F1");
    std::fs::write(&spec, tagged).unwrap();
    canon(r, &["inventory", "sync"]);
    // attested before the subject had a change, by records of which one is archived
    attested_long_ago(r, "world.cart.01");
    settle(r);

    let steps = |change: &str, scope: fn(String) -> Scope| {
        let scope = scope(change.to_string());
        let report = resolve_for_next(r, &scope);
        format!("{:?}", scoped(&report, &scope))
    };
    // the steps after a write about a scenario, from its subject's records and from every record
    let of_scenario = |read_as: &Scope| {
        let narrowed = Scope::Scenarios(vec!["world.cart.01".to_string()]);
        format!("{:?}", scoped(&resolve_for_next(r, read_as), &narrowed))
    };
    let agree = |when: &str| {
        for change in [SAVE, PAY, TAX] {
            let picked = steps(change, Scope::ChangeAlone);
            assert_eq!(picked, steps(change, Scope::Change), "{when}: {change}");
        }
        let scenarios = Scope::Scenarios(vec!["world.cart.01".to_string()]);
        assert_eq!(of_scenario(&scenarios), of_scenario(&Scope::Repo), "{when}");
    };
    agree("with briefs to write");
    // a brief that waits for its answer is the subject's only step
    for change in [SAVE, PAY] {
        std::fs::remove_file(r.join(format!(".canon/changes/{change}/brief.md"))).unwrap();
    }
    agree("with an open blocker");
    assert!(steps(PAY, Scope::ChangeAlone).contains("open blocker"));

    // a step that blocks every subject
    let policy = r.join(".canon/policy.yaml");
    let held = std::fs::read_to_string(&policy).unwrap();
    assert!(held.contains("review-missing: error"), "{held}");
    let invalid = held.replace("review-missing: error", "review-missing: 7");
    std::fs::write(&policy, invalid).unwrap();
    agree("with a policy the gate refuses");
    assert!(steps(TAX, Scope::ChangeAlone).contains("canon gate check"));
    std::fs::write(&policy, held).unwrap();

    // a `.feature` file the scenario index lags behind
    append(
        &spec,
        "\n  @subject:tax\n  @case:happy\n  @world.cart.02\n  Scenario: It is taxed\n    Given a step\n",
    );
    agree("with a stale scenario index");
}

/// What refuses a write when every record is read refuses it still, though the record is another subject's.
#[test]
fn a_damaged_record_of_another_change_still_refuses_a_write() {
    let dir = with_another_subject();
    let r = dir.path();
    let shown = canon(r, &["briefs", "get", SAVE, "--body"]);
    let digest = format!("{SAVE}={}", shown["data"]["digest"].as_str().unwrap());
    let theirs = records::record_files(&r.join(".canon/ledger/kind=finding/change=cart-tax"));
    std::fs::write(&theirs[0], "{}\n").unwrap();
    let ledger = r.join(".canon/ledger");
    let held = records::files_below(&ledger);

    for args in [
        &[
            "findings",
            "create",
            "--change",
            SAVE,
            "--round",
            "1",
            "--seq",
            "2",
            "--severity",
            "note",
            "--summary",
            "a note",
            "--promote",
        ][..],
        &[
            "reviews",
            "brief",
            SAVE,
            "--round",
            "1",
            "--verdict",
            "revise",
            "--digest",
            &digest,
        ][..],
    ] {
        let out = hermetic::canon()
            .args(args)
            .args(["--actor", "rev-1", "--session", "s-rev", "--json"])
            .env("CANON_SESSION", "s-rev")
            .current_dir(r)
            .output()
            .expect("spawn canon binary");
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            answer["error"]["code"], "RECORD_CORRUPT",
            "{args:?}: {answer}"
        );
        assert_eq!(records::files_below(&ledger), held, "{args:?}");
    }
}

#[test]
fn closing_a_finding_opens_no_other_changes_readable_finding() {
    let dir = with_another_subject();
    let r = dir.path();
    // an earlier call indexed the records
    canon(r, &["changes", "get", SAVE]);
    let close = [
        "findings",
        "close",
        "cart-save_1_1",
        "--disposition",
        "rejected",
        "--role",
        "reviewer",
        "--reason",
        "not so",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--promote",
    ];
    here(r, &close);
    assert_eq!(
        reads_under(&r.join(".canon/ledger/kind=finding/change=cart-tax")).files,
        0
    );
    let change = canon(r, &["changes", "get", SAVE]);
    assert_eq!(
        change["data"]["findings"]["items"][0]["record"]["disposition"], "rejected",
        "{change}"
    );
}

/// What refuses a close when every finding is read refuses it still, though the finding is another change's.
#[cfg(unix)]
#[test]
fn a_damaged_finding_of_another_change_still_refuses_a_close() {
    let dir = with_another_subject();
    let r = dir.path();
    canon(r, &["changes", "get", SAVE]);
    let link = r.join(".canon/ledger/kind=finding/change=cart-tax/cart-tax_1_9_00000000.json");
    std::os::unix::fs::symlink(r.join("canon.yaml"), link).unwrap();
    let ledger = r.join(".canon/ledger");
    let held = records::files_below(&ledger);

    let out = hermetic::canon()
        .args([
            "findings",
            "close",
            "cart-save_1_1",
            "--disposition",
            "rejected",
            "--role",
            "reviewer",
            "--reason",
            "not so",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--json",
        ])
        .env("CANON_SESSION", "s-rev")
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["error"]["code"], "REPO_INVALID", "{answer}");
    assert_eq!(
        answer["error"]["message"],
        "policy: refusing to traverse symlink `kind=finding/change=cart-tax/cart-tax_1_9_00000000.json`",
        "{answer}"
    );
    assert_eq!(records::files_below(&ledger), held);
}

/// The records of the other change a workflow standing would open: its tagged finding and its event.
#[test]
fn a_workflows_standing_opens_no_other_changes_tagged_record_or_event() {
    let dir = repo();
    let r = dir.path();
    let config = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    let config = format!("{}\nworkflows:\n  root: workflows\n", config.trim_end());
    std::fs::write(r.join("canon.yaml"), config).unwrap();
    std::fs::create_dir_all(r.join("workflows/delivery")).unwrap();
    std::fs::write(r.join("workflows/delivery/1.0.0.yaml"), DELIVERY).unwrap();
    canon(r, &["workflows", "lock"]);
    let tag = ["--workflow", "delivery@1.0.0", "--step", "plan"];
    for change in [SAVE, PAY] {
        canon(r, &[&["workflows", "done", change][..], &tag].concat());
        let finding = [
            "findings",
            "create",
            "--change",
            change,
            "--round",
            "1",
            "--seq",
            "2",
            "--severity",
            "note",
            "--summary",
            "a note",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--promote",
        ];
        canon(r, &[&finding[..], &tag].concat());
    }
    settle(r);
    let status = canon(r, &["workflows", "status", SAVE]);
    assert_eq!(
        status["data"]["events"].as_array().unwrap().len(),
        1,
        "{status}"
    );
    assert_eq!(
        status["data"]["tags"].as_array().unwrap().len(),
        1,
        "{status}"
    );

    here(r, &["workflows", "status", SAVE]);
    let ledger = r.join(".canon/ledger");
    assert_eq!(
        reads_under(&ledger.join("kind=finding/change=cart-pay")).files,
        0
    );
    for event in records::record_files(&ledger.join("kind=workflow_event")) {
        let name = event.file_name().unwrap().to_str().unwrap();
        if name.starts_with(PAY) {
            assert_eq!(reads_under(&event).files, 0, "{name}");
        }
    }

    // another change's damaged event leaves the answer as it was; one canon refuses to open still refuses
    let theirs = records::record_files(&ledger.join("kind=workflow_event"))
        .into_iter()
        .find(|event| event.to_string_lossy().contains(PAY))
        .unwrap();
    std::fs::write(&theirs, "{}\n").unwrap();
    assert_eq!(
        canon(r, &["workflows", "status", SAVE])["data"],
        status["data"]
    );
    #[cfg(unix)]
    {
        let link = theirs.with_file_name(format!("{PAY}_9_00000000.json"));
        std::os::unix::fs::symlink(r.join("canon.yaml"), link).unwrap();
        let out = hermetic::canon()
            .args(["workflows", "status", SAVE, "--json"])
            .current_dir(r)
            .output()
            .expect("spawn canon binary");
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["error"]["code"], "REPO_INVALID", "{answer}");
    }
}

const DELIVERY: &str = "schema: workflow/1
id: delivery
version: 1.0.0
title: Delivery
steps:
  - id: plan
    title: Plan
    evidence: {required: false, kind: path}
    next: []
";

/// A call refused for its arguments builds no index: it read no record.
#[test]
fn a_write_refused_before_it_reads_a_record_leaves_no_index() {
    let dir = repo();
    let r = dir.path();
    std::fs::remove_dir_all(r.join(".canon/index")).unwrap();
    let ledger = records::files_below(&r.join(".canon/ledger"));
    let create = [
        "findings",
        "create",
        "--change",
        SAVE,
        "--round",
        "1",
        "--seq",
        "2",
        "--severity",
        "note",
        "--summary",
        "a note",
    ];
    let no_file = [&create[..], &["--file-ref", "nope.rs:1"]].concat();
    let half_a_tag = [&create[..], &["--step", "plan"]].concat();
    let close = [
        "findings",
        "close",
        "cart-save_1_1",
        "--disposition",
        "rejected",
        "--role",
        "reviewer",
        "--reason",
        "not so",
        "--workflow",
        "delivery@1.0.0",
    ];
    for args in [no_file.as_slice(), &half_a_tag, &close] {
        let out = hermetic::canon()
            .args(args)
            .args(["--actor", "rev-1", "--session", "s-rev", "--json"])
            .env("CANON_SESSION", "s-rev")
            .current_dir(r)
            .output()
            .expect("spawn canon binary");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(!r.join(".canon/index/records.json").exists(), "{args:?}");
    }
    assert_eq!(records::files_below(&r.join(".canon/ledger")), ledger);
}

/// A new scenario's number is free among all scenarios on record, whosever they are: the next steps of a write offer the
/// one `status` offers.
#[test]
fn the_number_offered_for_a_new_scenario_counts_other_subjects_scenarios() {
    use canon_cli::next::{Scope, scoped};
    use canon_cli::status::resolve_for_next;

    let dir = with_another_subject();
    let r = dir.path();
    // a brief that waits for its answer is the subject's only step
    for change in [SAVE, PAY] {
        std::fs::remove_file(r.join(format!(".canon/changes/{change}/brief.md"))).unwrap();
    }
    canon(
        r,
        &[
            "features",
            "create",
            "--id",
            "world.cart",
            "--title",
            "Cart",
        ],
    );
    let scenario = |id: &str, subject: &str| {
        canon(
            r,
            &[
                "scenarios",
                "create",
                "--id",
                id,
                "--title",
                id,
                "--subject",
                subject,
                "--case",
                "happy",
            ],
        );
    };
    scenario("world.cart.01", "shop");
    scenario("world.cart.02", "tax");
    let agree = |offered: &str, when: &str| {
        canon(r, &["inventory", "sync"]);
        settle(r);
        let steps = |scope: Scope| {
            let report = resolve_for_next(r, &scope);
            format!("{:?}", scoped(&report, &scope))
        };
        let picked = steps(Scope::ChangeAlone(SAVE.to_string()));
        assert_eq!(picked, steps(Scope::Change(SAVE.to_string())), "{when}");
        assert!(picked.contains(offered), "{when}: {picked}");
    };
    agree("--id world.cart.03 ", "beside another subject's scenario");

    // one that a dropped change made is set aside, and its number is free again, as `status` has it
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "the briefs"]);
    std::thread::sleep(std::time::Duration::from_secs(1));
    scenario("world.cart.03", "tax");
    let spec = r.join(".canon/specs/kind=feature/area=world/cart.feature");
    let written = std::fs::read_to_string(&spec).unwrap();
    let at = written.rfind("@subject:tax").unwrap() + "@subject:tax".len();
    let tagged = format!("{} @flow:{TAX}.F1{}", &written[..at], &written[at..]);
    std::fs::write(&spec, tagged).unwrap();
    agree("--id world.cart.04 ", "beside a third");
    canon(
        r,
        &[
            "changes",
            "drop",
            TAX,
            "--reason",
            "not wanted",
            "--ref",
            "issue:1",
            "--approver",
            "Ana",
        ],
    );
    agree("--id world.cart.03 ", "with it set aside");
}

/// A change record written before 0.18 names its one subject as `subject_id`: the brief is judged for that subject, as
/// `status` judges it.
#[test]
fn a_change_record_that_names_one_subject_the_old_way_is_judged_for_it() {
    let dir = repo();
    let r = dir.path();
    canon(
        r,
        &[
            "subjects", "create", "--id", "legacy", "--domain", "dev", "--title", "legacy",
        ],
    );
    canon(r, &["subjects", "move", "legacy", "--to", "specced"]);
    canon(r, &["subjects", "move", "legacy", "--to", "building"]);
    std::fs::write(r.join(".canon/changes/cart-save/brief.md"), APPROVED_BRIEF).unwrap();

    let ledger = r.join(".canon/ledger");
    let held = records::record_files(&ledger.join("kind=change"))
        .into_iter()
        .find(|path| path.to_string_lossy().contains(SAVE))
        .unwrap();
    let mut body: Value = serde_json::from_str(&std::fs::read_to_string(&held).unwrap()).unwrap();
    let record = body.as_object_mut().unwrap();
    record.remove("subject_ids");
    record.remove("digest");
    record.insert("subject_id".into(), "legacy".into());
    record.insert(
        "at".into(),
        (chrono::Utc::now() + chrono::Duration::seconds(1))
            .to_rfc3339()
            .into(),
    );
    GitTier::new(&ledger)
        .write(&RawWrite(RawRecord(body)))
        .unwrap();
    settle(r);

    // `status` reads every record: the brief it shows under `legacy` is this change's
    let status = canon(r, &["status"]);
    let legacy = status["data"]["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|subject| subject["id"] == "legacy")
        .unwrap_or_else(|| panic!("{status}"));
    assert_eq!(legacy["briefs"][0]["change"], SAVE, "{status}");
    // so its flow steps are due, as for any subject that is building
    let out = hermetic::canon()
        .args(["briefs", "check", SAVE, "--json"])
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["data"]["phase"], "building", "{report}");
    let found = report["data"]["findings"].as_array().unwrap();
    let rules: Vec<&Value> = found.iter().map(|finding| &finding["rule"]).collect();
    assert_eq!(rules, ["brief.flow-uncovered"; 2], "{report}");
    assert_eq!(
        canon(r, &["briefs", "get", SAVE])["data"]["counts"],
        report["data"]["counts"]
    );
}

fn git(repo: &Path, args: &[&str]) {
    let done = Command::new("git").args(args).current_dir(repo).status();
    assert!(done.expect("spawn git").success(), "git {args:?}");
}

const APPROVED_BRIEF: &str = "# cart-save

## Intent

Save the cart

Visitors lose their cart when they switch devices.

## Desired outcome

A visitor who signs in sees the saved cart. ==**The cart follows the account.**==

## User flow

1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==
2. F2 The visitor submits a wrong password → sees an error → can retry.

## Step detail

### F1 Submit

The server issues the session. ==**The password is never logged.**==

### F2 Failed submit

Five failures lock the form for thirty seconds.

## Acceptance

- F1: valid credentials open the catalog and set a session cookie.
- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==

## Questions and assumptions

None.

## Out of scope

Social sign-in.

Approved: Ana 2026-10-14 — \"Go.\"
";

/// Before 0.61 a finding stated no stage and only named the review that raised it. One whose review is archived by now
/// makes a write read no other subject's review; nor does the check of the scenario index read every scenario record.
#[test]
fn a_write_over_an_old_finding_opens_no_other_subjects_review_or_scenario_record() {
    let dir = with_scenarios();
    let r = dir.path();
    let shown = canon(r, &["briefs", "get", SAVE, "--body"]);
    let digest = format!("{SAVE}={}", shown["data"]["digest"].as_str().unwrap());
    canon(
        r,
        &[
            "reviews",
            "brief",
            SAVE,
            "--round",
            "1",
            "--verdict",
            "revise",
            "--digest",
            &digest,
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
        ],
    );
    supersede_and_forget_the_stage(r, SAVE);
    no_briefs(r);
    let review = |scenario: &'static str, reviewer: &'static str| {
        [
            "reviews",
            "scenario",
            scenario,
            "--project",
            "root",
            "--actor",
            reviewer,
            "--session",
            reviewer,
            "--role",
            "reviewer",
            "--original-spec-ref",
            "cart.feature",
        ]
    };
    canon(r, &review("levy.vat.01", "rev-2"));
    settle(r);
    canon(r, &["changes", "get", SAVE]);

    let others = r.join(".canon/ledger/kind=review/area=levy");
    let scenarios = r.join(".canon/ledger/kind=scenario");
    let own = records::record_files(&scenarios)
        .iter()
        .filter(|file| {
            let held = std::fs::read_to_string(file).unwrap();
            held.contains("world.cart.01")
        })
        .count();
    assert!(own < records::record_files(&scenarios).len());
    assert!(!records::record_files(&others).is_empty());
    let finding = [
        "findings",
        "create",
        "--change",
        SAVE,
        "--round",
        "1",
        "--seq",
        "2",
        "--severity",
        "note",
        "--summary",
        "a note",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--promote",
    ];
    let add = [
        "evidence",
        "add",
        "--scenario",
        "world.cart.01",
        "--project",
        "root",
        "--class",
        "test-run",
        "--ref",
        "a run",
        "--actor",
        "dev-1",
        "--role",
        "implementer",
        "--promote",
    ];
    for write in [&add[..], &review("world.cart.01", "rev-3")] {
        here(r, write);
        assert_eq!(reads_under(&others).files, 0, "{write:?}");
        let read = reads_under(&scenarios).files;
        assert!(read <= own, "{write:?} read {read} of {own}");
    }
    // a change with no scenario still reads one, to tell that there is any
    here(r, &finding);
    assert_eq!(reads_under(&others).files, 0, "{finding:?}");
    assert_eq!(findings_of(&canon(r, &["changes", "get", SAVE])), 2);
}

/// Moves the plan review of `change` to the archive and rewrites its one finding as a canon before 0.61 wrote it:
/// without a stage, naming that review.
fn supersede_and_forget_the_stage(repo: &Path, change: &str) {
    let reviews = repo.join(".canon/ledger/kind=review");
    let (plan, review_id) = records::record_files(&reviews)
        .into_iter()
        .find_map(|file| {
            let body = records::records_in(&file).pop()?;
            (body["change_id"] == change).then(|| (file, body["review_id"].clone()))
        })
        .expect("the plan review");
    let archived = repo
        .join(".canon/archive/kind=review")
        .join(plan.strip_prefix(&reviews).unwrap());
    std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
    std::fs::rename(plan, archived).unwrap();

    let folder = repo.join(format!(".canon/ledger/kind=finding/change={change}"));
    let file = records::record_files(&folder).pop().expect("the finding");
    let mut body = records::records_in(&file).pop().unwrap();
    body.as_object_mut().unwrap().remove("stage");
    body["review_id"] = review_id;
    canon_model::envelope_check::seal_record(RecordKind::Finding, &mut body).unwrap();
    let relative =
        canon_store::partition::expected_relative_path(RecordKind::Finding, &body).unwrap();
    std::fs::remove_file(file).unwrap();
    let text = serde_json::to_string_pretty(&body).unwrap();
    std::fs::write(repo.join(".canon/ledger").join(relative), text).unwrap();
    settle(repo);
}

/// The index records of `scenario`, every generation.
fn indexed(repo: &Path, scenario: &str) -> Vec<Value> {
    let mut records = records::records_below(&repo.join(".canon/ledger/kind=scenario"));
    records.retain(|record| record["scenario_id"] == scenario);
    records
}

/// The `.feature` file that holds `scenario`, its text up to the scenario's tags, and the rest.
fn feature_of(repo: &Path, scenario: &str) -> (std::path::PathBuf, String, String) {
    let tag = format!("@{scenario}");
    let (file, mut before) = records::files_below(&repo.join(".canon/specs"))
        .into_iter()
        .map(|file| {
            let text = std::fs::read_to_string(&file).unwrap();
            (file, text)
        })
        .find(|(_, text)| text.contains(&tag))
        .expect("the feature of the scenario");
    let at = before[..before.find(&tag).unwrap()]
        .rfind('\n')
        .map_or(0, |end| end + 1);
    let block = before.split_off(at);
    (file, before, block)
}

/// A write skips the check of the scenario index only while the record index vouches for every file under it.
#[test]
fn a_file_changed_by_hand_after_the_index_was_built_is_seen_by_the_next_write() {
    let edit = |r: &Path| {
        let (file, before, block) = feature_of(r, "world.cart.01");
        let block = block.replace("It is kept", "It is kept twice");
        std::fs::write(file, before + &block).unwrap();
    };
    let added = |r: &Path| {
        let (file, before, block) = feature_of(r, "world.cart.01");
        let tags = &before[before.rfind("  # canon:").expect("who wrote the scenario")..];
        let second = block.replace("world.cart.01", "world.cart.02");
        std::fs::write(file, format!("{before}{block}\n{tags}{second}")).unwrap();
    };
    let removed = |r: &Path| {
        // a feature left with no scenario is refused by the sync, so the file goes
        std::fs::remove_file(feature_of(r, "levy.vat.01").0).unwrap();
    };
    let record_gone = |r: &Path| {
        let file = records::record_files(&r.join(".canon/ledger/kind=scenario"))
            .into_iter()
            .find(|file| {
                std::fs::read_to_string(file)
                    .unwrap()
                    .contains("levy.vat.01")
            })
            .expect("the index record");
        std::fs::remove_file(file).unwrap();
    };
    let torn_index = |r: &Path| {
        let index = r.join(".canon/index/records.json");
        let held = std::fs::read(&index).unwrap();
        std::fs::write(index, &held[..held.len() / 2]).unwrap();
        edit(r);
    };
    type Case<'a> = (
        &'a str,
        &'a dyn Fn(&Path),
        &'a dyn Fn(&Path, &[Value]) -> bool,
    );
    // a new generation may take the place of the one before it
    let rewritten = |r: &Path, before: &[Value]| indexed(r, "world.cart.01") != before;
    let cases: [Case; 5] = [
        ("a scenario edited", &edit, &rewritten),
        ("a scenario added", &added, &|r, _| {
            indexed(r, "world.cart.02").len() == 1
        }),
        ("a scenario removed", &removed, &|r, _| {
            indexed(r, "levy.vat.01")
                .iter()
                .any(|record| record["removed"] == true)
        }),
        ("an index record removed", &record_gone, &|r, _| {
            indexed(r, "levy.vat.01").len() == 1
        }),
        ("a half-written record index", &torn_index, &rewritten),
    ];
    let mut missed = Vec::new();
    for (case, change, seen) in cases {
        let dir = with_scenarios();
        let r = dir.path();
        no_briefs(r);
        canon(r, &["changes", "get", SAVE]);
        let before = indexed(r, "world.cart.01");
        change(r);
        canon(
            r,
            &[
                "evidence",
                "add",
                "--scenario",
                "world.cart.01",
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                case,
                "--role",
                "implementer",
                "--promote",
            ],
        );
        if !seen(r, &before) {
            missed.push(case);
        }
    }
    assert_eq!(missed, Vec::<&str>::new());
}

/// What a `changes get` says, having said nothing on the error stream.
fn quietly_got(repo: &Path) -> Value {
    let out = hermetic::canon()
        .args(["changes", "get", SAVE, "--json"])
        .env("CANON_ACTOR", "dev-1")
        .env("CANON_SESSION", "s-dev")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    serde_json::from_slice::<Value>(&out.stdout).unwrap()["data"].clone()
}

/// Two versions of canon that take turns in one checkout each build the index anew, saying nothing; a checkout that
/// cannot be written answers all the same.
#[cfg(unix)]
#[test]
fn an_index_another_canon_wrote_is_built_again_silently_and_a_read_only_checkout_answers() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = repo();
    let r = dir.path();
    let answer = quietly_got(r);
    let index = r.join(".canon/index/records.json");
    let older = || {
        let held = std::fs::read_to_string(&index).unwrap();
        assert!(held.contains(" records 11\""), "this canon's index");
        std::fs::write(&index, held.replacen(" records 11\"", " records 9\"", 1)).unwrap();
    };
    for _ in 0..2 {
        older();
        assert_eq!(quietly_got(r), answer);
    }
    older();
    let written = [r.join(".canon"), r.join(".canon/index")];
    let mode = |mode| {
        for folder in &written {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    mode(0o555);
    let read_only = std::panic::catch_unwind(|| quietly_got(r));
    mode(0o755);
    assert_eq!(read_only.expect("a read-only checkout answers"), answer);
}

/// Without a brief no change asks to be approved before evidence of its subject is recorded.
fn no_briefs(repo: &Path) {
    for change in [SAVE, PAY, TAX] {
        std::fs::remove_file(repo.join(format!(".canon/changes/{change}/brief.md"))).unwrap();
    }
}

#[test]
fn a_name_no_review_goes_by_makes_a_write_read_every_review() {
    let dir = with_scenarios();
    let r = dir.path();
    no_briefs(r);
    canon(
        r,
        &[
            "reviews",
            "scenario",
            "levy.vat.01",
            "--project",
            "root",
            "--actor",
            "rev-2",
            "--session",
            "s-rev-2",
            "--role",
            "reviewer",
            "--original-spec-ref",
            "vat.feature",
        ],
    );
    let folder = r.join(".canon/ledger/kind=finding/change=cart-save");
    let file = records::record_files(&folder).pop().expect("the finding");
    let mut body = records::records_in(&file).pop().unwrap();
    body.as_object_mut().unwrap().remove("stage");
    body["review_id"] = "01JZZZZZZZZZZZZZZZZZZZZZZZ".into();
    canon_model::envelope_check::seal_record(RecordKind::Finding, &mut body).unwrap();
    let relative =
        canon_store::partition::expected_relative_path(RecordKind::Finding, &body).unwrap();
    std::fs::remove_file(file).unwrap();
    let text = serde_json::to_string_pretty(&body).unwrap();
    std::fs::write(r.join(".canon/ledger").join(relative), text).unwrap();
    settle(r);
    canon(r, &["changes", "get", SAVE]);

    here(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "world.cart.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "a run",
            "--actor",
            "dev-1",
            "--role",
            "implementer",
            "--promote",
        ],
    );
    assert!(reads_under(&r.join(".canon/ledger/kind=review/area=levy")).files > 0);
}

#[test]
fn a_write_parses_the_record_index_once_and_lists_a_kind_again_only_after_writing_it() {
    let dir = with_scenarios();
    let r = dir.path();
    no_briefs(r);
    let add = |proof: &'static str| {
        [
            "evidence",
            "add",
            "--scenario",
            "world.cart.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            proof,
            "--actor",
            "dev-1",
            "--role",
            "implementer",
            "--promote",
        ]
    };
    let review = [
        "reviews",
        "scenario",
        "world.cart.01",
        "--project",
        "root",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--role",
        "reviewer",
        "--original-spec-ref",
        "cart.feature",
    ];
    let finding = [
        "findings",
        "create",
        "--change",
        SAVE,
        "--round",
        "1",
        "--seq",
        "2",
        "--severity",
        "note",
        "--summary",
        "another note",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--promote",
    ];
    // an earlier write indexed the records
    canon(r, &add("first run"));
    settle(r);
    for (args, written) in [
        (&add("second run")[..], "evidence"),
        (&review, "review"),
        (&finding, "finding"),
    ] {
        let before = work_count::on_this_thread();
        here(r, args);
        let done = work_count::on_this_thread().since(&before);
        assert_eq!(done.index_parses, 1, "{args:?}: {done:?}");
        assert!(!done.listings.is_empty(), "{args:?}: {done:?}");
        for (kind, count) in &done.listings {
            // once before the write, and once more for the steps after it where the write changed what is there
            let after_write = usize::from(kind.split(['/', ' ']).nth(1) == Some(written));
            assert!(*count <= 1 + after_write, "{args:?}: {done:?}");
        }
        settle(r);
    }
}
