//! Approval delegation (0.46 `canon-0-46-approval-delegation`) against the built `canon` binary: the policy's `delegation:` key, the plan review
//! (`canon review brief`), `canon brief approve --delegated`, its refusals, and where a delegation shows. The tests read machine fields only (codes,
//! reasons, fields, exit values, ids, counts, bytes), never the wording of a message, hint or note, except where a scenario is about
//! what a refusal names.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, ChangeId, Envelope, PlanReview, PlanVerdict, ProjectId, ProvenanceRef, RecordActivity,
    RecordKind, Review, ReviewId, RoleId, SessionId,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use sha2::{Digest, Sha256};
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

fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        git(repo, args);
    }
}

fn commit_all(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "x"]);
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env_remove("CANON_ACTOR")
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

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(o)))
}

fn code(o: &Output) -> String {
    json(o)["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn reason(o: &Output) -> String {
    json(o)["error"]["reason"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The positions named in DELEGATION_INVALID warnings; settings are not request fields.
fn invalid_positions(doc: &Value) -> Vec<usize> {
    ["data", "meta"]
        .iter()
        .flat_map(|part| doc[*part]["warnings"].as_array().into_iter().flatten())
        .filter(|warning| warning["code"] == "DELEGATION_INVALID")
        .map(|warning| {
            assert!(warning.get("field").is_none(), "{warning}");
            warning["message"]
                .as_str()
                .expect("warning message")
                .split_once("entry ")
                .and_then(|(_, tail)| tail.split_once(':'))
                .expect("warning names the entry index")
                .0
                .parse()
                .expect("an index")
        })
        .collect()
}

fn brief() -> String {
    "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
        .to_string()
}

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn read(repo: &Path, change: &str) -> String {
    std::fs::read_to_string(brief_path(repo, change)).unwrap()
}

const ENTRY: &str = "\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";

/// A repo with the changes `a`, `b`, `c` (clean briefs); `entry` is appended to the policy, which a human then approves.
fn repo_with(entry: Option<&str>) -> TempDir {
    let dir = TempDir::new().unwrap();
    git_seed(dir.path());
    let r = dir.path();
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    for change in ["a", "b", "c"] {
        ok(
            r,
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
        std::fs::write(brief_path(r, change), brief()).unwrap();
        attribute(r, change);
    }
    if let Some(entry) = entry {
        set_policy(r, entry);
    }
    dir
}

/// Replace the policy's `delegation:` with `entry` and approve the policy as a human. The approval is written as
/// `canon policy approve --approver Ana --note ok` writes it: the entries some tests give are invalid on purpose, and
/// `policy approve` refuses a policy that breaks its schema (0.57).
fn set_policy(r: &Path, entry: &str) {
    write_policy(r, entry);
    let policy = std::fs::read(r.join(".canon/policy.yaml")).unwrap();
    let approval = serde_json::json!({
        "policy_digest": canon_cli::policy_approval::policy_digest(&policy),
        "approved_by": "Ana",
        "approved_at": "2026-12-16T00:00:00Z",
        "note": "ok"
    });
    std::fs::write(
        r.join(".canon/policy.approval.json"),
        format!("{}\n", serde_json::to_string_pretty(&approval).unwrap()),
    )
    .unwrap();
}

fn write_policy(r: &Path, entry: &str) {
    let path = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&path).unwrap();
    let base = current
        .split("\ndelegation:")
        .next()
        .unwrap()
        .trim_end()
        .to_string();
    std::fs::write(path, format!("{base}\n{entry}")).unwrap();
}

fn shown_digest(r: &Path, change: &str) -> String {
    json(&ok(r, &["briefs", "get", change, "--body", "--json"]))["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string()
}

/// One plan review as `actor`; returns its stdout JSON.
fn plan_review(r: &Path, change: &str, actor: &str, round: &str, verdict: &str) -> Output {
    plan_review_in(r, change, (actor, &format!("s-{actor}")), round, verdict)
}

/// One plan review as `actor` in `session`.
fn plan_review_in(
    r: &Path,
    change: &str,
    (actor, session): (&str, &str),
    round: &str,
    verdict: &str,
) -> Output {
    let digest = format!("{change}={}", shown_digest(r, change));
    run(
        r,
        &[
            "reviews",
            "brief",
            change,
            "--as",
            "reviewer",
            "--actor",
            actor,
            "--session",
            session,
            "--round",
            round,
            "--verdict",
            verdict,
            "--digest",
            &digest,
            "--json",
        ],
    )
}

fn review_id(o: &Output) -> String {
    assert!(o.status.success(), "{}", text(o));
    json(o)["data"]["reviewId"].as_str().unwrap().to_string()
}

fn finding(r: &Path, change: &str, review: &str, round: &str, seq: &str, severity: &str) -> Output {
    run(
        r,
        &[
            "findings",
            "create",
            "--change",
            change,
            "--review",
            review,
            "--severity",
            severity,
            "--round",
            round,
            "--seq",
            seq,
            "--actor",
            "rev-1",
            "--summary",
            "x",
            "--introduced-unknown",
            "--json",
        ],
    )
}

fn approve_delegated(r: &Path, changes: &[&str], role: &str, actor: &str) -> Output {
    let mut args = vec!["briefs", "approve"];
    args.extend(changes);
    args.extend([
        "--as",
        role,
        "--actor",
        actor,
        "--session",
        "orch-session",
        "--delegated",
        "--json",
    ]);
    run(r, &args)
}

/// The planner `test-author` (session `test-author-session`) records the brief as it is now.
fn attribute(r: &Path, change: &str) {
    ok(
        r,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
        ],
    );
}

/// Every file under `dir`, path and bytes, in order: what a refused call must leave alone.
fn tree(dir: &Path) -> Files {
    fn walk(dir: &Path, out: &mut Files) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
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

/// The files a refused call leaves alone: the briefs, the policy approval and the ledger.
fn state(r: &Path) -> (Files, Vec<u8>, Files) {
    (
        tree(&r.join(".canon/changes")),
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default(),
        tree(&r.join(".canon/ledger")),
    )
}

fn refused_with(r: &Path, changes: &[&str], role: &str, actor: &str, want: &str) {
    let before = state(r);
    let out = approve_delegated(r, changes, role, actor);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(code(&out), "DELEGATION_REQUIRED", "{}", text(&out));
    assert_eq!(reason(&out), want, "{}", text(&out));
    let document = json(&out);
    match want {
        "NO_GRANT" => assert_eq!(document["error"]["field"], "/as", "{document}"),
        "SAME_ACTOR" => assert_eq!(document["error"]["field"], "/actor", "{document}"),
        // On `/session` when the review's session is the caller's, on none when the review names none.
        "SAME_SESSION" => {}
        _ => assert!(document["error"].get("field").is_none(), "{document}"),
    }
    assert_eq!(state(r), before, "a refused call writes nothing");
}

fn approved_line(r: &Path, change: &str) -> String {
    read(r, change)
        .lines()
        .find(|l| l.starts_with("Approved: "))
        .unwrap()
        .to_string()
}

// ── F1: the policy key ──

#[test]
fn f1_a_valid_entry_under_an_approved_policy_reaches_the_conditions_and_an_edit_unapproves_it() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    // The entry stands: the call gets as far as the conditions (no review yet).
    refused_with(r, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
    // An edit to the policy after its approval: no authority, and the approval file is untouched.
    let approval = std::fs::read(r.join(".canon/policy.approval.json")).unwrap();
    write_policy(r, &format!("{ENTRY}# edited\n  - approver: Bo\n    to: planner\n    acts: [brief-approve]\n    requires: clean-plan-review\n"));
    refused_with(r, &["a"], "orchestrator", "orch-1", "POLICY_UNAPPROVED");
    assert_eq!(
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap(),
        approval
    );
}

#[test]
fn f1_each_invalid_entry_is_a_warning_with_its_position_and_gives_no_grant() {
    let bad = [
        "  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n",
        "  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n    extra: 1\n",
        "  - approver: Ana\n    to: orchestrator\n    acts: [policy-approve]\n    requires: clean-plan-review\n",
        "  - approver: Ana\n    to: boss\n    acts: [brief-approve]\n    requires: clean-plan-review\n",
        "  - approver: ''\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n",
        "  - to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n",
    ];
    for entry in bad {
        let dir = repo_with(Some(&format!("delegation:\n{entry}")));
        let r = dir.path();
        let status = json(&ok(r, &["status", "--json"]));
        assert_eq!(invalid_positions(&status), vec![0], "{entry}: {status}");
        refused_with(r, &["a"], "orchestrator", "orch-1", "NO_GRANT");
    }
    // Two entries for one `to` and act are both invalid.
    let dup = format!("{}{}", ENTRY, &ENTRY["\ndelegation:\n".len() - 1..]);
    let dir = repo_with(Some(&dup));
    let status = json(&ok(dir.path(), &["status", "--json"]));
    assert_eq!(invalid_positions(&status), vec![0, 1]);
}

#[test]
fn f1_an_unapproved_or_changed_delegation_is_held_by_both_human_and_relayed_approvals() {
    let dir = repo_with(None);
    let r = dir.path();
    write_policy(r, ENTRY);
    let before = std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default();
    let human = json(&ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    ));
    assert_eq!(
        human["data"]["policyHeld"],
        serde_json::json!(["delegation"])
    );
    let digest = format!("b={}", shown_digest(r, "b"));
    let relayed = json(&ok(
        r,
        &[
            "briefs",
            "approve",
            "b",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "issue:1",
            "--actor",
            "agent-1",
            "--digest",
            &digest,
            "--as",
            "planner",
            "--json",
        ],
    ));
    assert_eq!(
        relayed["data"]["policyHeld"],
        serde_json::json!(["delegation"])
    );
    assert_eq!(
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default(),
        before
    );
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    refused_with(r, &["c"], "orchestrator", "orch-1", "NO_REVIEW");
}

#[test]
fn f1_the_init_policy_has_no_delegation_key_and_the_check_is_clean() {
    let dir = repo_with(None);
    let r = dir.path();
    let policy = std::fs::read_to_string(r.join(".canon/policy.yaml")).unwrap();
    assert!(
        policy.lines().all(|l| !l.starts_with("delegation:")),
        "the example is commented out"
    );
    let check = json(&ok(r, &["init-check", "--json"]));
    assert!(invalid_positions(&check).is_empty(), "{check}");
}

// ── F2 and F3: the plan review ──

#[test]
fn review_add_104_a_plan_review_is_a_review_record_bound_to_the_digest_and_a_repeat_is_unchanged() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let out = plan_review(r, "a", "rev-1", "1", "approve");
    assert!(out.status.success(), "{}", text(&out));
    let data = json(&out)["data"].clone();
    assert_eq!(data["round"], 1);
    assert_eq!(data["verdict"], "approve");
    assert_eq!(data["digest"].as_str().unwrap(), shown_digest(r, "a"));
    let id = data["reviewId"].as_str().unwrap().to_string();

    let found = json(&ok(
        r,
        &["query", "--kind", "review", "--change", "a", "--json"],
    ));
    let records = found["data"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "{found}");
    assert_eq!(records[0]["kind"], "review");
    assert_eq!(
        records[0]["plan"]["digest"].as_str().unwrap(),
        shown_digest(r, "a")
    );

    let again = plan_review(r, "a", "rev-1", "1", "approve");
    assert_eq!(json(&again)["data"]["reviewId"], id.as_str());
    assert_eq!(json(&again)["data"]["unchanged"], true, "{}", text(&again));

    // A finding can name the plan review.
    assert!(finding(r, "a", &id, "1", "1", "note").status.success());
}

#[test]
fn review_add_105_a_stale_or_ill_formed_digest_and_a_missing_or_closed_change_are_refused() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let args = |digest: &str| -> Vec<String> {
        [
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            digest,
            "--json",
        ]
        .iter()
        .map(ToString::to_string)
        .collect()
    };
    let call = |digest: &str| {
        let a = args(digest);
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        run(r, &a)
    };
    let before = tree(&r.join(".canon/ledger"));
    let stale = call(&format!("a=sha256:{}", "0".repeat(64)));
    assert_eq!(
        (stale.status.code(), code(&stale)),
        (Some(2), "RELAY_DIGEST_STALE".to_string()),
        "{}",
        text(&stale)
    );
    assert_eq!(tree(&r.join(".canon/ledger")), before);
    assert_eq!(code(&call("a=nonsense")), "INPUT_INVALID");
    let missing = run(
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
            "s1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--json",
        ],
    );
    assert_eq!(code(&missing), "INPUT_INVALID");
    let none = run(
        r,
        &[
            "reviews",
            "brief",
            "nope",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "s1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &format!("nope=sha256:{}", "0".repeat(64)),
            "--json",
        ],
    );
    assert_eq!(code(&none), "BRIEF_NOT_FOUND", "{}", text(&none));
    ok(
        r,
        &[
            "changes",
            "drop",
            "c",
            "--reason",
            "x",
            "--ref",
            "chat",
            "--approver",
            "Ana",
        ],
    );
    let closed = plan_review(r, "c", "rev-1", "1", "approve");
    assert_eq!(code(&closed), "CHANGE_CONFLICT", "{}", text(&closed));
    assert_eq!(json(&closed)["error"]["reason"], "CLOSED");
}

#[test]
fn f3_only_the_review_of_the_current_digest_counts_and_a_fixed_round_one_finding_does_not_block_round_two(
) {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let first = review_id(&plan_review(r, "a", "rev-1", "1", "revise"));
    refused_with(r, &["a"], "orchestrator", "orch-1", "REVIEW_REVISE");
    assert!(finding(r, "a", &first, "1", "1", "blocker")
        .status
        .success());
    // The planner fixes the brief: round 1 no longer reads.
    std::fs::write(
        brief_path(r, "a"),
        brief().replace("Social sign-in.", "Social sign-in and SSO."),
    )
    .unwrap();
    attribute(r, "a");
    refused_with(r, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
    ok(
        r,
        &[
            "findings",
            "close",
            "a_1_1",
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "by design",
        ],
    );
    let second = plan_review(r, "a", "rev-2", "2", "approve");
    assert!(second.status.success(), "{}", text(&second));
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
}

// ── F4: the approval ──

#[test]
fn subject_lifecycle_61_two_changes_are_approved_in_one_call_and_a_repeat_changes_nothing() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let ids: Vec<String> = ["a", "b"]
        .iter()
        .map(|c| review_id(&plan_review(r, c, "rev-1", "1", "approve")))
        .collect();
    let approval = std::fs::read(r.join(".canon/policy.approval.json")).unwrap();
    let out = approve_delegated(r, &["a", "b"], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
    let doc = json(&out);
    let entries = doc["data"]["approvals"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{doc}");
    for (i, c) in ["a", "b"].iter().enumerate() {
        assert_eq!(
            entries[i]["delegation"]["reviewId"],
            ids[i].as_str(),
            "{doc}"
        );
        let line = approved_line(r, c);
        assert!(
            line.find("(delegated to").unwrap() < line.find("(brief ").unwrap(),
            "the marker comes before the digest: {line}"
        );
        let show = json(&ok(r, &["briefs", "get", c, "--json"]));
        assert_eq!(show["data"]["state"], "approved");
        assert_eq!(
            show["data"]["approval"]["delegation"]["reviewId"],
            ids[i].as_str()
        );
    }
    assert_eq!(
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap(),
        approval
    );

    let before = state(r);
    let again = approve_delegated(r, &["a", "b"], "orchestrator", "orch-1");
    assert!(again.status.success(), "{}", text(&again));
    assert_eq!(state(r), before, "the repeat is unchanged");

    // An edit after the approval, of Out of scope: the delegated approval holds and says what changed.
    std::fs::write(brief_path(r, "a"), format!("{}x", read(r, "a"))).unwrap();
    let show = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(show["data"]["state"], "approved", "{show}");
    assert_eq!(
        show["data"]["changedContract"]["sections"],
        serde_json::json!(["Out of scope"]),
        "{show}"
    );
}

#[test]
fn f4_the_human_options_with_delegated_and_a_missing_role_are_usage_and_write_nothing() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    let before = state(r);
    let digest = format!("a={}", shown_digest(r, "a"));
    for extra in [
        vec!["--approver", "Ana"],
        vec!["--note", "x"],
        vec!["--relayed-via", "chat"],
        vec!["--digest", digest.as_str()],
    ] {
        let mut args = vec![
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--delegated",
            "--json",
        ];
        args.extend(extra);
        let out = run(r, &args);
        assert_eq!(code(&out), "INPUT_INVALID", "{args:?}: {}", text(&out));
    }
    // `--actor` alone, with neither `--relayed-via` nor `--delegated`, is refused and nothing is written.
    let bare = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "x",
            "--actor",
            "orch-1",
            "--json",
        ],
    );
    assert_eq!(
        (
            bare.status.code(),
            code(&bare),
            json(&bare)["error"]["field"].as_str().map(str::to_string)
        ),
        (Some(2), "INPUT_INVALID".to_string(), Some("/actor".into())),
        "{}",
        text(&bare)
    );
    let no_role = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--actor",
            "orch-1",
            "--delegated",
            "--json",
        ],
    );
    assert_eq!(code(&no_role), "INPUT_INVALID", "{}", text(&no_role));
    assert_eq!(json(&no_role)["error"]["field"], "/delegated");
    let no_actor = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--delegated",
            "--json",
        ],
    );
    assert_eq!(code(&no_actor), "INPUT_INVALID", "{}", text(&no_actor));
    assert_eq!(json(&no_actor)["error"]["field"], "/delegated");
    assert_eq!(state(r), before);
}

// ── F5: the six reasons ──

#[test]
fn subject_lifecycle_62_each_unmet_condition_is_its_own_reason_and_writes_nothing() {
    // NO_GRANT: the entry is the orchestrator's.
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    refused_with(r, &["a"], "planner", "plan-1", "NO_GRANT");
    // NO_REVIEW, then SAME_ACTOR, then REVIEW_REVISE on another brief.
    refused_with(r, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    refused_with(r, &["a"], "orchestrator", "rev-1", "SAME_ACTOR");
    review_id(&plan_review(r, "b", "rev-1", "1", "revise"));
    refused_with(r, &["b"], "orchestrator", "orch-1", "REVIEW_REVISE");
    // One id fine and one not: neither is written.
    refused_with(r, &["a", "b"], "orchestrator", "orch-1", "REVIEW_REVISE");
    // OPEN_BLOCKER: an approve review with two open blockers.
    let id = review_id(&plan_review(r, "c", "rev-1", "1", "approve"));
    assert!(finding(r, "c", &id, "1", "1", "blocker").status.success());
    assert!(finding(r, "c", &id, "1", "2", "blocker").status.success());
    let before = state(r);
    let out = approve_delegated(r, &["c"], "orchestrator", "orch-1");
    assert_eq!(
        (out.status.code(), reason(&out)),
        (Some(2), "OPEN_BLOCKER".to_string()),
        "{}",
        text(&out)
    );
    let document = json(&out);
    assert!(document["error"].get("field").is_none(), "{document}");
    let details = document["error"]["details"].as_array().unwrap();
    assert_eq!(details.len(), 2, "{document}");
    for (detail, id) in details.iter().zip(["c_1_1", "c_1_2"]) {
        assert!(detail.get("field").is_none(), "{detail}");
        assert!(detail["message"].as_str().unwrap().contains(id), "{detail}");
    }
    assert_eq!(state(r), before);
}

#[test]
fn f5_policy_unapproved_and_a_brief_check_blocker_come_in_their_order() {
    let dir = repo_with(None);
    let r = dir.path();
    write_policy(r, ENTRY);
    refused_with(r, &["a"], "orchestrator", "orch-1", "POLICY_UNAPPROVED");
    // A brief with a blocker is BRIEF_INVALID before any delegation condition.
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "d",
            "--subject",
            "s",
            "--title",
            "d",
        ],
    );
    let out = approve_delegated(r, &["d"], "orchestrator", "orch-1");
    assert_eq!(code(&out), "BRIEF_INVALID", "{}", text(&out));
    let listed = json(&ok(r, &["schema", "--errors", "--json"]));
    assert!(
        listed["data"]["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["code"] == "DELEGATION_REQUIRED"),
        "the code is registered"
    );
    let entry = json(&ok(
        r,
        &["schema", "--error", "DELEGATION_REQUIRED", "--json"],
    ))["data"]["error"]
        .clone();
    let mut reasons: Vec<&str> = entry["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["reason"].as_str().unwrap())
        .collect();
    reasons.sort_unstable();
    assert_eq!(
        reasons,
        vec![
            "EDITS_NEED_REVIEW",
            "EDITS_UNSHOWN",
            "NO_GRANT",
            "NO_REVIEW",
            "OPEN_BLOCKER",
            "PERSON_APPROVED",
            "POLICY_UNAPPROVED",
            "REVIEW_REVISE",
            "SAME_ACTOR",
            "SAME_SESSION",
            "SCOPE_KINDS",
            "SCOPE_UNDECLARED",
            "SCOPE_UNTOUCHED",
            "SCOPE_WHEN",
            "SELF_APPROVAL",
            "SELF_REVIEW",
            "UNANSWERED_WORDS",
            "UNATTRIBUTED"
        ]
    );
}

// ── F6: finding it ──

#[test]
fn f6_the_schema_names_the_option_the_command_and_the_word() {
    let dir = repo_with(None);
    let r = dir.path();
    let approve = json(&ok(r, &["schema", "briefs.approve", "--json"]));
    let options = approve["data"]["arguments"].as_array().unwrap();
    let delegated = options
        .iter()
        .find(|o| o["name"] == "delegated")
        .unwrap_or_else(|| panic!("{approve}"));
    assert!(delegated["help"].as_str().unwrap().contains("delegation"));
    let all = ok(r, &["schema", "--json"]);
    assert!(String::from_utf8_lossy(&all.stdout).contains("delegation"));
    for (role, operation) in [
        ("orchestrator", "briefs.approve"),
        ("reviewer", "reviews.brief"),
    ] {
        let summary = json(&ok(r, &["schema", "--as", role, "--json"]));
        assert!(
            summary["data"]["operations"]
                .as_array()
                .expect("operation summaries")
                .iter()
                .any(|node| node["operation"] == operation),
            "{summary}"
        );
    }
    let guide =
        String::from_utf8_lossy(&ok(r, &["skills", "get", "canon", "--full"]).stdout).to_string();
    assert!(guide.contains("--delegated") && guide.contains("reviews brief"));
}

fn next_steps(r: &Path, role: &str) -> Vec<Value> {
    json(&ok(r, &["status", "--as", role, "--json"]))["meta"]["next"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn mentions(steps: &[Value], role: &str, operation: &str, delegated: bool) -> bool {
    steps.iter().any(|s| {
        s["x-canon"]["role"] == role
            && s["operation"] == operation
            && (!delegated || s["arguments"]["delegated"] == true)
    })
}

#[test]
fn f6_status_names_the_delegated_steps_only_with_an_entry_and_the_denied_hint_names_the_call() {
    let plain = repo_with(None);
    for role in ["orchestrator", "reviewer", "planner"] {
        let steps = next_steps(plain.path(), role);
        assert!(
            !mentions(&steps, "orchestrator", "briefs.approve", true)
                && !mentions(&steps, "reviewer", "briefs.get", false),
            "{role}: {steps:?}"
        );
    }
    let denied = run(
        plain.path(),
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--approver",
            "Ana",
            "--note",
            "x",
            "--json",
        ],
    );
    assert_eq!(code(&denied), "ACTOR_DENIED");
    assert!(!text(&denied).contains("--delegated"));

    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let steps = next_steps(r, "reviewer");
    assert!(
        steps.iter().any(|step| step["operation"] == "briefs.get"
            && step["arguments"]["body"] == true
            && step["reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("canon reviews brief"))),
        "no review yet: {steps:?}"
    );
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    assert!(mentions(
        &next_steps(r, "orchestrator"),
        "orchestrator",
        "briefs.approve",
        true
    ));
    let denied = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--approver",
            "Ana",
            "--note",
            "x",
            "--json",
        ],
    );
    assert_eq!(code(&denied), "ACTOR_DENIED");
    assert!(text(&denied).contains("--delegated"));
}

/// The `ACTOR_DENIED` of a human approval attempted as `orchestrator`, for `changes`.
fn denied_as_orchestrator(r: &Path, changes: &[&str]) -> Output {
    let mut args = vec!["briefs", "approve"];
    args.extend(changes);
    args.extend([
        "--as",
        "orchestrator",
        "--approver",
        "Ana",
        "--note",
        "x",
        "--json",
    ]);
    run(r, &args)
}

/// The refusal of a human approval as an agent role names the delegated call only for briefs inside the entry's scope (0.53: `denied_call`
/// reads the scope): one brief outside it, among others, leaves the hint as it was. A brief or a ledger the scope cannot read is the refusal
/// of the call with its own code, never the old hint.
#[test]
fn f6_the_denied_hint_names_the_delegated_call_only_for_briefs_inside_the_scope_and_an_unreadable_brief_refuses(
) {
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    put(r, "b", &chore(None));
    for (changes, names_call) in [
        (vec!["b"], true),
        (vec!["a"], false),
        (vec!["b", "a"], false),
        (vec!["b", "c"], false),
    ] {
        let denied = denied_as_orchestrator(r, &changes);
        assert_eq!(
            code(&denied),
            "ACTOR_DENIED",
            "{changes:?}: {}",
            text(&denied)
        );
        assert_eq!(
            text(&denied).contains("--delegated"),
            names_call,
            "{changes:?}: {}",
            text(&denied)
        );
    }
    // No brief, a directory where the brief belongs, and a brief that is no UTF-8 text: the scope cannot be read, so the call is refused for that.
    let none = denied_as_orchestrator(r, &["nope"]);
    assert_eq!(
        (none.status.code(), code(&none)),
        (Some(2), "BRIEF_NOT_FOUND".to_string()),
        "{}",
        text(&none)
    );
    std::fs::remove_file(brief_path(r, "c")).unwrap();
    std::fs::create_dir(brief_path(r, "c")).unwrap();
    let directory = denied_as_orchestrator(r, &["b", "c"]);
    assert_eq!(
        (code(&directory), reason(&directory)),
        ("BRIEF_INVALID".to_string(), "UNREADABLE".to_string()),
        "{}",
        text(&directory)
    );
    std::fs::remove_dir(brief_path(r, "c")).unwrap();
    std::fs::write(brief_path(r, "c"), [0xff, 0xfe, 0x00]).unwrap();
    let binary = denied_as_orchestrator(r, &["c"]);
    assert_eq!(
        (code(&binary), reason(&binary)),
        ("BRIEF_INVALID".to_string(), "UNREADABLE".to_string()),
        "{}",
        text(&binary)
    );
    // An entry with no scope reads no brief: the hint names the call whatever the id is.
    let plain = repo_with(Some(ENTRY));
    let denied = denied_as_orchestrator(plain.path(), &["nope"]);
    assert_eq!(code(&denied), "ACTOR_DENIED", "{}", text(&denied));
    assert!(text(&denied).contains("--delegated"));
}

/// A scoped entry reads the ledger before it reads a brief (`denied_call`), and a ledger that cannot be read is the refusal of the call with
/// its own code: the hint of the delegated call is never the fallback, since without the ledger nobody has checked that the brief is inside
/// the scope. The same refusal as before names the call again once the ledger is back.
#[test]
fn f6_a_ledger_the_scope_cannot_read_refuses_the_denied_hint_instead_of_naming_the_call() {
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    put(r, "b", &chore(None));
    let named = denied_as_orchestrator(r, &["b"]);
    assert_eq!(code(&named), "ACTOR_DENIED", "{}", text(&named));
    assert!(text(&named).contains("--delegated"), "{}", text(&named));

    // A file where the ledger directory belongs: reading it fails with an I/O error, not with a violation of a record.
    let ledger = r.join(".canon/ledger");
    let aside = r.join(".canon/ledger.aside");
    std::fs::rename(&ledger, &aside).unwrap();
    std::fs::write(&ledger, "not a directory").unwrap();
    let refused = denied_as_orchestrator(r, &["b"]);
    assert_eq!(
        (refused.status.code(), code(&refused)),
        (Some(2), "CONFIG_INVALID".to_string()),
        "{}",
        text(&refused)
    );
    assert!(
        !text(&refused).contains("--delegated"),
        "{}",
        text(&refused)
    );
    std::fs::remove_file(&ledger).unwrap();
    std::fs::rename(&aside, &ledger).unwrap();

    let back = denied_as_orchestrator(r, &["b"]);
    assert_eq!(code(&back), "ACTOR_DENIED", "{}", text(&back));
    assert!(text(&back).contains("--delegated"), "{}", text(&back));
}

// ── F7: reading it later ──

#[test]
fn f7_a_delegated_approval_shows_as_delegation_and_withdrawing_the_entry_refuses_the_next_one() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    assert!(approve_delegated(r, &["a"], "orchestrator", "orch-1")
        .status
        .success());
    let line = approved_line(r, "a");

    let show = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert!(
        show["data"]["approval"]["delegation"].is_object()
            && show["data"]["approval"]["relay"].is_null(),
        "{show}"
    );
    let status = json(&ok(r, &["status", "--json"]));
    assert!(status.to_string().contains("\"delegation\""), "{status}");

    // Withdraw: the entry goes, the human approves the policy; the next change has no grant and the old line still reads.
    set_policy(r, "");
    review_id(&plan_review(r, "b", "rev-1", "1", "approve"));
    refused_with(r, &["b"], "orchestrator", "orch-1", "NO_GRANT");
    assert_eq!(approved_line(r, "a"), line);
    let show = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(show["data"]["state"], "approved");
}

#[test]
fn f2_an_uppercase_hex_digest_is_stored_canonical_and_the_review_is_accepted_by_the_approval() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let shown = shown_digest(r, "a");
    let (prefix, hex) = shown.split_at("sha256:".len());
    let upper = format!("a={prefix}{}", hex.to_uppercase());
    let out = run(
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
            "s-rev-1",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &upper,
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        json(&out)["data"]["digest"].as_str().unwrap(),
        shown,
        "the report names the canonical digest"
    );
    let found = json(&ok(
        r,
        &["query", "--kind", "review", "--change", "a", "--json"],
    ));
    assert_eq!(
        found["data"]["records"][0]["plan"]["digest"]
            .as_str()
            .unwrap(),
        shown,
        "the record stores the canonical digest"
    );
    let approved = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert!(approved.status.success(), "{}", text(&approved));
}

// ── 0.53 (`canon-0-53`): the scope of an entry (#197) ──

const UNTOUCHED_ALL: &str = "    untouched: [deletion, contact, hands, money]\n";

/// The entry of `ENTRY` with the scope lines `extra` added.
fn scoped(extra: &str) -> String {
    format!("{ENTRY}{extra}")
}

/// A filled-in chore brief (`kind: chore`), with `touches` in its frontmatter when `touches` is given.
fn chore(touches: Option<&str>) -> String {
    let front = touches.map_or(String::new(), |touches| format!("touches: {touches}\n"));
    format!(
        "---\nkind: chore\n{front}---\n\n# Bump the client\n\n\
## Intent\n\nBump the client\n\nThe client has a security fix.\n\n\
## Category\n\ndependency\n\n\
## Invariants\n\n- Requests and responses stay byte-identical. ==**No behavior changes.**==\n\n\
## Checks\n\n- The suite runs again at the chore commit. ==**The suite is the check.**==\n\n\
## Out of scope\n\nNone.\n"
    )
}

/// The feature brief with the frontmatter lines `front`.
fn declaring(front: &str) -> String {
    format!("---\n{front}\n---\n\n{}", brief())
}

fn put(r: &Path, change: &str, text: &str) {
    std::fs::write(brief_path(r, change), text).unwrap();
    attribute(r, change);
}

/// A clean plan review of `change` by `rev-1`, round 1.
fn clean(r: &Path, change: &str) {
    review_id(&plan_review(r, change, "rev-1", "1", "approve"));
}

/// The delegated approval of `change` succeeds; its `Approved:` line.
fn approved_under_scope(r: &Path, change: &str) -> String {
    let out = approve_delegated(r, &[change], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
    approved_line(r, change)
}

/// A line with every word that holds a digit (a time, a digest, an id, an actor) replaced: what is left is the line's shape.
fn shape(line: &str) -> String {
    line.split(' ')
        .map(|word| {
            if word.chars().any(|c| c.is_ascii_digit()) {
                "#"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// review.release053.01 (F2): under `kinds: [chore]` a clean-reviewed chore brief is approved with a line shaped as an unscoped entry's; a
/// feature brief is `SCOPE_KINDS` and nothing is written.
#[test]
fn review_release053_01_kinds_takes_a_chore_brief_and_refuses_a_feature_one() {
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    put(r, "a", &chore(None));
    clean(r, "a");
    clean(r, "b");
    let line = approved_under_scope(r, "a");
    let plain = repo_with(Some(ENTRY));
    clean(plain.path(), "a");
    assert_eq!(
        shape(&line),
        shape(&approved_under_scope(plain.path(), "a")),
        "the line carries no scope"
    );
    // The feature brief has a clean review and is refused for its kind alone; the brief and the policy approval stay as they were.
    refused_with(r, &["b"], "orchestrator", "orch-1", "SCOPE_KINDS");
}

/// review.release053.02 (F2): under `untouched` a brief that declares `touches: []` is approved; no key is `SCOPE_UNDECLARED`; a value of the
/// entry is `SCOPE_UNTOUCHED` whether it comes alone or after another. None of them needs a plan review, the scope is read first.
#[test]
fn review_release053_02_untouched_takes_an_empty_declaration_and_refuses_an_absent_or_a_matching_one(
) {
    let dir = repo_with(Some(&scoped(UNTOUCHED_ALL)));
    let r = dir.path();
    put(r, "a", &declaring("touches: []"));
    put(r, "c", &declaring("touches: [deletion]"));
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "d",
            "--subject",
            "s",
            "--title",
            "d",
        ],
    );
    put(r, "d", &declaring("touches: [money, contact]"));
    refused_with(r, &["b"], "orchestrator", "orch-1", "SCOPE_UNDECLARED");
    refused_with(r, &["c"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    refused_with(r, &["d"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    clean(r, "a");
    refused_with(r, &["a", "c"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    approved_under_scope(r, "a");
    // A value the entry does not keep out is fine.
    let some = repo_with(Some(&scoped("    untouched: [deletion]\n")));
    put(some.path(), "a", &declaring("touches: [money]"));
    clean(some.path(), "a");
    approved_under_scope(some.path(), "a");
}

/// review.release053.03 (F2): `when` over the subject of the change: a brief of a change adopted by subject `s` is approved; another subject,
/// a brief with no `Change` record, an expression that is not a bool and one that errors are `SCOPE_WHEN`.
#[test]
fn review_release053_03_when_reads_the_change_record_and_a_record_that_is_missing_or_a_value_that_is_no_bool_refuses(
) {
    let when = |cel: &str| scoped(&format!("    when: {{cel: '{cel}'}}\n"));
    let dir = repo_with(Some(&when("\"s\" in record.subject_ids")));
    let r = dir.path();
    clean(r, "a");
    approved_under_scope(r, "a");
    for cel in [
        "\"other\" in record.subject_ids",
        "record.change_id",
        "1 / 0 == 1",
    ] {
        set_policy(r, &when(cel));
        refused_with(r, &["b"], "orchestrator", "orch-1", "SCOPE_WHEN");
    }
    // No `Change` record: a brief that was never adopted.
    set_policy(r, &when("\"s\" in record.subject_ids"));
    let lone = brief_path(r, "lone");
    std::fs::create_dir_all(lone.parent().unwrap()).unwrap();
    std::fs::write(&lone, brief()).unwrap();
    refused_with(r, &["lone"], "orchestrator", "orch-1", "SCOPE_WHEN");
}

/// review.release053.04 (F2): an entry with no scope key is 0.52.1's: a chore, a feature and one that declares `touches: [money]` are approved
/// with the same line; when several keys fail only the first in the order `kinds`, `untouched`, `when` is the reason.
#[test]
fn review_release053_04_an_unscoped_entry_takes_every_brief_and_the_first_failing_key_is_the_reason(
) {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "b", &chore(None));
    put(r, "c", &declaring("touches: [money]"));
    for change in ["a", "b", "c"] {
        clean(r, change);
    }
    let lines: Vec<String> = ["a", "b", "c"]
        .iter()
        .map(|change| shape(&approved_under_scope(r, change)))
        .collect();
    assert!(lines.iter().all(|line| line == &lines[0]), "{lines:?}");
    assert!(
        !lines[0].contains("kinds") && !lines[0].contains("scope"),
        "{}",
        lines[0]
    );

    let all = scoped(&format!(
        "    kinds: [chore]\n{UNTOUCHED_ALL}    when: {{cel: '\"nope\" in record.subject_ids'}}\n"
    ));
    let dir = repo_with(Some(&all));
    let r = dir.path();
    put(r, "b", &chore(Some("[money]")));
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_KINDS");
    refused_with(r, &["b"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    put(r, "b", &chore(Some("[]")));
    refused_with(r, &["b"], "orchestrator", "orch-1", "SCOPE_WHEN");
}

/// review.release053.05 (F2): `briefs get` and `status` judge each entry on its own scope: with an orchestrator entry for chores and a planner
/// entry for features, a feature brief is ready for the planner only; a brief outside every entry gives no delegated step.
#[test]
fn review_release053_05_briefs_get_and_status_judge_each_entry_on_its_own_scope() {
    let two = format!("{ENTRY}    kinds: [chore]\n  - approver: Ana\n    to: planner\n    acts: [brief-approve]\n    requires: clean-plan-review\n    kinds: [feature]\n");
    let dir = repo_with(Some(&two));
    let r = dir.path();
    put(r, "b", &chore(None));
    clean(r, "a");
    clean(r, "b");
    let entries = |change: &str| -> Vec<(String, bool, Option<String>)> {
        json(&ok(r, &["briefs", "get", change, "--json"]))["data"]["delegation"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["to"].as_str().unwrap().to_string(),
                    e["ready"].as_bool().unwrap(),
                    e["unmet"].as_str().map(str::to_string),
                )
            })
            .collect()
    };
    assert_eq!(
        entries("a"),
        vec![
            ("orchestrator".into(), false, Some("SCOPE_KINDS".into())),
            ("planner".into(), true, None)
        ]
    );
    assert_eq!(
        entries("b"),
        vec![
            ("orchestrator".into(), true, None),
            ("planner".into(), false, Some("SCOPE_KINDS".into()))
        ]
    );
    assert!(
        mentions(&next_steps(r, "planner"), "planner", "briefs.approve", true),
        "the planner is named for the feature brief"
    );
    assert!(
        mentions(
            &next_steps(r, "orchestrator"),
            "orchestrator",
            "briefs.approve",
            true
        ),
        "the orchestrator for the chore brief"
    );

    // Only chores are delegated and the one brief is a feature: no delegated step, and the human's approval stays.
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    clean(r, "a");
    let steps = next_steps(r, "orchestrator");
    assert!(
        !mentions(&steps, "orchestrator", "briefs.approve", true),
        "{steps:?}"
    );
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(
        (
            shown["data"]["delegation"][0]["ready"].clone(),
            shown["data"]["delegation"][0]["unmet"].clone()
        ),
        (false.into(), "SCOPE_KINDS".into()),
        "{shown}"
    );
    // The human's step stays (the text status prints it as `human: ...`), and no role is named a delegated step.
    let plain = String::from_utf8_lossy(&ok(r, &["status"]).stdout).to_string();
    assert!(
        plain
            .lines()
            .any(|line| line.trim_start().starts_with("human: ")),
        "the human's step stays: {plain}"
    );
    for role in ["orchestrator", "planner", "reviewer"] {
        let next = next_steps(r, role);
        assert!(
            !mentions(&next, role, "briefs.approve", true)
                && !mentions(&next, "reviewer", "briefs.get", false),
            "{role}: {next:?}"
        );
    }
}

/// The changes the steps of `role` under `operation` name: `id` of `briefs check`, `changes` of `briefs approve`.
fn named(steps: &[Value], role: &str, operation: &str) -> Vec<String> {
    let strings = |value: &Value| -> Vec<String> {
        value.as_array().map_or_else(
            || value.as_str().map(str::to_string).into_iter().collect(),
            |list| {
                list.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            },
        )
    };
    steps
        .iter()
        .filter(|s| s["x-canon"]["role"] == role && s["operation"] == operation)
        .flat_map(|s| {
            strings(&s["arguments"]["id"])
                .into_iter()
                .chain(strings(&s["arguments"]["changes"]))
        })
        .collect()
}

/// review.release053.05 (F2): `status` judges each entry on its own scope, brief by brief. With an orchestrator entry for chores and a planner
/// entry for features, the orchestrator is told to approve the chore brief and never the feature one, and the planner the other way round; a
/// brief outside every entry gives no delegated step, no `briefs check` for the planner either.
#[test]
fn review_release053_05_status_names_each_role_for_the_briefs_of_its_own_entry_only() {
    let two = format!("{ENTRY}    kinds: [chore]\n  - approver: Ana\n    to: planner\n    acts: [brief-approve]\n    requires: clean-plan-review\n    kinds: [feature]\n");
    let dir = repo_with(Some(&two));
    let r = dir.path();
    put(r, "b", &chore(None));
    clean(r, "a");
    clean(r, "b");
    let orchestrator = next_steps(r, "orchestrator");
    let planner = next_steps(r, "planner");
    assert_eq!(
        named(&orchestrator, "orchestrator", "briefs.approve"),
        vec!["b"],
        "{orchestrator:?}"
    );
    assert_eq!(
        named(&planner, "planner", "briefs.approve"),
        vec!["a"],
        "{planner:?}"
    );

    // One entry, for chores; the feature briefs are outside it and wait for the human alone.
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    clean(r, "a");
    for role in ["orchestrator", "planner", "reviewer"] {
        let steps = next_steps(r, role);
        assert!(
            named(&steps, role, "briefs.approve").is_empty()
                && named(&steps, role, "briefs.check").is_empty(),
            "{role}: {steps:?}"
        );
    }
}

/// review.release053.06 (F1): editing the scope changes the policy digest, so the delegation gives nothing (`POLICY_UNAPPROVED`) until a human approves
/// the policy; a human's `briefs approve` in between holds `delegation` back and records no policy approval.
#[test]
fn review_release053_06_a_changed_scope_needs_the_policy_approved_again() {
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    put(r, "b", &chore(None));
    clean(r, "a");
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_KINDS");
    // A policy edited after its approval does not hide the scope: the brief is outside it whatever the owner approves, so the scope is
    // read first and the human is not sent to approve a policy that would not help.
    write_policy(r, &scoped("    kinds: [chore]\n# edited\n"));
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_KINDS");
    // The owner widens the scope in the file only.
    write_policy(r, &scoped("    kinds: [chore, feature]\n"));
    let approval = std::fs::read(r.join(".canon/policy.approval.json")).unwrap();
    refused_with(r, &["a"], "orchestrator", "orch-1", "POLICY_UNAPPROVED");
    let human = json(&ok(
        r,
        &[
            "briefs",
            "approve",
            "b",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    ));
    assert_eq!(
        human["data"]["policyHeld"],
        serde_json::json!(["delegation"]),
        "{human}"
    );
    assert_eq!(
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap(),
        approval,
        "the human's brief approval records no policy approval"
    );
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    approved_under_scope(r, "a");
}

/// review.release053.07 (F1): an entry with valid `kinds`, `untouched` and `when` is valid; each wrong one is a `DELEGATION_INVALID` warning at its
/// position and gives no grant.
#[test]
fn review_release053_07_a_wrong_scope_key_makes_the_entry_invalid_and_a_right_one_does_not() {
    let valid = scoped(&format!("    kinds: [feature, chore]\n{UNTOUCHED_ALL}    when: {{cel: '\"s\" in record.subject_ids'}}\n"));
    let dir = repo_with(Some(&valid));
    assert_eq!(
        invalid_positions(&json(&ok(dir.path(), &["status", "--json"]))),
        Vec::<usize>::new()
    );
    refused_with(
        dir.path(),
        &["a"],
        "orchestrator",
        "orch-1",
        "SCOPE_UNDECLARED",
    );
    for extra in [
        "    kinds: [bug]\n",
        "    kinds: []\n",
        "    kinds: feature\n",
        "    untouched: [tax]\n",
        "    untouched: []\n",
        "    when: {cel: 'record.no_such_field == 1'}\n",
        "    when: {cel: '1 +'}\n",
        "    when: {if: 'true'}\n",
        "    when: {cel: 'true', also: 1}\n",
        "    when: 'true'\n",
    ] {
        let dir = repo_with(Some(&scoped(extra)));
        let status = json(&ok(dir.path(), &["status", "--json"]));
        assert_eq!(invalid_positions(&status), vec![0], "{extra}: {status}");
        refused_with(dir.path(), &["a"], "orchestrator", "orch-1", "NO_GRANT");
    }
}

/// authoring.release053.08 (F1): `touches: [deletion]` and `touches: []` pass `briefs check`; a value outside the four or a non-list is a
/// frontmatter blocker, a key with no value an unwritten part (0.63.1), and `briefs approve` refuses the brief.
#[test]
fn authoring_release053_08_touches_is_checked_in_the_frontmatter() {
    let dir = repo_with(None);
    let r = dir.path();
    for front in [
        "touches: [deletion]",
        "touches: []",
        "touches: [money, hands, contact, deletion]",
    ] {
        put(r, "a", &declaring(front));
        let out = run(r, &["briefs", "check", "a", "--json"]);
        assert_eq!(out.status.code(), Some(0), "{front}: {}", text(&out));
    }
    for (front, rule) in [
        ("touches: [tax]", "brief.frontmatter-invalid"),
        ("touches: deletion", "brief.frontmatter-invalid"),
        ("touches:", "brief.placeholder"),
    ] {
        put(r, "a", &declaring(front));
        let out = run(r, &["briefs", "check", "a", "--json"]);
        assert_ne!(out.status.code(), Some(0), "{front}: {}", text(&out));
        assert!(text(&out).contains(rule), "{front}: {}", text(&out));
        let approve = run(
            r,
            &[
                "briefs",
                "approve",
                "a",
                "--approver",
                "Ana",
                "--note",
                "Go.",
                "--json",
            ],
        );
        assert_eq!(
            (code(&approve), reason(&approve)),
            ("BRIEF_INVALID".to_string(), "BLOCKERS".to_string()),
            "{front}: {}",
            text(&approve)
        );
    }
}

/// The paragraph of `guide` that carries the `touches` rule (the one that names the frontmatter key), on one line.
fn touches_paragraph(guide: &str) -> String {
    let found: Vec<String> = guide
        .split("\n\n")
        .map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|paragraph| paragraph.contains("frontmatter `touches`"))
        .collect();
    assert_eq!(found.len(), 1, "one paragraph carries the rule: {found:?}");
    found.into_iter().next().unwrap()
}

/// authoring.release053.11 (F1): the planner's guide tells the planner to write `touches` from the four values, the reviewer's tells the
/// reviewer to compare it with the brief and to raise a `blocker` when it is wrong, and the scaffold `canon changes create` writes
/// the `touches` key with no value (0.63.1: a default `touches: []` would make the declaration boilerplate).
#[test]
fn authoring_release053_11_the_guides_carry_the_touches_rule_and_the_scaffold_writes_no_value() {
    let dir = repo_with(None);
    let r = dir.path();
    let values = ["deletion", "contact", "hands", "money"];
    let guide =
        |role: &str| String::from_utf8_lossy(&ok(r, &["skills", "get", role]).stdout).to_string();
    let planner = touches_paragraph(&guide("role-planner"));
    assert!(
        planner.contains("write the brief's frontmatter `touches`")
            && planner.contains("`touches: []`")
            && values.iter().all(|value| planner.contains(value)),
        "{planner}"
    );
    assert!(
        planner.contains("`canon changes create` writes `touches:` with no value"),
        "the planner is told the scaffold leaves the value to them: {planner}"
    );
    let reviewer = touches_paragraph(&guide("role-reviewer"));
    assert!(
        reviewer.starts_with("Check the brief's frontmatter `touches`")
            && reviewer.contains("against what the brief says")
            && values.iter().all(|value| reviewer.contains(value)),
        "{reviewer}"
    );
    assert!(
        reviewer.contains("is a `blocker`"),
        "a wrong declaration is a blocker: {reviewer}"
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "feature-one",
            "--subject",
            "s",
            "--title",
            "one",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "chore-one",
            "--subject",
            "s",
            "--title",
            "two",
            "--change-kind",
            "chore",
        ],
    );
    for change in ["feature-one", "chore-one"] {
        assert!(
            read(r, change).contains("\ntouches:\n---\n"),
            "{change}'s scaffold writes the key and no value"
        );
    }
}

/// The guide `canon skills get canon-policy` serves for the `delegation:` key names the scope keys this release added, the reasons they give and
/// the `touches` key a brief declares, and no longer says that an entry has the four keys only.
#[test]
fn f6_the_policy_guide_describes_the_scope_keys_of_an_entry() {
    let dir = repo_with(None);
    let guide = String::from_utf8_lossy(&ok(dir.path(), &["skills", "get", "canon-policy"]).stdout)
        .to_string();
    let guide: String = guide.split_whitespace().collect::<Vec<_>>().join(" ");
    for word in [
        "kinds",
        "untouched",
        "when",
        "touches",
        "SCOPE_KINDS",
        "SCOPE_UNDECLARED",
        "SCOPE_UNTOUCHED",
        "SCOPE_WHEN",
        "record.change_id",
        "record.subject_ids",
        "canon policy approve",
    ] {
        assert!(
            guide.contains(word),
            "the policy guide does not name `{word}`"
        );
    }
    assert!(
        !guide.contains("All four keys are required"),
        "the four keys are the required ones; the scope keys are optional"
    );
}

/// review.release053.12 (F2): declaring `touches: []` on a brief that declared nothing leaves its contract and its plan review, but that
/// review read no `touches`, so the delegation stays `SCOPE_UNDECLARED` until a new plan review accepts the declaration.
#[test]
fn review_release053_12_declaring_touches_on_an_old_brief_needs_a_new_plan_review() {
    let dir = repo_with(Some(&scoped(UNTOUCHED_ALL)));
    let r = dir.path();
    let old = shown_digest(r, "a");
    clean(r, "a");
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNDECLARED");
    put(r, "a", &declaring("touches: []"));
    assert_eq!(shown_digest(r, "a"), old);
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNDECLARED");
    review_id(&plan_review(r, "a", "rev-1", "2", "approve"));
    approved_under_scope(r, "a");
}

/// review.release053.13 (F2): a brief refused for its scope is approved by a human with `--approver` and `--note`, and the line is the human's; the
/// delegated call on it is then refused over that approval.
#[test]
fn review_release053_13_a_human_approves_what_the_scope_refused() {
    let dir = repo_with(Some(&scoped("    kinds: [chore]\n")));
    let r = dir.path();
    clean(r, "a");
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_KINDS");
    let human = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    );
    assert!(human.status.success(), "{}", text(&human));
    let line = approved_line(r, "a");
    assert!(
        line.starts_with("Approved: Ana ") && !line.contains("(delegated"),
        "{line}"
    );
    let again = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(
        (again.status.code(), code(&again), reason(&again)),
        (
            Some(2),
            "DELEGATION_REQUIRED".to_string(),
            "PERSON_APPROVED".to_string()
        ),
        "{}",
        text(&again)
    );
}

// ── 0.62: an approval and a plan review bind the brief's contract ──

/// The scope line that keeps a brief touching `deletion` for a human.
const NO_DELETION: &str = "    untouched: [deletion]\n";

/// `text` with a Materials section, which no contract holds.
fn with_materials(text: &str) -> String {
    format!("{text}\n## Materials\n\n- The payments team's kickoff notes.\n")
}

/// The feature brief with one contract sentence changed, in Out of scope.
fn moved_on() -> String {
    brief().replace("Social sign-in.", "Social sign-in and SSO.")
}

/// The message of a delegated refusal of `change`.
fn refusal_message(r: &Path, change: &str) -> String {
    let out = approve_delegated(r, &[change], "orchestrator", "orch-1");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    json(&out)["error"]["message"].as_str().unwrap().to_string()
}

/// `reviews brief` of `a`, round `round`, approving, bound to `digest` as given.
fn review_bound(r: &Path, round: &str, digest: &str) -> Output {
    let bound = format!("a={digest}");
    run(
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
            "s-rev-1",
            "--round",
            round,
            "--verdict",
            "approve",
            "--digest",
            &bound,
            "--json",
        ],
    )
}

/// The plan review canon 0.61 would have recorded of the text `read`: the digest of the whole file and nothing read of it.
fn seed_0_61_review(r: &Path, change: &str, read: &str) {
    seed_review(r, change, read, Some("s-rev-1"));
}

/// [`seed_0_61_review`] with the session the record names, none as canon before 0.57 could leave it.
fn seed_review(r: &Path, change: &str, read: &str, session: Option<&str>) {
    let digest = format!(
        "sha256:{:x}",
        Sha256::digest(format!("{}\n\n", read.trim_end()))
    );
    let mut actor = Actor::new("rev-1", RoleId::parse("reviewer").unwrap());
    if let Some(session) = session {
        actor = actor.with_session(SessionId::parse(session).unwrap());
    }
    let review = Review::for_plan(
        Envelope::current(RecordKind::Review, Utc::now(), actor)
            .with_activity(RecordActivity::PlanReview),
        ProjectId::parse("demo").unwrap(),
        ChangeId::parse(change).unwrap(),
        "rev-1",
        "a".repeat(40),
        ProvenanceRef::OriginalSpecRef(format!(".canon/changes/{change}/brief.md")),
        PlanReview {
            round: 1,
            verdict: PlanVerdict::Approve,
            digest,
            escalation: None,
        },
    )
    .with_review_id(ReviewId::new());
    GitTier::new(r.join(".canon/ledger"))
        .write(&review)
        .unwrap();
}

/// brief.contract.30 (F1): a Materials section and a rewrap after the plan review leave the contract as it was: the digest is
/// unchanged, the review and the author record still stand and the delegated approval goes through.
#[test]
fn brief_contract_30_materials_and_a_rewrap_keep_the_plan_review_and_its_digest() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let shown = shown_digest(r, "a");
    clean(r, "a");
    let edited = with_materials(
        &brief().replace("when they switch devices.", "when they\nswitch   devices."),
    );
    std::fs::write(brief_path(r, "a"), edited).unwrap();
    assert_eq!(shown_digest(r, "a"), shown);
    approved_under_scope(r, "a");
}

/// brief.contract.31 (F1, failure path): a `deletion` the approving review read and the brief then dropped still refuses the
/// delegation, naming it.
#[test]
fn brief_contract_31_a_deletion_value_dropped_after_the_review_still_refuses_delegation() {
    let dir = repo_with(Some(&scoped(NO_DELETION)));
    let r = dir.path();
    put(r, "a", &declaring("touches: [deletion]"));
    clean(r, "a");
    for dropped in [declaring("touches: []"), brief()] {
        std::fs::write(brief_path(r, "a"), dropped).unwrap();
        refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
        let message = refusal_message(r, "a");
        assert!(message.contains("holds [deletion]"), "{message}");
    }
}

/// brief.contract.32 (F1, failure path): once a person approved, a later plan review never replaces the `touches` that approval
/// read, whatever the contract became.
#[test]
fn brief_contract_32_a_plan_review_never_replaces_the_touches_a_person_approved() {
    let dir = repo_with(Some(&scoped(NO_DELETION)));
    let r = dir.path();
    put(r, "a", &declaring("touches: [deletion]"));
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    put(r, "a", &format!("---\ntouches: []\n---\n\n{}", moved_on()));
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
}

/// brief.contract.33 (F1): before any approval, a new approving plan review accepts a changed `touches` list.
#[test]
fn brief_contract_33_a_new_approving_review_accepts_a_dropped_value_before_any_approval() {
    let dir = repo_with(Some(&scoped(NO_DELETION)));
    let r = dir.path();
    put(r, "a", &declaring("touches: [deletion]"));
    clean(r, "a");
    std::fs::write(brief_path(r, "a"), declaring("touches: []")).unwrap();
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    review_id(&plan_review(r, "a", "rev-2", "2", "approve"));
    approved_under_scope(r, "a");
}

/// brief.contract.35 (F2, failure path): a contract edit voids the plan review, the refusal names the changed section, and the
/// restored text restores the review.
#[test]
fn brief_contract_35_a_contract_edit_needs_a_new_plan_review_and_the_refusal_names_the_section() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    clean(r, "a");
    put(r, "a", &moved_on());
    refused_with(r, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
    let message = refusal_message(r, "a");
    assert!(
        message.contains("Out of scope") && !message.contains("Intent"),
        "{message}"
    );
    std::fs::write(brief_path(r, "a"), brief()).unwrap();
    approved_under_scope(r, "a");
}

/// brief.contract.36 (F2, failure path): a `--digest` read before a contract edit is `RELAY_DIGEST_STALE`, naming no section
/// and writing nothing.
#[test]
fn brief_contract_36_an_outdated_digest_is_refused_naming_no_section_and_writing_nothing() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let old = shown_digest(r, "a");
    put(r, "a", &moved_on());
    let before = state(r);
    let out = review_bound(r, "1", &old);
    assert_eq!(
        (out.status.code(), code(&out)),
        (Some(2), "RELAY_DIGEST_STALE".to_string()),
        "{}",
        text(&out)
    );
    assert!(!text(&out).contains("Out of scope"), "{}", text(&out));
    assert_eq!(state(r), before, "a refused review writes nothing");
}

/// brief.contract.39 (F3): after a revise over a waive alone, `canon status` names the next round, the reviewer closes the
/// finding and the approving round records on the same digest.
#[test]
fn brief_contract_39_a_revise_over_a_waive_is_followed_by_an_approving_round_on_the_same_digest() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let waived = declaring("waive:\n  - rule: prose.code-citation\n    section: intent\n    reason: quoted from the ticket");
    put(r, "a", &waived);
    let digest = shown_digest(r, "a");
    let first = review_id(&plan_review(r, "a", "rev-1", "1", "revise"));
    assert!(finding(r, "a", &first, "1", "1", "blocker")
        .status
        .success());
    std::fs::write(brief_path(r, "a"), brief()).unwrap();
    assert_eq!(shown_digest(r, "a"), digest);
    refused_with(r, &["a"], "orchestrator", "orch-1", "REVIEW_REVISE");
    let status = text(&ok(r, &["status", "--as", "planner"]));
    assert!(
        status.contains("canon reviews brief a --round 2`")
            && status.contains("close the findings"),
        "{status}"
    );
    ok(
        r,
        &[
            "findings",
            "close",
            "a_1_1",
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "the waive is gone",
        ],
    );
    let second = plan_review(r, "a", "rev-1", "2", "approve");
    assert_eq!(
        json(&second)["data"]["digest"].as_str().unwrap(),
        digest,
        "{}",
        text(&second)
    );
    approved_under_scope(r, "a");
}

/// brief.contract.40 (F3, failure path): only a contract edit needs a new author record before the next round, and it gets the
/// old digest refused.
#[test]
fn brief_contract_40_a_contract_edit_needs_a_new_author_record_and_refuses_the_old_digest() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let old = shown_digest(r, "a");
    std::fs::write(brief_path(r, "a"), with_materials(&brief())).unwrap();
    review_id(&plan_review(r, "a", "rev-1", "1", "revise"));

    std::fs::write(brief_path(r, "a"), moved_on()).unwrap();
    let unattributed = plan_review(r, "a", "rev-1", "2", "approve");
    assert_eq!(
        (code(&unattributed), reason(&unattributed)),
        ("BRIEF_INVALID".to_string(), "UNATTRIBUTED".to_string()),
        "{}",
        text(&unattributed)
    );
    let stale = review_bound(r, "2", &old);
    assert_eq!(code(&stale), "RELAY_DIGEST_STALE", "{}", text(&stale));
    attribute(r, "a");
    review_id(&plan_review(r, "a", "rev-1", "2", "approve"));
}

/// brief.contract.41 (F4): a plan review of canon 0.61 stands for an unchanged brief with no committed version of it.
#[test]
fn brief_contract_41_an_unchanged_0_61_plan_review_stands_without_history() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    seed_0_61_review(r, "a", &brief());
    approved_under_scope(r, "a");
}

/// brief.contract.42 (F4): a 0.61 plan review of a brief whose Materials were edited since stands on its committed version,
/// with the `touches` that version listed.
#[test]
fn brief_contract_42_a_materials_edited_0_61_review_stands_on_its_committed_text_and_touches() {
    let dir = repo_with(Some(&scoped(NO_DELETION)));
    let r = dir.path();
    let deleting = declaring("touches: [deletion]");
    let harmless = declaring("touches: []");
    put(r, "a", &deleting);
    put(r, "b", &harmless);
    seed_0_61_review(r, "a", &deleting);
    seed_0_61_review(r, "b", &harmless);
    commit_all(r);
    std::fs::write(brief_path(r, "a"), with_materials(&harmless)).unwrap();
    std::fs::write(brief_path(r, "b"), with_materials(&harmless)).unwrap();
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    approved_under_scope(r, "b");
}

/// brief.contract.43 (F4, failure path): a shallow clone without the reviewed version reports the text as unrecoverable.
#[test]
fn brief_contract_43_a_shallow_clone_reports_the_reviewed_text_as_unrecoverable() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    seed_0_61_review(r, "a", &brief());
    commit_all(r);
    std::fs::write(brief_path(r, "a"), with_materials(&brief())).unwrap();
    commit_all(r);
    let holder = TempDir::new().unwrap();
    let url = format!("file://{}", r.display());
    git(
        holder.path(),
        &["clone", "-q", "--depth", "1", &url, "shallow"],
    );
    let clone = holder.path().join("shallow");
    refused_with(&clone, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
    let message = refusal_message(&clone, "a");
    assert!(message.contains("git fetch --unshallow"), "{message}");
    // The full history holds it.
    approved_under_scope(r, "a");
}

// ── an approval holds until its change ends (0.62.2) ──

/// A repo whose change `a` has one task to attest and `text` as its brief, approved under `entry`; the subject is verifying.
fn delegated_repo(entry: &str, text: &str) -> TempDir {
    let dir = repo_with(Some(entry));
    let r = dir.path();
    let tasks = r.join(".canon/changes/a/tasks.md");
    std::fs::write(tasks, "# Tasks: a\n\n- [ ] 1 Write the scenarios\n").unwrap();
    ok(r, &["ingest-plans"]);
    put(r, "a", text);
    clean(r, "a");
    approved_under_scope(r, "a");
    for to in ["specced", "building", "verifying"] {
        ok(r, &["subjects", "move", "s", "--to", to]);
    }
    dir
}

/// Evidence for the task of `a`.
fn attest(r: &Path) -> Output {
    run(
        r,
        &[
            "evidence",
            "add",
            "--task",
            "a#1",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--as",
            "implementer",
            "--actor",
            "impl",
        ],
    )
}

fn assert_recorded(r: &Path, warned: &str) {
    let out = attest(r);
    assert!(
        out.status.success() && text(&out).contains(warned),
        "{warned}: {}",
        text(&out)
    );
}

fn assert_asked(r: &Path, named: &str) {
    let out = attest(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(
        text(&out).contains(&format!("(BRIEF_APPROVAL_STALE): {named}")),
        "{named}: {}",
        text(&out)
    );
}

/// brief.contract.51: under a delegated approval an edited User flow is said and nobody is asked.
#[test]
fn brief_contract_51_a_delegated_approval_holds_past_an_edited_flow() {
    let dir = delegated_repo(ENTRY, &brief());
    let r = dir.path();
    let edited = read(r, "a").replace("lands on the catalog", "lands on the cart");
    std::fs::write(brief_path(r, "a"), edited).unwrap();
    assert_recorded(r, "(BRIEF_APPROVAL_CARRIED): User flow; the approval holds");
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]))["data"].clone();
    assert_eq!(shown["state"], "approved", "{shown}");
    assert_eq!(
        shown["changedContract"]["sections"],
        serde_json::json!(["User flow"]),
        "{shown}"
    );
    assert!(
        shown["next"]
            .as_array()
            .unwrap()
            .iter()
            .all(|step| step["step"] != "approve"),
        "{shown}"
    );
}

/// brief.contract.52 (failure path): a deletion marked after a delegated approval that kept deletions for a person is asked,
/// whatever the policy says by then, no second delegated approval clears it, and taking the mark back or a person's answer does.
/// What the approval recorded decides which marks are asked, and a `touches` that does not parse is taken to mark them.
#[test]
fn brief_contract_52_a_risk_marked_after_a_delegated_approval_is_a_persons_to_answer() {
    let harmless = declaring("touches: []");
    let dir = delegated_repo(&scoped(NO_DELETION), &harmless);
    let r = dir.path();
    let approved = read(r, "a");
    let marked = approved.replace("touches: []", "touches: [deletion]");
    std::fs::write(brief_path(r, "a"), &marked).unwrap();
    assert_asked(r, "touches (deletion)");

    set_policy(r, ENTRY);
    assert_asked(r, "touches (deletion)");
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");

    // the policy read now would take every mark; the approval recorded that it kept deletions alone
    let paid = approved.replace("touches: []", "touches: [money]");
    std::fs::write(brief_path(r, "a"), paid).unwrap();
    let out = attest(r);
    assert!(out.status.success(), "{}", text(&out));

    for unread in ["touches: deletion", "touches: [deletion, monye]"] {
        let broken = approved.replace("touches: []", unread);
        std::fs::write(brief_path(r, "a"), broken).unwrap();
        assert_asked(r, "touches (deletion)");
    }
    let unclosed = approved.replacen("touches: []\n---\n", "touches: []\n", 1);
    std::fs::write(brief_path(r, "a"), unclosed).unwrap();
    let out = attest(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(text(&out).contains("touches (deletion)"), "{}", text(&out));

    std::fs::write(brief_path(r, "a"), &approved).unwrap();
    let out = attest(r);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("changed after its approval"));
    std::fs::write(brief_path(r, "a"), &marked).unwrap();
    assert_asked(r, "touches (deletion)");

    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    let out = attest(r);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("changed after its approval"));
}

/// The delegated approval canon before 0.68 recorded over a person's of `change`, resting on its one plan review.
fn plant_delegated_over(r: &Path, change: &str) {
    let mut approval = record_of(r, "change_state", change);
    let review = record_of(r, "review", change);
    let policy = std::fs::read(r.join(".canon/policy.yaml")).unwrap();
    approval["supersedes"] = approval["digest"].clone();
    approval["at"] = Utc::now()
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
        .into();
    approval["actor"] = serde_json::json!({ "agent_id": "orch-1", "role": "orchestrator", "session_id": "orch-session" });
    approval["authority"] = format!(
        "delegation:{}#orchestrator",
        canon_cli::policy_approval::policy_digest(&policy)
    )
    .into();
    approval["review_id"] = review["review_id"].clone();
    approval["brief_digest"] = review["plan"]["digest"].clone();
    approval["brief_read"] = review["brief_read"].clone();
    approval["untouched"] = serde_json::json!([]);
    canon_store::seal_record(RecordKind::ChangeState, &mut approval).unwrap();
    let name = canon_store::partition::resolve_name(RecordKind::ChangeState, &approval).unwrap();
    std::fs::write(
        r.join(format!(
            ".canon/ledger/kind=change_state/{}_{}.json",
            name.key, name.digest
        )),
        serde_json::to_string_pretty(&approval).unwrap(),
    )
    .unwrap();
}

/// brief.contract.53 (failure path): a delegated approval after a person's does not stand in for it: the scope the person
/// agreed to is still asked again. Since 0.68 canon records no such approval (#416), so the one here is planted as an
/// older canon left it.
#[test]
fn brief_contract_53_a_delegated_approval_does_not_replace_a_persons_scope() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    put(r, "a", &read(r, "a").replace("issues the", "opens the"));
    clean(r, "a");
    refused_with(r, &["a"], "orchestrator", "orch-1", "PERSON_APPROVED");
    plant_delegated_over(r, "a");
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert!(
        shown["data"]["approval"]["delegation"].is_object(),
        "{shown}"
    );
    let state = |text: &str| {
        std::fs::write(brief_path(r, "a"), text).unwrap();
        json(&ok(r, &["briefs", "get", "a", "--json"]))["data"]["state"].clone()
    };
    let approved = read(r, "a");
    assert_eq!(
        state(&approved.replace("opens the", "starts the")),
        "approved"
    );
    assert_eq!(
        state(&approved.replace("Social sign-in.", "Social sign-in and SSO.")),
        "changed-since-approval"
    );
}

/// brief.contract.55 (failure path): a delegated approval is refused once the scope a person agreed to has changed, so it
/// cannot clear the question; the person's answer does.
#[test]
fn brief_contract_55_a_delegated_approval_of_a_changed_persons_scope_is_refused() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let by_ana = || {
        ok(
            r,
            &[
                "briefs",
                "approve",
                "a",
                "--approver",
                "Ana",
                "--note",
                "Go.",
            ],
        )
    };
    by_ana();
    let edited = read(r, "a").replace("lands on the catalog", "lands on the cart");
    put(r, "a", &edited);
    clean(r, "a");
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
    let refused = text(&approve_delegated(r, &["a"], "orchestrator", "orch-1"));
    assert!(refused.contains("changed (User flow)"), "{refused}");
    let state = || json(&ok(r, &["briefs", "get", "a", "--json"]))["data"]["state"].clone();
    assert_eq!(state(), "changed-since-approval");

    by_ana();
    assert_eq!(state(), "approved");
}

/// brief.contract.54: a delegated approval holds for a brief that became another kind, and the warning says that its
/// delegation does not take it any more.
#[test]
fn brief_contract_54_a_brief_outside_its_delegation_now_keeps_the_approval_and_says_so() {
    let dir = delegated_repo(
        &scoped("    kinds: [feature]\n"),
        &declaring("kind: feature"),
    );
    let r = dir.path();
    let edited = read(r, "a").replace("kind: feature", "kind: chore");
    std::fs::write(brief_path(r, "a"), edited).unwrap();
    assert_recorded(r, "the brief is now outside its delegation");
}

// ── Advisory mode (0.62): who may switch it on ──

/// `advisory:` ending five days from now.
fn advisory_entry() -> String {
    let until = (Utc::now() + chrono::Duration::days(5)).date_naive();
    format!("advisory: {{ until: {until}, reason: record only }}\n")
}

fn policy_approval(r: &Path) -> Vec<u8> {
    std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default()
}

fn advisory_on(r: &Path) -> Value {
    json(&ok(r, &["status", "--json"]))["data"]["advisoryMode"]["on"].clone()
}

/// gate.advisory.06 (F1, failure path): the approval of a brief, by a human or relayed, never approves a policy that newly declares
/// or changes `advisory`; `canon policy approve` does, a person's own or relayed one. A role without the person's answer is refused.
#[test]
fn gate_advisory_06_a_brief_approval_never_switches_the_mode_on() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    // The approved policy is read from git: committed, its delegation is known and only `advisory` is new.
    commit_all(r);
    let policy = std::fs::read_to_string(r.join(".canon/policy.yaml")).unwrap();
    std::fs::write(
        r.join(".canon/policy.yaml"),
        format!("{policy}{}", advisory_entry()),
    )
    .unwrap();
    let before = policy_approval(r);
    let human = json(&ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    ));
    assert_eq!(human["data"]["policyHeld"], serde_json::json!(["advisory"]));
    let digest = format!("b={}", shown_digest(r, "b"));
    let relayed = json(&ok(
        r,
        &[
            "briefs",
            "approve",
            "b",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "issue:1",
            "--actor",
            "agent-1",
            "--digest",
            &digest,
            "--as",
            "planner",
            "--json",
        ],
    ));
    assert_eq!(
        relayed["data"]["policyHeld"],
        serde_json::json!(["advisory"])
    );
    assert_eq!(policy_approval(r), before);
    assert_eq!(advisory_on(r), false);

    // Nor does it under a policy that holds a key twice, which the reader of the held keys cannot read: the brief stands
    // approved and the changed policy is left to `canon policy approve`.
    std::fs::write(
        r.join(".canon/policy.yaml"),
        format!(
            "{policy}{}risk_routing:\n  low: false\n  low: false\n",
            advisory_entry()
        ),
    )
    .unwrap();
    let twice = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    );
    assert!(twice.status.success(), "{}", text(&twice));
    let answer: serde_json::Value = serde_json::from_slice(&twice.stdout).unwrap();
    assert_eq!(answer["data"]["policyApproved"], false, "{answer}");
    assert_eq!(policy_approval(r), before);
    assert_eq!(advisory_on(r), false);
    std::fs::write(
        r.join(".canon/policy.yaml"),
        format!("{policy}{}", advisory_entry()),
    )
    .unwrap();

    let as_role = |extra: &[&str]| {
        let mut args = vec![
            "policy",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "ok",
            "--json",
        ];
        args.extend_from_slice(extra);
        hermetic::canon()
            .args(&args)
            .current_dir(r)
            .env("CANON_ROLE", "orchestrator")
            .output()
            .expect("spawn canon binary")
    };
    assert_eq!(code(&as_role(&[])), "ACTOR_DENIED");
    assert_eq!(policy_approval(r), before);
    let out = as_role(&[
        "--relayed-via",
        "ask",
        "--relay-ref",
        "issue:1",
        "--actor",
        "agent-1",
    ]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(advisory_on(r), true);

    // A change of the approved key is held as a new one is.
    commit_all(r);
    let policy = std::fs::read_to_string(r.join(".canon/policy.yaml")).unwrap();
    std::fs::write(
        r.join(".canon/policy.yaml"),
        policy.replace("record only", "record and report"),
    )
    .unwrap();
    let held = json(&ok(
        r,
        &[
            "briefs",
            "approve",
            "c",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    ));
    assert_eq!(held["data"]["policyHeld"], serde_json::json!(["advisory"]));
    assert_eq!(advisory_on(r), false);
}

/// gate.advisory.06 (F1, failure path): a delegated approval records no policy approval: with the key added it is refused, and under an
/// approved policy it leaves the policy approval as it was.
#[test]
fn gate_advisory_06_a_delegated_approval_never_switches_the_mode_on() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let review = plan_review(r, "a", "rev-1", "1", "approve");
    assert!(review.status.success(), "{}", text(&review));
    let approved = policy_approval(r);
    let policy = std::fs::read_to_string(r.join(".canon/policy.yaml")).unwrap();
    std::fs::write(
        r.join(".canon/policy.yaml"),
        format!("{policy}{}", advisory_entry()),
    )
    .unwrap();
    refused_with(r, &["a"], "orchestrator", "orch-1", "POLICY_UNAPPROVED");
    assert_eq!(advisory_on(r), false);
    std::fs::write(r.join(".canon/policy.yaml"), policy).unwrap();
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(policy_approval(r), approved);
}

/// A brief that names a setting in its step detail, which a draft may not.
fn citing() -> String {
    brief().replace(
        "The server issues the session.",
        "The server issues the session and reads LOG_LEVEL.",
    )
}

/// [`citing`] with the waiver canon 0.61 took for it.
fn waived_citing() -> String {
    format!("---\nwaive:\n  - rule: prose.code-citation\n    section: detail\n    reason: a setting the user types\n---\n\n{}", citing())
}

/// A person approves `change`.
fn approve_as_person(r: &Path, change: &str) -> Output {
    run(
        r,
        &[
            "briefs",
            "approve",
            change,
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    )
}

/// The approval of `change` is refused over its own findings; the refusal's message, which names them.
fn blocked(r: &Path, change: &str) -> String {
    let before = state(r);
    let out = approve_as_person(r, change);
    assert_eq!(
        (out.status.code(), code(&out), reason(&out)),
        (Some(2), "BRIEF_INVALID".to_string(), "BLOCKERS".to_string()),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before, "a refused call writes nothing");
    json(&out)["error"]["message"].as_str().unwrap().to_string()
}

/// brief.contract.64 (F1, failure path): a draft that names code and waives the rule blocks `briefs check` as before.
#[test]
fn brief_contract_64_a_draft_that_names_code_blocks_the_check() {
    let dir = repo_with(None);
    let r = dir.path();
    put(r, "a", &waived_citing());
    let out = run(r, &["briefs", "check", "a"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let said = text(&out);
    assert!(
        said.contains("prose.code-citation") && said.contains("brief.waiver-invalid"),
        "{said}"
    );
}

/// brief.contract.58 (F2): an approving plan review of a draft that names code, or waives the rule, is refused and writes
/// nothing; a review that asks for changes is recorded.
#[test]
fn brief_contract_58_no_approving_review_is_recorded_over_a_code_name() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "a", &citing());
    put(
        r,
        "b",
        &declaring("waive:\n  - rule: prose.code-citation\n    section: intent\n    reason: quoted from the ticket"),
    );
    for change in ["a", "b"] {
        let before = state(r);
        let refused = plan_review(r, change, "rev-1", "1", "approve");
        assert_eq!(
            (refused.status.code(), code(&refused), reason(&refused)),
            (Some(2), "BRIEF_INVALID".to_string(), "BLOCKERS".to_string()),
            "{}",
            text(&refused)
        );
        assert_eq!(state(r), before, "a refused review writes nothing");
        review_id(&plan_review(r, change, "rev-1", "1", "revise"));
    }
}

/// brief.contract.59 (F3): a brief reviewed before canon refused to record such a review is approved under a delegation, by
/// a person and by a relayed answer, each with a warning that names the lines, and its text is not changed.
#[test]
fn brief_contract_59_a_reviewed_brief_that_names_code_is_approved_with_a_warning() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    for change in ["a", "b", "c"] {
        put(r, change, &waived_citing());
        seed_0_61_review(r, change, &waived_citing());
    }
    let shown = format!("c={}", shown_digest(r, "c"));
    let outs = [
        ("a", approve_delegated(r, &["a"], "orchestrator", "orch-1")),
        ("b", approve_as_person(r, "b")),
        (
            "c",
            hermetic::canon()
                .args([
                    "briefs",
                    "approve",
                    "c",
                    "--approver",
                    "Ana",
                    "--note",
                    "Go.",
                    "--relayed-via",
                    "chat",
                    "--relay-ref",
                    "issue:1",
                    "--actor",
                    "orch-1",
                    "--digest",
                    &shown,
                    "--json",
                ])
                .current_dir(r)
                .env("CANON_ROLE", "orchestrator")
                .env_remove("CANON_ACTOR")
                .output()
                .expect("spawn canon binary"),
        ),
    ];
    for (change, out) in outs {
        assert!(out.status.success(), "{change}: {}", text(&out));
        let said = json(&out)["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|warning| warning["code"] == "BRIEF_CITATION_REVIEWED")
            .and_then(|warning| warning["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| panic!("{change}: no warning: {}", text(&out)));
        assert!(
            said.contains("prose.code-citation line ")
                && said.contains("brief.waiver-invalid line "),
            "{said}"
        );
        assert!(read(r, change).starts_with(waived_citing().trim_end()));
    }
}

/// brief.contract.60 (F3, failure path): without a standing approving review the names block as before (none at all, one a
/// newer revise follows, one of a contract that has changed since), and a review lets no other blocker by.
#[test]
fn brief_contract_60_without_a_standing_approving_review_code_names_block() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "a", &citing());
    assert!(blocked(r, "a").contains("prose.code-citation"));
    seed_0_61_review(r, "a", &citing());
    review_id(&plan_review(r, "a", "rev-2", "2", "revise"));
    assert!(blocked(r, "a").contains("prose.code-citation"));

    put(r, "b", &citing());
    seed_0_61_review(r, "b", &citing());
    put(
        r,
        "b",
        &citing().replace("Social sign-in.", "Social sign-in and SSO."),
    );
    assert!(blocked(r, "b").contains("prose.code-citation"));

    let stray = citing().replacen("# Change\n\n", "# Change\n\n## Extra\n\nNotes.\n\n", 1);
    put(r, "c", &stray);
    seed_0_61_review(r, "c", &stray);
    let said = blocked(r, "c");
    assert!(
        said.contains("brief.stray-heading") && !said.contains("prose.code-citation line"),
        "{said}"
    );
}

/// brief.contract.61 (F3, failure path): a review of 0.61 whose text no committed version holds, edited since outside its
/// contract, cannot be told to stand, so the names block.
#[test]
fn brief_contract_61_a_reviewed_text_that_cannot_be_recovered_blocks() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "a", &citing());
    seed_0_61_review(r, "a", &citing());
    std::fs::write(brief_path(r, "a"), with_materials(&citing())).unwrap();
    assert!(blocked(r, "a").contains("prose.code-citation"));
}

/// brief.contract.62 (F3, failure path): a review by a reviewer who wrote a version of the brief lets nothing by.
#[test]
fn brief_contract_62_a_review_by_an_author_lets_nothing_by() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    // `briefs attribute` appends nothing while another author's record stands: the reviewer writes an earlier version.
    std::fs::write(
        brief_path(r, "a"),
        brief().replace("Social sign-in.", "Social sign-in and SSO."),
    )
    .unwrap();
    ok(
        r,
        &[
            "briefs",
            "attribute",
            "a",
            "--actor",
            "rev-1",
            "--session",
            "s-rev-1",
        ],
    );
    put(r, "a", &citing());
    seed_0_61_review(r, "a", &citing());
    assert!(blocked(r, "a").contains("prose.code-citation"));
}

/// brief.contract.63 (F3, failure path): a section canon.yaml requires only since the review was not read as contract, so a
/// code name in it blocks.
#[test]
fn brief_contract_63_a_name_in_a_section_required_since_the_review_blocks() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let text = format!(
        "{}\n## Materials\n\n- The kickoff notes.\n\n## Rollback\n\nThe server reads LOG_LEVEL.\n",
        brief()
    );
    put(r, "a", &text);
    clean(r, "a");
    let path = r.join("canon.yaml");
    let yaml = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        format!("{yaml}\nbriefs:\n  require_refs:\n    conditional:\n      - id: extra\n        when_touches: [\"infra/**\"]\n        required_sections: [Rollback]\n"),
    )
    .unwrap();
    assert!(blocked(r, "a").contains("prose.code-citation"));
}

// ── records that do not read ──

/// The first record file of `kind`, with a line added after its document; its path from the repository's root.
fn unread(r: &Path, kind: &str) -> String {
    let path = records::record_files(&r.join(format!(".canon/ledger/kind={kind}"))).remove(0);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend_from_slice(b"one more line\n");
    std::fs::write(&path, bytes).unwrap();
    path.strip_prefix(r).unwrap().to_string_lossy().into_owned()
}

#[test]
fn a_finding_that_does_not_read_refuses_a_delegated_approval_and_warns_a_person() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let review = review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    review_id(&plan_review(r, "b", "rev-1", "1", "approve"));
    let made = finding(r, "a", &review, "1", "1", "blocker");
    assert!(made.status.success(), "{}", text(&made));
    refused_with(r, &["a"], "orchestrator", "lead", "OPEN_BLOCKER");
    let file = unread(r, "finding");

    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "lead");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(code(&out), "RECORD_CORRUPT", "{}", text(&out));
    assert!(text(&out).contains(&file), "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");

    // another change does not stand on that record
    let other = approve_delegated(r, &["b"], "orchestrator", "lead");
    assert!(other.status.success(), "{}", text(&other));

    let person = ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    );
    assert!(text(&person).contains(&file), "{}", text(&person));
    assert!(approved_line(r, "a").starts_with("Approved: Ana"));
}

#[test]
fn a_review_that_does_not_read_refuses_a_delegated_approval() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    let file = unread(r, "review");
    let out = approve_delegated(r, &["a"], "orchestrator", "lead");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(code(&out), "RECORD_CORRUPT", "{}", text(&out));
    assert!(text(&out).contains(&file), "{}", text(&out));
}

#[test]
fn evidence_storage_16_evidence_that_does_not_read_refuses_a_delegated_approval_and_no_persons() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    let file = ".canon/ledger/kind=evidence/month=2026-12/20261224t000000000z_0a1b2c3d.jsonl";
    std::fs::create_dir_all(r.join(file).parent().unwrap()).unwrap();
    std::fs::write(r.join(file), "{\"kind\":\"evi").unwrap();
    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "lead");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(code(&out), "RECORD_CORRUPT", "{}", text(&out));
    assert!(text(&out).contains(file), "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    assert!(approved_line(r, "a").starts_with("Approved: Ana"));
}

#[test]
fn a_record_named_for_another_change_refuses_a_delegated_approval() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let review = review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    let made = finding(r, "a", &review, "1", "1", "blocker");
    assert!(made.status.success(), "{}", text(&made));
    let findings = r.join(".canon/ledger/kind=finding");
    let record = records::record_files(&findings).remove(0);
    let name = record.file_name().unwrap().to_string_lossy();
    std::fs::rename(&record, record.with_file_name(name.replacen("a_", "b_", 1))).unwrap();
    let out = approve_delegated(r, &["a"], "orchestrator", "lead");
    assert_eq!(code(&out), "RECORD_CORRUPT", "{}", text(&out));
}

#[test]
fn the_gate_names_a_subject_or_change_record_that_does_not_read() {
    for kind in ["subject", "change"] {
        let dir = repo_with(None);
        let r = dir.path();
        let file = unread(r, kind);
        let out = run(r, &["gate", "check", "--json"]);
        assert_eq!(out.status.code(), Some(1), "{kind}: {}", text(&out));
        let named = file.trim_start_matches(".canon/ledger/");
        assert!(text(&out).contains(named), "{kind}: {}", text(&out));
    }
}

#[test]
fn the_gate_advises_on_a_broken_record_that_no_verdict_rests_on() {
    let dir = repo_with(None);
    let r = dir.path();
    let before = run(r, &["gate", "check", "--json"]);
    for kind in [
        "task",
        "run",
        "work_event",
        "item_event",
        "directive_event",
        "trajectory",
    ] {
        let records = r.join(format!(".canon/ledger/kind={kind}"));
        std::fs::create_dir_all(&records).unwrap();
        std::fs::write(records.join("broken_0000000000000000.json"), "{").unwrap();
    }
    let after = run(r, &["gate", "check", "--json"]);
    assert_eq!(
        after.status.code(),
        before.status.code(),
        "{}",
        text(&after)
    );
    let said = text(&after);
    assert!(said.contains("record-unreadable"), "{said}");
    for kind in [
        "task",
        "run",
        "work_event",
        "item_event",
        "directive_event",
        "trajectory",
    ] {
        assert!(
            said.contains(&format!("kind={kind}/broken_0000000000000000.json")),
            "{said}"
        );
    }
}

#[test]
fn scenarios_and_features_write_feature_files_of_a_spec_root_and_one_line_titles() {
    let dir = repo_with(None);
    let r = dir.path();
    std::fs::write(
        r.join("canon.yaml"),
        "specs:\n  roots:\n    - id: app\n      root: .\n",
    )
    .unwrap();
    let changes = r.join(".canon/ledger/kind=change");
    let record = std::fs::read_dir(changes).unwrap().next().unwrap().unwrap();
    let record = record.path();
    let record = record.strip_prefix(r).unwrap().to_str().unwrap();
    let kept = || {
        (
            tree(&r.join(".canon")),
            std::fs::read(r.join("canon.yaml")).unwrap(),
            std::fs::read(r.join(".git/config")).unwrap(),
            r.join("b.feature").exists() || r.join("kind=feature").exists(),
        )
    };
    let before = kept();
    let create = |title: &str, feature: Option<&str>| {
        let mut args = vec![
            "scenarios",
            "create",
            "--id",
            "a.b.01",
            "--title",
            title,
            "--json",
        ];
        args.extend(feature.iter().flat_map(|path| ["--feature", *path]));
        run(r, &args)
    };
    for path in [
        record,
        "canon.yaml",
        ".git/config",
        ".git/kind=feature/area=a/b.feature",
        "b.feature",
        "kind=feature/../b.feature",
    ] {
        let out = create("t", Some(path));
        assert_eq!(code(&out), "FEATURE_PATH_INVALID", "{path}: {}", text(&out));
    }
    let out = create("t\nScenario: u", None);
    assert_eq!(code(&out), "INPUT_INVALID", "{}", text(&out));
    let out = run(
        r,
        &[
            "features", "create", "--id", "a.b", "--title", "t\r\nu", "--json",
        ],
    );
    assert_eq!(code(&out), "INPUT_INVALID", "{}", text(&out));
    assert_eq!(kept(), before, "a refused call writes nothing");

    let out = create("t", Some("kind=feature/area=a/b.feature"));
    assert!(out.status.success(), "{}", text(&out));
}

/// The delegating repo whose brief `a` was sent back in round 1 with the blockers `a_1_<seq>` of `seqs`, then edited in its
/// contract and approved in round 2 by another reviewer, with every blocker left open.
fn left_open(entry: &str, seqs: &[&str]) -> TempDir {
    let dir = repo_with(Some(entry));
    let r = dir.path();
    let first = review_id(&plan_review(r, "a", "rev-1", "1", "revise"));
    for seq in seqs {
        assert!(finding(r, "a", &first, "1", seq, "blocker")
            .status
            .success());
    }
    put(
        r,
        "a",
        &brief().replace("Social sign-in.", "Social sign-in and SSO."),
    );
    review_id(&plan_review(r, "a", "rev-2", "2", "approve"));
    dir
}

fn close(r: &Path, id: &str, disposition: &str) {
    let mut args = vec!["findings", "close", id, "--disposition", disposition];
    if disposition != "fixed" {
        args.extend(["--reason", "later", "--as", "reviewer"]);
    }
    ok(r, &args);
}

/// The ids of the blockers an `OPEN_BLOCKER` refusal of the delegated approval of `a` names, in its order: read from the message,
/// which names them all, since ATIP lists `details` only when there are two or more.
fn held_by(r: &Path) -> Vec<String> {
    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(
        (out.status.code(), reason(&out)),
        (Some(2), "OPEN_BLOCKER".to_string()),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before, "a refused call writes nothing");
    json(&out)["error"]["message"]
        .as_str()
        .unwrap()
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|quoted| quoted.starts_with("a_"))
        .map(str::to_string)
        .collect()
}

/// brief.contract.65 (F1): a blocker of a review that read an older text holds the delegated approval; `briefs get` says so.
#[test]
fn brief_contract_65_a_blocker_of_an_older_text_holds_the_delegated_approval() {
    let dir = left_open(ENTRY, &["1"]);
    let r = dir.path();
    assert_eq!(held_by(r), ["a_1_1"]);
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]))["data"].clone();
    assert_eq!(shown["delegation"][0]["ready"], false, "{shown}");
    assert_eq!(shown["delegation"][0]["unmet"], "OPEN_BLOCKER", "{shown}");
}

/// brief.contract.66 (F1): the old blocker holds the delegation alone: `briefs get` offers a person the approval, and it goes
/// through.
#[test]
fn brief_contract_66_a_person_is_not_held_by_the_old_blocker() {
    let dir = left_open(ENTRY, &["1"]);
    let r = dir.path();
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]))["data"].clone();
    assert!(
        shown["next"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["step"] == "approve"),
        "{shown}"
    );
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
}

/// brief.contract.67 (F1): a deferred blocker holds too.
#[test]
fn brief_contract_67_a_deferred_blocker_holds() {
    let dir = left_open(ENTRY, &["1"]);
    let r = dir.path();
    close(r, "a_1_1", "deferred");
    assert_eq!(held_by(r), ["a_1_1"]);
}

/// brief.contract.68 (F1, failure path): a blocker about the code of the change does not hold its brief.
#[test]
fn brief_contract_68_a_code_blocker_does_not_hold_the_brief() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    ok(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--severity",
            "blocker",
            "--round",
            "1",
            "--seq",
            "1",
            "--actor",
            "rev-1",
            "--summary",
            "x",
            "--introduced-unknown",
        ],
    );
    clean(r, "a");
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
}

/// brief.contract.69 (F1, failure path): under the approver's own reading the old blocker warns and the approval is given.
#[test]
fn brief_contract_69_the_approvers_own_reading_warns_of_the_old_blocker() {
    let dir = left_open(
        &ENTRY.replace("clean-plan-review", "approver-reading"),
        &["1"],
    );
    let r = dir.path();
    let out = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "orch-session",
            "--delegated",
            "--note",
            "Read it.",
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let answer = json(&out);
    assert!(
        answer["meta"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning["code"] == "BRIEF_APPROVED_OVER_REVIEW"
                && warning["message"].as_str().unwrap().contains("a_1_1")),
        "{answer}"
    );
}

/// brief.contract.70 (F2): the planner closes the blocker as fixed, and the standing review clears the same call.
#[test]
fn brief_contract_70_closing_the_blocker_needs_no_further_review() {
    let dir = left_open(ENTRY, &["1"]);
    let r = dir.path();
    close(r, "a_1_1", "fixed");
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
}

/// brief.contract.71 (F2, failure path): one of two blockers closed leaves the other holding.
#[test]
fn brief_contract_71_one_closed_blocker_leaves_the_other_holding() {
    let dir = left_open(ENTRY, &["1", "2"]);
    let r = dir.path();
    close(r, "a_1_1", "rejected");
    assert_eq!(held_by(r), ["a_1_2"]);
}

/// brief.contract.72 (F1): the blocker of a plan review that was moved to the archive holds as before.
#[test]
fn brief_contract_72_a_blocker_of_an_archived_review_holds() {
    let dir = left_open(ENTRY, &["1"]);
    let r = dir.path();
    let ledger = r.join(".canon/ledger/kind=review");
    let archive = r.join(".canon/archive/kind=review");
    let round_one = records::record_files(&ledger)
        .into_iter()
        .find(|path| {
            let record: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            record["change_id"] == "a" && record["plan"]["round"] == 1
        })
        .unwrap();
    let archived = archive.join(round_one.strip_prefix(&ledger).unwrap());
    std::fs::create_dir_all(archived.parent().unwrap()).unwrap();
    std::fs::rename(&round_one, archived).unwrap();
    assert_eq!(held_by(r), ["a_1_1"]);
}

const DELETES: &str = "The server issues the session and deletes the saved draft.";

const KEEPS_DELETION: &str = "    untouched: [deletion]\n";

const ANSWER: &str = "touches: []\nwaive:\n  - rule: brief.deletion-word\n    section: detail\n    match: \"deletes the saved draft\"\n    reason: \"The draft is the visitor's own unsent one\"";

/// The feature brief with the frontmatter lines `front` and one line about deleting in Step detail.
fn deleting(front: &str) -> String {
    declaring(front).replace("The server issues the session.", DELETES)
}

fn checked(r: &Path, change: &str) -> (Option<i32>, Value) {
    let out = run(r, &["briefs", "check", change, "--json"]);
    (out.status.code(), json(&out)["data"].clone())
}

/// The findings of `rule` in a `briefs check` report.
fn found<'a>(report: &'a Value, rule: &str) -> Vec<&'a Value> {
    report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .filter(|finding| finding["rule"] == rule)
        .collect()
}

fn create(r: &Path, change: &str, kind: &str) -> String {
    ok(
        r,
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
            "--change-kind",
            kind,
        ],
    );
    read(r, change)
}

fn refused_words(r: &Path, change: &str) -> String {
    let before = state(r);
    let out = approve_delegated(r, &[change], "orchestrator", "orch-1");
    assert_eq!(reason(&out), "UNANSWERED_WORDS", "{}", text(&out));
    assert_eq!(code(&out), "DELEGATION_REQUIRED", "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");
    json(&out)["error"]["message"]
        .as_str()
        .expect("message")
        .to_string()
}

fn review_at(r: &Path, change: &str, round: &str) -> Value {
    let out = plan_review(r, change, "rev-1", round, "approve");
    review_id(&out);
    json(&out)["data"].clone()
}

fn person_approves(r: &Path, change: &str) {
    ok(
        r,
        &[
            "briefs",
            "approve",
            change,
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
}

/// gate.risk-words.01 (F1): the skeleton holds `touches:` with no value, which the check names until it is filled.
#[test]
fn gate_risk_words_01_a_new_brief_holds_an_empty_touches_line_the_check_names() {
    let dir = repo_with(None);
    let r = dir.path();
    for (change, kind, head) in [
        ("d", "feature", "---\ntouches:\n---\n\n# d\n"),
        ("e", "chore", "---\nkind: chore\ntouches:\n---\n\n# e\n"),
    ] {
        let skeleton = create(r, change, kind);
        assert!(skeleton.starts_with(head), "{skeleton}");
        let named = |report: &Value| {
            found(report, "brief.placeholder")
                .iter()
                .any(|finding| finding["excerpt"] == "touches:")
        };
        let (code, report) = checked(r, change);
        assert_eq!(code, Some(1), "{report}");
        assert!(named(&report), "{report}");
        assert!(
            found(&report, "brief.touches-missing").is_empty(),
            "{report}"
        );
        std::fs::write(
            brief_path(r, change),
            skeleton.replace("touches:\n", "touches: []\n"),
        )
        .unwrap();
        let (_, report) = checked(r, change);
        assert!(!named(&report), "{report}");
    }
}

/// gate.risk-words.02 (F1): an older brief has no key, which is said and refuses nothing.
#[test]
fn gate_risk_words_02_a_brief_with_no_touches_key_gets_an_advisory_and_no_blocker() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    let (code, report) = checked(r, "a");
    assert_eq!(code, Some(0), "{report}");
    let missing = found(&report, "brief.touches-missing");
    assert_eq!(missing.len(), 1, "{report}");
    assert_eq!(missing[0]["severity"], "advisory", "{report}");
    assert_eq!(read(r, "a"), brief(), "the check writes no value");
    // no entry keeps anything out: nothing is asked
    let plain = repo_with(None);
    let (_, report) = checked(plain.path(), "a");
    assert!(
        found(&report, "brief.touches-missing").is_empty(),
        "{report}"
    );
}

/// gate.risk-words.03 (F2): every line of the body is read, in any section and in a fence; a comment and the frontmatter are not.
#[test]
fn gate_risk_words_03_every_body_line_with_a_listed_word_is_quoted() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    let text = declaring("touches: []\nwaive:\n  - rule: prose.length\n    section: brief\n    reason: \"delete nothing\"")
        .replace("# Change\n", "# Change that wipes\n")
        .replace("submits credentials", "wipes the form")
        .replace("The server issues the session.", "The server issues the session. <!-- then delete -->")
        .replace("Social sign-in.\n", "Deleting accounts.\n\n## Materials\n\nThe schema it starts from.\n\n```sql\nDROP TABLE carts;\n```\n");
    put(r, "a", &text);
    let (code, report) = checked(r, "a");
    assert_eq!(code, Some(0), "{report}");
    let quoted: Vec<(&str, &str)> = found(&report, "brief.deletion-word")
        .iter()
        .map(|finding| {
            (
                finding["section"].as_str().unwrap_or("brief"),
                finding["excerpt"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        quoted,
        [
            ("brief", "# Change that wipes"),
            (
                "flow",
                "1. F1 The visitor sees the form → wipes the form → lands on the catalog. ==**Only a valid sign-in opens a session.**==",
            ),
            ("out-of-scope", "Deleting accounts."),
            ("materials", "DROP TABLE carts;"),
        ],
        "{report}"
    );
}

/// gate.risk-words.04 (F2): `match` is required, so no entry answers a whole section unseen.
#[test]
fn gate_risk_words_04_a_waive_entry_without_match_answers_nothing() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(
        r,
        "a",
        &deleting("touches: []\nwaive:\n  - rule: brief.deletion-word\n    section: detail\n    reason: \"all fine\""),
    );
    let (code, report) = checked(r, "a");
    assert_eq!(code, Some(1), "{report}");
    assert_eq!(found(&report, "brief.waiver-invalid").len(), 1, "{report}");
    assert_eq!(found(&report, "brief.deletion-word").len(), 1, "{report}");
}

/// gate.risk-words.05 (F3): the review says each asked line with the answer that covers it.
#[test]
fn gate_risk_words_05_a_review_says_each_asked_line_with_its_answer() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(r, "a", &deleting(ANSWER));
    let data = review_at(r, "a", "1");
    let asked = data["asked"].as_array().expect("asked lines");
    assert_eq!(asked.len(), 1, "{data}");
    assert_eq!(asked[0]["section"], "detail", "{data}");
    assert_eq!(asked[0]["kind"], "deletion", "{data}");
    assert_eq!(asked[0]["answeredBy"], "waive", "{data}");
    assert_eq!(
        asked[0]["reason"], "The draft is the visitor's own unsent one",
        "{data}"
    );
}

/// gate.risk-words.06 (F3): an answer written after the review is outside the contract, so the review stands and did not read it.
#[test]
fn gate_risk_words_06_a_waiver_written_after_the_review_is_not_counted() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    review_at(r, "a", "1");
    put(r, "a", &deleting(ANSWER));
    refused_words(r, "a");
    review_at(r, "a", "2");
    approved_under_scope(r, "a");
}

/// gate.risk-words.07 (F4): answered and reviewed lines pass; where one is asked about, `approver-reading` takes the review too.
#[test]
fn gate_risk_words_07_read_answers_are_approved_also_under_approver_reading() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(r, "a", &deleting(ANSWER));
    review_at(r, "a", "1");
    approved_under_scope(r, "a");

    let reading = scoped(KEEPS_DELETION).replace("clean-plan-review", "approver-reading");
    let dir = repo_with(Some(&reading));
    let r = dir.path();
    put(r, "a", &deleting(ANSWER));
    let approve = |r: &Path| {
        run(
            r,
            &[
                "briefs",
                "approve",
                "a",
                "--as",
                "orchestrator",
                "--actor",
                "orch-1",
                "--session",
                "orch-session",
                "--delegated",
                "--note",
                "read it",
                "--json",
            ],
        )
    };
    let out = approve(r);
    assert_eq!(reason(&out), "UNANSWERED_WORDS", "{}", text(&out));
    review_at(r, "a", "1");
    let out = approve(r);
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.risk-words.08 (F4): an entry that keeps only contact for a person asks about no deleting line.
#[test]
fn gate_risk_words_08_an_entry_asks_only_about_the_kinds_it_keeps() {
    let dir = repo_with(Some(&scoped("    untouched: [contact]\n")));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    review_at(r, "a", "1");
    approved_under_scope(r, "a");
}

/// gate.risk-words.09 (F5): no answer, a `match` no line holds and paths without a kind are each refused with nothing written.
#[test]
fn gate_risk_words_09_an_unanswered_line_and_paths_alone_are_refused() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    review_at(r, "a", "1");
    let message = refused_words(r, "a");
    assert!(
        message.contains("detail line ") && message.contains("deletes the saved draft"),
        "{message}"
    );
    put(
        r,
        "a",
        &deleting(&ANSWER.replace("deletes the saved draft", "drops the cart")),
    );
    review_at(r, "a", "2");
    refused_words(r, "a");

    put(r, "b", &declaring("touches: [src/cart.rs]"));
    review_at(r, "b", "1");
    let message = refused_words(r, "b");
    assert!(message.contains("names paths and no kind"), "{message}");
    put(
        r,
        "b",
        &declaring("touches: [src/cart.rs]\nwaive:\n  - rule: brief.no-kind\n    section: brief\n    reason: \"Only a layout change\""),
    );
    review_at(r, "b", "2");
    approved_under_scope(r, "b");
}

/// gate.risk-words.10 (F5): the policy's list replaces canon's; an unapproved or unreadable one passes nothing.
#[test]
fn gate_risk_words_10_the_policys_list_replaces_canons_and_must_be_approved_and_readable() {
    let words = |list: &str| {
        format!(
            "{}briefs:\n  risk_words:\n    deletion: {list}\n",
            scoped(KEEPS_DELETION)
        )
    };
    let dir = repo_with(Some(&words("[retires]")));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    put(
        r,
        "b",
        &declaring("touches: []").replace(
            "The server issues the session.",
            "The server retires the draft.",
        ),
    );
    review_at(r, "a", "1");
    review_at(r, "b", "1");
    assert!(refused_words(r, "b").contains("retires the draft"));

    write_policy(r, &words("[]"));
    refused_with(r, &["a"], "orchestrator", "orch-1", "POLICY_UNAPPROVED");

    set_policy(r, &words("retires"));
    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(code(&out), "POLICY_INVALID", "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");

    set_policy(r, &words("[retires]"));
    approved_under_scope(r, "a");
}

/// gate.risk-words.11 (F6): a person's approval asks about no line.
#[test]
fn gate_risk_words_11_a_person_approves_without_an_answer() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    person_approves(r, "a");
    assert!(approved_line(r, "a").contains("Ana"));
}

/// gate.risk-words.12 (F6): a delegated retry leaves the person's approval as it was.
#[test]
fn gate_risk_words_12_a_delegated_retry_changes_nothing_of_a_persons_approval() {
    let dir = repo_with(Some(&scoped(KEEPS_DELETION)));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    person_approves(r, "a");
    let before = state(r);
    approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(state(r), before);
}

/// The delegated approval of `change` as `actor` in `session`.
fn approve_in(r: &Path, change: &str, actor: &str, session: &str) -> Output {
    run(
        r,
        &[
            "briefs",
            "approve",
            change,
            "--as",
            "orchestrator",
            "--actor",
            actor,
            "--session",
            session,
            "--delegated",
            "--json",
        ],
    )
}

/// `out` is `SAME_SESSION` on `/session` and nothing moved from `before`.
fn refused_same_session(r: &Path, out: &Output, before: &(Files, Vec<u8>, Files)) {
    assert_eq!(reason(out), "SAME_SESSION", "{}", text(out));
    assert_eq!(code(out), "DELEGATION_REQUIRED", "{}", text(out));
    assert_eq!(json(out)["error"]["field"], "/session", "{}", text(out));
    assert_eq!(&state(r), before, "a refused call writes nothing");
}

/// gate.review-session.01 (F1): the session decides whatever the actor is called; the actor rule is read first; a session
/// other than the harness's is not taken.
#[test]
fn gate_review_session_01_the_reviewing_session_is_refused_under_another_actor_name() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    clean(r, "a");
    let before = state(r);
    refused_same_session(r, &approve_in(r, "a", "orch-1", "s-rev-1"), &before);
    let out = approve_in(r, "a", "rev-1", "s-rev-1");
    assert_eq!(reason(&out), "SAME_ACTOR", "{}", text(&out));

    let out = hermetic::canon()
        .args([
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "another",
            "--delegated",
            "--json",
        ])
        .current_dir(r)
        .env("PI_SESSION_ID", "s-rev-1")
        .output()
        .expect("spawn canon binary");
    assert_eq!(code(&out), "INPUT_INVALID", "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");
}

/// gate.review-session.02 (F1): the newest review is the one the approval rests on, for both entries.
#[test]
fn gate_review_session_02_the_review_the_approval_rests_on_decides_under_either_requirement() {
    for requires in ["clean-plan-review", "approver-reading"] {
        let entry = scoped("    untouched: [deletion]\n").replace("clean-plan-review", requires);
        let dir = repo_with(Some(&entry));
        let r = dir.path();
        put(r, "a", &deleting(ANSWER));
        review_at(r, "a", "1");
        review_id(&plan_review_in(r, "a", ("rev-2", "s-late"), "2", "approve"));
        let before = state(r);
        refused_same_session(r, &approve_in(r, "a", "orch-1", "s-late"), &before);
    }
}

/// gate.review-session.03 (F2): a review with no session is said to every reader, and only a new review clears it.
#[test]
fn gate_review_session_03_a_review_that_names_no_session_waits_for_a_new_one() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    seed_review(r, "a", &read(r, "a"), None);
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(
        shown["data"]["delegation"][0]["unmet"], "SAME_SESSION",
        "{shown}"
    );
    for _ in 0..2 {
        refused_with(r, &["a"], "orchestrator", "orch-1", "SAME_SESSION");
    }
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    let error = &json(&out)["error"];
    assert!(error.get("field").is_none(), "{error}");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("names no session"),
        "{error}"
    );
    review_id(&plan_review(r, "a", "rev-2", "2", "approve"));
    approved_under_scope(r, "a");
}

/// gate.review-session.04 (F3): a delegate in its own session.
#[test]
fn gate_review_session_04_another_session_approves_as_before() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    clean(r, "a");
    approved_under_scope(r, "a");
}

/// gate.review-session.05 (F3): the session rule adds nothing to a review that does not stand.
#[test]
fn gate_review_session_05_a_review_of_an_older_text_is_still_no_review() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    clean(r, "a");
    put(
        r,
        "a",
        &brief().replace("sees the saved cart", "finds the saved cart"),
    );
    refused_with(r, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
}

/// gate.review-session.06 (F4): a later review in the approving session takes nothing from the approval.
#[test]
fn gate_review_session_06_a_recorded_approval_is_not_judged_again() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    clean(r, "a");
    approved_under_scope(r, "a");
    review_id(&plan_review_in(
        r,
        "a",
        ("rev-2", "orch-session"),
        "2",
        "approve",
    ));
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(shown["data"]["state"], "approved", "{shown}");
    let status = text(&ok(r, &["status", "--json"]));
    assert!(!status.contains("SAME_SESSION"), "{status}");
}

/// gate.review-session.07 (F4): the approval of the text as edited since is a new one.
#[test]
fn gate_review_session_07_a_new_approval_after_an_edit_is_judged() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    clean(r, "a");
    approved_under_scope(r, "a");
    let edited = read(r, "a").replace("sees the saved cart", "finds the saved cart");
    put(r, "a", &edited);
    review_id(&plan_review_in(r, "a", ("rev-2", "s-late"), "2", "approve"));
    let before = state(r);
    refused_same_session(r, &approve_in(r, "a", "orch-1", "s-late"), &before);
}

/// The brief of `change` has a line about deleting that nothing answers, was reviewed in the session that approves, and that
/// review left an open blocker.
fn held_three_ways(r: &Path, change: &str) {
    put(r, change, &deleting("touches: []"));
    let in_session = plan_review_in(r, change, ("rev-1", "orch-session"), "1", "approve");
    let review = review_id(&in_session);
    let made = finding(r, change, &review, "1", "1", "blocker");
    assert!(made.status.success(), "{}", text(&made));
}

/// Everything that can hold up a delegated approval at once: each is told in the order `delegation.rs` states, and the next one
/// once it is mended. A person's approval of a brief held in all these ways goes through and leaves the policy as it is.
#[test]
fn the_refusals_of_a_delegated_approval_come_in_one_order_and_none_is_a_persons() {
    let entry = scoped(KEEPS_DELETION);
    let dir = repo_with(Some(&entry));
    let r = dir.path();
    held_three_ways(r, "a");
    held_three_ways(r, "b");
    write_policy(r, &format!("{entry}# edited\n"));
    let broken =
        r.join(".canon/ledger/kind=evidence/month=2026-12/20261224t000000000z_0a1b2c3d.jsonl");
    std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
    std::fs::write(&broken, "{").unwrap();

    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(code(&out), "RECORD_CORRUPT", "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");

    let approval = policy_approval(r);
    person_approves(r, "b");
    assert!(approved_line(r, "b").starts_with("Approved: Ana"));
    assert_eq!(policy_approval(r), approval);

    std::fs::remove_file(&broken).unwrap();
    refused_with(r, &["a"], "orchestrator", "orch-1", "POLICY_UNAPPROVED");
    write_policy(r, &entry);
    refused_with(r, &["a"], "orchestrator", "orch-1", "SAME_SESSION");
    review_id(&plan_review(r, "a", "rev-2", "2", "approve"));
    refused_with(r, &["a"], "orchestrator", "orch-1", "OPEN_BLOCKER");
    close(r, "a_1_1", "fixed");
    refused_with(r, &["a"], "orchestrator", "orch-1", "UNANSWERED_WORDS");
    put(r, "a", &deleting(ANSWER));
    review_id(&plan_review(r, "a", "rev-3", "3", "approve"));
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert!(out.status.success(), "{}", text(&out));
}

/// A word list that does not read refuses a delegated approval; a person reads the brief and approves it.
#[test]
fn a_word_list_that_does_not_read_holds_up_no_person() {
    let entry = scoped(KEEPS_DELETION);
    let dir = repo_with(Some(&entry));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    write_policy(r, &format!("{entry}\nbriefs:\n  risk_words: 3\n"));
    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(code(&out), "POLICY_INVALID", "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");
    ok(r, &["briefs", "get", "a", "--json"]);
    person_approves(r, "a");
    assert!(approved_line(r, "a").starts_with("Approved: Ana"));
}

// ── 0.68: a plan review that counts for later edits (#431), and a person's own approval (#416) ──

const LATER: &str = "    review_holds: later-edits\n";

const SEES: &str = "sees the saved cart";
const ISSUES: &str = "The server issues the session.";

/// The feature brief that touches nothing, with `edits` made in turn.
fn untouching(edits: &[(&str, &str)]) -> String {
    edited(&declaring("touches: []"), edits)
}

fn edited(text: &str, edits: &[(&str, &str)]) -> String {
    edits.iter().fold(text.to_string(), |text, (from, to)| {
        assert!(text.contains(from), "{from:?} is not in the brief");
        text.replacen(from, to, 1)
    })
}

/// A repo whose entry has `review_holds: later-edits`, with `text` as the brief of `a`, cleanly reviewed.
fn later_with(text: &str) -> TempDir {
    let dir = repo_with(Some(&scoped(LATER)));
    put(dir.path(), "a", text);
    clean(dir.path(), "a");
    dir
}

/// The delegated approval of `changes`, each naming the digest given for it.
fn approve_named(r: &Path, changes: &[(&str, &str)]) -> Output {
    let named: Vec<String> = changes
        .iter()
        .map(|(change, digest)| format!("{change}={digest}"))
        .collect();
    let mut args = vec!["briefs", "approve"];
    args.extend(changes.iter().map(|(change, _)| *change));
    args.extend([
        "--as",
        "orchestrator",
        "--actor",
        "orch-1",
        "--session",
        "orch-session",
        "--delegated",
        "--json",
    ]);
    for digest in &named {
        args.extend(["--digest", digest]);
    }
    run(r, &args)
}

/// The delegated approval of `a` that names the text as it is.
fn approve_as_read(r: &Path) -> Output {
    approve_named(r, &[("a", &shown_digest(r, "a"))])
}

/// `out` is refused with `want` and nothing moved from `before`; its message.
fn refused_for(r: &Path, out: &Output, want: &str, before: &(Files, Vec<u8>, Files)) -> String {
    assert_eq!(out.status.code(), Some(2), "{}", text(out));
    assert_eq!(reason(out), want, "{}", text(out));
    assert_eq!(&state(r), before, "a refused call writes nothing");
    json(out)["error"]["message"].as_str().unwrap().to_string()
}

/// The one ledger record of `kind` about `change`.
fn record_of(r: &Path, kind: &str, change: &str) -> Value {
    let mut found = records::records_below(&r.join(format!(".canon/ledger/kind={kind}")));
    found.retain(|record| record["change_id"] == change);
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

/// gate.review-holds.01 (F1): the setting takes effect with the policy's approval, and `briefs get` names what changed.
#[test]
fn gate_review_holds_01_an_approved_setting_counts_the_review_and_names_the_edits() {
    let dir = repo_with(None);
    let r = dir.path();
    write_policy(r, &scoped(LATER));
    put(r, "a", &untouching(&[]));
    clean(r, "a");
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    let entry = || json(&ok(r, &["briefs", "get", "a", "--json"]))["data"]["delegation"][0].clone();
    assert_eq!(entry()["ready"], false, "{}", entry());

    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let shown = entry();
    assert_eq!(shown["ready"], true, "{shown}");
    assert_eq!(
        shown["editsSinceReview"]["sections"],
        serde_json::json!(["Desired outcome"]),
        "{shown}"
    );
}

/// gate.review-holds.02 (F1, failure path): without the setting, or with `this-text`, a review counts for its own text.
#[test]
fn gate_review_holds_02_without_the_setting_an_older_review_counts_for_nothing() {
    for extra in ["", "    review_holds: this-text\n"] {
        let dir = repo_with(Some(&scoped(extra)));
        let r = dir.path();
        put(r, "a", &untouching(&[]));
        clean(r, "a");
        put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
        refused_with(r, &["a"], "orchestrator", "orch-1", "NO_REVIEW");
    }
}

/// gate.review-holds.03 (F1, failure path): the setting where no review is read, with an unknown value, and not yet approved.
#[test]
fn gate_review_holds_03_a_setting_that_does_not_fit_is_refused_and_a_new_one_is_held() {
    let reading = scoped(LATER).replace("clean-plan-review", "approver-reading");
    let unknown = scoped("    review_holds: forever\n");
    let empty = scoped("    review_holds:\n");
    for (entry, want) in [
        (reading, "CONFIG_INVALID"),
        (unknown, "POLICY_INVALID"),
        (empty, "POLICY_INVALID"),
    ] {
        let dir = repo_with(None);
        let r = dir.path();
        write_policy(r, &entry);
        let out = run(
            r,
            &[
                "policy",
                "approve",
                "--approver",
                "Ana",
                "--note",
                "ok",
                "--json",
            ],
        );
        assert_eq!(code(&out), want, "{}", text(&out));
        let status = json(&ok(r, &["status", "--json"]));
        assert_eq!(invalid_positions(&status), vec![0], "{status}");
    }

    // added after a person approved the policy without it
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "a", &untouching(&[]));
    clean(r, "a");
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    let before = state(r);
    refused_for(r, &approve_as_read(r), "NO_REVIEW", &before);
    let approved = policy_approval(r);
    assert!(!approved.is_empty());
    write_policy(r, &scoped(LATER));
    let approve = ["briefs", "approve", "b", "--approver", "Ana", "--note"];
    let human = json(&ok(r, &[&approve[..], &["Go.", "--json"]].concat()));
    assert_eq!(
        human["data"]["policyHeld"],
        serde_json::json!(["delegation"]),
        "{human}"
    );
    assert_eq!(policy_approval(r), approved);
    let before = state(r);
    refused_for(r, &approve_as_read(r), "POLICY_UNAPPROVED", &before);

    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let out = approve_as_read(r);
    assert!(out.status.success(), "{}", text(&out));
}

/// Whether `briefs get a --body` warns that `section` changed since the review.
fn warned_of_edits(r: &Path, section: &str) -> bool {
    json(&ok(r, &["briefs", "get", "a", "--body", "--json"]))["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|warning| {
            warning["code"] == "BRIEF_EDITED_SINCE_REVIEW"
                && warning["message"].as_str().unwrap().contains(section)
        })
}

/// gate.review-holds.04 (F2): the first call names the sections and the digest, the second records what was reviewed and approved.
#[test]
fn gate_review_holds_04_the_approver_sees_the_edits_and_the_approval_records_them() {
    let dir = later_with(&untouching(&[]));
    let r = dir.path();
    let reviewed = shown_digest(r, "a");
    put(
        r,
        "a",
        &untouching(&[
            (SEES, "finds the saved cart"),
            (ISSUES, "The server opens the session."),
        ]),
    );
    assert!(warned_of_edits(r, "Step detail"));

    let now = shown_digest(r, "a");
    let before = state(r);
    let first = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    let message = refused_for(r, &first, "EDITS_UNSHOWN", &before);
    for said in [
        "Desired outcome",
        "Step detail",
        reviewed.as_str(),
        &format!("--digest a={now}"),
    ] {
        assert!(message.contains(said), "{said}: {message}");
    }
    assert_eq!(json(&first)["error"]["field"], "/digest");

    let out = approve_named(r, &[("a", &now)]);
    assert!(out.status.success(), "{}", text(&out));
    let sections = serde_json::json!(["Desired outcome", "Step detail"]);
    let record = record_of(r, "change_state", "a");
    assert_eq!(record["brief_digest"], now.as_str(), "{record}");
    assert_eq!(
        record["edits_since_review"],
        serde_json::json!({ "reviewed": reviewed, "sections": sections }),
        "{record}"
    );
    let line = approved_line(r, "a");
    assert!(line.contains("Desired outcome, Step detail"), "{line}");
    let shown = json(&ok(r, &["briefs", "get", "a", "--json"]));
    assert_eq!(
        shown["data"]["approval"]["delegation"]["editsSinceReview"]["sections"], sections,
        "{shown}"
    );
    let status = text(&ok(r, &["status", "--json"]));
    assert!(status.contains("editsSinceReview"), "{status}");

    let after = state(r);
    let again = approve_named(r, &[("a", &now)]);
    assert!(again.status.success(), "{}", text(&again));
    assert_eq!(state(r), after, "the repeat is unchanged");

    assert!(!warned_of_edits(r, "Step detail"), "approved as it is");
    put(
        r,
        "a",
        &edited(
            &read(r, "a"),
            &[("Social sign-in.", "Social sign-in and SSO.")],
        ),
    );
    assert!(
        warned_of_edits(r, "Out of scope"),
        "edited after the delegated approval"
    );
}

/// gate.review-holds.05 (F2, failure path): no approval before the edits were named, for no brief of the call.
#[test]
fn gate_review_holds_05_nothing_is_written_before_the_edits_were_named() {
    let dir = later_with(&untouching(&[]));
    let r = dir.path();
    clean(r, "b");
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    let before = state(r);
    for changes in [&["a"][..], &["b", "a"]] {
        let out = approve_delegated(r, changes, "orchestrator", "orch-1");
        refused_for(r, &out, "EDITS_UNSHOWN", &before);
    }

    let read = shown_digest(r, "a");
    put(r, "a", &untouching(&[(SEES, "opens the saved cart")]));
    let before = state(r);
    let out = approve_named(r, &[("a", &read)]);
    assert_eq!(code(&out), "RELAY_DIGEST_STALE", "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");
}

/// gate.review-holds.06 (F2, failure path): what else a review has to meet stays, whatever text it read.
#[test]
fn gate_review_holds_06_a_later_revise_an_open_blocker_or_an_author_who_reviewed_still_refuse() {
    // A revise of an edited text, and then one more edit: the older approve is not taken instead.
    let dir = later_with(&untouching(&[]));
    let r = dir.path();
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    review_id(&plan_review(r, "a", "rev-2", "2", "revise"));
    put(r, "a", &untouching(&[(SEES, "opens the saved cart")]));
    let before = state(r);
    refused_for(r, &approve_as_read(r), "REVIEW_REVISE", &before);

    let dir = repo_with(Some(&scoped(LATER)));
    let r = dir.path();
    put(r, "a", &untouching(&[]));
    let review = review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    let found = finding(r, "a", &review, "1", "1", "blocker");
    assert!(found.status.success(), "{}", text(&found));
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    let before = state(r);
    refused_for(r, &approve_as_read(r), "OPEN_BLOCKER", &before);

    let dir = later_with(&untouching(&[]));
    let r = dir.path();
    std::fs::write(
        brief_path(r, "a"),
        untouching(&[(SEES, "finds the saved cart")]),
    )
    .unwrap();
    ok(
        r,
        &[
            "briefs",
            "attribute",
            "a",
            "--actor",
            "rev-1",
            "--session",
            "s-rev-1",
        ],
    );
    let before = state(r);
    refused_for(r, &approve_as_read(r), "SELF_REVIEW", &before);
}

/// gate.review-holds.07 (F3): a line about deleting that the review read asks for nothing when its section changes.
#[test]
fn gate_review_holds_07_a_deleting_line_the_review_read_is_no_new_risk() {
    let dir = later_with(&deleting("touches: []"));
    let r = dir.path();
    put(
        r,
        "a",
        &edited(
            &deleting("touches: []"),
            &[(
                "### F1 Submit\n\n",
                "### F1 Submit\n\nThe form keeps the typed name.\n\n",
            )],
        ),
    );
    let out = approve_as_read(r);
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.review-holds.08 (F3, failure path): each way an edit adds a risk, with and without a change of the contract; a new review
/// of the text clears it.
#[test]
fn gate_review_holds_08_an_edit_that_adds_a_risk_waits_for_a_new_review() {
    const DELETING_SCOPE: &str = "Deleting the saved draft.";
    const SUBMIT: &str = "### F1 Submit\n\n";
    let outcome = (SEES, "finds the saved cart");
    let above = format!("{SUBMIT}{DELETING_SCOPE}\n\n");
    let reviewed = untouching(&[("Social sign-in.", DELETING_SCOPE)]);
    for (text, names) in [
        (edited(&declaring("touches: [money]"), &[outcome]), "money"),
        (
            edited(&reviewed, &[("touches: []", "touches: [money]")]),
            "money",
        ),
        (edited(&brief(), &[outcome]), "`touches`"),
        (untouching(&[(ISSUES, DELETES)]), "deletes the saved draft"),
        (
            untouching(&[(ISSUES, "The server emails the visitor.")]),
            "emails the visitor",
        ),
        // A line the review read under Out of scope, moved into Step detail and copied there.
        (untouching(&[(SUBMIT, &above)]), "Step detail line"),
        (edited(&reviewed, &[(SUBMIT, &above)]), "Step detail line"),
    ] {
        let dir = later_with(&reviewed);
        let r = dir.path();
        put(r, "a", &text);
        let before = state(r);
        let message = refused_for(r, &approve_as_read(r), "EDITS_NEED_REVIEW", &before);
        assert!(message.contains(names), "{names}: {message}");

        review_at(r, "a", "2");
        approved_under_scope(r, "a");
    }
}

/// gate.review-holds.09 (F3, failure path): a value the review read holds the brief to it after the brief drops it.
#[test]
fn gate_review_holds_09_dropping_a_reviewed_risk_releases_nothing() {
    let dir = repo_with(Some(&scoped(&format!("{NO_DELETION}{LATER}"))));
    let r = dir.path();
    put(r, "a", &declaring("touches: [deletion]"));
    clean(r, "a");
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    refused_with(r, &["a"], "orchestrator", "orch-1", "SCOPE_UNTOUCHED");
}

/// gate.review-holds.10 (F3, failure path): a review from before the setting does not say which deleting lines it read.
#[test]
fn gate_review_holds_10_a_review_from_before_the_setting_cannot_vouch_for_a_deleting_line() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    clean(r, "a");
    set_policy(r, &scoped(LATER));
    put(
        r,
        "a",
        &edited(
            &deleting("touches: []"),
            &[(
                "### F1 Submit\n\n",
                "### F1 Submit\n\nThe form keeps the typed name.\n\n",
            )],
        ),
    );
    let before = state(r);
    refused_for(r, &approve_as_read(r), "EDITS_NEED_REVIEW", &before);

    put(
        r,
        "a",
        &edited(&deleting("touches: []"), &[(SEES, "finds the saved cart")]),
    );
    let out = approve_as_read(r);
    assert!(out.status.success(), "{}", text(&out));
}

/// gate.review-holds.13 (F2, edge): without the setting neither record has a member 0.68 brought.
#[test]
fn gate_review_holds_13_without_the_setting_the_records_keep_their_shape() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    put(r, "a", &deleting("touches: []"));
    clean(r, "a");
    approved_under_scope(r, "a");
    let review = record_of(r, "review", "a");
    assert!(review["brief_read"].get("risk_lines").is_none(), "{review}");
    let approval = record_of(r, "change_state", "a");
    assert!(approval.get("edits_since_review").is_none(), "{approval}");
}

/// gate.persons-approval.01 (F5): a person replaces their own answer and a delegated one.
#[test]
fn gate_persons_approval_01_a_person_answers_again_over_either_approval() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    person_approves(r, "a");
    clean(r, "b");
    approved_under_scope(r, "b");
    for change in ["a", "b"] {
        ok(
            r,
            &[
                "briefs",
                "approve",
                change,
                "--approver",
                "Ana",
                "--note",
                "Still yes.",
            ],
        );
        let line = approved_line(r, change);
        assert!(
            line.contains("Still yes.") && !line.contains("(delegated"),
            "{line}"
        );
    }
}

/// gate.persons-approval.02 (F5, failure path): a delegated approval over a person's own that still stands, alone and in a batch.
#[test]
fn gate_persons_approval_02_a_delegated_approval_over_a_persons_own_names_it() {
    let dir = repo_with(Some(&ENTRY.replace("approver: Ana", "approver: Bo")));
    let r = dir.path();
    person_approves(r, "a");
    put(
        r,
        "a",
        &edited(&read(r, "a"), &[(ISSUES, "The server opens the session.")]),
    );
    clean(r, "a");
    clean(r, "b");
    let before = state(r);
    for changes in [&["a"][..], &["b", "a"]] {
        let out = approve_delegated(r, changes, "orchestrator", "orch-1");
        let message = refused_for(r, &out, "PERSON_APPROVED", &before);
        assert!(message.contains("`Ana`"), "{message}");
    }
}

/// gate.persons-approval.03 (F5, failure path): an answer an agent relayed is the person's own.
#[test]
fn gate_persons_approval_03_a_relayed_answer_is_not_replaced_either() {
    let dir = repo_with(Some(&ENTRY.replace("approver: Ana", "approver: Bo")));
    let r = dir.path();
    let digest = format!("a={}", shown_digest(r, "a"));
    ok(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "issue:1",
            "--actor",
            "agent-1",
            "--digest",
            &digest,
            "--as",
            "planner",
        ],
    );
    clean(r, "a");
    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    let message = refused_for(r, &out, "PERSON_APPROVED", &before);
    assert!(message.contains("`Ana`"), "{message}");
}

/// gate.persons-approval.04 (F5, edge): reopening a change voids the person's approval, so a delegated one is taken.
#[test]
fn gate_persons_approval_04_a_reopened_change_takes_a_delegated_approval() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    person_approves(r, "a");
    ok(
        r,
        &[
            "changes",
            "defer",
            "a",
            "--reason",
            "later",
            "--ref",
            "issue:1",
            "--approver",
            "Ana",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "reopen",
            "a",
            "--reason",
            "now",
            "--approver",
            "Ana",
        ],
    );
    clean(r, "a");
    approved_under_scope(r, "a");
}

// ── 0.68: what a later edit cannot hide from the approval ──

/// Without a cap a reviewer new to the change starts at round 1: the last review is the one recorded last.
#[test]
fn a_later_revise_of_a_lower_round_is_the_last_review() {
    let dir = repo_with(None);
    let r = dir.path();
    std::fs::write(r.join(".canon/policy.yaml"), "spec_coverage: {}\n").unwrap();
    set_policy(r, &scoped(LATER));
    put(r, "a", &untouching(&[]));
    review_id(&plan_review(r, "a", "rev-1", "1", "revise"));
    put(
        r,
        "a",
        &untouching(&[(ISSUES, "The server opens the session.")]),
    );
    review_id(&plan_review(r, "a", "rev-1", "2", "approve"));
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    review_id(&plan_review(r, "a", "rev-2", "1", "revise"));
    put(r, "a", &untouching(&[(SEES, "opens the saved cart")]));
    let before = state(r);
    refused_for(r, &approve_as_read(r), "REVIEW_REVISE", &before);
}

/// The approval that does not read may be a person's own: a delegate does not decide over it, and a person does.
#[test]
fn an_approval_that_does_not_read_refuses_a_delegated_one_and_no_persons() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    person_approves(r, "a");
    clean(r, "a");
    clean(r, "b");
    let record = records::record_files(&r.join(".canon/ledger/kind=change_state")).remove(0);
    std::fs::write(&record, "{").unwrap();
    let file = record.strip_prefix(r).unwrap().to_str().unwrap();

    let before = state(r);
    let out = approve_delegated(r, &["a"], "orchestrator", "orch-1");
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(code(&out), "RECORD_CORRUPT", "{}", text(&out));
    assert!(text(&out).contains(file), "{}", text(&out));
    assert_eq!(state(r), before, "a refused call writes nothing");

    // another change does not stand on that record
    approved_under_scope(r, "b");
    let person = approve_as_person(r, "a");
    assert!(person.status.success(), "{}", text(&person));
    assert!(text(&person).contains(file), "{}", text(&person));
}

/// The author closes the blocker as fixed: the review from before the fix did not read it.
#[test]
fn a_blocker_closed_after_the_review_waits_for_one_that_read_the_fix() {
    let dir = repo_with(Some(&scoped(LATER)));
    let r = dir.path();
    put(r, "a", &untouching(&[]));
    let review = review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    let found = finding(r, "a", &review, "1", "1", "blocker");
    assert!(found.status.success(), "{}", text(&found));
    put(r, "a", &untouching(&[(SEES, "finds the saved cart")]));
    close(r, "a_1_1", "fixed");
    let before = state(r);
    let message = refused_for(r, &approve_as_read(r), "OPEN_BLOCKER", &before);
    assert!(message.contains("a_1_1"), "{message}");

    review_id(&plan_review(r, "a", "rev-2", "2", "approve"));
    put(r, "a", &untouching(&[(SEES, "opens the saved cart")]));
    let out = approve_as_read(r);
    assert!(out.status.success(), "{}", text(&out));
}

/// A blocker recorded with `--no-promote` is in no ledger yet, and holds all the same.
#[test]
fn a_staged_blocker_holds_the_delegated_approval() {
    let dir = repo_with(Some(ENTRY));
    let r = dir.path();
    let review = review_id(&plan_review(r, "a", "rev-1", "1", "approve"));
    ok(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--review",
            &review,
            "--severity",
            "blocker",
            "--round",
            "1",
            "--seq",
            "1",
            "--actor",
            "rev-1",
            "--summary",
            "x",
            "--introduced-unknown",
            "--no-promote",
        ],
    );
    assert_eq!(held_by(r), ["a_1_1"]);
    ok(r, &["gate", "promote"]);
    assert_eq!(held_by(r), ["a_1_1"]);
    close(r, "a_1_1", "fixed");
    approved_under_scope(r, "a");
}

/// [`untouching`] with a second step, whose detail ends in the list `items`.
fn two_steps(items: &str) -> String {
    untouching(&[
        (
            "\n\n## Step detail",
            "\n2. F2 The visitor leaves → comes back → sees the cart.\n\n## Step detail",
        ),
        (
            "\n\n## Acceptance\n\n",
            &format!("\n\n### F2 Leave\n\nThe cart stays.\n\n{items}\n\n## Acceptance\n\n- F2: the cart is there.\n"),
        ),
    ])
}

/// The reasons `edits` of the brief `reviewed` are refused with, each on its own; `None` for one that is approved.
fn judged(reviewed: &str, edits: &[String]) -> Vec<Option<String>> {
    let dir = later_with(reviewed);
    let r = dir.path();
    edits
        .iter()
        .map(|edit| {
            put(r, "a", edit);
            let shown = json(&ok(r, &["briefs", "get", "a", "--json"]));
            let entry = &shown["data"]["delegation"][0];
            assert!(
                entry["ready"] == false || entry["editsSinceReview"].is_object(),
                "{entry}"
            );
            entry["unmet"].as_str().map(str::to_string)
        })
        .collect()
}

/// A line about deleting is read with what gives it its meaning: the rest of its item, the item it is part of and the step.
#[test]
fn a_deleting_line_counts_with_its_item_and_its_step() {
    let need = Some("EDITS_NEED_REVIEW".to_string());
    let item = "- The job never\n  deletes drafts.";
    let reviewed = two_steps(item);
    let turned = two_steps("- The job always\n  deletes drafts.");
    let moved = edited(
        &two_steps("- The job runs at night."),
        &[("### F1 Submit\n\n", &format!("### F1 Submit\n\n{item}\n\n"))],
    );
    assert_eq!(
        judged(&reviewed, &[turned, moved]),
        [need.clone(), need.clone()]
    );

    let parent =
        |word: &str| two_steps(&format!("- The job {word} does this:\n  - deletes drafts."));
    assert_eq!(judged(&parent("never"), &[parent("always")]), [need]);
}

/// The other items of the list, and how the lines wrap, say nothing new about deleting.
#[test]
fn an_edit_of_another_item_is_no_new_risk() {
    let list = |first: &str, second: &str| {
        two_steps(&format!("1. {first}\n2. {second}\n3. The log stays."))
    };
    let reviewed = list("The job runs at night.", "The job never deletes drafts.");
    let edits = [
        list("The job runs at noon.", "The job never deletes drafts."),
        list("The job runs at noon.", "The job never\n   deletes drafts."),
        list(
            "The job runs at noon.\n2. It writes a log.",
            "The job never deletes drafts.",
        )
        .replace("2. The job", "3. The job"),
    ];
    assert_eq!(judged(&reviewed, &edits), [None, None, None]);
}

/// A word is found however it is written: in a comment, over a line break, decomposed, with an invisible character, wide.
#[test]
fn a_deleting_word_is_found_however_it_is_written() {
    let edits: Vec<String> = [
        "<!-- The job deletes the draft after a month. -->",
        "The job runs a drop\ntable at night.",
        "The job runs \u{1109}\u{1161}\u{11a8}\u{110c}\u{1166} at night.",
        "The job de\u{200b}letes the draft.",
        "The job \u{ff44}\u{ff45}\u{ff4c}\u{ff45}\u{ff54}\u{ff45}s the draft.",
        "The job de<!-- x -->letes the draft.",
    ]
    .iter()
    .map(|line| untouching(&[("### F1 Submit\n\n", &format!("### F1 Submit\n\n{line}\n\n"))]))
    .collect();
    let need = Some("EDITS_NEED_REVIEW".to_string());
    assert_eq!(judged(&untouching(&[]), &edits), vec![need; edits.len()]);
}

// ── the words of 0.69 (#434) ──

/// `lines` in the Step detail of a brief under an entry that keeps deletion and contact out, and the lines `briefs check`
/// quotes of them under each rule.
fn quoted_under(lines: &[&str]) -> [Vec<String>; 2] {
    let dir = repo_with(Some(&scoped("    untouched: [deletion, contact]\n")));
    let r = dir.path();
    let paragraph = format!("{}\n\nThe server issues the session.", lines.join("\n"));
    let text = declaring("touches: []").replace("The server issues the session.", &paragraph);
    put(r, "a", &text);
    let (code, report) = checked(r, "a");
    assert_eq!(code, Some(0), "{report}");
    ["brief.deletion-word", "brief.contact-word"].map(|rule| {
        found(&report, rule)
            .iter()
            .map(|finding| finding["excerpt"].as_str().unwrap().to_string())
            .collect()
    })
}

/// gate.risk-words.15 (F3): the common forms that delete or contact are asked about.
#[test]
fn gate_risk_words_15_the_common_forms_of_deleting_and_contacting_are_asked_about() {
    let deleting = [
        "30일이 지난 초안을 제거한다.",
        "해지를 누르면 구독을 끊는다.",
        "탈퇴한 사람의 기록을 말소한다.",
        "모든 기기의 세션을 끊는다.",
        "The user logs out.",
    ];
    let contacting = [
        "가입자에게 결과를 통지한다.",
        "재고가 떨어지면 담당자에게 SMS를 보낸다.",
        "The server notifies the owner.",
    ];
    let lines: Vec<&str> = deleting.iter().chain(&contacting).copied().collect();
    let [deletion, contact] = quoted_under(&lines);
    assert_eq!(deletion, deleting);
    assert_eq!(contact, contacting);
}

/// gate.risk-words.14 (F3): a line that only holds the letters of a word, or speaks of an interruption or of finishing, is
/// not asked about.
#[test]
fn gate_risk_words_14_a_line_that_only_holds_the_letters_is_not_asked_about() {
    let [deletion, contact] = quoted_under(&[
        "네트워크가 느리면 대응이 끊긴다.",
        "빌드를 끝내는 단계에서 저장한다.",
        "The design output is kept, and the log output too.",
        "A swipe to the left opens the menu.",
        "We send every row to the report.",
        "인공지능이 화면을 그린다.",
        "전화번호를 입력하는 이전화면이 있다.",
        "보관 기간이 정해지면 값이 더해지고 화면에 남는다.",
        "The mechanisms stay as they were.",
        "The job removes the prefix.",
    ]);
    assert_eq!(deletion, Vec::<String>::new());
    assert_eq!(contact, Vec::<String>::new());
}
