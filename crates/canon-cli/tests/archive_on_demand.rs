//! Which commands open the archive (#374).
//!
//! The archive keeps every superseded version, so in a large repository it is most of the record files. A command that asks
//! about one change opens none of it; what reports or judges the archive still reads all of it. The commands run in this
//! process and the record files they read are counted by [`canon_store::git_tier::reads_under`]; no test here looks at a clock.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};

use canon_model::{
    Actor, Envelope, EvidenceRecord, EvidenceVerdict, ProjectId, ProvenanceRef, RecordActivity,
    RecordKind, Review, RoleId, ScenarioId, SessionId,
};
use canon_store::git_tier::{reads_under, FileStamp, GitTier};
use canon_store::tier::Tier as _;
use chrono::{Duration, Utc};
use clap::Parser as _;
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
    let mut files: Vec<PathBuf> = std::fs::read_dir(repo.join(".canon/archive/kind=evidence"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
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
    let archived = std::fs::read_dir(repo.join(".canon/archive/kind=review")).unwrap();
    assert_eq!(archived.count(), 1, "the older review is archived");
}

/// Give every archived record the age it has in a repository in use: a file written in the last seconds
/// ([`FileStamp::SETTLE`]) is read again each time, whoever asks.
fn settle(repo: &Path) {
    let written = std::time::SystemTime::now() - 30 * FileStamp::SETTLE;
    for kind in std::fs::read_dir(repo.join(".canon/archive")).unwrap() {
        for record in std::fs::read_dir(kind.unwrap().path()).unwrap() {
            std::fs::File::options()
                .write(true)
                .open(record.unwrap().path())
                .unwrap()
                .set_modified(written)
                .unwrap();
        }
    }
}

/// The archived record files `canon <args>` reads, run in this process.
fn archive_reads(repo: &Path, args: &[&str]) -> (ExitCode, usize) {
    let mut line = vec!["canon"];
    line.extend_from_slice(args);
    line.extend(["--json", "--repo", repo.to_str().unwrap()]);
    let archive = repo.join(".canon/archive");
    let before = reads_under(&archive).files;
    let code = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
    (code, reads_under(&archive).files - before)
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
    for args in [["briefs", "get", CHANGE], ["briefs", "check", CHANGE]] {
        let (_, reads) = archive_reads(dir.path(), &args);
        assert_eq!(reads, 0, "canon {args:?}");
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
    let files: usize = std::fs::read_dir(dir.path().join(".canon/archive"))
        .unwrap()
        .map(|kind| std::fs::read_dir(kind.unwrap().path()).unwrap().count())
        .sum();
    let (_, reads) = archive_reads(dir.path(), &["gate", "check"]);
    assert_eq!(reads, files);
}

#[test]
fn a_damaged_archive_still_fails_the_gate_and_is_counted_by_status() {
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
    assert!(text.contains("LEDGER_RECORDS_UNREADABLE"), "{text}");

    let after = canon(r, &["briefs", "get", CHANGE]);
    assert_eq!(after.status.code(), brief.status.code());
    assert_eq!(
        String::from_utf8_lossy(&after.stdout),
        String::from_utf8_lossy(&brief.stdout),
        "a question about one change does not depend on the archive"
    );
}
