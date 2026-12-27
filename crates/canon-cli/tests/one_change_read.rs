//! A command about one change opens the record files of that change and no other change's (#374), and answers from the
//! records as they stand: what was added or damaged since an earlier call indexed them is in the answer.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::path::Path;
use std::process::Command;

use canon_model::evidence::RawRecord;
use canon_store::git_tier::{reads_under, FileStamp, GitTier};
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
    for file in records::files_below(&repo.join(".canon/ledger")) {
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
    // no brief, so none waits for an approval
    for change in [SAVE, PAY] {
        std::fs::remove_file(r.join(format!(".canon/changes/{change}/brief.md"))).unwrap();
    }
    // the second attestation supersedes the first, which the archive then holds
    for proof in ["first run", "second run"] {
        canon(
            r,
            &[
                "evidence",
                "add",
                "--task",
                "cart-save#1",
                "--class",
                "test-run",
                "--ref",
                proof,
                "--role",
                "implementer",
                "--promote",
            ],
        );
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
        flipped.contains("2 evidence records (2 faithful); latest: second run"),
        "{flipped}"
    );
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

/// A warm read asks git for where the repository stands, its settings, its status and `HEAD`'s commit, and builds no tree.
/// Counted by a `git` on the path that notes each call in `$CALLS` and runs the real one.
#[cfg(unix)]
fn builds_no_tree_once_warm(args: &[&str]) {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = repo();
    let r = dir.path();
    for args in [&["add", "-A"][..], &["commit", "-q", "-m", "records"]] {
        let done = Command::new("git").args(args).current_dir(r).status();
        assert!(done.expect("spawn git").success(), "git {args:?}");
    }
    // a code file written a moment ago is not vouched for yet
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
    let first = canon(r, args);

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
        .current_dir(r)
        .output()
        .expect("spawn canon binary");

    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["data"], first["data"]);
    let calls = std::fs::read_to_string(&calls).unwrap();
    assert_eq!(
        calls.lines().map(subcommand).collect::<Vec<_>>(),
        ["rev-parse", "config", "status", "rev-parse"],
        "{calls}"
    );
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
    use canon_cli::next::{scoped, Scope};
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
    settle(r);

    let steps = |change: &str, scope: fn(String) -> Scope| {
        let scope = scope(change.to_string());
        let report = resolve_for_next(r, &scope);
        format!("{:?}", scoped(&report, &scope))
    };
    let agree = |when: &str| {
        for change in [SAVE, PAY, TAX] {
            let picked = steps(change, Scope::ChangeAlone);
            assert_eq!(picked, steps(change, Scope::Change), "{when}: {change}");
        }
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
    assert!(held.contains("require_evidence: true"), "{held}");
    let invalid = held.replace("require_evidence: true", "require_evidence: 7");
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
    use canon_cli::next::{scoped, Scope};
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
