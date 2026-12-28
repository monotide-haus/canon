//! A repository of two sides, the shop and the bank: each a subject with its one change, linked to a pull request of its own.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::path::{Path, PathBuf};
use std::process::Command;

use canon_model::{RawRecord, RecordKind};
use canon_store::git_tier::{FileStamp, GitTier};
use canon_store::tier::{RawWrite, Tier as _};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use tempfile::TempDir;

use crate::hermetic;
use crate::records;

pub const LEDGER: &str = ".canon/ledger";
pub const ARCHIVE: &str = ".canon/archive";

/// A subject, its one change, the pull request that change is linked to, and the feature its two scenarios are in.
pub struct Side {
    pub subject: &'static str,
    pub change: &'static str,
    pub pull_request: &'static str,
    pub feature: &'static str,
}

pub const SHOP: Side = Side {
    subject: "shop",
    change: "cart-save",
    pull_request: "7",
    feature: "shop.cart",
};
pub const BANK: Side = Side {
    subject: "bank",
    change: "pay-now",
    pull_request: "8",
    feature: "bank.till",
};

pub const BRIEF: &str =
    "---\nkind: feature\ntouches: []\n---\n\n# A change\n\n## Intent\n\nWords.\n\n## User flow\n\n\
1. F1 the buyer saves the cart → the cart is kept → the buyer goes on.\n";

pub fn command(repo: &Path, args: &[&str]) -> Command {
    let mut command = hermetic::canon();
    command
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", "dev-1")
        .env("CANON_SESSION", "s-dev")
        .current_dir(repo);
    command
}

pub fn canon(repo: &Path, args: &[&str]) -> Value {
    let out = command(repo, args).output().expect("spawn canon binary");
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

pub fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

pub fn commit(repo: &Path) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
    git(repo, &["rev-parse", "HEAD"])
}

pub fn note(repo: &Path, change: &str, seq: &str) {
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

pub fn attest(repo: &Path, scenario: &str, run: &str) {
    canon(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            scenario,
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            run,
            "--role",
            "implementer",
            "--override-reason",
            "a fixture",
            "--promote",
        ],
    );
}

/// The two sides, each with evidence that superseded some, a review and a closed finding on record; every record old enough to
/// be indexed.
pub fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    canon(r, &["init", "--no-harness", "--no-agents-md"]);
    for side in [SHOP, BANK] {
        let Side {
            subject,
            change,
            pull_request,
            feature,
        } = side;
        let url = format!("https://github.com/acme/shop/pull/{pull_request}");
        for args in [
            &[
                "subjects", "create", "--id", subject, "--domain", "dev", "--title", subject,
            ][..],
            &[
                "changes",
                "create",
                "--id",
                change,
                "--subject",
                subject,
                "--title",
                change,
            ],
            &["changes", "link", change, "--url", &url],
            &["features", "create", "--id", feature, "--title", feature],
        ] {
            canon(r, args);
        }
        std::fs::write(r.join(format!(".canon/changes/{change}/brief.md")), BRIEF).unwrap();
        for (number, case) in [("01", "happy"), ("02", "failure")] {
            let id = format!("{feature}.{number}");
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
                    subject,
                    "--case",
                    case,
                    "--flow",
                    "F1",
                    "--change",
                    change,
                ],
            );
        }
    }
    canon(r, &["inventory", "sync"]);
    let head = commit(r);
    for side in [SHOP, BANK] {
        for number in ["01", "02"] {
            let id = format!("{}.{number}", side.feature);
            attest(r, &id, "run 1");
            attest(r, &id, "run 2");
            for pass in ["first.feature", "second.feature"] {
                canon(
                    r,
                    &[
                        "reviews",
                        "scenario",
                        &id,
                        "--project",
                        "root",
                        "--actor",
                        "rev-1",
                        "--session",
                        "s-rev",
                        "--role",
                        "reviewer",
                        "--original-spec-ref",
                        pass,
                    ],
                );
            }
        }
        let superseded = &naming(
            r,
            ".canon/ledger",
            "evidence",
            &format!("{}.01", side.feature),
        )[0];
        let below = superseded.strip_prefix(r.join(".canon/ledger")).unwrap();
        let archived = r.join(".canon/archive").join(below);
        std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
        std::fs::rename(superseded, archived).unwrap();
        note(r, side.change, "1");
        let id = format!("{}_1_1", side.change);
        canon(
            r,
            &[
                "findings",
                "close",
                &id,
                "--disposition",
                "fixed",
                "--resolution-rev",
                &head,
                "--promote",
            ],
        );
    }
    commit(r);
    settle(r);
    dir
}

pub fn settle(repo: &Path) {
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

/// The record files of `kind` below `root` that name `text`.
pub fn naming(repo: &Path, root: &str, kind: &str, text: &str) -> Vec<PathBuf> {
    let mut files = records::record_files(&repo.join(root).join(format!("kind={kind}")));
    files.retain(|file| std::fs::read_to_string(file).unwrap().contains(text));
    files
}

/// Writes the record in `file` again as `edit` says, under the name its new content gives it.
pub fn rewrite(file: &Path, kind: RecordKind, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let mut body = records::records_in(file).remove(0);
    edit(&mut body);
    canon_model::envelope_check::seal_record(kind, &mut body).unwrap();
    let relative = canon_store::partition::expected_relative_path(kind, &body).unwrap();
    std::fs::remove_file(file).unwrap();
    let written = file.with_file_name(relative.file_name().unwrap());
    std::fs::write(&written, serde_json::to_string_pretty(&body).unwrap()).unwrap();
    written
}

/// Leaves of `file` a text that is no record.
pub fn tear(file: &Path) {
    std::fs::write(file, "{").unwrap();
}

/// The well-formed record of `kind` canon's own model keeps.
pub fn sample(kind: RecordKind) -> Value {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../canon-model/fixtures/well-formed")
        .join(format!("{}.json", kind.as_str()));
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

pub fn time(at: DateTime<Utc>) -> Value {
    at.to_rfc3339_opts(SecondsFormat::Millis, true).into()
}

/// Puts the record `body` below `root` of `repo`, named as its content computes.
pub fn put(repo: &Path, root: &str, kind: RecordKind, mut body: Value) -> PathBuf {
    canon_model::envelope_check::seal_record(kind, &mut body)
        .unwrap_or_else(|why| panic!("{}: {why:?}: {body:#}", kind.as_str()));
    let apart = TempDir::new().unwrap();
    let below = GitTier::new(apart.path())
        .write(&RawWrite(RawRecord(body)))
        .unwrap()
        .location;
    let file = repo.join(root).join(&below);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::copy(apart.path().join(&below), &file).unwrap();
    file
}
