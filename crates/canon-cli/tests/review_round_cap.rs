//! The review round cap (0.61 `canon-0-61-review-round-cap`, scenarios `review.round-cap.01-10`) and its start time
//! (0.61.5 `canon-0-61-4-review-cap-since`, scenarios `review.round-cap.11-17`) against the built `canon` binary:
//! `review-rounds` in `.canon/policy.yaml`, the round checks of `canon reviews brief` and `canon findings create`, the stored
//! finding `stage` and `--escalation`, the `review-round-cap` gate check and ship guard, and the starter policy. The tests read machine
//! fields (codes, reasons, fields, exit values, stored records, violation subjects), never the wording of a message.
//!
//! Tests are named by scenario id (`review_round_cap_04_…` proves `review.round-cap.04`).

#[path = "support/advisory.rs"]
mod advisory;
#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use canon_gate::lint::{Before, next_history};
use canon_model::{
    Actor, ChangeId, Envelope, PlanReview, PlanVerdict, ProjectId, ProvenanceRef, RecordActivity,
    RecordKind, Review, ReviewId, RoleId,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const CHANGE: &str = "add-login";
const CAP: &str = "    review-rounds: { level: error, options: { max_rounds: 3 } }\n";
/// The strict starter policy without its cap, which goes at its end.
const BEFORE_LINT: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n";
const DELEGATION: &str = "\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n";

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
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(out)))
}

/// The exit, code, reason and field of a refusal.
fn refusal(out: &Output) -> (Option<i32>, String, String, String) {
    let body = json_of(out);
    let error = &body["error"];
    let field = |name: &str| error[name].as_str().unwrap_or_default().to_string();
    (
        out.status.code(),
        field("code"),
        field("reason"),
        field("field"),
    )
}

/// The refusal names no input field: the key is absent, not empty or null (ATIP-0002 1.1).
fn assert_no_field(out: &Output) {
    let body = json_of(out);
    assert!(body["error"].get("field").is_none(), "{body}");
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

fn brief_path(repo: &Path, change: &str) -> std::path::PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn attribute(repo: &Path, change: &str) {
    ok(
        repo,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            "author",
            "--session",
            "author-session",
        ],
    );
}

/// Create `change` on the subject `demo`, written and attributed by `author`.
fn create_change(repo: &Path, change: &str) {
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "author",
            "--session",
            "author-session",
            "--id",
            change,
            "--subject",
            "demo",
            "--title",
            change,
        ],
    );
    std::fs::write(brief_path(repo, change), brief()).unwrap();
    attribute(repo, change);
}

/// A git repository set up by `canon init`, whose policy caps review rounds at 3 in the key of before 0.73, with the subject `demo` and the change
/// `add-login`.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.name", "t"]);
    git(repo, &["config", "user.email", "t@example.com"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
    ok(repo, &["init", "--no-harness", "--no-agents-md"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    create_change(repo, CHANGE);
    set_policy(repo, &format!("{BEFORE_LINT}{CAP}"));
    dir
}

fn policy(repo: &Path) -> String {
    std::fs::read_to_string(repo.join(".canon/policy.yaml")).unwrap()
}

fn set_policy(repo: &Path, text: &str) {
    policy::put(repo, text);
}

/// Take the cap out of the policy.
fn uncap(repo: &Path) {
    let text = policy(repo);
    assert!(text.contains(CAP), "{text}");
    set_policy(repo, &text.replace(CAP, ""));
}

/// Put the cap back, for every record.
fn recap(repo: &Path) {
    set_policy(repo, &with_cap(&policy(repo)));
}

/// `text` with [`CAP`] among its rules.
fn with_cap(text: &str) -> String {
    text.replace("\n  rules:\n", &format!("\n  rules:\n{CAP}"))
}

fn digest(repo: &Path, change: &str) -> String {
    json_of(&ok(repo, &["briefs", "get", change, "--body", "--json"]))["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string()
}

/// `canon reviews brief <change>` by `actor` in session `s-<actor>`, verdict revise, bound to the brief's digest now, with `extra`.
///
/// A round above those recorded reads an edited brief, except where `extra` brings the escalation.
fn review(repo: &Path, change: &str, actor: &str, round: u32, extra: &[&str]) -> Output {
    let highest = highest_plan_round(repo, change);
    if highest.is_some_and(|highest| round > highest) && !extra.contains(&"--escalation") {
        edit_brief(repo, change, round);
    }
    review_of(repo, change, &digest(repo, change), actor, round, extra)
}

fn highest_plan_round(repo: &Path, change: &str) -> Option<u32> {
    let of_change = |review: &Value| review["change_id"] == change;
    let rounds = reviews(repo).into_iter().filter(of_change);
    let rounds = rounds.filter_map(|review| review["plan"]["round"].as_u64());
    rounds.max().map(|round| u32::try_from(round).unwrap())
}

/// The author edits the contract of the brief before `round`.
fn edit_brief(repo: &Path, change: &str, round: u32) {
    let path = brief_path(repo, change);
    let text = std::fs::read_to_string(&path).unwrap();
    let edited = text.replacen(
        "switch devices",
        &format!("switch devices or come back after {round} days"),
        1,
    );
    assert_ne!(edited, text);
    std::fs::write(&path, edited).unwrap();
    attribute(repo, change);
}

/// `review-rounds` as `canon context --json` shows it.
fn rule_in(context: &Value) -> Value {
    context["data"]["policy"]["lint"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["rule"] == "review-rounds")
        .unwrap_or_else(|| panic!("{context}"))
        .clone()
}

/// [`review`] bound to `digest` as given.
fn review_of(
    repo: &Path,
    change: &str,
    digest: &str,
    actor: &str,
    round: u32,
    extra: &[&str],
) -> Output {
    let bound = format!("{change}={digest}");
    let session = format!("s-{actor}");
    let round = round.to_string();
    let mut args = vec![
        "reviews",
        "brief",
        change,
        "--as",
        "reviewer",
        "--actor",
        actor,
        "--session",
        &session,
        "--round",
        &round,
        "--verdict",
        "revise",
        "--digest",
        &bound,
    ];
    args.extend_from_slice(extra);
    args.push("--json");
    run(repo, &args)
}

/// The id of the review a successful `review` wrote.
fn reviewed(out: &Output) -> String {
    assert!(out.status.success(), "{}", text(out));
    json_of(out)["data"]["reviewId"]
        .as_str()
        .unwrap_or_else(|| panic!("no reviewId: {}", text(out)))
        .to_string()
}

/// `canon findings create` of a note on `change` by `rev-f`, with `extra`.
fn finding(repo: &Path, change: &str, round: u32, seq: u32, extra: &[&str]) -> Output {
    let (round, seq) = (round.to_string(), seq.to_string());
    let mut args = vec![
        "findings",
        "create",
        "--change",
        change,
        "--round",
        &round,
        "--seq",
        &seq,
        "--severity",
        "note",
        "--actor",
        "rev-f",
        "--summary",
        "a note",
    ];
    args.extend_from_slice(extra);
    args.push("--json");
    run(repo, &args)
}

fn records_under(dir: &Path) -> Vec<Value> {
    records::records_below(dir)
}

/// Every stored review (ledger and archive).
fn reviews(repo: &Path) -> Vec<Value> {
    let mut all = records_under(&repo.join(".canon/ledger/kind=review"));
    all.extend(records_under(&repo.join(".canon/archive/kind=review")));
    all
}

/// The latest committed version of finding `<change>_<round>_<seq>`.
fn committed_finding(repo: &Path, change: &str, round: u32, seq: u32) -> Value {
    records_under(&repo.join(".canon/ledger/kind=finding"))
        .into_iter()
        .filter(|f| f["change_id"] == change && f["round"] == round && f["seq"] == seq)
        .max_by(|a, b| a["at"].as_str().cmp(&b["at"].as_str()))
        .unwrap_or_else(|| panic!("no committed finding {change}_{round}_{seq}"))
}

/// The files of the ledger, its staging area and the archive, with their bytes.
fn store(repo: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for root in [".canon/ledger", ".canon/archive"] {
        let mut stack = vec![repo.join(root)];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.insert(
                        path.strip_prefix(repo).unwrap().display().to_string(),
                        std::fs::read(&path).unwrap(),
                    );
                }
            }
        }
    }
    out
}

/// `canon gate check --json`'s violations.
fn violations(repo: &Path) -> Vec<Value> {
    let out = run(repo, &["gate", "check", "--json"]);
    json_of(&out)["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("no violations array: {}", text(&out)))
        .clone()
}

/// The subjects of the `review-round-cap` violations, sorted.
fn cap_subjects(repo: &Path) -> Vec<String> {
    let mut subjects: Vec<String> = violations(repo)
        .iter()
        .filter(|v| v["class"] == "review-round-cap")
        .map(|v| v["subject"].as_str().unwrap().to_string())
        .collect();
    subjects.sort();
    subjects
}

/// The reasons a refusal names: its own and each detail's.
fn reasons(out: &Output) -> Vec<String> {
    let body = json_of(out);
    let error = &body["error"];
    std::iter::once(&error["reason"])
        .chain(
            error["details"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|d| &d["reason"]),
        )
        .filter_map(|reason| reason.as_str().map(str::to_string))
        .collect()
}

fn commit_all(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", "snapshot"]);
}

/// One more version of subject `id`, as `subjects move` writes it: the newest version with the status, time and change list given.
fn plant_subject(repo: &Path, id: &str, status: &str, at: DateTime<Utc>, changes: &[&str]) {
    let dir = repo.join(".canon/ledger/kind=subject");
    let mut newest: Option<Value> = None;
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let version: Value =
            serde_json::from_str(&std::fs::read_to_string(entry.path()).unwrap()).unwrap();
        if version["subject_id"] == id
            && newest
                .as_ref()
                .is_none_or(|best| version["at"].as_str() > best["at"].as_str())
        {
            newest = Some(version);
        }
    }
    let mut version = newest.expect("the subject has a version");
    version["status"] = json!(status);
    version["at"] = json!(at.to_rfc3339_opts(SecondsFormat::Micros, true));
    version["change_ids"] = json!(changes);
    canon_model::envelope_check::seal_record(canon_model::RecordKind::Subject, &mut version)
        .unwrap();
    let digest: String = Sha256::digest(serde_json::to_vec(&version).unwrap())
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(
        dir.join(format!("{id}_{digest}.json")),
        serde_json::to_string_pretty(&version).unwrap(),
    )
    .unwrap();
}

// ── F1 ──

/// review.round-cap.01: with `review-rounds` at 3 the gate reports no `policy-keys` violation, round 3 is written and round 4
/// refused; without the section round 7 is written as before.
#[test]
fn review_round_cap_01_a_cap_in_policy_is_read_and_enforced_and_without_it_rounds_are_unlimited() {
    let dir = repo();
    let r = dir.path();
    let all = violations(r);
    assert!(
        !all.iter()
            .any(|v| v["subject"].as_str().unwrap().contains("review-rounds")),
        "`review-rounds` is a known rule: {all:?}"
    );
    assert!(cap_subjects(r).is_empty(), "{all:?}");
    let context = json_of(&ok(r, &["context", "--json"]));
    assert_eq!(
        rule_in(&context)["options"]["max_rounds"],
        3,
        "`canon context` shows the cap the gate resolved: {context}"
    );
    let policy_text = text(&ok(r, &["context", "--fields", "policy"]));
    assert!(
        policy_text.contains("\n    review-rounds: error (max_rounds: 3)"),
        "the text form shows it too: {policy_text}"
    );
    reviewed(&review(r, CHANGE, "r1", 3, &[]));
    let over = review(r, CHANGE, "r1", 4, &[]);
    assert!(over.status.success(), "{}", text(&over));
    let over_body = json_of(&over);
    assert!(
        over_body["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|w| w["code"] == "REVIEW_ROUND_OVER_CAP" && w["field"] == "/round"),
        "expected REVIEW_ROUND_OVER_CAP warning: {over_body}"
    );
    assert_eq!(cap_subjects(r), ["add-login#plan.4"]);

    let open = repo();
    let r = open.path();
    uncap(r);
    let id = reviewed(&review(r, CHANGE, "r1", 7, &[]));
    let stored = reviews(r)
        .into_iter()
        .find(|review| review["review_id"] == id.as_str())
        .unwrap();
    assert_eq!(stored["plan"]["round"], 7, "{stored}");
    assert!(stored["plan"].get("escalation").is_none(), "{stored}");
}

/// The cap counts readings of an edited brief, so a verdict corrected on the same text stays in its round.
#[test]
fn a_verdict_corrected_on_the_same_text_is_no_new_round() {
    let dir = repo();
    let r = dir.path();
    let now = digest(r, CHANGE);
    reviewed(&review_of(r, CHANGE, &now, "r1", 3, &[]));
    let before = store(r);
    let next = review_of(r, CHANGE, &now, "r1", 4, &[]);
    let conflict = "REVIEW_ROUND_CONFLICT".to_string();
    assert_eq!(
        refusal(&next),
        (Some(2), conflict, "SAME_TEXT".into(), "/round".into()),
        "{}",
        text(&next)
    );
    assert!(text(&next).contains("--round 3"), "{}", text(&next));
    assert_eq!(store(r), before);

    let bound = format!("{CHANGE}={now}");
    let mut corrected = vec!["reviews", "brief", CHANGE, "--as", "reviewer"];
    corrected.extend(["--actor", "r1", "--session", "s-r1", "--round", "3"]);
    corrected.extend(["--verdict", "approve", "--digest", &bound, "--json"]);
    reviewed(&run(r, &corrected));
    assert_eq!(reviews(r).len(), 2, "the earlier review is kept");
    assert!(cap_subjects(r).is_empty());

    // an edited brief makes the next round one, also where its contract and digest stay
    let path = brief_path(r, CHANGE);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{text}\n## Materials\n\nA note.\n")).unwrap();
    assert_eq!(digest(r, CHANGE), now);
    reviewed(&review_of(r, CHANGE, &now, "r1", 4, &[]));
    assert_eq!(cap_subjects(r), ["add-login#plan.4"]);
    // and so does the decision of a person
    let signed = ["--escalation", "GT-12"];
    reviewed(&review_of(r, CHANGE, &now, "r1", 5, &signed));
    assert!(cap_subjects(r).is_empty());
}

#[test]
fn a_first_code_review_numbered_past_the_cap_is_refused_and_a_real_fourth_is_recorded() {
    let dir = repo();
    let r = dir.path();
    let first = finding(r, CHANGE, 5, 1, &[]);
    let (code, name, reason, field) = refusal(&first);
    assert_eq!(code, Some(2));
    assert_eq!(
        [name, reason, field],
        ["REVIEW_ROUND_CONFLICT", "FIRST_ROUND", "/round"]
    );
    let hint = json_of(&first)["error"]["hint"]["text"].clone();
    assert!(hint.as_str().unwrap().contains("--round 1"), "{hint}");
    assert!(hint.as_str().unwrap().contains("--round 3"), "{hint}");
    assert!(finding(r, CHANGE, 1, 1, &[]).status.success());
    // rounds 2 and 3 found nothing, so nothing of them is recorded
    assert!(finding(r, CHANGE, 4, 1, &[]).status.success());
    assert_eq!(cap_subjects(r), ["add-login#code.4"]);
}

/// review.round-cap.02: each malformed setting of `review-rounds` is one violation that names its entry, and it and an unparsable policy make
/// both write commands refuse with `CONFIG_INVALID` reason `POLICY`, writing nothing. An unparsable policy is one `review-round-cap`
/// violation too (the gate never reads it as no cap), so the ship guard refuses an over-cap round under it.
#[test]
fn review_round_cap_02_a_malformed_section_or_an_unparsable_policy_refuses_both_writes_and_is_one_violation()
 {
    let dir = repo();
    let r = dir.path();
    let base = policy(r).replace(CAP, "");
    let bound = digest(r, CHANGE);
    let before = store(r);
    for (setting, entry) in [
        ("null", ""),
        ("{}", ".level"),
        ("error", ".options.max_rounds"),
        (
            "{ level: error, options: { max_rounds: 0 } }",
            ".options.max_rounds",
        ),
        (
            "{ level: error, options: { max_rounds: -1 } }",
            ".options.max_rounds",
        ),
        (
            "{ level: error, options: { max_rounds: 2.5 } }",
            ".options.max_rounds",
        ),
        (
            "{ level: error, options: { max_rounds: \"3\" } }",
            ".options.max_rounds",
        ),
        (
            "{ level: error, options: { max_rounds: 3, per_stage: true } }",
            ".options.per_stage",
        ),
    ] {
        let section = with_cap(&base).replace(CAP, &format!("    review-rounds: {setting}\n"));
        set_policy(r, &section);
        let named = format!("lint.rules.review-rounds{entry}");
        assert_eq!(
            violations(r)
                .iter()
                .filter(|v| v["subject"] == named.as_str())
                .count(),
            1,
            "{section}"
        );
        assert!(cap_subjects(r).is_empty(), "{section}: said once");
        for out in [
            review_of(r, CHANGE, &bound, "r1", 1, &[]),
            finding(r, CHANGE, 1, 1, &[]),
        ] {
            assert_eq!(
                refusal(&out),
                (
                    Some(2),
                    "CONFIG_INVALID".into(),
                    "POLICY".into(),
                    String::new()
                ),
                "{section}: {}",
                text(&out)
            );
            assert_no_field(&out);
        }
    }
    set_policy(r, &format!("{base}\nquery: [unclosed\n"));
    for out in [
        review_of(r, CHANGE, &bound, "r1", 1, &[]),
        finding(r, CHANGE, 1, 1, &[]),
    ] {
        let (exit, code, reason, _) = refusal(&out);
        assert_eq!(
            (exit, code.as_str(), reason.as_str()),
            (Some(2), "CONFIG_INVALID", "POLICY"),
            "{}",
            text(&out)
        );
        assert_no_field(&out);
    }
    assert_eq!(store(r), before, "nothing was written");
    assert_eq!(cap_subjects(r), ["reviews"], "an unparsable policy");

    set_policy(r, &base);
    let over = finding(r, CHANGE, 4, 1, &[]);
    assert!(over.status.success(), "{}", text(&over));
    set_policy(r, &format!("{base}\nquery: [unclosed\n"));
    plant_subject(r, "demo", "verifying", Utc::now(), &[CHANGE]);
    let ship = run(
        r,
        &["subjects", "move", "demo", "--to", "shipped", "--json"],
    );
    assert_eq!(ship.status.code(), Some(2), "{}", text(&ship));
    assert!(
        reasons(&ship)
            .iter()
            .any(|reason| reason == "REVIEW_ROUND_CAP"),
        "{}",
        text(&ship)
    );
}

// ── F2 ──

/// review.round-cap.03: two reviewers record round 3 on one digest, round 4 is written with `--escalation guillotine#1` and stores it
/// with its actor, the delegation hint for round 4 names `--escalation`, and a finding naming the archived round-1 plan review is a
/// plan-stage finding.
#[test]
fn review_round_cap_03_plan_reviews_at_the_cap_are_written_and_an_over_cap_round_with_an_escalation()
 {
    let dir = repo();
    let r = dir.path();
    set_policy(r, &format!("{}{DELEGATION}", policy(r)));
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );

    let first = reviewed(&review(r, CHANGE, "r1", 1, &[]));
    reviewed(&review(r, CHANGE, "r1", 2, &[]));
    assert!(
        records_under(&r.join(".canon/archive/kind=review"))
            .iter()
            .any(|review| review["review_id"] == first.as_str()),
        "the reviewer's next plan review archived round 1"
    );
    let plan_finding = finding(r, CHANGE, 2, 1, &["--review", &first]);
    assert!(plan_finding.status.success(), "{}", text(&plan_finding));
    assert_eq!(committed_finding(r, CHANGE, 2, 1)["stage"], "plan");

    let third_a = reviewed(&review(r, CHANGE, "r1", 3, &[]));
    let third_b = reviewed(&review(r, CHANGE, "r2", 3, &[]));
    let stored = reviews(r);
    for id in [&third_a, &third_b] {
        assert!(
            stored
                .iter()
                .any(|review| review["review_id"] == id.as_str() && review["plan"]["round"] == 3),
            "{id}"
        );
    }

    let status = text(&ok(r, &["status", "--as", "planner"]));
    assert!(
        status.contains("--round 4 --escalation <ref>"),
        "the next-round hint names the escalation: {status}"
    );

    let fourth = reviewed(&review(
        r,
        CHANGE,
        "r1",
        4,
        &["--escalation", "guillotine#1"],
    ));
    let record = reviews(r)
        .into_iter()
        .find(|review| review["review_id"] == fourth.as_str())
        .unwrap();
    assert_eq!(
        record["plan"]["escalation"],
        json!({"ref": "guillotine#1", "actor": "r1"}),
        "{record}"
    );
}

/// review.round-cap.03 (PR 323 AR-5): the delegation hint names the round `canon reviews brief` takes, and the policy's own cap. A
/// plan-stage finding at round 2 with no round-2 plan review leaves round 2 open to the next plan review, so the hint says
/// `--round 2`, not 3; with `max_rounds: 2` the next round after two plan reviews needs an escalation, and the owner is told after
/// round 2.
#[test]
fn review_round_cap_03_the_delegation_hint_takes_the_round_the_check_allows_and_the_policys_cap() {
    let dir = repo();
    let r = dir.path();
    set_policy(
        r,
        &format!(
            "{}{DELEGATION}",
            policy(r).replace("max_rounds: 3", "max_rounds: 2")
        ),
    );
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let first = reviewed(&review(r, CHANGE, "r1", 1, &[]));
    let plan_finding = finding(r, CHANGE, 2, 1, &["--review", &first]);
    assert!(plan_finding.status.success(), "{}", text(&plan_finding));

    let status = text(&ok(r, &["status", "--as", "planner"]));
    assert!(
        status.contains(&format!("canon reviews brief {CHANGE} --round 2`"))
            && status.contains("after round 2")
            && !status.contains("after round 3"),
        "{status}"
    );
    reviewed(&review(r, CHANGE, "r2", 2, &[]));
    let status = text(&ok(r, &["status", "--as", "planner"]));
    assert!(
        status.contains("--round 3 --escalation <ref>") && status.contains("after round 2"),
        "{status}"
    );
}

/// review.round-cap.01 (PR 323 AR-7): without a cap the delegation hint is as before 0.61: the next plan review is one after
/// the highest plan review round, whatever round a plan-stage finding holds, and the owner is told after round 3.
#[test]
fn review_round_cap_01_without_a_cap_the_delegation_hint_counts_plan_reviews_only() {
    let dir = repo();
    let r = dir.path();
    set_policy(r, &format!("{}{DELEGATION}", policy(r).replace(CAP, "")));
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    let first = reviewed(&review(r, CHANGE, "r1", 1, &[]));
    let plan_finding = finding(r, CHANGE, 3, 1, &["--review", &first]);
    assert!(plan_finding.status.success(), "{}", text(&plan_finding));

    let status = text(&ok(r, &["status", "--as", "planner"]));
    assert!(
        status.contains(&format!("canon reviews brief {CHANGE} --round 2`"))
            && status.contains("after round 3")
            && !status.contains("--escalation"),
        "{status}"
    );
}

/// review.round-cap.04: with cap 3, round 4 without an escalation is `OVER_CAP`; after the brief is edited past round 2, rounds 1 and 2
/// on the new digest are `BACKWARD`; an escalation within the cap or without a cap is `ESCALATION_UNNEEDED`, and `x` is
/// `ESCALATION_SHAPE`. Nothing is written.
#[test]
fn review_round_cap_04_over_cap_and_backward_plan_rounds_and_unneeded_or_malformed_escalations_are_refused()
 {
    let dir = repo();
    let r = dir.path();
    reviewed(&review(r, CHANGE, "r1", 1, &[]));
    reviewed(&review(r, CHANGE, "r1", 2, &[]));
    // An escalation on a within-cap round is refused even when the rest of the call repeats the stored review: the repeat never
    // hides it.
    let repeat = review(r, CHANGE, "r1", 2, &["--escalation", "guillotine#1"]);
    assert_eq!(
        refusal(&repeat),
        (
            Some(2),
            "REVIEW_ARGUMENT_INVALID".into(),
            "ESCALATION_UNNEEDED".into(),
            "/escalation".into()
        ),
        "{}",
        text(&repeat)
    );
    std::fs::write(
        brief_path(r, CHANGE),
        brief().replace("Social sign-in.", "Social sign-in and passkeys."),
    )
    .unwrap();
    attribute(r, CHANGE);
    let before = store(r);
    let refused = |out: Output, code: &str, reason: &str, field: &str| {
        assert_eq!(
            refusal(&out),
            (Some(2), code.into(), reason.into(), field.into()),
            "{}",
            text(&out)
        );
    };
    for round in [1, 2] {
        refused(
            review(r, CHANGE, "r2", round, &[]),
            "REVIEW_ROUND_CONFLICT",
            "BACKWARD",
            "/round",
        );
    }
    refused(
        review(r, CHANGE, "r2", 3, &["--escalation", "guillotine#1"]),
        "REVIEW_ARGUMENT_INVALID",
        "ESCALATION_UNNEEDED",
        "/escalation",
    );
    refused(
        review(r, CHANGE, "r2", 4, &["--escalation", "x"]),
        "REVIEW_ARGUMENT_INVALID",
        "ESCALATION_SHAPE",
        "/escalation",
    );
    assert_eq!(store(r), before, "nothing was written");
    let over = review(r, CHANGE, "r2", 4, &[]);
    assert!(over.status.success(), "{}", text(&over));
    assert!(
        json_of(&over)["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|w| w["code"] == "REVIEW_ROUND_OVER_CAP" && w["field"] == "/round"),
        "over-cap plan review must warn REVIEW_ROUND_OVER_CAP: {}",
        text(&over)
    );
    assert_eq!(cap_subjects(r), ["add-login#plan.4"]);

    let before_uncap = store(r);
    uncap(r);
    refused(
        review(r, CHANGE, "r2", 3, &["--escalation", "guillotine#1"]),
        "REVIEW_ARGUMENT_INVALID",
        "ESCALATION_UNNEEDED",
        "/escalation",
    );
    assert_eq!(store(r), before_uncap, "nothing was written");
}

/// brief.contract.45 (F4): a round canon 0.61 recorded under the whole-file digest is the same round for the same contract, so
/// another reviewer may record it too.
#[test]
fn brief_contract_45_a_round_canon_0_61_recorded_may_be_repeated_for_the_same_contract() {
    let dir = repo();
    let r = dir.path();
    let review_0_61 = Review::for_plan(
        Envelope::current(
            RecordKind::Review,
            Utc::now(),
            Actor::new("r0", RoleId::parse("reviewer").unwrap()),
        )
        .with_activity(RecordActivity::PlanReview),
        ProjectId::parse("demo").unwrap(),
        ChangeId::parse(CHANGE).unwrap(),
        "r0",
        "a".repeat(40),
        ProvenanceRef::OriginalSpecRef(format!(".canon/changes/{CHANGE}/brief.md")),
        PlanReview {
            round: 1,
            verdict: PlanVerdict::Revise,
            digest: canon_model::sha256_digest(format!("{}\n\n", brief().trim_end())),
            escalation: None,
        },
    )
    .with_review_id(ReviewId::new());
    GitTier::new(r.join(".canon/ledger"))
        .write(&review_0_61)
        .unwrap();
    reviewed(&review(r, CHANGE, "r1", 1, &[]));
}

// ── F3 ──

/// review.round-cap.05: with the plan stage at round 3, a code-stage finding starts at round 1, a round-4 code finding is written with
/// `--escalation MEM-VIV-2612-0000-0`, its close keeps the escalation and the stage, and `review-round-cap` passes.
#[test]
fn review_round_cap_05_findings_count_rounds_per_stage_store_their_stage_and_keep_an_escalation_through_close()
 {
    let dir = repo();
    let r = dir.path();
    for round in 1..=3 {
        reviewed(&review(r, CHANGE, "r1", round, &[]));
    }
    let code_one = finding(r, CHANGE, 1, 1, &[]);
    assert!(code_one.status.success(), "{}", text(&code_one));
    assert_eq!(committed_finding(r, CHANGE, 1, 1)["stage"], "code");

    let escalated = finding(r, CHANGE, 4, 1, &["--escalation", "MEM-VIV-2612-0000-0"]);
    assert!(escalated.status.success(), "{}", text(&escalated));
    let written = committed_finding(r, CHANGE, 4, 1);
    let escalation = json!({"ref": "MEM-VIV-2612-0000-0", "actor": "rev-f"});
    assert_eq!(
        (&written["stage"], &written["escalation"]),
        (&json!("code"), &escalation),
        "{written}"
    );

    ok(
        r,
        &[
            "findings",
            "close",
            &format!("{CHANGE}_4_1"),
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "works as designed",
        ],
    );
    let closed = committed_finding(r, CHANGE, 4, 1);
    assert_eq!(
        (
            &closed["disposition"],
            &closed["stage"],
            &closed["escalation"]
        ),
        (&json!("rejected"), &json!("code"), &escalation),
        "{closed}"
    );
    assert!(cap_subjects(r).is_empty());
}

/// review.round-cap.06: with cap 3 and `write.promote: manual`, a staged round-2 code finding makes round 1 `BACKWARD`, an `--input`
/// batch of round 2 then round 1 is refused at its second element, round 4 without an escalation is `OVER_CAP`, and an occupied seq is
/// `FINDING_EXISTS` before any round check.
#[test]
fn review_round_cap_06_backward_and_over_cap_finding_rounds_are_refused_staged_findings_and_batch_order_included()
 {
    let dir = repo();
    let r = dir.path();
    let canon_yaml = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    assert!(canon_yaml.contains("promote: auto"), "{canon_yaml}");
    std::fs::write(
        r.join("canon.yaml"),
        canon_yaml.replace("promote: auto", "promote: manual"),
    )
    .unwrap();
    for round in [1, 2] {
        let out = finding(r, CHANGE, round, 1, &[]);
        assert!(out.status.success(), "{}", text(&out));
    }
    assert!(
        records_under(&r.join(".canon/ledger/kind=finding")).is_empty(),
        "the findings are staged"
    );

    let backward = finding(r, CHANGE, 1, 2, &[]);
    assert_eq!(
        refusal(&backward),
        (
            Some(2),
            "REVIEW_ROUND_CONFLICT".into(),
            "BACKWARD".into(),
            "/round".into()
        ),
        "{}",
        text(&backward)
    );
    let occupied = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            CHANGE,
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "rev-f",
            "--summary",
            "another note",
            "--json",
        ],
    );
    let (exit, code, _, _) = refusal(&occupied);
    assert_eq!(
        (exit, code.as_str()),
        (Some(2), "FINDING_EXISTS"),
        "the occupied seq comes first: {}",
        text(&occupied)
    );
    let over = finding(r, CHANGE, 4, 1, &[]);
    assert!(over.status.success(), "{}", text(&over));
    assert!(
        json_of(&over)["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|w| w["code"] == "REVIEW_ROUND_OVER_CAP" && w["field"] == "/round"),
        "over-cap finding must warn REVIEW_ROUND_OVER_CAP: {}",
        text(&over)
    );

    let item = |round: u32| json!({"change": "batch-change", "round": round, "seq": 1, "severity": "note", "actor": "rev-f", "summary": "a note"});
    let doc = json!([item(2), item(1)]).to_string();
    let batch = run(r, &["findings", "create", "--input", &doc, "--json"]);
    let body = json_of(&batch);
    assert_eq!(body["error"]["code"], "BATCH_INCOMPLETE", "{body}");
    let items = body["data"]["items"].as_array().expect("items");
    assert_ne!(items[0]["status"], "failed", "{body}");
    assert_eq!(
        (
            items[1]["status"].as_str(),
            items[1]["error"]["code"].as_str(),
            items[1]["error"]["reason"].as_str()
        ),
        (
            Some("failed"),
            Some("REVIEW_ROUND_CONFLICT"),
            Some("BACKWARD")
        ),
        "{body}"
    );
}

// ── F4 ──

/// review.round-cap.07: with cap 3, an open change whose round 4 holds an escalated finding, a shipped change and a dropped change
/// holding unescalated round-5 findings all pass `review-round-cap`. A ship history canon cannot read (`Shipped::Unknown`) never
/// exempts a change: the approved change that shipped keeps its violation once a subject version does not read.
#[test]
fn review_round_cap_07_escalated_over_cap_rounds_and_closed_changes_pass_review_round_cap() {
    let dir = repo();
    let r = dir.path();
    create_change(r, "ship-it");
    create_change(r, "drop-it");
    uncap(r);
    for change in [CHANGE, "ship-it", "drop-it"] {
        let round = if change == CHANGE { 4 } else { 5 };
        let out = finding(r, change, round, 1, &[]);
        assert!(out.status.success(), "{}", text(&out));
    }
    recap(r);
    assert_eq!(
        cap_subjects(r),
        ["add-login#code.4", "drop-it#code.5", "ship-it#code.5"],
        "the unescalated rounds fail before anything else happens"
    );

    let escalated = finding(r, CHANGE, 4, 2, &["--escalation", "guillotine#7"]);
    assert!(escalated.status.success(), "{}", text(&escalated));
    ok(
        r,
        &[
            "briefs",
            "approve",
            "ship-it",
            "--approver",
            "Ana",
            "--note",
            "Go",
        ],
    );
    commit_all(r);
    plant_subject(
        r,
        "demo",
        "shipped",
        Utc::now(),
        &[CHANGE, "ship-it", "drop-it"],
    );
    ok(
        r,
        &[
            "changes",
            "drop",
            "drop-it",
            "--reason",
            "not building it",
            "--ref",
            "chat 2026-12-20",
            "--approver",
            "Ana",
        ],
    );
    assert!(cap_subjects(r).is_empty(), "{:?}", violations(r));

    // An unreadable subject version: whether `ship-it` shipped cannot be told, so it is judged as open.
    std::fs::write(
        r.join(".canon/ledger/kind=subject/demo_0badc0de.json"),
        r#"{"schema":3,"kind":"subject","subject_id":"demo","status":"nonsense"}"#,
    )
    .unwrap();
    assert_eq!(cap_subjects(r), ["ship-it#code.5"], "{:?}", violations(r));
}

/// review.round-cap.08: unescalated code findings at rounds 4 and 5 written before the cap fail `review-round-cap` as
/// `<change>#code.4` and `<change>#code.5` and refuse the move to shipped with and without a status override. A plain round-4
/// finding is `OVER_CAP` (it is over the cap and backward, and the cap is read first) with a hint that round 5 is already recorded;
/// an escalated one is `BACKWARD`. One escalated round-5 finding clears both violations and the ship guard no longer reports the
/// class; without the key the same ledger passes.
#[test]
fn review_round_cap_08_unescalated_over_cap_rounds_fail_and_block_shipping_until_one_later_escalation_covers_them()
 {
    let dir = repo();
    let r = dir.path();
    uncap(r);
    for round in [4, 5] {
        let out = finding(r, CHANGE, round, 1, &[]);
        assert!(out.status.success(), "{}", text(&out));
    }
    assert!(
        cap_subjects(r).is_empty(),
        "without the key the ledger passes"
    );
    recap(r);
    assert_eq!(cap_subjects(r), ["add-login#code.4", "add-login#code.5"]);

    plant_subject(r, "demo", "verifying", Utc::now(), &[CHANGE]);
    let ship = |extra: &[&str]| {
        let mut args = vec!["subjects", "move", "demo", "--to", "shipped"];
        args.extend_from_slice(extra);
        args.push("--json");
        run(r, &args)
    };
    for extra in [&[][..], &["--override-reason", "ship it anyway"][..]] {
        let out = ship(extra);
        assert_eq!(out.status.code(), Some(2), "{}", text(&out));
        assert!(
            reasons(&out)
                .iter()
                .any(|reason| reason == "REVIEW_ROUND_CAP"),
            "{extra:?}: {}",
            text(&out)
        );
    }

    let plain = finding(r, CHANGE, 4, 2, &[]);
    assert_eq!(
        refusal(&plain),
        (
            Some(2),
            "REVIEW_ROUND_CONFLICT".into(),
            "BACKWARD".into(),
            "/round".into()
        ),
        "{}",
        text(&plain)
    );
    let backward = finding(r, CHANGE, 4, 2, &["--escalation", "guillotine#9"]);
    assert_eq!(
        refusal(&backward),
        (
            Some(2),
            "REVIEW_ROUND_CONFLICT".into(),
            "BACKWARD".into(),
            "/round".into()
        ),
        "{}",
        text(&backward)
    );
    let escalated = finding(
        r,
        CHANGE,
        5,
        2,
        &["--escalation", "https://example.com/decision/1"],
    );
    assert!(escalated.status.success(), "{}", text(&escalated));
    assert!(cap_subjects(r).is_empty(), "{:?}", violations(r));
    let lifted = ship(&[]);
    assert!(
        !reasons(&lifted)
            .iter()
            .any(|reason| reason == "REVIEW_ROUND_CAP"),
        "the ship guard no longer reports review-round-cap: {}",
        text(&lifted)
    );
}

// ── F5 ──

/// review.round-cap.09: `canon init` caps review rounds at 3 in a new repository's policy (`review-rounds` since 0.73), which
/// the gate reads as well-formed.
#[test]
fn review_round_cap_09_canon_init_caps_review_rounds_at_3_in_a_new_policy() {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    let text = policy(r);
    assert!(
        text.contains("\n    review-rounds: { level: error, options: { max_rounds: 3 } }\n"),
        "{text}"
    );
    let all = violations(r);
    assert!(
        !all.iter()
            .any(|v| v["subject"] == "reviews" || v["class"] == "review-round-cap"),
        "{all:?}"
    );
}

/// review.round-cap.10: `canon migrate` on a repository whose policy has no round cap adds none, and the policy's bytes and digest
/// are unchanged.
#[test]
fn review_round_cap_10_canon_migrate_leaves_an_existing_policy_without_a_cap_unchanged() {
    let dir = repo();
    let r = dir.path();
    set_policy(r, "lint:\n  rules:\n    review-missing: error\n");
    commit_all(r);
    let before = std::fs::read(r.join(".canon/policy.yaml")).unwrap();
    let preview = json_of(&ok(r, &["migrate", "--json"]));
    if let Some(digest) = preview["data"]["planDigest"].as_str() {
        ok(
            r,
            &["migrate", "--commit", "--plan-digest", digest, "--json"],
        );
    }
    let after = std::fs::read(r.join(".canon/policy.yaml")).unwrap();
    assert!(!String::from_utf8_lossy(&after).contains("review-rounds"));
    assert_eq!(
        Sha256::digest(&after),
        Sha256::digest(&before),
        "the policy digest is unchanged"
    );
}

// ── PR 323 round 1 ──

/// AR-1: a committed finding that does not read refuses the next round-taking write with `RECORD_CORRUPT` and nothing is
/// written (the rounds are never judged on part of the history), while `canon gate check` names the bad record once.
#[test]
fn an_unreadable_committed_finding_refuses_the_write_and_is_named_once_by_the_gate() {
    let dir = repo();
    let r = dir.path();
    let first = finding(r, CHANGE, 1, 1, &[]);
    assert!(first.status.success(), "{}", text(&first));
    let ledger = r.join(".canon/ledger/kind=finding");
    let file = records::record_files(&ledger)
        .pop()
        .expect("the committed finding");
    std::fs::write(&file, "{\"schema\": 3, 1: 2}").unwrap();
    let name = file.file_name().unwrap().to_string_lossy().to_string();

    let before = store(r);
    let out = finding(r, CHANGE, 1, 2, &[]);
    let (exit, code, _, _) = refusal(&out);
    assert_eq!(
        (exit, code.as_str()),
        (Some(2), "RECORD_CORRUPT"),
        "{}",
        text(&out)
    );
    assert_eq!(store(r), before, "nothing was written");

    let named: Vec<Value> = violations(r)
        .into_iter()
        .filter(|v| v.to_string().contains(&name))
        .collect();
    assert_eq!(named.len(), 1, "{named:?}");
}

/// PR 323 AR2-1: a committed plan review or finding whose bytes changed after it was sealed (digest mismatch), or whose file
/// name is not the one its body computes, makes `subjects move --to shipped` refuse with `REVIEW_ROUND_CAP`: the ship guard
/// reads no other check's output, so it never judges the rounds on a tampered or misnamed history.
#[test]
fn a_tampered_or_misnamed_committed_review_or_finding_refuses_the_ship_with_review_round_cap() {
    for (kind, damage) in [
        ("review", "tampered"),
        ("review", "misnamed"),
        ("finding", "tampered"),
        ("finding", "misnamed"),
    ] {
        let dir = repo();
        let r = dir.path();
        if kind == "review" {
            reviewed(&review(r, CHANGE, "r1", 1, &[]));
        } else {
            let added = finding(r, CHANGE, 1, 1, &[]);
            assert!(added.status.success(), "{}", text(&added));
        }
        let dir_of_kind = r.join(format!(".canon/ledger/kind={kind}"));
        let file = records::record_files(&dir_of_kind)
            .pop()
            .expect("the committed record");
        if damage == "tampered" {
            let mut body: Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            assert!(body.get("reviewer").is_some(), "{body}");
            body["reviewer"] = json!("someone-else");
            std::fs::write(&file, serde_json::to_string_pretty(&body).unwrap()).unwrap();
        } else {
            let stem = file.file_stem().unwrap().to_string_lossy().to_string();
            let last = if stem.ends_with('0') { '1' } else { '0' };
            let renamed = format!("{}{last}.json", &stem[..stem.len() - 1]);
            std::fs::rename(&file, file.with_file_name(renamed)).unwrap();
        }
        plant_subject(r, "demo", "verifying", Utc::now(), &[CHANGE]);
        let ship = run(
            r,
            &["subjects", "move", "demo", "--to", "shipped", "--json"],
        );
        assert_eq!(
            ship.status.code(),
            Some(2),
            "{kind} {damage}: {}",
            text(&ship)
        );
        assert!(
            reasons(&ship)
                .iter()
                .any(|reason| reason == "REVIEW_ROUND_CAP"),
            "{kind} {damage}: {}",
            text(&ship)
        );
    }
}

/// PR 323 AR2-2: under `write.promote: manual` no promote follows a write, so a staged finding that does not read refuses the
/// next `findings create` and `reviews brief` with `RECORD_CORRUPT` and nothing is written. With `--promote` the round read leaves
/// it to the gate's promote, which never commits it: the write goes through and the damaged record stays staged.
#[test]
fn an_unreadable_staged_finding_refuses_a_write_no_promote_follows() {
    let dir = repo();
    let r = dir.path();
    let canon_yaml = std::fs::read_to_string(r.join("canon.yaml")).unwrap();
    assert!(canon_yaml.contains("promote: auto"), "{canon_yaml}");
    std::fs::write(
        r.join("canon.yaml"),
        canon_yaml.replace("promote: auto", "promote: manual"),
    )
    .unwrap();
    let staged = finding(r, CHANGE, 1, 1, &[]);
    assert!(staged.status.success(), "{}", text(&staged));
    let staging = r.join(".canon/ledger/_staging/kind=finding");
    let file = records::record_files(&staging)
        .pop()
        .expect("the staged finding");
    std::fs::write(&file, "{\"schema\": 3, 1: 2}").unwrap();

    let before = store(r);
    for out in [
        finding(r, CHANGE, 1, 2, &[]),
        review(r, CHANGE, "r1", 1, &[]),
    ] {
        let (exit, code, _, _) = refusal(&out);
        assert_eq!(
            (exit, code.as_str()),
            (Some(2), "RECORD_CORRUPT"),
            "{}",
            text(&out)
        );
    }
    assert_eq!(store(r), before, "nothing was written");

    let promoted = finding(r, CHANGE, 1, 2, &["--promote"]);
    assert!(promoted.status.success(), "{}", text(&promoted));
    assert!(file.exists(), "the damaged record stays staged");
}

// ── the start time: the approval that turned the cap on ──

/// The time now, as the history of an approval may write it. Every record written before the call is earlier.
fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Cap rounds at 3 from `since` on: the approval says that the policy had no cap before that time.
fn cap_since(repo: &Path, since: &str) {
    let base = policy(repo).replace(CAP, "");
    let text = with_cap(&base);
    let steps = |text: &str, before| {
        next_history(text, before, DateTime::UNIX_EPOCH)
            .unwrap()
            .steps
            .unwrap()
    };
    let before = steps(&base, Before::Never);
    let mut history = steps(&text, Before::History(&before));
    history.last_mut().unwrap().at = since.to_string();
    set_policy(repo, &text);
    let file = repo.join(".canon/policy.approval.json");
    let mut approval: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    approval["history"] = serde_json::to_value(history).unwrap();
    std::fs::write(file, approval.to_string()).unwrap();
}

/// Rounds recorded while the policy had no cap, one code-stage finding each.
fn recorded(repo: &Path, change: &str, rounds: &[u32]) {
    for round in rounds {
        let out = finding(repo, change, *round, 1, &[]);
        assert!(out.status.success(), "{}", text(&out));
    }
}

/// review.round-cap.11: plan rounds 4 to 7 recorded before the start time fail the capped gate without it and pass with it, a later
/// start clears a reported round.
#[test]
fn review_round_cap_11_rounds_recorded_before_the_start_time_never_break_the_cap() {
    let dir = repo();
    let r = dir.path();
    uncap(r);
    for round in 4..=7 {
        reviewed(&review(r, CHANGE, "r1", round, &[]));
    }
    recap(r);
    let old = [
        "add-login#plan.4",
        "add-login#plan.5",
        "add-login#plan.6",
        "add-login#plan.7",
    ];
    assert_eq!(cap_subjects(r), old);
    let start = now();
    cap_since(r, &start);
    assert!(cap_subjects(r).is_empty());

    // Rounds 8 and 9 are recorded after the start with no cap in force: 8 is the limit, 9 is past it until the start moves.
    uncap(r);
    for round in [8, 9] {
        reviewed(&review(r, CHANGE, "r1", round, &[]));
    }
    cap_since(r, &start);
    assert_eq!(cap_subjects(r), ["add-login#plan.9"]);
    cap_since(r, &now());
    assert!(cap_subjects(r).is_empty());
}

/// review.round-cap.12: a start time that is no time, does not exist or has no offset makes the approval unreadable: the gate
/// fails, and a round past the cap is refused for the approval and not judged. A changed cap fails the gate until a human
/// approves the policy again.
#[test]
fn review_round_cap_12_an_unusable_start_time_fails_the_gate_and_refuses_both_writes() {
    let dir = repo();
    let r = dir.path();
    let bound = digest(r, CHANGE);
    let before = store(r);
    for since in ["soon", "2026-02-30", "2026-01-01T10:00:00", "", "2026"] {
        cap_since(r, since);
        assert!(!run(r, &["gate", "check"]).status.success(), "{since}");
        for out in [
            review_of(r, CHANGE, &bound, "r1", 4, &[]),
            finding(r, CHANGE, 4, 1, &[]),
        ] {
            let (exit, code, _, _) = refusal(&out);
            assert_eq!(
                (exit, code.as_str()),
                (Some(2), "POLICY_APPROVAL_CORRUPT"),
                "{since}: {}",
                text(&out)
            );
        }
    }
    assert_eq!(store(r), before, "nothing was written");

    cap_since(r, "2026-01-01T00:00:00Z");
    let approved = violations(r);
    std::fs::write(
        r.join(".canon/policy.yaml"),
        policy(r).replace("max_rounds: 3", "max_rounds: 2"),
    )
    .unwrap();
    assert_ne!(violations(r), approved, "an edited policy fails the gate");
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "read it",
        ],
    );
    assert_eq!(violations(r), approved);
}

/// review.round-cap.13: with a cap of 3, stages at round 2, 3 and 5 before the start time end at 3, 4 and 6, and round 7 of the last
/// is written with an escalation.
#[test]
fn review_round_cap_13_a_stage_ends_at_the_cap_or_one_past_its_highest_earlier_round() {
    let dir = repo();
    let r = dir.path();
    uncap(r);
    for change in ["at-three", "at-five"] {
        create_change(r, change);
    }
    recorded(r, CHANGE, &[1, 2]);
    recorded(r, "at-three", &[3]);
    recorded(r, "at-five", &[4, 5]);
    cap_since(r, &now());
    for (change, limit) in [(CHANGE, 3), ("at-three", 4), ("at-five", 6)] {
        let last = finding(r, change, limit, 1, &[]);
        assert!(last.status.success(), "{change}: {}", text(&last));
        let over = finding(r, change, limit + 1, 1, &[]);
        assert!(over.status.success(), "{change}: {}", text(&over));
        assert!(
            json_of(&over)["meta"]["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|w| w["code"] == "REVIEW_ROUND_OVER_CAP"),
            "{change}: expected REVIEW_ROUND_OVER_CAP: {}",
            text(&over)
        );
    }
    assert_eq!(
        cap_subjects(r),
        ["add-login#code.4", "at-five#code.7", "at-three#code.5"]
    );
    let escalated = finding(r, "at-five", 7, 2, &["--escalation", "guillotine#7"]);
    assert!(escalated.status.success(), "{}", text(&escalated));
    assert_eq!(
        committed_finding(r, "at-five", 7, 2)["escalation"]["ref"],
        "guillotine#7"
    );
    assert_eq!(cap_subjects(r), ["add-login#code.4", "at-three#code.5"]);
}

/// review.round-cap.14: in a stage that reached round 5 before the start time, round 7 without an escalation is refused naming the limit
/// 6, round 4 is backward and an escalation on round 6 lifts nothing, in both stages; a new change ends at 3; closing an old finding
/// changes no limit and makes no violation.
#[test]
fn review_round_cap_14_rounds_past_the_limit_backward_rounds_and_unneeded_escalations_are_refused()
{
    let dir = repo();
    let r = dir.path();
    uncap(r);
    create_change(r, "fresh");
    recorded(r, CHANGE, &[5]);
    reviewed(&review(r, CHANGE, "r1", 5, &[]));
    cap_since(r, &now());
    let before = store(r);
    assert_eq!(refusal(&finding(r, CHANGE, 4, 1, &[])).2, "BACKWARD");
    for out in [
        finding(r, CHANGE, 6, 1, &["--escalation", "guillotine#1"]),
        review(r, CHANGE, "r2", 6, &["--escalation", "guillotine#1"]),
    ] {
        assert_eq!(refusal(&out).2, "ESCALATION_UNNEEDED", "{}", text(&out));
    }
    assert_eq!(store(r), before, "nothing was written");

    ok(
        r,
        &[
            "findings",
            "close",
            "add-login_5_1",
            "--disposition",
            "fixed",
            "--as",
            "reviewer",
        ],
    );
    let last = finding(r, CHANGE, 6, 1, &[]);
    assert!(last.status.success(), "{}", text(&last));
    assert!(cap_subjects(r).is_empty());

    let over = finding(r, CHANGE, 7, 1, &[]);
    assert!(over.status.success(), "{}", text(&over));
    let over_msg = json_of(&over)["meta"]["warnings"][0]["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        over_msg.contains("limit of 6 "),
        "warning names effective limit: {}",
        text(&over)
    );
    let over_plan = review(r, CHANGE, "r2", 7, &[]);
    assert!(over_plan.status.success(), "{}", text(&over_plan));
    assert_eq!(
        json_of(&over_plan)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_OVER_CAP"
    );
    assert!(finding(r, "fresh", 1, 1, &[]).status.success());
    let over_fresh = finding(r, "fresh", 4, 1, &[]);
    assert!(over_fresh.status.success(), "{}", text(&over_fresh));
    assert_eq!(
        json_of(&over_fresh)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_OVER_CAP"
    );
    assert_eq!(
        cap_subjects(r),
        ["add-login#code.7", "add-login#plan.7", "fresh#code.4"]
    );
}

/// review.round-cap.15: the delegation hint of a stage that reached round 5 before the start time asks for no escalation at round 6 and
/// for one at round 7, and `canon context` shows the start time beside the cap.
#[test]
fn review_round_cap_15_the_delegation_hint_and_the_context_follow_the_start_time() {
    let dir = repo();
    let r = dir.path();
    uncap(r);
    reviewed(&review(r, CHANGE, "r1", 5, &[]));
    let since = now();
    set_policy(r, &format!("{}{DELEGATION}", policy(r)));
    cap_since(r, &since);
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "read it",
        ],
    );
    let hint = || {
        text(&run(
            r,
            &["briefs", "get", CHANGE, "--as", "reviewer", "--json"],
        ))
    };
    let edit = |line: &str| {
        let path = brief_path(r, CHANGE);
        let body = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, body.replace("Social sign-in.", line)).unwrap();
        attribute(r, CHANGE);
    };
    edit("Social sign-in and more.");
    let six = hint();
    assert!(
        six.contains("--round 6 ") && !six.contains("--round 6 --escalation"),
        "{six}"
    );
    reviewed(&review(r, CHANGE, "r1", 6, &[]));
    let path = brief_path(r, CHANGE);
    let body = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, body.replace("and more.", "and even more.")).unwrap();
    attribute(r, CHANGE);
    let seven = hint();
    assert!(seven.contains("--round 7 --escalation"), "{seven}");

    let context = json_of(&ok(r, &["context", "--json"]));
    let rule = rule_in(&context);
    assert_eq!(rule["options"], json!({ "max_rounds": 3 }), "{context}");
    let at = rule["since"]["at"].as_str().unwrap();
    assert_eq!(
        DateTime::parse_from_rfc3339(at).unwrap(),
        DateTime::parse_from_rfc3339(&since).unwrap()
    );
}

/// review.round-cap.16: a new change's round 4, recorded after the start time while the policy had no cap, is reported and blocks
/// shipping.
#[test]
fn review_round_cap_16_a_round_past_the_cap_recorded_since_the_start_is_reported_and_blocks_shipping()
 {
    let dir = repo();
    let r = dir.path();
    let start = now();
    uncap(r);
    recorded(r, CHANGE, &[4]);
    cap_since(r, &start);
    assert_eq!(cap_subjects(r), ["add-login#code.4"]);
    plant_subject(r, "demo", "verifying", Utc::now(), &[CHANGE]);
    let ship = run(
        r,
        &["subjects", "move", "demo", "--to", "shipped", "--json"],
    );
    assert_eq!(ship.status.code(), Some(2), "{}", text(&ship));
    assert!(
        reasons(&ship)
            .iter()
            .any(|reason| reason == "REVIEW_ROUND_CAP"),
        "{}",
        text(&ship)
    );
}

/// review.round-cap.17: an old version of a finding that cannot be read is reported under a start time and refuses the next round;
/// it is never skipped. Without a start time the cap does not read it.
#[test]
fn review_round_cap_17_an_unreadable_old_version_of_a_finding_is_reported_and_refuses_the_write() {
    let dir = repo();
    let r = dir.path();
    recorded(r, CHANGE, &[1]);
    ok(
        r,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "fixed",
            "--as",
            "reviewer",
        ],
    );
    let archive = r.join(".canon/archive/kind=finding");
    let old = records::record_files(&archive)
        .pop()
        .expect("an archived finding");
    std::fs::write(&old, "{").unwrap();
    assert!(cap_subjects(r).is_empty(), "a cap alone does not read it");
    cap_since(r, &now());
    let subjects = cap_subjects(r);
    assert!(
        subjects.len() == 1 && subjects[0].contains("add-login"),
        "{subjects:?}"
    );
    let before = store(r);
    let out = finding(r, CHANGE, 2, 1, &[]);
    assert_eq!(refusal(&out).1, "RECORD_CORRUPT", "{}", text(&out));
    assert_eq!(store(r), before);
}

// ── The ticket spelling `GT-<number>` (0.61.5 `canon-0-61-5-ticket-notation`, `review.ticket-ref.*`) ──

/// A repository whose plan stage reached the cap, so round 4 of either command needs an escalation.
fn at_cap() -> TempDir {
    let dir = repo();
    for round in 1..=3 {
        reviewed(&review(dir.path(), CHANGE, "r1", round, &[]));
    }
    dir
}

/// The `plan.escalation` of the round-4 plan review and the `escalation` of the round-4 finding, both written with `given`.
fn escalations_written_with(repo: &Path, given: &str) -> (Value, Value) {
    let id = reviewed(&review(repo, CHANGE, "r1", 4, &["--escalation", given]));
    let out = finding(repo, CHANGE, 4, 1, &["--escalation", given]);
    assert!(out.status.success(), "{}", text(&out));
    let review = reviews(repo)
        .into_iter()
        .find(|review| review["review_id"] == id.as_str())
        .expect("the round-4 review");
    (
        review["plan"]["escalation"].clone(),
        committed_finding(repo, CHANGE, 4, 1)["escalation"].clone(),
    )
}

fn assert_recorded(repo: &Path, given: &str, recorded: &str) {
    assert_eq!(
        escalations_written_with(repo, given),
        (
            json!({"ref": recorded, "actor": "r1"}),
            json!({"ref": recorded, "actor": "rev-f"})
        ),
        "{given}"
    );
}

/// review.ticket-ref.01: `reviews brief` and `findings create` past the cap take `--escalation GT-1263` and record it.
#[test]
fn review_ticket_ref_01_a_round_past_the_cap_is_written_with_a_gt_ticket_by_both_commands() {
    let dir = at_cap();
    assert_recorded(dir.path(), "GT-1263", "GT-1263");
    assert!(cap_subjects(dir.path()).is_empty());
}

/// review.ticket-ref.02: `gt-1263` is taken by both commands, from an option or an `--input` document, and recorded `GT-1263`.
#[test]
fn review_ticket_ref_02_a_small_gt_ticket_is_recorded_in_capitals() {
    let dir = at_cap();
    let r = dir.path();
    assert_recorded(r, "gt-1263", "GT-1263");
    let doc = format!(
        r#"{{"change":"{CHANGE}","round":4,"seq":2,"severity":"note","actor":"rev-f","summary":"a note","escalation":"gt-7"}}"#
    );
    ok(r, &["findings", "create", "--input", &doc, "--json"]);
    assert_eq!(
        committed_finding(r, CHANGE, 4, 2)["escalation"]["ref"],
        "GT-7"
    );
}

/// review.ticket-ref.03: a memory id, an `https://` address and the older `guillotine#1263` are taken as before.
#[test]
fn review_ticket_ref_03_the_older_escalation_shapes_are_recorded_as_given() {
    for given in [
        "guillotine#1263",
        "MEM-A-1",
        "https://example.com/decision/1",
    ] {
        let dir = at_cap();
        assert_recorded(dir.path(), given, given);
    }
}

/// review.ticket-ref.04: a malformed ticket is refused by both commands with `ESCALATION_SHAPE`, the refusal names
/// `GT-<number>`, and nothing is written.
#[test]
fn review_ticket_ref_04_a_malformed_ticket_escalation_is_refused_and_nothing_is_written() {
    let dir = at_cap();
    let r = dir.path();
    let before = store(r);
    for given in ["GT-", "GT-0", "GT-012", "GT-12x", "GT 1263", "gt-0"] {
        for (out, code) in [
            (
                review(r, CHANGE, "r1", 4, &["--escalation", given]),
                "REVIEW_ARGUMENT_INVALID",
            ),
            (
                finding(r, CHANGE, 4, 1, &["--escalation", given]),
                "FINDING_ARGUMENT_INVALID",
            ),
        ] {
            assert_eq!(
                refusal(&out),
                (
                    Some(2),
                    code.into(),
                    "ESCALATION_SHAPE".into(),
                    "/escalation".into()
                ),
                "{given}: {}",
                text(&out)
            );
            let message = json_of(&out)["error"]["message"].to_string();
            assert!(message.contains("GT-<number>"), "{given}: {message}");
        }
    }
    assert_eq!(store(r), before, "nothing was written");
}

/// review.ticket-ref.09: closing a finding escalated with `guillotine#1263` keeps that reference as written.
#[test]
fn review_ticket_ref_09_closing_a_finding_keeps_an_older_ticket_reference() {
    let dir = at_cap();
    let r = dir.path();
    let out = finding(r, CHANGE, 4, 1, &["--escalation", "guillotine#1263"]);
    assert!(out.status.success(), "{}", text(&out));
    ok(
        r,
        &[
            "findings",
            "close",
            &format!("{CHANGE}_4_1"),
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "works as designed",
        ],
    );
    let closed = committed_finding(r, CHANGE, 4, 1);
    assert_eq!(
        (&closed["disposition"], &closed["escalation"]["ref"]),
        (&json!("rejected"), &json!("guillotine#1263")),
        "{closed}"
    );
}

/// review.ticket-ref.10: `gate check`, `status` and `briefs get` read a repository that holds only older spellings, report no
/// invalid record and rewrite nothing.
#[test]
fn review_ticket_ref_10_records_with_older_spellings_read_without_being_rewritten() {
    let dir = at_cap();
    let r = dir.path();
    let out = finding(r, CHANGE, 4, 1, &["--escalation", "guillotine#1263"]);
    assert!(out.status.success(), "{}", text(&out));
    let bound = format!("{CHANGE}={}", digest(r, CHANGE));
    ok(
        r,
        &[
            "briefs",
            "approve",
            CHANGE,
            "--approver",
            "Ana",
            "--note",
            "Approved.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "guillotine:1263",
            "--as",
            "planner",
            "--actor",
            "plan-1",
            "--digest",
            &bound,
        ],
    );
    let before = store(r);

    assert!(cap_subjects(r).is_empty());
    let invalid: Vec<Value> = violations(r)
        .into_iter()
        .filter(|v| v["class"].as_str().unwrap().starts_with("record-"))
        .collect();
    assert!(invalid.is_empty(), "{invalid:?}");
    ok(r, &["status", "--json"]);
    ok(r, &["briefs", "get", CHANGE, "--body", "--json"]);
    assert_eq!(store(r), before, "no record is rewritten");
}

/// tier.storage.18 (0.61.6 F5, failure path): a review directory that cannot be listed is refused by its cause, and the
/// message names it: `REPO_DENIED` for a review write, a finding that names a review, `gate check` and `query`, and
/// `RETENTION_STORE_DENIED` for `export`. Skipped where the mode does not stop the read (root).
#[cfg(unix)]
#[test]
fn tier_storage_18_a_review_directory_that_cannot_be_listed_is_refused_by_its_cause() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo();
    let r = dir.path();
    let bound = digest(r, CHANGE);
    let first = review_of(r, CHANGE, &bound, "r1", 1, &[]);
    assert!(first.status.success(), "{}", text(&first));
    let reviews = r.join(".canon/ledger/kind=review");
    std::fs::set_permissions(&reviews, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&reviews).is_ok() {
        std::fs::set_permissions(&reviews, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipping: the directory lists despite mode 0000 (running as root)");
        return;
    }
    let refused = [
        (review_of(r, CHANGE, &bound, "r2", 2, &[]), "REPO_DENIED"),
        (finding(r, CHANGE, 1, 1, &[]), "REPO_DENIED"),
        (run(r, &["gate", "check", "--json"]), "REPO_DENIED"),
        (
            run(r, &["query", "--kind", "review", "--json"]),
            "REPO_DENIED",
        ),
        (
            run(r, &["export", "--kind", "review", "--json"]),
            "RETENTION_STORE_DENIED",
        ),
    ];
    std::fs::set_permissions(&reviews, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (out, want) in &refused {
        let error = &json_of(out)["error"];
        assert_eq!(error["code"], *want, "{}", text(out));
        assert!(
            error["message"].as_str().unwrap().contains("kind=review"),
            "{}",
            text(out)
        );
    }
}

/// tier.storage.18 (0.61.6 F5, failure path): `purge` over a ledger directory that cannot be listed is
/// `RETENTION_STORE_DENIED`, naming it. Skipped where the mode does not stop the read (root).
#[cfg(unix)]
#[test]
fn tier_storage_18_purge_over_a_directory_that_cannot_be_listed_is_refused_by_its_cause() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo();
    let r = dir.path();
    std::fs::create_dir_all(r.join(".canon/learn")).unwrap();
    let trajectories = r.join(".canon/ledger/kind=trajectory");
    std::fs::create_dir_all(&trajectories).unwrap();
    std::fs::set_permissions(&trajectories, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&trajectories).is_ok() {
        std::fs::set_permissions(&trajectories, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipping: the directory lists despite mode 0000 (running as root)");
        return;
    }
    let out = run(
        r,
        &[
            "purge",
            "--kind",
            "trajectory",
            "--before",
            "2020-01-01T00:00:00Z",
            "--json",
        ],
    );
    std::fs::set_permissions(&trajectories, std::fs::Permissions::from_mode(0o755)).unwrap();
    let error = &json_of(&out)["error"];
    assert_eq!(error["code"], "RETENTION_STORE_DENIED", "{}", text(&out));
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("kind=trajectory"),
        "{}",
        text(&out)
    );
}

/// tier.storage.18 (0.61.6 F5, failure path): a directory the system fails to list in a way a repeat can pass is
/// `REPO_UNAVAILABLE`, naming it. The failure is the debug build's `CANON_TEST_EIO` seam.
#[cfg(debug_assertions)]
#[test]
fn tier_storage_18_a_directory_the_system_fails_to_list_is_repo_unavailable() {
    let dir = repo();
    let r = dir.path();
    std::fs::create_dir_all(r.join(".canon/archive/kind=review")).unwrap();
    let bound = format!("{CHANGE}={}", digest(r, CHANGE));
    let out = hermetic::canon()
        .args([
            "reviews",
            "brief",
            CHANGE,
            "--as",
            "reviewer",
            "--actor",
            "r1",
            "--session",
            "s-r1",
            "--round",
            "1",
            "--verdict",
            "revise",
            "--digest",
            &bound,
            "--json",
        ])
        .env("CANON_TEST_EIO", "*/.canon/archive/kind=review")
        .current_dir(r)
        .output()
        .expect("spawn canon binary");
    let error = &json_of(&out)["error"];
    assert_eq!(error["code"], "REPO_UNAVAILABLE", "{}", text(&out));
    assert!(
        error["message"].as_str().unwrap().contains("kind=review"),
        "{}",
        text(&out)
    );
}

/// gate.advisory.14 (F3): under advisory mode (0.62) a round past the cap is written by both commands, warns and carries the note; a backward
/// round is refused as ever; after the mode the gate check asks for the escalation.
#[test]
fn gate_advisory_14_a_round_past_the_cap_is_written_and_a_backward_one_is_not() {
    let dir = repo();
    let repo = dir.path();
    advisory::set_mode(repo, 10, 0);
    let passed = json!([{"code": "REVIEW_ROUND_CONFLICT", "reason": "OVER_CAP", "subject": "add-login#code.4"}]);
    let out = finding(repo, CHANGE, 4, 1, &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        json_of(&out)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_CONFLICT",
        "{}",
        text(&out)
    );
    assert_eq!(
        committed_finding(repo, CHANGE, 4, 1)["advisory"]["passed"],
        passed
    );
    let out = review(repo, CHANGE, "rev-a", 4, &[]);
    reviewed(&out);
    assert_eq!(
        json_of(&out)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_CONFLICT",
        "{}",
        text(&out)
    );
    assert_eq!(
        reviews(repo)[0]["advisory"]["passed"][0]["subject"],
        "add-login#plan.4"
    );

    let before = store(repo);
    let out = finding(repo, CHANGE, 3, 1, &[]);
    assert_eq!(refusal(&out).2, "BACKWARD", "{}", text(&out));
    assert_eq!(store(repo), before);

    let capped = |repo: &Path| {
        violations(repo)
            .iter()
            .filter(|v| v["class"] == "review-round-cap")
            .count()
    };
    assert_eq!(capped(repo), 0);
    advisory::set_mode(repo, -1, -10);
    assert_eq!(capped(repo), 2);
}

/// 0.85.5: over-cap rounds record with `REVIEW_ROUND_OVER_CAP` warning, block delegated brief approval
/// (`DELEGATION_REQUIRED` / `REVIEW_ROUND_CAP`), `gate check`, and `subjects move --to shipped`; a direct
/// human brief approval clears plan-stage over-cap violations while code-stage still requires `--escalation`.
#[test]
fn review_round_cap_085_over_cap_writes_block_delegation_and_human_approval_clears_plan_stage() {
    let dir = repo();
    let r = dir.path();
    set_policy(r, &format!("{}{DELEGATION}", policy(r)));
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );

    for round in 1..=3 {
        reviewed(&review(r, CHANGE, "r1", round, &[]));
    }

    // 4th plan review (approve) without `--escalation`: writes with `REVIEW_ROUND_OVER_CAP`.
    edit_brief(r, CHANGE, 4);
    let bound = format!("{CHANGE}={}", digest(r, CHANGE));
    let round4_approve = run(
        r,
        &[
            "reviews",
            "brief",
            CHANGE,
            "--as",
            "reviewer",
            "--actor",
            "r1",
            "--session",
            "s-r1",
            "--round",
            "4",
            "--verdict",
            "approve",
            "--digest",
            &bound,
            "--json",
        ],
    );
    let r4_id = reviewed(&round4_approve);
    assert_eq!(
        json_of(&round4_approve)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_OVER_CAP",
        "{}",
        text(&round4_approve)
    );
    let plan_f4 = finding(r, CHANGE, 4, 1, &["--review", &r4_id]);
    assert!(plan_f4.status.success(), "{}", text(&plan_f4));
    assert_eq!(
        json_of(&plan_f4)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_OVER_CAP",
        "{}",
        text(&plan_f4)
    );

    // Delegated brief approval refuses with DELEGATION_REQUIRED / REVIEW_ROUND_CAP.
    let delegated = run(
        r,
        &[
            "briefs",
            "approve",
            CHANGE,
            "--as",
            "orchestrator",
            "--actor",
            "orch-1",
            "--session",
            "s-orch",
            "--delegated",
            "--json",
        ],
    );
    assert_eq!(
        refusal(&delegated),
        (
            Some(2),
            "DELEGATION_REQUIRED".into(),
            "REVIEW_ROUND_CAP".into(),
            String::new()
        ),
        "{}",
        text(&delegated)
    );
    assert_eq!(cap_subjects(r), ["add-login#plan.4"]);

    // Direct human brief approval clears plan-stage over-cap violations.
    ok(
        r,
        &[
            "briefs",
            "approve",
            CHANGE,
            "--approver",
            "Ana",
            "--note",
            "reviewed round 4 and approved",
        ],
    );
    assert!(
        cap_subjects(r).is_empty(),
        "direct human approval must clear plan-stage review-round-cap: {:?}",
        violations(r)
    );

    // Code-stage over-cap finding still writes with warning and still blocks gate check even after brief approval.
    assert!(finding(r, CHANGE, 1, 1, &[]).status.success());
    let code_f4 = finding(r, CHANGE, 4, 2, &[]);
    assert!(code_f4.status.success(), "{}", text(&code_f4));
    assert_eq!(
        json_of(&code_f4)["meta"]["warnings"][0]["code"],
        "REVIEW_ROUND_OVER_CAP",
        "{}",
        text(&code_f4)
    );
    assert_eq!(cap_subjects(r), ["add-login#code.4"]);
}
