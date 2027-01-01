//! A repository in which nothing is broken, for the tests of the lint rules: the subject `checkout`, verifying since
//! [`CLAIMED`], owns two scenarios with evidence of [`EVIDENCED`] and an approved change. Records are planted with the times a
//! test needs, and an approval of the policy can be dated back.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::paths::{POLICY_APPROVAL_FILE, POLICY_FILE};
use canon_model::{
    Actor, ChangeId, Envelope, EvidenceRecord, EvidenceVerdict, Finding, FindingSeverity,
    ProjectId, ProvenanceRef, RecordActivity, RecordKind, Review, RoleId, ScenarioId, Sha, Subject,
    SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "hermetic.rs"]
pub mod hermetic;

pub const EVIDENCED: &str = "2026-10-08T17:15:15Z";
pub const CLAIMED: &str = "2026-10-11T14:43:59Z";
/// Before every record of the repository.
pub const ALWAYS: &str = "2026-01-01T00:00:00Z";
pub const SUBJECT: &str = "checkout";
pub const CHANGE: &str = "c-checkout";
pub const PAID: &str = "checkout.pay.01";
pub const REFUSED: &str = "checkout.pay.02";
/// Who wrote a feature or a scenario, and when: the line canon asks for on each.
pub const BY: &str = "  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n";
pub const FEATURE: &str = "specs/kind=feature/area=checkout/add.feature";

pub fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

pub fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

pub fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
}

pub fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(out.status.success(), "canon {args:?}: {}", text(&out));
    out
}

pub fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", text(&out));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn commit(repo: &Path) -> Sha {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
    Sha::parse(git(repo, &["rev-parse", "HEAD"])).unwrap()
}

pub fn write(repo: &Path, relative: &str, body: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

pub fn read(repo: &Path, relative: &str) -> String {
    std::fs::read_to_string(repo.join(relative)).unwrap()
}

/// Replaces `from`, which the file has once, by `to`.
pub fn replace(repo: &Path, relative: &str, from: &str, to: &str) {
    let body = read(repo, relative);
    assert_eq!(body.matches(from).count(), 1, "{relative}: {from:?}");
    write(repo, relative, &body.replace(from, to));
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The repository without git and without a policy.
pub fn bare() -> TempDir {
    let dir = TempDir::new().unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../conformance/cases/subject-ship-allowed/repo"),
        dir.path(),
    );
    for file in [POLICY_FILE, POLICY_APPROVAL_FILE] {
        std::fs::remove_file(dir.path().join(file)).unwrap();
    }
    dir
}

/// The repository in git.
pub fn repo() -> TempDir {
    let dir = bare();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    commit(dir.path());
    dir
}

/// Every record of the repository with its bytes: what a refused write leaves alone.
pub fn records(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![repo.join(".canon/ledger"), repo.join(".canon/archive")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path, bytes);
            }
        }
    }
    out
}

fn approval(repo: &Path) -> Value {
    serde_json::from_str(&read(repo, POLICY_APPROVAL_FILE)).unwrap()
}

/// Approves `policy`; what the approval changed is dated `at`.
pub fn approve_at(repo: &Path, policy: &str, at: &str) {
    let steps = if repo.join(POLICY_APPROVAL_FILE).exists() {
        approval(repo)["history"].as_array().map_or(0, Vec::len)
    } else {
        0
    };
    write(repo, POLICY_FILE, policy);
    ok(repo, &["policy", "approve", "--approver", "Ana"]);
    let mut held = approval(repo);
    held["approved_at"] = json!(at);
    for step in held
        .get_mut("history")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .skip(steps)
    {
        step["at"] = json!(at);
    }
    write(repo, POLICY_APPROVAL_FILE, &held.to_string());
}

/// Appends `more` to the approved policy, and has an approval of now cover it as it stands.
pub fn append_approved(repo: &Path, more: &str) {
    let policy = format!("{}{more}", read(repo, POLICY_FILE));
    write(repo, POLICY_FILE, &policy);
    let mut held = approval(repo);
    held["approved_at"] = json!(Utc::now().to_rfc3339());
    held["policy_digest"] = json!(canon_cli::policy_approval::policy_digest(policy.as_bytes()));
    write(repo, POLICY_APPROVAL_FILE, &held.to_string());
}

/// `canon gate check --json`: the exit and `data`.
pub fn gate(repo: &Path) -> (Option<i32>, Value) {
    let out = canon(repo, &["gate", "check", "--json"]);
    (out.status.code(), json_of(&out)["data"].clone())
}

/// The entries of `list` (`violations`, `warnings`) in `data` that are of `rule`.
pub fn of_rule(data: &Value, list: &str, rule: &str) -> Vec<Value> {
    data[list]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["rule"] == rule)
        .cloned()
        .collect()
}

/// The subjects of [`of_rule`], sorted.
pub fn subjects_of(data: &Value, list: &str, rule: &str) -> Vec<String> {
    let mut subjects: Vec<String> = of_rule(data, list, rule)
        .iter()
        .map(|item| item["subject"].as_str().unwrap().to_string())
        .collect();
    subjects.sort();
    subjects
}

/// How many earlier records `data` says `rule` passed over.
pub fn passed_over(data: &Value, rule: &str) -> u64 {
    data["passedOver"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|passed| passed["rule"] == rule)
        .map_or(0, |passed| passed["count"].as_u64().unwrap())
}

pub fn time(at: &str) -> DateTime<Utc> {
    at.parse().unwrap()
}

fn actor(id: &str, role: &str) -> Actor {
    Actor::new(id, RoleId::parse(role).unwrap())
}

pub fn ledger(repo: &Path) -> GitTier {
    GitTier::new(repo.join(".canon/ledger"))
}

/// The subject `id` as of `at`.
pub fn plant_subject(repo: &Path, id: &str, status: SubjectStatus, changes: &[&str], at: &str) {
    let subject = Subject::new(
        Envelope::current(RecordKind::Subject, time(at), actor("canon", "implementer")),
        SubjectId::parse(id).unwrap(),
        id,
        "",
        "commerce",
        status,
        RoleId::parse("implementer").unwrap(),
    )
    .with_change_ids(
        changes
            .iter()
            .map(|change| ChangeId::parse(*change).unwrap())
            .collect(),
    );
    ledger(repo).write(&subject).unwrap();
}

/// Ships `checkout` at `at`, whatever a guard would say.
pub fn ship_at(repo: &Path, at: &str) {
    plant_subject(repo, SUBJECT, SubjectStatus::Shipped, &[CHANGE], at);
}

/// Evidence of `scenario` of `at`, not written.
pub fn evidence(scenario: &str, verdict: EvidenceVerdict, at: &str) -> EvidenceRecord {
    EvidenceRecord::new(
        Envelope::current(RecordKind::Evidence, time(at), actor("impl", "implementer"))
            .with_activity(RecordActivity::Verification),
        None,
        Some(ScenarioId::parse(scenario).unwrap()),
        None,
        verdict,
    )
    .with_project_id(ProjectId::parse("root").unwrap())
}

/// Faithful evidence of `scenario` of `at`, on `sha` where it is given.
pub fn plant_evidence(repo: &Path, scenario: &str, at: &str, sha: Option<&Sha>) {
    let mut record = evidence(scenario, EvidenceVerdict::Faithful, at);
    if let Some(sha) = sha {
        record = record.with_evidence_sha(sha.clone());
    }
    ledger(repo).write(&record).unwrap();
}

pub fn drop_evidence(repo: &Path) {
    std::fs::remove_dir_all(repo.join(".canon/ledger/kind=evidence")).unwrap();
}

/// A finding of round `round` on `change`, raised at `at` and, where `fixed` is given, closed `fixed` then.
pub fn plant_finding(
    repo: &Path,
    (change, round): (&str, u32),
    severity: FindingSeverity,
    at: &str,
    fixed: Option<&str>,
) {
    let finding = Finding::new(
        Envelope::current(RecordKind::Finding, time(at), actor("rev", "reviewer"))
            .with_activity(RecordActivity::FindingRaised),
        ChangeId::parse(change).unwrap(),
        round,
        1,
        severity,
        "rev",
        "the total is wrong",
    );
    ledger(repo).write(&finding).unwrap();
    if let Some(at) = fixed {
        let mut closed = finding.fixed_by(Sha::parse("c".repeat(40)).unwrap());
        closed.envelope.at = time(at);
        closed.envelope.activity = Some(RecordActivity::FindingClosed);
        ledger(repo).write(&closed).unwrap();
    }
}

/// A signed review of `scenario` by somebody else, of the spec and the evidence as they are.
pub fn plant_review(repo: &Path, scenario: &str) {
    let mut ctx = canon_gate::GateContext::load(
        canon_gate::GateCtx::from_repo(repo),
        &canon_policy::SchemaRegistry::load(),
        Utc::now(),
    )
    .unwrap();
    canon_cli::inventory::overlay_stale_index(&mut ctx);
    let id = ScenarioId::parse(scenario).unwrap();
    let project = ProjectId::parse("root").unwrap();
    let held = canon_gate::spec_coverage::latest_scenario(&ctx, &project, &id).unwrap();
    let mut review = Review::new(
        Envelope::current(RecordKind::Review, Utc::now(), actor("rev", "reviewer"))
            .with_activity(RecordActivity::ScenarioReview),
        project.clone(),
        id.clone(),
        "rev",
        "pin",
        ProvenanceRef::OriginalSpecRef(FEATURE.into()),
    );
    review.pins = Some(canon_gate::freshness::current_pins(&ctx, held));
    ledger(repo).write(&review).unwrap();
}

/// A record file of the ledger that holds no record.
pub fn plant_broken_finding(repo: &Path) -> &'static str {
    const FILE: &str = "kind=finding/change=c-checkout/c-checkout_1_1_0a1b2c3d.json";
    write(repo, &format!(".canon/ledger/{FILE}"), "{ not a record");
    FILE
}
