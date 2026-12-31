//! `canon findings settle` (0.62 `canon-0-62-dangling-findings`) against the built `canon` binary: a finding whose change
//! or review is gone is settled with a reason, the finding stays as recorded, and the lost reference counts as settled.
//! The tests read machine fields (codes, reasons, exits, counts, bytes), never the wording of a message.
//!
//! Tests are named by scenario id (`finding_settle_02_…` proves `finding.settle.02`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, RecordKind, RoleId, Subject, SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(String, Vec<u8>)>;

fn git(repo: &Path, args: &[&str]) {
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

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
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

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    json(&out)
}

fn tree(dir: &Path) -> Files {
    fn walk(dir: &Path, out: &mut Files) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out
}

/// What a preview and a refused call leave alone: the ledger and the changes.
fn state(r: &Path) -> (Files, Files) {
    (
        tree(&r.join(".canon/ledger")),
        tree(&r.join(".canon/changes")),
    )
}

/// The refusal of a call that must write nothing: `(code, reason)`.
fn refused(repo: &Path, args: &[&str]) -> (String, String) {
    let before = state(repo);
    let out = run(repo, args);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {}", text(&out));
    assert_eq!(state(repo), before, "a refused call writes nothing");
    let body = json(&out);
    let field = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (field("code"), field("reason"))
}

fn of_kind(r: &Path, kind: &str) -> Vec<Value> {
    tree(&r.join(".canon/ledger"))
        .into_iter()
        .filter_map(|(_, bytes)| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(|body| body["kind"] == kind)
        .collect()
}

fn commit(r: &Path) {
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
}

fn brief() -> &'static str {
    "# Change\n\n\
## Intent\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
}

fn create_change(r: &Path, change: &str) {
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            change,
            "--subject",
            "s",
            "--title",
            change,
            "--actor",
            "planner-1",
            "--session",
            "s-plan",
        ],
    );
    std::fs::write(r.join(format!(".canon/changes/{change}/brief.md")), brief()).unwrap();
    ok(
        r,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            "planner-1",
            "--session",
            "s-plan",
        ],
    );
}

/// A repo with the subject `s` and the changes `a` and `gone`, committed.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        git(r, args);
    }
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    create_change(r, "a");
    create_change(r, "gone");
    commit(r);
    dir
}

/// A committed finding `<change>_1_<seq>` written by `rev-1` in the session `s-rev`.
fn finding(r: &Path, change: &str, seq: &str, severity: &str, review: Option<&str>) {
    let mut args = vec![
        "findings",
        "create",
        "--change",
        change,
        "--round",
        "1",
        "--seq",
        seq,
        "--severity",
        severity,
        "--introduced-unknown",
        "--actor",
        "rev-1",
        "--session",
        "s-rev",
        "--summary",
        "x",
    ];
    if let Some(review) = review {
        args.extend(["--review", review]);
    }
    ok(r, &args);
    ok(r, &["gate", "promote"]);
    commit(r);
}

/// A plan review of the change `a`; its id.
fn review(r: &Path) -> String {
    let digest = ok(r, &["briefs", "get", "a", "--body"])["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string();
    let out = ok(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s-rev",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("a={digest}"),
        ],
    );
    out["data"]["reviewId"].as_str().unwrap().to_string()
}

/// Remove every committed file that holds the change `change`: its folder and its `Change` records.
fn lose_change(r: &Path, change: &str) {
    std::fs::remove_dir_all(r.join(format!(".canon/changes/{change}"))).unwrap();
    for (path, bytes) in tree(&r.join(".canon/ledger/kind=change")) {
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if body["change_id"] == change {
            std::fs::remove_file(path).unwrap();
        }
    }
    commit(r);
}

fn lose_review(r: &Path, review: &str) {
    for (path, bytes) in tree(&r.join(".canon/ledger/kind=review")) {
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if body["review_id"] == review {
            std::fs::remove_file(path).unwrap();
        }
    }
    commit(r);
}

/// [`repo`] with `gone_1_1` on a lost change, `a_1_1` on a lost review and `a_1_2` with nothing lost.
fn lost() -> (TempDir, String) {
    let dir = repo();
    let r = dir.path();
    let review = review(r);
    finding(r, "a", "1", "should-fix", Some(&review));
    finding(r, "a", "2", "note", None);
    finding(r, "gone", "1", "should-fix", None);
    lose_change(r, "gone");
    lose_review(r, &review);
    (dir, review)
}

fn preview(r: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["findings", "settle"];
    args.extend_from_slice(extra);
    ok(r, &args)["data"].clone()
}

fn digest(r: &Path, extra: &[&str]) -> String {
    preview(r, extra)["planDigest"]
        .as_str()
        .expect("a plan digest")
        .to_string()
}

fn ids(listed: &Value) -> Vec<String> {
    listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

/// The commit of the list `plan` digests, with `extra` arguments.
fn commit_args<'a>(plan: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["findings", "settle", "--commit", "--plan-digest", plan];
    args.extend_from_slice(extra);
    args
}

const BY_ANA: [&str; 4] = [
    "--reason",
    "the change was never merged",
    "--approver",
    "Ana",
];

fn settle(r: &Path) {
    let plan = digest(r, &[]);
    let out = run(r, &commit_args(&plan, &BY_ANA));
    assert!(out.status.success(), "{}", text(&out));
}

fn references(r: &Path) -> Value {
    ok(r, &["status"])["data"]["danglingReferences"].clone()
}

/// The dangling references findings hold: the subject that listed a lost change is counted beside them.
fn dangling_of_findings(references: &Value) -> u64 {
    ["finding.change_id", "finding.review_id"]
        .iter()
        .map(|key| references["byReference"][*key].as_u64().unwrap_or(0))
        .sum()
}

/// finding.settle.01 (F1): the preview lists exactly the findings on a missing change and a missing review, each with the
/// missing source, narrows to a named source, and changes no file.
#[test]
fn finding_settle_01_a_preview_lists_the_findings_whose_source_is_gone() {
    let (dir, review) = lost();
    let r = dir.path();
    let before = state(r);
    let listed = preview(r, &[]);
    assert_eq!(ids(&listed), ["a_1_1", "gone_1_1"]);
    assert_eq!(
        listed["items"][0]["missing"],
        serde_json::json!([{ "target": "review", "id": review }])
    );
    assert_eq!(
        listed["items"][1]["missing"],
        serde_json::json!([{ "target": "change", "id": "gone" }])
    );
    assert_eq!(listed["items"][1]["severity"], "should-fix");
    assert_eq!(listed["items"][1]["disposition"], "open");
    assert_eq!(listed["committed"], false);
    let narrowed = ok(r, &["findings", "settle", "--missing-change", "gone"]);
    assert_eq!(ids(&narrowed["data"]), ["gone_1_1"]);
    assert_eq!(
        narrowed["meta"]["next"][0]["arguments"]["missingChange"],
        serde_json::json!(["gone"])
    );
    assert_eq!(ids(&preview(r, &["--missing-review", &review])), ["a_1_1"]);
    let short = &canon_cli::short::of_id(&review)[..8];
    assert_eq!(ids(&preview(r, &["--missing-review", short])), ["a_1_1"]);
    assert_eq!(
        ids(&preview(r, &["--input", r#"{"missingChange":["gone"]}"#])),
        ["gone_1_1"]
    );
    // the commit a person is told to type, when the call names no approver, carries the new names
    let plan = digest(r, &["--missing-change", "gone"]);
    let unnamed = run(
        r,
        &commit_args(&plan, &["--missing-change", "gone", "--reason", "x"]),
    );
    assert!(!unnamed.status.success(), "{}", text(&unnamed));
    assert!(
        text(&unnamed).contains("--missing-change gone"),
        "{}",
        text(&unnamed)
    );
    assert_eq!(state(r), before, "a preview writes nothing");
}

/// finding.settle.02 (F1, failure path): a named source that exists, one nothing refers to, and sources that cannot be read.
#[test]
fn finding_settle_02_a_present_unknown_or_unreadable_source_lists_nothing() {
    let (dir, _) = lost();
    let r = dir.path();
    assert_eq!(
        refused(r, &["findings", "settle", "--missing-change", "a"]),
        ("FINDING_CONFLICT".into(), "SOURCE_PRESENT".into())
    );
    assert_eq!(
        refused(
            r,
            &["findings", "settle", "--missing-change", "never-there"]
        )
        .0,
        "FINDING_NOT_FOUND"
    );
    let broken = r.join(".canon/ledger/kind=review/area=-/broken.json");
    std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
    std::fs::write(&broken, "{not json").unwrap();
    assert_eq!(
        refused(r, &["findings", "settle"]),
        ("FINDING_CONFLICT".into(), "SOURCES_UNREADABLE".into())
    );
}

/// finding.settle.12 (F1, failure path): the names the two options had before 0.71 are refused with the new name, on the
/// command line and in `--input`, and nothing is written.
#[test]
fn finding_settle_12_the_old_option_names_are_refused_with_the_new_ones() {
    let (dir, review) = lost();
    let r = dir.path();
    let plan = digest(r, &[]);
    let mut commit_with_old = commit_args(&plan, &BY_ANA);
    commit_with_old.extend(["--change", "gone"]);
    let review_input = format!(r#"{{"review":["{review}"]}}"#);
    for (args, new) in [
        (
            vec!["findings", "settle", "--change", "gone"],
            "--missing-change",
        ),
        (
            vec!["findings", "settle", "--review", &review],
            "--missing-review",
        ),
        (commit_with_old, "--missing-change"),
        (
            vec!["findings", "settle", "--input", r#"{"change":["gone"]}"#],
            "--missing-change",
        ),
        (
            vec!["findings", "settle", "--input", &review_input],
            "--missing-review",
        ),
    ] {
        assert_eq!(
            refused(r, &args),
            ("INPUT_INVALID".into(), "UNKNOWN_ARGUMENT".into()),
            "{args:?}"
        );
        let hint = json(&run(r, &args))["error"]["hint"].to_string();
        assert!(hint.contains(new), "{args:?}: {hint}");
    }
}

/// finding.settle.03 (F2): every finding record stays byte for byte, one settlement per finding is recorded, the dangling
/// count falls by the references settled, and a repeated call writes nothing.
#[test]
fn finding_settle_03_a_commit_settles_the_references_and_leaves_the_findings() {
    let (dir, _) = lost();
    let r = dir.path();
    let findings = tree(&r.join(".canon/ledger/kind=finding"));
    let before = references(r);
    assert_eq!(dangling_of_findings(&before), 2, "{before}");
    settle(r);
    assert_eq!(tree(&r.join(".canon/ledger/kind=finding")), findings);
    let recorded = of_kind(r, "finding_settlement");
    assert_eq!(recorded.len(), 2);
    for record in &recorded {
        assert_eq!(record["reason"], "the change was never merged");
        assert_eq!(record["approver"], "Ana");
        assert!(
            record["finding_identity"]
                .as_str()
                .is_some_and(|d| d.starts_with("sha256:"))
        );
        assert_eq!(record["missing"].as_array().map(Vec::len), Some(1));
        assert!(record["at"].is_string());
    }
    let after = references(r);
    assert_eq!(dangling_of_findings(&after), 0, "{after}");
    assert_eq!(
        after["count"].as_u64(),
        before["count"].as_u64().map(|count| count - 2),
        "{after}"
    );
    assert_eq!(after["settled"]["count"], 2, "{after}");
    let repeated = preview(r, &[]);
    assert_eq!(repeated["items"], serde_json::json!([]));
    assert_eq!(repeated["alreadySettled"].as_array().map(Vec::len), Some(2));
    let before = state(r);
    // nothing is left: another digest is stale, and the commit of the empty plan writes nothing
    assert_eq!(
        refused(r, &commit_args("sha256:00", &BY_ANA)),
        ("PLAN_STALE".into(), String::new())
    );
    ok(r, &commit_args(&digest(r, &[]), &BY_ANA));
    assert_eq!(state(r), before, "a repeated call writes nothing");
}

/// finding.settle.04 (F2): an agent role needs a relayed answer or `--delegated`, a commit needs a reason, and the list
/// must be the previewed one.
#[test]
fn finding_settle_04_a_refused_commit_writes_nothing() {
    let (dir, _) = lost();
    let r = dir.path();
    let plan = digest(r, &[]);
    let mut agent = commit_args(&plan, &BY_ANA);
    agent.extend(["--as", "implementer"]);
    assert_eq!(refused(r, &agent).0, "ACTOR_DENIED");
    for extra in [
        &["--approver", "Ana"][..],
        &["--reason", "  ", "--approver", "Ana"],
        &["--reason", "", "--approver", "Ana"],
    ] {
        assert_eq!(
            refused(r, &commit_args(&plan, extra)).0,
            "FINDING_REASON_REQUIRED",
            "{extra:?}"
        );
    }
    let narrowed = digest(r, &["--missing-change", "gone"]);
    assert_eq!(
        refused(r, &commit_args(&narrowed, &BY_ANA)),
        ("PLAN_STALE".into(), String::new())
    );
    let mut relayed = agent.clone();
    relayed.extend([
        "--actor",
        "impl-1",
        "--relayed-via",
        "ask",
        "--relay-ref",
        "issue:330",
    ]);
    let out = run(r, &relayed);
    assert!(out.status.success(), "{}", text(&out));
    let record = of_kind(r, "finding_settlement").remove(0);
    assert_eq!(record["approver"], "Ana");
    assert_eq!(record["relay"]["tool"], "ask");
    assert_eq!(record["actor"]["agent_id"], "impl-1");
}

/// finding.settle.05 (F3): `status` counts settled references apart, `findings list` and `query` show the reason and the
/// approver, and closing the finding later keeps it settled.
#[test]
fn finding_settle_05_readers_show_settled_apart_from_dangling() {
    let (dir, review) = lost();
    let r = dir.path();
    settle(r);
    let summary = references(r)["settled"].clone();
    assert_eq!(summary["byReference"]["finding.change_id"], 1, "{summary}");
    assert_eq!(summary["byReference"]["finding.review_id"], 1, "{summary}");
    let listed = ok(r, &["findings", "list", "--change", "a"])["data"]["items"].clone();
    assert_eq!(listed[0]["settled"][0]["id"], review);
    assert_eq!(listed[0]["settled"][0]["approver"], "Ana");
    assert_eq!(
        listed[0]["settled"][0]["reason"],
        "the change was never merged"
    );
    assert!(listed[1].get("settled").is_none());
    let queried = ok(r, &["query", "--kind", "finding"])["data"]["dangling"].clone();
    assert_eq!(queried["count"], 0, "{queried}");
    assert_eq!(queried["settled"]["count"], 2, "{queried}");
    assert_eq!(queried["settled"]["references"][0]["approver"], "Ana");

    ok(
        r,
        &[
            "findings",
            "close",
            "a_1_1",
            "--disposition",
            "rejected",
            "--reason",
            "by design",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
        ],
    );
    ok(r, &["gate", "promote"]);
    commit(r);
    let after = references(r);
    assert_eq!(dangling_of_findings(&after), 0, "{after}");
    assert_eq!(after["settled"]["count"], 2, "{after}");
}

/// The gate's violations for dangling references.
fn dangling_violations(r: &Path) -> usize {
    let out = run(r, &["gate", "check"]);
    json(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .iter()
        .filter(|v| {
            v["message"]
                .as_str()
                .is_some_and(|m| m.contains("`reference-dangling`") && m.contains("`finding."))
        })
        .count()
}

/// finding.settle.06 (F3): a policy that forbids dangling references reports them before and not after all are settled.
#[test]
fn finding_settle_06_the_gate_no_longer_counts_settled_references() {
    let (dir, _) = lost();
    let r = dir.path();
    policy::put(
        r,
        "lint:\n  rules:\n    evidence-steps: { level: error, options: { scope: [building, verifying] } }\n    reference-dangling: error\n",
    );
    assert_eq!(dangling_violations(r), 2);
    settle(r);
    assert_eq!(dangling_violations(r), 0);
}

/// finding.settle.07 (F3, failure path): settling closes nothing, so an open blocker of a subject's change still blocks.
#[test]
fn finding_settle_07_an_open_blocker_still_blocks_after_it_is_settled() {
    let dir = repo();
    let r = dir.path();
    let review = review(r);
    finding(r, "a", "1", "blocker", Some(&review));
    lose_review(r, &review);
    let subject = Subject::new(
        Envelope::new(
            1,
            RecordKind::Subject,
            Utc::now(),
            Actor::new("impl-1", RoleId::parse("implementer").unwrap()),
        ),
        SubjectId::parse("blocked").unwrap(),
        "blocked",
        "A subject with an open blocker",
        "dev",
        SubjectStatus::Verifying,
        RoleId::parse("implementer").unwrap(),
    )
    .with_change_ids(vec![ChangeId::parse("a").unwrap()]);
    GitTier::new(r.join(".canon/ledger"))
        .write(&subject)
        .expect("write the subject");
    policy::put(
        r,
        "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n",
    );
    commit(r);
    let blockers = |r: &Path| {
        json(&run(r, &["gate", "check"]))["data"]["violations"]
            .as_array()
            .expect("violations")
            .iter()
            .filter(|v| v["class"] == "open-blocker")
            .count()
    };
    assert_eq!(blockers(r), 1);
    settle(r);
    assert_eq!(dangling_of_findings(&references(r)), 0);
    assert_eq!(blockers(r), 1);
}

/// finding.settle.08 (F4): a restored source resolves again, so its findings are neither settled nor dangling; the
/// settlement covers only what it names, so a new finding on a missing source is dangling.
#[test]
fn finding_settle_08_a_settlement_has_no_effect_once_the_source_returns() {
    let dir = repo();
    let r = dir.path();
    create_change(r, "other");
    finding(r, "gone", "1", "note", None);
    lose_change(r, "gone");
    settle(r);
    assert_eq!(references(r)["settled"]["count"], 1);

    std::fs::create_dir_all(r.join(".canon/changes/gone")).unwrap();
    std::fs::write(r.join(".canon/changes/gone/brief.md"), brief()).unwrap();
    commit(r);
    let restored = references(r);
    assert_eq!(dangling_of_findings(&restored), 0, "{restored}");
    assert!(restored.get("settled").is_none(), "{restored}");
    assert_eq!(of_kind(r, "finding_settlement").len(), 1, "history stays");

    finding(r, "other", "1", "note", None);
    lose_change(r, "other");
    finding(r, "gone", "2", "note", None);
    lose_change(r, "gone");
    let after = references(r);
    assert_eq!(after["settled"]["count"], 1, "{after}");
    assert_eq!(dangling_of_findings(&after), 2, "{after}");
}

const ENTRY: &str = "delegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [finding-settle]\n    requires: approver-reading\n";
const BRIEF_ENTRY: &str = "delegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";

/// Replace the policy's `delegation:` with `entry`.
fn write_policy(r: &Path, entry: &str) {
    let path = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&path).unwrap();
    let base = current
        .split("\ndelegation:")
        .next()
        .unwrap()
        .trim_end()
        .to_string();
    std::fs::write(path, format!("{base}\n\n{entry}")).unwrap();
}

/// [`write_policy`], approved by a person.
fn set_policy(r: &Path, entry: &str) {
    write_policy(r, entry);
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
}

/// The commit of the list under the delegation, by `actor` as `role` in `session`.
fn delegated<'a>(plan: &'a str, role: &'a str, actor: &'a str, session: &'a str) -> Vec<&'a str> {
    commit_args(
        plan,
        &[
            "--reason",
            "the change was never merged",
            "--delegated",
            "--as",
            role,
            "--actor",
            actor,
            "--session",
            session,
        ],
    )
}

fn delegation_refused(r: &Path, plan: &str, role: &str, actor: &str, session: &str, reason: &str) {
    assert_eq!(
        refused(r, &delegated(plan, role, actor, session)),
        ("DELEGATION_REQUIRED".to_string(), reason.to_string())
    );
}

/// finding.settle.09 (F5): with the entry approved, the role settles without a person's answer, beside a `brief-approve`
/// entry of the same role, and each settlement shows the delegation.
#[test]
fn finding_settle_09_a_delegated_role_settles_and_the_record_names_the_delegation() {
    let (dir, _) = lost();
    let r = dir.path();
    set_policy(
        r,
        &format!("{BRIEF_ENTRY}{}", ENTRY.trim_start_matches("delegation:\n")),
    );
    let plan = digest(r, &[]);
    let out = run(
        r,
        &delegated(&plan, "orchestrator", "orch-1", "orch-session"),
    );
    assert!(out.status.success(), "{}", text(&out));
    let recorded = of_kind(r, "finding_settlement");
    assert_eq!(recorded.len(), 2);
    for record in recorded {
        assert_eq!(record["approver"], "Ana");
        assert_eq!(record["delegation"]["approver"], "Ana");
        assert_eq!(record["delegation"]["role"], "orchestrator");
        assert_eq!(record["delegation"]["actor"], "orch-1");
        assert!(
            record["delegation"]["policy_digest"]
                .as_str()
                .is_some_and(|d| d.starts_with("sha256:"))
        );
    }
}

/// finding.settle.10 (F5, failure path): no entry for the act, another role, an unapproved policy, and an actor or a
/// session that wrote a listed finding.
#[test]
fn finding_settle_10_an_unmet_delegation_records_nothing() {
    let (dir, _) = lost();
    let r = dir.path();
    let plan = digest(r, &[]);
    delegation_refused(
        r,
        &plan,
        "orchestrator",
        "orch-1",
        "orch-session",
        "NO_GRANT",
    );
    set_policy(r, BRIEF_ENTRY);
    delegation_refused(
        r,
        &plan,
        "orchestrator",
        "orch-1",
        "orch-session",
        "NO_GRANT",
    );
    set_policy(r, ENTRY);
    delegation_refused(
        r,
        &plan,
        "implementer",
        "orch-1",
        "orch-session",
        "NO_GRANT",
    );
    delegation_refused(
        r,
        &plan,
        "orchestrator",
        "rev-1",
        "orch-session",
        "SELF_APPROVAL",
    );
    delegation_refused(r, &plan, "orchestrator", "orch-1", "s-rev", "SELF_APPROVAL");
    write_policy(r, &ENTRY.replace("Ana", "Bea"));
    delegation_refused(
        r,
        &plan,
        "orchestrator",
        "orch-1",
        "orch-session",
        "POLICY_UNAPPROVED",
    );
}

/// finding.settle.11 (F5, failure path): an entry for this act with a scope key or a plan-review condition gives no
/// authority: `status` warns, and `policy approve` refuses the policy.
#[test]
fn finding_settle_11_a_scoped_entry_gives_the_act_no_authority() {
    let (dir, _) = lost();
    let r = dir.path();
    let plan = digest(r, &[]);
    for entry in [
        format!("{ENTRY}    kinds: [chore]\n"),
        format!("{ENTRY}    untouched: [money]\n"),
        format!("{ENTRY}    when: {{cel: \"true\"}}\n"),
        ENTRY.replace("approver-reading", "clean-plan-review"),
    ] {
        write_policy(r, &entry);
        let status = ok(r, &["status"]).to_string();
        assert!(status.contains("DELEGATION_INVALID"), "{entry}: {status}");
        assert_eq!(
            refused(
                r,
                &["policy", "approve", "--approver", "Ana", "--note", "ok"]
            ),
            ("CONFIG_INVALID".to_string(), "POLICY".to_string()),
            "{entry}"
        );
        delegation_refused(
            r,
            &plan,
            "orchestrator",
            "orch-1",
            "orch-session",
            "NO_GRANT",
        );
    }
}

#[test]
fn a_finding_that_does_not_read_refuses_a_delegated_settlement() {
    let (dir, _) = lost();
    let r = dir.path();
    set_policy(r, ENTRY);
    let plan = digest(r, &[]);
    let record = r.join(".canon/ledger/kind=finding/change=a/a_1_9_0000000000000000.json");
    std::fs::write(record, "{").unwrap();
    let said = refused(
        r,
        &delegated(&plan, "orchestrator", "orch-1", "orch-session"),
    );
    assert_eq!(said.0, "RECORD_CORRUPT");
}

#[test]
fn evidence_storage_16_evidence_that_does_not_read_refuses_a_delegated_settlement() {
    let (dir, _) = lost();
    let r = dir.path();
    set_policy(r, ENTRY);
    let plan = digest(r, &[]);
    let file =
        r.join(".canon/ledger/kind=evidence/month=2026-12/20261224t000000000z_0a1b2c3d.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "{").unwrap();
    let said = refused(
        r,
        &delegated(&plan, "orchestrator", "orch-1", "orch-session"),
    );
    assert_eq!(said.0, "RECORD_CORRUPT");
}
