//! Which commands open the archive and the migration records, and which files of them (#374).
//!
//! The archive keeps every superseded version, so in a large repository it is most of the record files; a migration record
//! lists what a whole migration touched, so it can be the largest one. A command that asks about one change opens neither,
//! and nor does `canon status` unless a rule judges history; a write of one record opens the versions of that record; the
//! gate check and artifact pruning judge all of them. The commands run in this process and the record files they read are
//! counted by [`canon_store::git_tier::reads_under`]; no test here looks at a clock. Tests named `ledger_unread_NN_…`
//! prove scenario `ledger.unread.NN`.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};

use canon_gate::{check_set, FailureClass, GateContext, GateCtx, Violation};
use canon_model::{
    Actor, ChangeId, Envelope, EvidenceRecord, EvidenceVerdict, Finding, FindingSeverity,
    PlanReview, PlanVerdict, ProjectId, ProvenanceRef, RecordActivity, RecordKind, Review,
    ReviewId, RoleId, ScenarioId, SessionId,
};
use canon_policy::SchemaRegistry;
use canon_store::git_tier::{reads_under, scans_on_this_thread, FileStamp, GitTier};
use canon_store::tier::Tier as _;
use chrono::{Duration, Utc};
use clap::Parser as _;
use serde_json::Value;
use tempfile::TempDir;

const CHANGE: &str = "cart-save";
const SCENARIO: &str = "cart.save.01";

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", "impl-1")
        .env("CANON_SESSION", "s-impl")
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn setup(repo: &Path, args: &[&str]) {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

/// One subject, one change, and one scenario attested three times: the ledger holds the last attestation, the archive two.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    setup(r, &["init", "--no-harness", "--no-agents-md"]);
    setup(
        r,
        &[
            "subjects", "create", "--id", "shop", "--domain", "dev", "--title", "shop",
        ],
    );
    setup(
        r,
        &[
            "changes",
            "create",
            "--id",
            CHANGE,
            "--subject",
            "shop",
            "--title",
            "Save a cart",
        ],
    );
    let ledger = GitTier::new(r.join(".canon/ledger"));
    for offset in [-30, -20, -10] {
        let actor = Actor::new("impl-1", RoleId::parse("implementer").unwrap())
            .with_session(SessionId::parse("s-impl").unwrap());
        let record = EvidenceRecord::new(
            Envelope::current(
                RecordKind::Evidence,
                Utc::now() + Duration::seconds(offset),
                actor,
            )
            .with_activity(RecordActivity::Verification),
            None,
            Some(ScenarioId::parse(SCENARIO).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("demo").unwrap());
        ledger.write(&record).unwrap();
    }
    assert_eq!(
        archived(r).len(),
        2,
        "the two older attestations are archived"
    );
    dir
}

fn archived(repo: &Path) -> Vec<PathBuf> {
    records::record_files(&repo.join(".canon/archive/kind=evidence"))
}

/// Review the scenario twice, so the archive holds the older review.
fn archive_a_review(repo: &Path) {
    let ledger = GitTier::new(repo.join(".canon/ledger"));
    for offset in [-20, -10] {
        let actor = Actor::new("rev-1", RoleId::parse("reviewer").unwrap())
            .with_session(SessionId::parse("s-rev").unwrap());
        let review = Review::new(
            Envelope::current(
                RecordKind::Review,
                Utc::now() + Duration::seconds(offset),
                actor,
            )
            .with_activity(RecordActivity::ScenarioReview),
            ProjectId::parse("demo").unwrap(),
            ScenarioId::parse(SCENARIO).unwrap(),
            "rev-1",
            "0".repeat(40),
            ProvenanceRef::OriginalSpecRef("docs/prd.md".into()),
        );
        ledger.write(&review).unwrap();
    }
    let archived = records::record_files(&repo.join(".canon/archive/kind=review"));
    assert_eq!(archived.len(), 1, "the older review is archived");
}

/// Give every archived record and migration record the age it has in a repository in use: a file written in the last
/// seconds ([`FileStamp::SETTLE`]) is read again each time, whoever asks.
fn settle(repo: &Path) {
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    let mut files = records::files_below(&repo.join(".canon/archive"));
    files.extend(records::files_below(&repo.join(MIGRATIONS)));
    for file in files {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
}

/// The record files under `dir` of `repo` that `canon <args>` reads, run in this process.
fn reads_of(repo: &Path, dir: &str, args: &[&str]) -> (ExitCode, usize) {
    let mut line = vec!["canon"];
    line.extend_from_slice(args);
    line.extend(["--json", "--repo", repo.to_str().unwrap()]);
    let dir = repo.join(dir);
    let before = reads_under(&dir).files;
    let code = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
    (code, reads_under(&dir).files - before)
}

/// The archived record files `canon <args>` reads, run in this process.
fn archive_reads(repo: &Path, args: &[&str]) -> (ExitCode, usize) {
    reads_of(repo, ".canon/archive", args)
}

/// Change an archived record after it was written: its digest no longer holds.
fn damage(repo: &Path) {
    let path = &archived(repo)[0];
    let text = std::fs::read_to_string(path).unwrap();
    let changed = text.replace("impl-1", "impl-2");
    assert_ne!(text, changed);
    std::fs::write(path, changed).unwrap();
}

#[test]
fn asking_about_one_change_opens_no_archived_record() {
    let dir = repo();
    let shown = canon(dir.path(), &["briefs", "get", CHANGE, "--body", "--json"]);
    let shown: Value = serde_json::from_slice(&shown.stdout).unwrap();
    let digest = format!("{CHANGE}={}", shown["data"]["digest"].as_str().unwrap());
    let review = [
        "reviews",
        "brief",
        CHANGE,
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
    ];
    let raised = canon(
        dir.path(),
        &[
            "findings",
            "create",
            "--change",
            CHANGE,
            "--round",
            "1",
            "--seq",
            "9",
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
    assert!(raised.status.success(), "{raised:?}");
    let close = [
        "findings",
        "close",
        "cart-save_1_9",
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
    ];
    // the brief is unwritten, so the check says so
    for (args, exit) in [
        (&["briefs", "get", CHANGE][..], ExitCode::SUCCESS),
        (&["briefs", "check", CHANGE][..], ExitCode::from(1)),
        (&review[..], ExitCode::SUCCESS),
        (&close[..], ExitCode::SUCCESS),
        (&["workflows", "status", CHANGE][..], ExitCode::SUCCESS),
    ] {
        assert_eq!(archive_reads(dir.path(), args), (exit, 0), "canon {args:?}");
    }
}

#[test]
fn recording_a_finding_opens_no_archived_record() {
    let dir = repo();
    let (_, reads) = archive_reads(
        dir.path(),
        &[
            "findings",
            "create",
            "--change",
            CHANGE,
            "--severity",
            "note",
            "--round",
            "1",
            "--seq",
            "1",
            "--actor",
            "rev-1",
            "--summary",
            "x",
        ],
    );
    assert_eq!(reads, 0, "neither for the record nor for the next step");
    assert!(
        dir.path().join(".canon/ledger/kind=finding").is_dir()
            || dir.path().join(".canon/staging").is_dir(),
        "the finding is written"
    );
}

#[test]
fn the_gate_reads_each_archived_record_once() {
    let dir = repo();
    archive_a_review(dir.path());
    let policy = std::fs::read_to_string(dir.path().join(".canon/policy.yaml")).unwrap();
    assert!(
        policy.contains("\nreviews:"),
        "the review round cap reads the archived reviews: {policy}"
    );
    settle(dir.path());
    let files = records::files_below(&dir.path().join(".canon/archive")).len();
    let (_, reads) = archive_reads(dir.path(), &["gate", "check"]);
    assert_eq!(reads, files);
}

const MIGRATIONS: &str = ".canon/ledger/kind=preservation_event";

/// The migration record files of the ledger.
fn migrations(repo: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(repo.join(MIGRATIONS))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

/// A person approves the policy in force, which canon records with a migration record.
fn approve_policy(repo: &Path, more: &[&str]) {
    let mut args = vec!["policy", "approve", "--approver", "alice", "--note", "ok"];
    args.extend_from_slice(more);
    setup(repo, &args);
}

/// A brief of [`CHANGE`], its author recorded, that a person can approve.
fn write_brief(repo: &Path) {
    let dir = repo.join(".canon/changes").join(CHANGE);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("brief.md"),
        "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n",
    )
    .unwrap();
    setup(repo, &["briefs", "attribute", CHANGE]);
}

#[test]
fn ledger_unread_01_a_call_about_one_change_and_status_open_no_migration_record() {
    let dir = repo();
    let r = dir.path();
    write_brief(r);
    approve_policy(r, &[]);
    setup(
        r,
        &["features", "create", "--id", "shop.cart", "--title", "Cart"],
    );
    setup(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "shop.cart.01",
            "--title",
            "It is saved",
            "--subject",
            "shop",
            "--case",
            "happy",
            "--change",
            CHANGE,
            "--flow",
            "F1",
        ],
    );
    for step in ["specced", "building"] {
        setup(r, &["subjects", "move", "shop", "--to", step]);
    }
    let shown: Value =
        serde_json::from_slice(&canon(r, &["briefs", "get", CHANGE, "--body"]).stdout).unwrap();
    let bound = format!("{CHANGE}={}", shown["data"]["digest"].as_str().unwrap());
    let calls: [&[&str]; 7] = [
        &["briefs", "get", CHANGE],
        &["briefs", "check", CHANGE],
        &[
            "reviews",
            "brief",
            CHANGE,
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s-r3",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &bound,
        ],
        &[
            "briefs",
            "approve",
            CHANGE,
            "--approver",
            "alice",
            "--note",
            "ok",
        ],
        &[
            "evidence",
            "add",
            "--project",
            "root",
            "--scenario",
            "shop.cart.01",
            "--class",
            "test-run",
            "--ref",
            "run",
            "--role",
            "implementer",
            "--actor",
            "impl",
            "--promote",
        ],
        &[
            "findings",
            "create",
            "--change",
            CHANGE,
            "--severity",
            "note",
            "--round",
            "1",
            "--seq",
            "1",
            "--actor",
            "rev-1",
            "--summary",
            "x",
        ],
        &["status"],
    ];
    for args in calls {
        let (code, reads) = reads_of(r, MIGRATIONS, args);
        assert_eq!((code, reads), (ExitCode::SUCCESS, 0), "canon {args:?}");
    }
    let (_, reads) = reads_of(r, MIGRATIONS, &["gate", "check"]);
    assert_eq!(
        reads,
        migrations(r).len(),
        "the gate check judges every record"
    );
}

#[test]
fn ledger_unread_02_a_damaged_migration_record_leaves_the_answers_and_fails_the_gate() {
    let dir = repo();
    let r = dir.path();
    write_brief(r);
    approve_policy(r, &[]);
    let brief = canon(r, &["briefs", "get", CHANGE]);
    let unchanged_answers = || {
        let after = canon(r, &["briefs", "get", CHANGE]);
        assert_eq!(after.status.code(), brief.status.code());
        assert_eq!(
            String::from_utf8_lossy(&after.stdout),
            String::from_utf8_lossy(&brief.stdout)
        );
        let status = canon(r, &["status"]);
        let text = String::from_utf8_lossy(&status.stdout);
        assert!(status.status.success(), "{text}");
        assert!(!text.contains("LEDGER_"), "{text}");
    };

    let record = migrations(r).remove(0);
    let text = std::fs::read_to_string(&record).unwrap();
    let changed = text.replace("alice", "mallory");
    assert_ne!(text, changed);
    std::fs::write(&record, changed).unwrap();
    unchanged_answers();
    let gate = canon(r, &["gate", "check"]);
    let text = String::from_utf8_lossy(&gate.stdout);
    assert_eq!(gate.status.code(), Some(1), "{text}");
    assert!(text.contains("record-digest-mismatch"), "{text}");
    assert_eq!(canon(r, &["artifacts", "prune"]).status.code(), Some(2));

    // A record that cannot be opened at all stops the gate check and no other call.
    #[cfg(unix)]
    {
        std::fs::remove_file(&record).unwrap();
        std::os::unix::fs::symlink(r.join("canon.yaml"), &record).unwrap();
        unchanged_answers();
        let gate = canon(r, &["gate", "check"]);
        let text = String::from_utf8_lossy(&gate.stdout);
        assert!(!gate.status.success(), "{text}");
        assert!(text.contains("symlink"), "{text}");
    }
}

#[test]
fn ledger_unread_03_recovery_and_a_repeated_key_still_find_their_migration_record() {
    let dir = repo();
    let r = dir.path();
    approve_policy(r, &["--idempotency-key", "pol-1"]);
    // Without the kept answer to the first call, the key is found in its migration record alone.
    std::fs::remove_dir_all(r.join(".canon/migrate/idempotency")).unwrap();
    let again = hermetic::canon()
        .args(["policy", "approve", "--approver", "alice", "--note", "ok"])
        .args(["--idempotency-key", "pol-1"])
        .env("CANON_ACTOR", "impl-1")
        .env("CANON_SESSION", "s-impl")
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    let text = String::from_utf8_lossy(&again.stdout);
    assert!(
        text.contains("already recorded under idempotency key"),
        "{text}"
    );
    assert_eq!(migrations(r).len(), 1);

    // An approval cut off after its record was written, before its journal was deleted.
    std::fs::write(
        r.join(".canon/policy.yaml"),
        "spec_coverage:\n  require_evidence: false\n",
    )
    .unwrap();
    let cut = hermetic::canon()
        .args(["policy", "approve", "--approver", "alice", "--note", "two"])
        .env("CANON_TEST_FAIL_OP_AT", "after-promote")
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    assert!(!cut.status.success());
    let journals = || std::fs::read_dir(r.join(".canon/migrate/ops")).map_or(0, Iterator::count);
    assert_eq!(journals(), 1);
    let (code, reads) = reads_of(r, MIGRATIONS, &["gate", "promote"]);
    assert_eq!(
        (code, reads),
        (ExitCode::SUCCESS, 1),
        "the record of the unfinished operation alone"
    );
    assert_eq!(journals(), 0);
    assert_eq!(migrations(r).len(), 2, "finished, not written again");
}

#[test]
fn ledger_unread_04_status_opens_and_lists_no_archived_record_without_a_history_rule() {
    let dir = repo();
    let r = dir.path();
    let (code, reads) = archive_reads(r, &["status"]);
    assert_eq!((code, reads), (ExitCode::SUCCESS, 0));
    let text = String::from_utf8(canon(r, &["status"]).stdout).unwrap();
    assert!(
        text.contains(".canon/ledger/kind=evidence"),
        "the answer lists what it read: {text}"
    );
    assert!(!text.contains(".canon/archive"), "{text}");

    // In the last days of advisory mode status asks the gate's rules what will block, and judges no record for it.
    let path = r.join(".canon/policy.yaml");
    let until = (Utc::now() + Duration::days(3)).date_naive();
    let policy = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        format!("{policy}\nadvisory: {{ until: {until}, reason: record only }}\n"),
    )
    .unwrap();
    approve_policy(r, &[]);
    let (code, reads) = archive_reads(r, &["status"]);
    assert_eq!((code, reads), (ExitCode::SUCCESS, 0));
    let status: Value = serde_json::from_slice(&canon(r, &["status"]).stdout).unwrap();
    assert!(
        status["data"]["advisoryMode"]["ending"].is_object(),
        "{status}"
    );
}

#[test]
fn ledger_unread_05_a_damaged_archive_fails_gate_and_prune_and_status_says_nothing() {
    let dir = repo();
    let r = dir.path();
    let brief = canon(r, &["briefs", "get", CHANGE]);
    damage(r);

    let gate = canon(r, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(1));
    let text = String::from_utf8_lossy(&gate.stdout);
    assert!(text.contains("record-digest-mismatch"), "{text}");

    for args in [
        &["artifacts", "prune"][..],
        &["artifacts", "prune", "--commit"],
    ] {
        let mut args = args.to_vec();
        let digest = format!("sha256:{}", "0".repeat(64));
        if args.contains(&"--commit") {
            args.extend(["--plan-digest", &digest]);
        }
        let prune = canon(r, &args);
        let text = String::from_utf8_lossy(&prune.stdout);
        assert_eq!(prune.status.code(), Some(2), "{args:?}: {text}");
        assert!(!text.contains("PLAN_STALE"), "{args:?}: {text}");
    }

    let status = canon(r, &["status"]);
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(status.status.success(), "{text}");
    assert!(!text.contains("LEDGER_"), "{text}");

    let after = canon(r, &["briefs", "get", CHANGE]);
    assert_eq!(after.status.code(), brief.status.code());
    assert_eq!(
        String::from_utf8_lossy(&after.stdout),
        String::from_utf8_lossy(&brief.stdout),
        "a question about one change does not depend on the archive"
    );

    // An archived record that cannot be opened at all is the gate check's to report too.
    let record = &archived(r)[1];
    std::fs::remove_file(record).unwrap();
    std::os::unix::fs::symlink(r.join("canon.yaml"), record).unwrap();
    let status = canon(r, &["status"]);
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(status.status.success(), "{text}");
    assert!(!text.contains("LEDGER_"), "{text}");
    assert!(!canon(r, &["gate", "check"]).status.success());

    // A damaged current record is still warned of.
    tamper(&records::record_files(
        &r.join(".canon/ledger/kind=evidence"),
    ));
    let status = canon(r, &["status"]);
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(text.contains("LEDGER_RECORDS_UNREADABLE"), "{text}");
}

/// The context a gate check judges and what its rules found in it, in this process.
fn judge(repo: &Path) -> (GateContext, Vec<Violation>) {
    let context = GateContext::load_to_judge(
        GateCtx::from_repo(repo),
        &SchemaRegistry::load(),
        Utc::now(),
    )
    .unwrap();
    let found = check_set(false)
        .iter()
        .flat_map(|check| check.run(&context))
        .collect();
    (context, found)
}

/// The record files under `dir` of `repo` that `read` opens: what a context does not hold it opens again.
fn opened(repo: &Path, dir: &str, read: impl FnOnce()) -> usize {
    let dir = repo.join(dir);
    let before = reads_under(&dir).files;
    read();
    reads_under(&dir).files - before
}

/// Neither the archived test results nor the migration records are held as read: asking for them opens each file again.
fn assert_not_held(repo: &Path, context: &GateContext) {
    let again = opened(repo, ".canon/archive/kind=evidence", || {
        context.records().archive(RecordKind::Evidence).unwrap();
    });
    assert_eq!(
        again,
        archived(repo).len(),
        "the archived test results are held in their typed form alone"
    );
    let again = opened(repo, MIGRATIONS, || {
        context
            .records()
            .ledger(RecordKind::PreservationEvent)
            .unwrap();
    });
    assert_eq!(again, migrations(repo).len(), "no migration record is held");
}

#[test]
fn ledger_unread_07_after_the_rules_ran_no_archived_result_or_migration_record_is_held_as_read() {
    let dir = repo();
    let r = dir.path();
    approve_policy(r, &[]);
    settle(r);
    let (context, _) = judge(r);
    assert_not_held(r, &context);
}

#[test]
fn ledger_unread_08_damage_in_a_record_that_is_not_held_fails_the_check_naming_its_file_once() {
    let dir = repo();
    let r = dir.path();
    approve_policy(r, &[]);
    damage(r);
    let migration = migrations(r).remove(0);
    let text = std::fs::read_to_string(&migration).unwrap();
    let changed = text.replace("alice", "mallory");
    assert_ne!(text, changed);
    std::fs::write(&migration, changed).unwrap();
    settle(r);
    let (context, found) = judge(r);
    for file in [&archived(r)[0], &migration] {
        let name = file.file_name().unwrap().to_str().unwrap();
        let named = found
            .iter()
            .filter(|violation| {
                violation.class == FailureClass::RecordDigestMismatch
                    && violation.subject.trim_end_matches(":1").ends_with(name)
            })
            .count();
        assert_eq!(named, 1, "{name}: {found:?}");
    }
    assert_not_held(r, &context);
}

const WORK_EVENTS: &str = ".canon/ledger/kind=work_event";

/// Records the opening of `count` works and gives the files, in path order.
fn open_works(repo: &Path, count: usize) -> Vec<PathBuf> {
    let ledger = GitTier::new(repo.join(".canon/ledger"));
    for n in 0..count {
        let event: canon_model::WorkEvent = serde_json::from_value(serde_json::json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"},
            "authority": "unapproved-policy", "event_id": ulid::Ulid::new().to_string(), "work_id": format!("w{n}"),
            "seq": 1, "event": "open", "work_kind": "fix", "title": format!("Zebra crossing {n}"),
            "targets": ["standing#tests"], "deliverables": [{"row": "code", "performer": "ada"}]
        }))
        .unwrap();
        ledger.write(&event).unwrap();
    }
    records::record_files(&repo.join(WORK_EVENTS))
}

/// A command that says nothing of works opens no event of one, however many there are. The gate opens each once and holds none.
#[test]
fn the_events_of_works_are_opened_by_the_gate_alone_and_not_held() {
    let dir = repo();
    let r = dir.path();
    write_brief(r);
    let events = open_works(r, 3);
    assert_eq!(events.len(), 3);
    for args in [
        &["status"][..],
        &["briefs", "get", CHANGE],
        &["search", "zebra"],
        &["search", "cart"],
    ] {
        let (code, reads) = reads_of(r, WORK_EVENTS, args);
        assert_eq!((code, reads), (ExitCode::SUCCESS, 0), "canon {args:?}");
    }
    let (_, reads) = reads_of(r, WORK_EVENTS, &["gate", "check"]);
    assert_eq!(reads, events.len(), "the gate judges each event once");

    settle(r);
    let (context, _) = judge(r);
    let again = opened(r, WORK_EVENTS, || {
        context.records().ledger(RecordKind::WorkEvent).unwrap();
    });
    assert_eq!(again, events.len(), "no event of a work is held");
}

#[test]
fn a_damaged_or_misplaced_event_of_a_work_is_named_by_the_gate_and_changes_no_other_answer() {
    let dir = repo();
    let r = dir.path();
    let events = open_works(r, 3);
    let hits = || {
        let found = canon(r, &["search", "cart"]);
        serde_json::from_slice::<Value>(&found.stdout).unwrap()["data"]["hits"].clone()
    };
    let before = hits();
    assert!(!before.as_array().unwrap().is_empty());

    let text = std::fs::read_to_string(&events[0]).unwrap();
    std::fs::write(&events[0], text.replace("Zebra", "Horse")).unwrap();
    let misplaced = events[2].with_file_name(events[1].file_name().unwrap());
    std::fs::rename(&events[1], &misplaced).unwrap();

    let status = canon(r, &["status"]);
    let said = String::from_utf8_lossy(&status.stdout);
    assert!(status.status.success(), "{said}");
    assert!(!said.contains("LEDGER_"), "{said}");
    assert_eq!(hits(), before);

    let gate = canon(r, &["gate", "check"]);
    let said = String::from_utf8_lossy(&gate.stdout);
    for file in [&events[0], &misplaced] {
        let below = file.strip_prefix(r.join(".canon/ledger")).unwrap();
        assert!(said.contains(below.to_str().unwrap()), "{said}");
    }

    #[cfg(unix)]
    {
        std::fs::remove_file(&misplaced).unwrap();
        std::os::unix::fs::symlink(r.join("canon.yaml"), &misplaced).unwrap();
        assert!(canon(r, &["status"]).status.success());
        let gate = canon(r, &["gate", "check"]);
        let said = String::from_utf8_lossy(&gate.stdout);
        assert!(!gate.status.success(), "{said}");
        assert!(said.contains("symlink"), "{said}");
    }
}

/// Two scenarios of one surface whose ids begin alike, and one of another surface.
const ONE: &str = "cart.save.10";
const LONGER: &str = "cart.save.100";
const VIEW: &str = "cart.view.10";

fn attest(repo: &Path, scenario: &str, more: &[&str]) {
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        scenario,
        "--role",
        "implementer",
        "--actor",
        "impl-1",
        "--class",
        "test-run",
        "--ref",
        "cargo test",
    ];
    args.extend_from_slice(more);
    setup(repo, &args);
}

/// A finding of [`CHANGE`]'s round 1 by `rev-1`.
fn raise<'a>(seq: &'a str, summary: &'a str) -> [&'a str; 15] {
    [
        "findings",
        "create",
        "--change",
        CHANGE,
        "--severity",
        "note",
        "--round",
        "1",
        "--seq",
        seq,
        "--actor",
        "rev-1",
        "--summary",
        summary,
        "--promote",
    ]
}

/// The three scenarios, each attested three times; findings 1 and 10 of one round, each closed; two reviews of each of the two
/// `cart.save` scenarios. So the archive holds older versions of every kind a write of one record could open.
fn history() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    setup(r, &["init", "--no-harness", "--no-agents-md"]);
    // The findings' change belongs to another subject than the scenarios: its unapproved brief holds no test result back.
    for subject in ["shop", "desk"] {
        setup(
            r,
            &[
                "subjects", "create", "--id", subject, "--domain", "dev", "--title", subject,
            ],
        );
    }
    setup(
        r,
        &[
            "changes",
            "create",
            "--id",
            CHANGE,
            "--subject",
            "desk",
            "--title",
            "Save a cart",
        ],
    );
    for id in [ONE, LONGER, VIEW] {
        setup(
            r,
            &[
                "scenarios",
                "create",
                "--id",
                id,
                "--title",
                id,
                "--subject",
                "shop",
            ],
        );
    }
    setup(r, &["inventory", "sync"]);
    for id in [ONE, VIEW, LONGER] {
        // Three different runs: two equal bodies are one record.
        for run in ["first", "second", "third"] {
            attest(r, id, &["--summary", run, "--promote"]);
        }
    }
    for seq in ["1", "10"] {
        setup(r, &raise(seq, "x"));
        setup(
            r,
            &[
                "findings",
                "close",
                &format!("{CHANGE}_1_{seq}"),
                "--disposition",
                "fixed",
                "--actor",
                "rev-1",
                "--promote",
            ],
        );
    }
    for id in [ONE, LONGER] {
        // Two different reviews: a repeat of one writes nothing.
        for spec in ["docs/prd.md", "docs/design.md"] {
            setup(
                r,
                &[
                    "reviews",
                    "scenario",
                    id,
                    "--role",
                    "reviewer",
                    "--actor",
                    "rev-1",
                    "--session",
                    "s-rev",
                    "--original-spec-ref",
                    spec,
                ],
            );
        }
    }
    dir
}

/// The record files of `kind` on one side (`ledger` or `archive`) whose name holds `part`. The name of an evidence file says nothing
/// of its records, so `part` is looked for in `<project>_scenario_<id>_` of each.
fn files(repo: &Path, side: &str, kind: &str, part: &str) -> Vec<PathBuf> {
    let mut files = records::record_files(&repo.join(format!(".canon/{side}/kind={kind}")));
    files.retain(|path| {
        if kind != "evidence" {
            return path.file_name().unwrap().to_str().unwrap().contains(part);
        }
        records::records_in(path)
            .iter()
            .any(|record| of(record, part))
    });
    files
}

fn of(record: &Value, part: &str) -> bool {
    let text = |field: &str| record[field].as_str().unwrap_or("-");
    format!("{}_scenario_{}_", text("project_id"), text("scenario_id")).contains(part)
}

/// The archived versions of one scenario's evidence.
fn versions(repo: &Path, scenario: &str) -> usize {
    files(
        repo,
        "archive",
        "evidence",
        &format!("_scenario_{scenario}_"),
    )
    .len()
}

/// The highest `run_seq` of the evidence of the scenarios whose id starts with `prefix`, on one side.
fn highest(repo: &Path, side: &str, prefix: &str) -> u64 {
    let part = format!("_scenario_{prefix}");
    files(repo, side, "evidence", &part)
        .iter()
        .flat_map(|path| records::records_in(path))
        .filter(|record| of(record, &part))
        .map(|record| record["run_seq"].as_u64().unwrap())
        .max()
        .unwrap_or(0)
}

/// The archived evidence, review and finding files `canon <args>` reads: what a write of one of them could have asked. (The
/// approval a test result needs also reads the subjects' and changes' history.)
fn record_reads(repo: &Path, args: &[&str]) -> (ExitCode, usize) {
    let kinds = ["evidence", "review", "finding"]
        .map(|kind| repo.join(format!(".canon/archive/kind={kind}")));
    let read = || {
        kinds
            .iter()
            .map(|dir| reads_under(dir).files)
            .sum::<usize>()
    };
    let before = read();
    let (code, _) = archive_reads(repo, args);
    (code, read() - before)
}

/// Move the files to the archive, as a tool that archived without keeping a partition's highest number in the ledger would.
fn archive_by_hand(repo: &Path, files: Vec<PathBuf>) {
    for file in files {
        let below = file.strip_prefix(repo.join(".canon/ledger")).unwrap();
        let target = repo.join(".canon/archive").join(below);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::rename(&file, target).unwrap();
    }
}

#[test]
fn recording_one_record_reads_the_archived_evidence_once_and_its_own_reviews_and_findings_alone() {
    let dir = history();
    let r = dir.path();
    settle(r);
    let (held, own) = (archived(r).len(), versions(r, ONE));
    assert!([ONE, LONGER, VIEW].iter().all(|id| versions(r, id) > 0));
    assert_eq!(files(r, "archive", "finding", "").len(), 2);
    assert_eq!(files(r, "archive", "review", "").len(), 2);

    let (code, reads) = record_reads(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            ONE,
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--promote",
        ],
    );
    assert_eq!(code, ExitCode::SUCCESS);
    // The name of an evidence file says nothing of its records, so each of the archive's is read once for the index; the
    // scenario's own are then opened for their lines.
    assert_eq!(reads, held + own, "a test result of {ONE}");

    let (code, reads) = record_reads(
        r,
        &[
            "reviews",
            "scenario",
            LONGER,
            "--role",
            "reviewer",
            "--actor",
            "rev-1",
            "--review-outcome",
            "indeterminate",
            "--original-spec-ref",
            "docs/prd.md",
        ],
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(reads, 0, "a review asks nothing of an older one");

    // Finding 1 has one superseded version; finding 10, whose key begins with its key, has one too.
    let (code, reads) = record_reads(
        r,
        &[
            "findings",
            "close",
            "cart-save_1_1",
            "--disposition",
            "rejected",
            "--role",
            "reviewer",
            "--reason",
            "not a defect",
            "--actor",
            "rev-1",
            "--promote",
        ],
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(reads, 1, "finding 1's own superseded version");

    // Under the default round cap: no plan review of the change, so no archived review can count.
    let (code, reads) = record_reads(r, &raise("2", "y"));
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(reads, 0, "a new finding has no older version");
    assert_eq!(files(r, "ledger", "finding", "cart-save_1_2_").len(), 1);
}

/// A test result of a scenario attested before its subject adopted a change that is not approved yet is taken as before. The
/// guard finds that older record in the archive by the scenario's name; the next step the command names then asks the same of
/// every scenario of the subject. Neither opens a record of a scenario outside it.
#[test]
fn a_test_result_under_an_unapproved_change_adopted_later_opens_no_other_subjects_records() {
    let dir = history();
    let r = dir.path();
    setup(
        r,
        &[
            "changes",
            "create",
            "--id",
            "cart-late",
            "--subject",
            "shop",
            "--title",
            "Share a cart",
        ],
    );
    let other = EvidenceRecord::new(
        Envelope::current(
            RecordKind::Evidence,
            Utc::now() - Duration::seconds(30),
            Actor::new("impl-1", RoleId::parse("implementer").unwrap()),
        )
        .with_activity(RecordActivity::Verification),
        None,
        Some(ScenarioId::parse("bill.pay.10").unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse("root").unwrap());
    GitTier::new(r.join(".canon/ledger")).write(&other).unwrap();
    // The only proof that the scenario was attested before the adoption is in the archive.
    archive_by_hand(r, files(r, "ledger", "evidence", "_scenario_cart.save.10_"));
    archive_by_hand(
        r,
        files(r, "ledger", "evidence", "_scenario_cart.save.100_"),
    );
    archive_by_hand(r, files(r, "ledger", "evidence", "_scenario_cart.view.10_"));
    archive_by_hand(r, files(r, "ledger", "evidence", "_scenario_bill.pay.10_"));
    settle(r);
    assert_eq!(versions(r, "bill.pay.10"), 1);
    let (held, own) = (archived(r).len(), versions(r, ONE));
    let (code, reads) = record_reads(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            ONE,
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--promote",
        ],
    );
    assert_eq!(code, ExitCode::SUCCESS);
    // Each archived file is read once, for the index, which answers for the subject's other scenarios. The scenario's own are
    // then opened twice: for the brief that holds the result, and for the highest number.
    assert_eq!(reads, held + 2 * own);
}

/// `--review` asks which review carries an id; a review the ledger holds answers without the archive.
#[test]
fn a_finding_naming_a_current_review_opens_no_archived_record() {
    let dir = history();
    let r = dir.path();
    let named = plan_review(r, "other", 1, -10).to_string();
    let mut args = raise("2", "y").to_vec();
    args.extend(["--review", &named]);
    let (code, reads) = record_reads(r, &args);
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(reads, 0);
}

#[test]
fn a_batch_written_at_once_reads_the_archive_once_a_pass() {
    let report = format!(
        r#"<testsuite><testcase classname="cart" name="{ONE} saves"/><testcase classname="cart" name="{VIEW} shows"/></testsuite>"#
    );
    for command in ["add-all", "gate promote"] {
        let dir = history();
        let r = dir.path();
        std::fs::write(r.join("junit.xml"), &report).unwrap();
        // In-process: a relative path would be resolved against the test's own directory.
        let junit = format!("junit:{}", r.join("junit.xml").display());
        let args: &[&str] = if command == "add-all" {
            &[
                "evidence",
                "add-all",
                "--report",
                &junit,
                "--role",
                "implementer",
                "--actor",
                "impl-1",
                "--promote",
            ]
        } else {
            attest(r, ONE, &["--no-promote"]);
            attest(r, VIEW, &["--no-promote"]);
            &["gate", "promote"]
        };
        settle(r);
        let held = archived(r).len();
        let own = versions(r, ONE) + versions(r, VIEW);
        assert!(versions(r, LONGER) > 0);
        let archive = r.join(".canon/archive/kind=evidence");
        let walks = |dir: &Path| scans_on_this_thread().get(dir).copied().unwrap_or(0);
        let walked = walks(&archive);
        let before = highest(r, "ledger", "cart.");

        let (code, reads) = record_reads(r, args);

        assert_eq!(code, ExitCode::SUCCESS, "{command}");
        // Never one per item: `gate promote` judges the whole batch before it writes, so it lists once for that and once to
        // write; `add-all` lists once for the index and once for the history its numbers are taken beside.
        assert_eq!(walks(&archive) - walked, 2, "{command}");
        // `add-all` reads each file once for the index, and then those of the batch's scenarios.
        let opened = if command == "add-all" {
            held + own
        } else {
            2 * held
        };
        assert_eq!(reads, opened, "{command}");
        assert!(highest(r, "ledger", "cart.") > before, "{command}");
    }
}

#[test]
fn the_next_number_is_right_when_an_archived_record_alone_holds_the_highest() {
    // The scenario's own: the ledger holds lower numbers of the surface.
    let dir = history();
    let r = dir.path();
    attest(r, ONE, &["--promote"]);
    let own = highest(r, "ledger", "cart.save.10_");
    assert!(own > highest(r, "ledger", "cart.save.100_"));
    archive_by_hand(r, files(r, "ledger", "evidence", "_scenario_cart.save.10_"));
    attest(r, ONE, &["--promote"]);
    assert_eq!(highest(r, "ledger", "cart.save.10_"), own + 1);

    // Another scenario's of the same surface: the ledger holds none of the partition.
    let dir = history();
    let r = dir.path();
    let sibling = highest(r, "ledger", "cart.save.100_");
    assert!(sibling > highest(r, "ledger", "cart.save.10_"));
    archive_by_hand(r, files(r, "ledger", "evidence", "_scenario_cart.save."));
    settle(r);
    let held = archived(r).len();
    let surface = files(r, "archive", "evidence", "_scenario_cart.save.").len();
    let (code, reads) = record_reads(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            ONE,
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--promote",
        ],
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(highest(r, "ledger", "cart.save.10_"), sibling + 1);
    assert_eq!(
        reads,
        held + surface,
        "each file once for the index, then the surface's"
    );
}

#[test]
fn a_second_finding_under_a_key_held_in_the_archive_alone_is_refused() {
    let dir = history();
    let r = dir.path();
    archive_by_hand(r, files(r, "ledger", "finding", "cart-save_1_1_"));
    let out = canon(r, &raise("1", "another"));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{text}");
    assert!(text.contains("FINDING_INCOMPLETE"), "{text}");
    assert_eq!(files(r, "ledger", "finding", "cart-save_1_1_").len(), 0);
}

/// Overwrite the files of the archive with bytes that are no record.
fn tear(files: &[PathBuf]) {
    assert!(!files.is_empty());
    for file in files {
        std::fs::write(file, "{").unwrap();
    }
}

/// Change who wrote each record after it was written: its digest no longer holds.
fn tamper(files: &[PathBuf]) {
    assert!(!files.is_empty());
    for file in files {
        let text = std::fs::read_to_string(file).unwrap();
        let changed = text.replace("impl-1", "impl-2").replace("rev-1", "rev-2");
        assert_ne!(text, changed);
        std::fs::write(file, changed).unwrap();
    }
}

/// A plan review of `change` in the ledger, by `rev-p`; a second one of the same change moves the first to the archive.
fn plan_review(repo: &Path, change: &str, round: u32, offset: i64) -> ReviewId {
    let actor = Actor::new("rev-p", RoleId::parse("reviewer").unwrap())
        .with_session(SessionId::parse("s-plan").unwrap());
    let id = ReviewId::new();
    let review = Review::for_plan(
        Envelope::current(
            RecordKind::Review,
            Utc::now() + Duration::seconds(offset),
            actor,
        )
        .with_activity(RecordActivity::PlanReview),
        ProjectId::parse("demo").unwrap(),
        ChangeId::parse(change).unwrap(),
        "rev-p",
        "0".repeat(40),
        ProvenanceRef::OriginalSpecRef("docs/prd.md".into()),
        PlanReview {
            round,
            verdict: PlanVerdict::Approve,
            digest: format!("sha256:{}", "0".repeat(64)),
            escalation: None,
        },
    )
    .with_review_id(id);
    GitTier::new(repo.join(".canon/ledger"))
        .write(&review)
        .unwrap();
    id
}

#[test]
fn a_damaged_record_of_another_scenario_or_finding_stops_no_write_and_the_gate_reports_it() {
    let dir = history();
    let r = dir.path();
    plan_review(r, "other", 1, -20);
    plan_review(r, "other", 2, -10);
    let mut damaged = files(r, "archive", "evidence", "_scenario_cart.save.100_");
    damaged.extend(files(r, "archive", "finding", "cart-save_1_10_"));
    tamper(&damaged);
    let torn = files(r, "archive", "review", "_change_other_");
    tear(&torn);
    damaged.extend(torn);

    attest(r, ONE, &["--promote"]);
    setup(
        r,
        &[
            "findings",
            "close",
            "cart-save_1_1",
            "--disposition",
            "rejected",
            "--role",
            "reviewer",
            "--reason",
            "not a defect",
            "--actor",
            "rev-1",
            "--promote",
        ],
    );
    setup(r, &raise("2", "y"));

    let gate = canon(r, &["gate", "check"]);
    let text = String::from_utf8_lossy(&gate.stdout);
    for file in &damaged {
        let name = file.file_name().unwrap().to_str().unwrap();
        assert!(text.contains(name), "{name}: {text}");
    }
}

/// The round cap reads the archived plan reviews of the change it judges, and refuses one that does not read.
#[test]
fn a_damaged_plan_review_of_the_findings_own_change_refuses_it() {
    let dir = history();
    let r = dir.path();
    plan_review(r, CHANGE, 1, -20);
    plan_review(r, CHANGE, 1, -10);
    tear(&files(r, "archive", "review", "_change_cart-save_"));
    let out = canon(r, &raise("2", "y"));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{text}");
    assert!(text.contains("RECORD_CORRUPT"), "{text}");
}

/// A finding written before 0.61 stores no stage: it is a plan finding when the review it names is a plan review, also one
/// of another change that the archive alone holds. Counted as a code round 3, it would make round 1 backward.
#[test]
fn a_finding_with_no_stage_that_names_another_changes_archived_plan_review_counts_as_a_plan_round()
{
    let dir = history();
    let r = dir.path();
    let named = plan_review(r, "other", 1, -20);
    plan_review(r, "other", 2, -10);
    let old = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            Utc::now(),
            Actor::new("rev-1", RoleId::parse("reviewer").unwrap())
                .with_session(SessionId::parse("s-rev").unwrap()),
        )
        .with_activity(RecordActivity::FindingRaised),
        ChangeId::parse(CHANGE).unwrap(),
        3,
        1,
        FindingSeverity::Note,
        "rev-1",
        "from before stages",
    )
    .raised_in_review(named);
    GitTier::new(r.join(".canon/ledger")).write(&old).unwrap();

    setup(r, &raise("2", "y"));
}

/// The gate check asks a migration record for its operation id, and builds no body of a sound one.
#[test]
fn the_gate_builds_no_body_of_a_sound_migration_record() {
    let dir = repo();
    let r = dir.path();
    write_brief(r);
    approve_policy(r, &[]);
    let records = r.join(MIGRATIONS);
    let before = reads_under(&records).bodies;
    let (_, reads) = reads_of(r, MIGRATIONS, &["gate", "check"]);
    assert_eq!(reads, migrations(r).len());
    assert_eq!(reads_under(&records).bodies - before, 0);
}
