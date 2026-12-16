//! Two reviewers' findings under one id stay two findings (0.57 `canon-0-57-fixes`, scenarios `finding.add.44`, `finding.list.06`,
//! `finding.close.90-91`, `gate.finding-fold.01-03` and `ledger.compact.01`, issue #252) against the built `canon` binary and the library
//! readers. A merged ledger is built by writing the second reviewer's record straight into the ledger: the two checkouts that recorded them
//! could not see each other, so nothing refused it.
//!
//! Tests are named by scenario id (`finding_close_90_…` proves `finding.close.90`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{Actor, ChangeId, Envelope, Finding, FindingSeverity, RecordKind, RoleId, Sha};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use tempfile::TempDir;

const CHANGE: &str = "c";

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn error_of(o: &Output, field: &str) -> String {
    json(o)["error"][field]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}");
}

/// A repo with a `canon.yaml` and one commit: every finding command binds a git revision.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    std::fs::write(r.join("canon.yaml"), "storage:\n  mode: local\n").unwrap();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "initial"]);
    dir
}

fn ledger(repo: &Path) -> GitTier {
    GitTier::new(repo.join(".canon/ledger"))
}

fn files_of(dir: PathBuf) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    paths
}

fn ledger_findings(repo: &Path) -> Vec<PathBuf> {
    files_of(repo.join(".canon/ledger/kind=finding"))
}

fn archived_findings(repo: &Path) -> Vec<PathBuf> {
    files_of(repo.join(".canon/archive/kind=finding"))
}

/// Every byte of the ledger, the staging area and the archive.
fn state(repo: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo.join(".canon"), &mut out);
    out
}

fn reviewer_role() -> RoleId {
    RoleId::parse("reviewer").unwrap()
}

/// A finding of `CHANGE` round 2 seq 2 by `reviewer`, raised `offset` seconds from `base`.
fn finding(
    reviewer: &str,
    severity: FindingSeverity,
    summary: &str,
    base: DateTime<Utc>,
    offset: i64,
) -> Finding {
    Finding::new(
        Envelope::current(
            RecordKind::Finding,
            base + Duration::seconds(offset),
            Actor::new(reviewer, reviewer_role()),
        ),
        ChangeId::parse(CHANGE).unwrap(),
        2,
        2,
        severity,
        reviewer,
        summary,
    )
    .introduced_unknown()
}

fn fixed(finding: Finding) -> Finding {
    finding.fixed_by(Sha::parse("a".repeat(40)).unwrap())
}

/// The merged ledger of two checkouts: reviewer `ra`'s blocker, open, and reviewer `rb`'s blocker, open and then closed `fixed`, all at
/// `c_2_2`. `rb`'s close is the later record, so a fold by id alone keeps it and loses `ra`'s.
fn merged(repo: &Path) {
    let base = Utc::now() - Duration::seconds(60);
    let a = finding("ra", FindingSeverity::Blocker, "A's blocker", base, 0);
    let b = finding("rb", FindingSeverity::Blocker, "B's blocker", base, 1);
    let closed = fixed(finding(
        "rb",
        FindingSeverity::Blocker,
        "B's blocker",
        base,
        2,
    ));
    for record in [&a, &b, &closed] {
        ledger(repo).write_unarchived(record).unwrap();
    }
}

fn create(repo: &Path, seq: &str, summary: &str) -> Output {
    run(
        repo,
        &[
            "findings",
            "create",
            "--change",
            CHANGE,
            "--round",
            "2",
            "--seq",
            seq,
            "--severity",
            "note",
            "--actor",
            "rx",
            "--summary",
            summary,
            "--promote",
            "--repo",
            ".",
            "--json",
        ],
    )
}

fn close(repo: &Path, id: &str, disposition: &str) -> Output {
    run(
        repo,
        &[
            "findings",
            "close",
            id,
            "--disposition",
            disposition,
            "--reason",
            "works as designed",
            "--as",
            "reviewer",
            "--actor",
            "rx",
            "--promote",
            "--repo",
            ".",
            "--json",
        ],
    )
}

/// finding.add.44 (F3, failure path): with findings at round 2 seq 1 to 4 committed, `findings create --round 2 --seq 2` with other content is
/// refused with `FINDING_EXISTS`, the hint names `--seq 5`, and no record is written.
#[test]
fn finding_add_44_a_taken_seq_is_refused_naming_the_next_free_seq() {
    let dir = repo();
    let r = dir.path();
    for seq in ["1", "2", "3", "4"] {
        let out = create(r, seq, &format!("finding {seq}"));
        assert!(out.status.success(), "{}", text(&out));
    }
    let before = state(r);

    let out = create(r, "2", "another reviewer's finding");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "FINDING_EXISTS", "{}", text(&out));
    let hint = json(&out)["error"]["hint"].to_string();
    assert!(hint.contains("--seq 5"), "{hint}");
    assert_eq!(state(r), before, "a refused create writes nothing");

    // The hint is right: the seq it names is free, and the next refusal names the one after it.
    assert!(create(r, "5", "finding 5").status.success());
    let again = create(r, "2", "yet another");
    assert!(json(&again)["error"]["hint"]
        .to_string()
        .contains("--seq 6"));
}

/// finding.list.06 (F4, failure path): `findings list` shows both findings two reviewers recorded under one id, each at its latest version.
#[test]
fn finding_list_06_two_findings_under_one_id_are_two_rows() {
    let dir = repo();
    let r = dir.path();
    merged(r);
    let out = run(
        r,
        &[
            "findings", "list", "--change", CHANGE, "--json", "--repo", ".",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let body = json(&out);
    let rows = body["data"]["items"].as_array().expect("rows");
    assert!(rows.iter().all(|row| row["id"] == "c_2_2"), "{body}");
    let mut seen: Vec<(String, String)> = rows
        .iter()
        .map(|row| {
            (
                row["reviewer"].as_str().unwrap().to_string(),
                row["disposition"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        vec![
            ("ra".to_string(), "open".to_string()),
            ("rb".to_string(), "fixed".to_string())
        ],
        "{body}"
    );
}

/// gate.finding-fold.01 (F4, failure path): of two blockers under `c_2_2`, the open one still counts as an open blocker and the closed one stays
/// in the fixed-blocker list, whichever was recorded later.
#[test]
fn gate_finding_fold_01_both_findings_count_for_the_gate() {
    let dir = repo();
    let r = dir.path();
    merged(r);
    let context = canon_gate::GateContext::load(
        canon_gate::GateCtx::from_repo(r),
        &canon_policy::SchemaRegistry::load(),
        Utc::now(),
    )
    .unwrap();
    let open: Vec<&str> = canon_gate::review_gate::open_blockers(&context)
        .iter()
        .map(|f| f.reviewer.as_str())
        .collect();
    assert_eq!(open, vec!["ra"]);
    let fixed: Vec<&str> = canon_gate::review_gate::fixed_blockers(&context)
        .iter()
        .map(|f| f.finding.reviewer.as_str())
        .collect();
    assert_eq!(fixed, vec!["rb"]);
}

/// ledger.compact.01 (F4, failure path): `ledger compact` keeps both findings that share an id in the ledger and archives only the older `open`
/// record of the finding whose own `fixed` close is there.
#[test]
fn ledger_compact_01_compaction_keeps_both_findings_of_one_id() {
    let dir = repo();
    let r = dir.path();
    merged(r);
    assert_eq!(
        (ledger_findings(r).len(), archived_findings(r).len()),
        (3, 0)
    );

    let preview = run(r, &["ledger", "compact", "--json", "--repo", "."]);
    assert!(preview.status.success(), "{}", text(&preview));
    let digest = json(&preview)["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let done = run(
        r,
        &[
            "ledger",
            "compact",
            "--commit",
            "--plan-digest",
            &digest,
            "--json",
            "--repo",
            ".",
        ],
    );
    assert!(done.status.success(), "{}", text(&done));

    assert_eq!(
        (ledger_findings(r).len(), archived_findings(r).len()),
        (2, 1)
    );
    let in_ledger: Vec<String> = ledger_findings(r)
        .iter()
        .map(|p| {
            let body: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
            format!(
                "{}:{}",
                body["reviewer"].as_str().unwrap(),
                body["disposition"].as_str().unwrap()
            )
        })
        .collect();
    assert!(in_ledger.contains(&"ra:open".to_string()), "{in_ledger:?}");
    assert!(in_ledger.contains(&"rb:fixed".to_string()), "{in_ledger:?}");
}

/// finding.close.90 (F5, failure path): `findings close c_2_2` over two different findings is `FINDING_CONFLICT`, reason `AMBIGUOUS`, naming both
/// reviewers and both record files; the repo is byte-identical afterwards.
#[test]
fn finding_close_90_an_id_naming_two_findings_is_refused() {
    let dir = repo();
    let r = dir.path();
    let base = Utc::now() - Duration::seconds(60);
    ledger(r)
        .write(&finding(
            "ra",
            FindingSeverity::Blocker,
            "A's blocker",
            base,
            0,
        ))
        .unwrap();
    ledger(r)
        .write(&finding("rb", FindingSeverity::Note, "B's note", base, 1))
        .unwrap();
    let before = state(r);

    let out = close(r, "c_2_2", "rejected");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(error_of(&out, "code"), "FINDING_CONFLICT", "{}", text(&out));
    assert_eq!(error_of(&out, "reason"), "AMBIGUOUS", "{}", text(&out));
    let message = error_of(&out, "message");
    assert!(
        message.contains("`ra`") && message.contains("`rb`"),
        "{message}"
    );
    for file in ledger_findings(r) {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        assert!(message.contains(&name), "{name} not named in {message}");
    }
    assert!(json(&out)["error"]["hint"].to_string().contains("--seq 3"));
    assert_eq!(state(r), before, "a refused close writes nothing");
}

/// finding.close.91 (F5): an open finding and its own `fixed` close in an uncompacted ledger are one finding, so a close moves it as before; a
/// finding that is still staged is refused with reason `STAGED`.
#[test]
fn finding_close_91_one_finding_with_its_own_close_is_not_ambiguous() {
    let dir = repo();
    let r = dir.path();
    let base = Utc::now() - Duration::seconds(60);
    let open = finding("ra", FindingSeverity::Blocker, "A's blocker", base, 0);
    ledger(r).write_unarchived(&open).unwrap();
    ledger(r)
        .write_unarchived(&fixed(finding(
            "ra",
            FindingSeverity::Blocker,
            "A's blocker",
            base,
            1,
        )))
        .unwrap();

    let out = close(r, "c_2_2", "deferred");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(json(&out)["data"]["disposition"], "deferred");

    let staged = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            CHANGE,
            "--round",
            "3",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "rx",
            "--summary",
            "still staged",
            "--no-promote",
            "--repo",
            ".",
        ],
    );
    assert!(staged.status.success(), "{}", text(&staged));
    let refused = close(r, "c_3_1", "deferred");
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert_eq!(error_of(&refused, "code"), "FINDING_CONFLICT");
    assert_eq!(error_of(&refused, "reason"), "STAGED");
}
