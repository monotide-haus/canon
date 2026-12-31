//! A delegation whose entry says `requires: approver-reading` (0.61.3): the approver's own reading of a brief is enough, against the built
//! `canon` binary. The tests read machine fields (codes, reasons, ids, bytes); the only words they look for are the ones the caller gave.
//!
//! Tests are named by scenario id (`gate_approver_reading_01_…` proves `gate.approver-reading.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(String, Vec<u8>)>;

const WORDS: &str = "Read it. It matches the design.";

/// The entry of the orchestrator that requires `requires`, with `scope` keys after it.
fn entry(requires: &str, scope: &str) -> String {
    format!(
        "\ndelegation:\n  - approver: Ana\n    to: orchestrator\n    acts: [brief-approve]\n    requires: {requires}\n{scope}"
    )
}

fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}");
    }
}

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

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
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

fn digest(repo: &Path, change: &str) -> String {
    json(&ok(repo, &["briefs", "get", change, "--body", "--json"]))["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string()
}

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

/// What a refused call leaves alone: the changes (briefs and `authors.jsonl`), the policy approval and the ledger.
fn state(r: &Path) -> (Files, Vec<u8>, Files) {
    (
        tree(&r.join(".canon/changes")),
        std::fs::read(r.join(".canon/policy.approval.json")).unwrap_or_default(),
        tree(&r.join(".canon/ledger")),
    )
}

fn create_change(r: &Path, change: &str, actor: &str, session: &str) {
    let out = run(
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
            actor,
            "--session",
            session,
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    std::fs::write(brief_path(r, change), brief()).unwrap();
    attribute(r, change, actor, session);
}

fn attribute(r: &Path, change: &str, actor: &str, session: &str) {
    ok(
        r,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            actor,
            "--session",
            session,
            "--json",
        ],
    );
}

fn approved_line(r: &Path, change: &str) -> Option<String> {
    std::fs::read_to_string(brief_path(r, change))
        .unwrap()
        .lines()
        .find(|line| line.starts_with("Approved: "))
        .map(str::to_string)
}

fn set_policy(r: &Path, entry: &str) {
    let path = r.join(".canon/policy.yaml");
    let current = std::fs::read_to_string(&path).unwrap();
    let base = current.split("\ndelegation:").next().unwrap().trim_end();
    std::fs::write(&path, format!("{base}\n{entry}")).unwrap();
}

/// A repo with the subject `s` and the change `a`, whose clean brief `a1` wrote in session `s1`, under the policy entry `entry`, approved
/// by a human.
fn repo(entry: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git_seed(r);
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "s", "--domain", "dev", "--title", "S",
        ],
    );
    set_policy(r, entry);
    ok(
        r,
        &["policy", "approve", "--approver", "Ana", "--note", "ok"],
    );
    create_change(r, "a", "a1", "s1");
    dir
}

fn reading() -> TempDir {
    repo(&entry("approver-reading", ""))
}

/// One plan review of `a` by `r3` in its own session; returns the review's id.
fn review(r: &Path, verdict: &str) -> String {
    let bound = format!("a={}", digest(r, "a"));
    let out = ok(
        r,
        &[
            "reviews",
            "brief",
            "a",
            "--as",
            "reviewer",
            "--actor",
            "r3",
            "--session",
            "s-r3",
            "--round",
            "1",
            "--verdict",
            verdict,
            "--digest",
            &bound,
            "--json",
        ],
    );
    json(&out)["data"]["reviewId"].as_str().unwrap().to_string()
}

/// `canon briefs approve a --delegated` as the orchestrator `actor` in `session`, with `note` as `--note`.
fn approve_as(r: &Path, actor: &str, session: &str, note: Option<&str>) -> Output {
    let mut args = vec![
        "briefs",
        "approve",
        "a",
        "--as",
        "orchestrator",
        "--actor",
        actor,
        "--session",
        session,
        "--delegated",
        "--json",
    ];
    if let Some(note) = note {
        args.extend(["--note", note]);
    }
    run(r, &args)
}

fn approve(r: &Path) -> Output {
    approve_as(r, "o2", "s2", Some(WORDS))
}

fn assert_ok(out: &Output) {
    assert!(out.status.success(), "{}", text(out));
}

/// The call is refused with `code` and `reason`, and writes nothing.
fn refused(r: &Path, call: impl Fn(&Path) -> Output, code: &str, reason: &str) {
    let before = state(r);
    let out = call(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(
        (error_of(&out, "code"), error_of(&out, "reason")),
        (code.to_string(), reason.to_string()),
        "{}",
        text(&out)
    );
    assert_eq!(state(r), before, "a refused call writes nothing");
}

fn warnings(doc: &Value, code: &str) -> Vec<String> {
    doc["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|warning| warning["code"] == code)
        .map(|warning| warning["message"].as_str().unwrap().to_string())
        .collect()
}

fn brief_state(r: &Path) -> Value {
    json(&ok(r, &["briefs", "get", "a", "--json"]))["data"].clone()
}

#[test]
fn gate_approver_reading_01_the_value_is_a_valid_entry_that_stands_once_the_policy_is_approved() {
    let dir = reading();
    let r = dir.path();
    let status = json(&run(r, &["status", "--json"]));
    assert_eq!(
        warnings(&status, "DELEGATION_INVALID"),
        Vec::<String>::new()
    );
    let ready = brief_state(r)["delegation"][0].clone();
    assert_eq!(ready["requires"], "approver-reading", "{ready}");
    assert_eq!(ready["ready"], true, "{ready}");

    // An edit after the approval takes the authority away, as for any policy.
    set_policy(r, &entry("approver-reading", "    kinds: [feature]\n"));
    refused(r, approve, "DELEGATION_REQUIRED", "POLICY_UNAPPROVED");
}

#[test]
fn gate_approver_reading_02_an_unknown_value_is_invalid_and_the_message_lists_both() {
    let dir = reading();
    let r = dir.path();
    set_policy(r, &entry("own-reading", ""));
    let status = json(&run(r, &["status", "--json"]));
    let found = warnings(&status, "DELEGATION_INVALID");
    assert_eq!(found.len(), 1, "{status}");
    assert!(
        found[0].contains("clean-plan-review") && found[0].contains("approver-reading"),
        "{found:?}"
    );
    refused(r, approve, "DELEGATION_REQUIRED", "NO_GRANT");
}

#[test]
fn gate_approver_reading_03_one_call_approves_with_no_plan_review_and_evidence_is_then_taken() {
    let dir = reading();
    let r = dir.path();
    ok(
        r,
        &[
            "features",
            "create",
            "--id",
            "shop.cart",
            "--title",
            "Cart",
            "--actor",
            "u",
        ],
    );
    ok(
        r,
        &[
            "scenarios",
            "create",
            "--id",
            "shop.cart.01",
            "--title",
            "It is saved",
            "--subject",
            "s",
            "--case",
            "happy",
            "--change",
            "a",
            "--flow",
            "F1",
            "--actor",
            "u",
        ],
    );
    for step in ["specced", "building"] {
        ok(r, &["subjects", "move", "s", "--to", step]);
    }
    let attest = |r: &Path| {
        run(
            r,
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
                "--json",
            ],
        )
    };
    assert_eq!(error_of(&attest(r), "code"), "BRIEF_APPROVAL_REQUIRED");
    assert_ok(&approve(r));
    assert_eq!(brief_state(r)["state"], "approved");
    assert_ok(&attest(r));
}

#[test]
fn gate_approver_reading_04_a_revise_or_an_open_blocker_warns_and_does_not_stop_the_approval() {
    let clean = reading();
    review(clean.path(), "approve");
    let out = approve(clean.path());
    assert_ok(&out);
    assert_eq!(
        warnings(&json(&out), "BRIEF_APPROVED_OVER_REVIEW"),
        Vec::<String>::new()
    );
    assert_eq!(brief_state(clean.path())["state"], "approved");

    let dir = reading();
    let r = dir.path();
    let id = review(r, "revise");
    ok(
        r,
        &[
            "findings",
            "create",
            "--change",
            "a",
            "--review",
            &id,
            "--severity",
            "blocker",
            "--round",
            "1",
            "--seq",
            "1",
            "--actor",
            "r3",
            "--summary",
            "no failure path",
            "--introduced-unknown",
            "--json",
        ],
    );
    let out = approve(r);
    assert_ok(&out);
    let said = warnings(&json(&out), "BRIEF_APPROVED_OVER_REVIEW");
    assert_eq!(said.len(), 2, "the revise and the finding: {said:?}");
    assert!(said.iter().any(|one| one.contains("a_1_1")), "{said:?}");
    assert_eq!(brief_state(r)["state"], "approved");
    let open = json(&ok(
        r,
        &["findings", "list", "--change", "a", "--open", "--json"],
    ));
    assert_eq!(open["data"]["items"].as_array().unwrap().len(), 1, "{open}");
}

#[test]
fn gate_approver_reading_05_the_next_step_is_the_approval_and_no_plan_review() {
    let dir = reading();
    let r = dir.path();
    let steps = |role: &str| -> Vec<Value> {
        json(&run(r, &["status", "--as", role, "--json"]))["meta"]["next"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    assert!(
        steps("orchestrator").iter().any(|step| {
            step["operation"] == "briefs.get"
                && step["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("canon briefs approve a"))
        }),
        "{:?}",
        steps("orchestrator")
    );
    assert!(
        !steps("reviewer")
            .iter()
            .any(|step| step["operation"] == "briefs.get"),
        "{:?}",
        steps("reviewer")
    );
    let next = brief_state(r)["next"].clone();
    let kinds: Vec<&str> = next
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|step| step["step"].as_str())
        .collect();
    assert!(
        kinds.contains(&"delegate") && !kinds.contains(&"review"),
        "{next}"
    );
}

#[test]
fn gate_approver_reading_06_the_author_a_missing_note_and_a_brief_outside_the_scope_are_refused() {
    let dir = reading();
    let r = dir.path();
    refused(
        r,
        |r| approve_as(r, "a1", "s1", Some(WORDS)),
        "DELEGATION_REQUIRED",
        "SELF_APPROVAL",
    );
    refused(
        r,
        |r| approve_as(r, "o2", "s1", Some(WORDS)),
        "DELEGATION_REQUIRED",
        "SELF_APPROVAL",
    );
    refused(
        r,
        |r| approve_as(r, "o2", "s2", None),
        "APPROVAL_INVALID",
        "",
    );
    refused(
        r,
        |r| approve_as(r, "o2", "s2", Some("  ")),
        "APPROVAL_INVALID",
        "",
    );

    let scoped = repo(&entry("approver-reading", "    kinds: [chore]\n"));
    refused(scoped.path(), approve, "DELEGATION_REQUIRED", "SCOPE_KINDS");

    // Under a clean plan review the words are canon's.
    let reviewed = repo(&entry("clean-plan-review", ""));
    review(reviewed.path(), "approve");
    refused(reviewed.path(), approve, "INPUT_INVALID", "VALIDATOR");
}

#[test]
fn gate_approver_reading_07_the_approval_shows_the_words_and_what_it_rests_on() {
    let dir = reading();
    let r = dir.path();
    let out = approve(r);
    assert_ok(&out);
    let line = approved_line(r, "a").expect("an approval line");
    assert!(
        line.starts_with("Approved: Ana ") && line.contains(WORDS),
        "{line}"
    );
    let shown = brief_state(r)["approval"]["delegation"].clone();
    assert_eq!(json(&out)["data"]["delegation"], shown);
    assert_eq!(shown["requires"], "approver-reading", "{shown}");
    assert_eq!(shown["actor"], "o2", "{shown}");
    assert!(shown.get("reviewId").is_none(), "{shown}");

    // The record alone says the same when the line is gone from the brief.
    let without: String = read(r, "a")
        .lines()
        .filter(|one| !one.starts_with("Approved: "))
        .map(|one| format!("{one}\n"))
        .collect();
    std::fs::write(brief_path(r, "a"), without).unwrap();
    assert_eq!(brief_state(r)["approval"]["delegation"], shown);

    // The same call repairs the line, and then changes nothing.
    assert_ok(&approve(r));
    let before = state(r);
    assert_ok(&approve(r));
    assert_eq!(state(r), before, "the repeat is unchanged");

    let reviewed = repo(&entry("clean-plan-review", ""));
    let p = reviewed.path();
    let id = review(p, "approve");
    assert_ok(&approve_as(p, "o2", "s2", None));
    let shown = brief_state(p)["approval"]["delegation"].clone();
    assert_eq!(shown["requires"], "clean-plan-review", "{shown}");
    assert_eq!(shown["reviewId"], id.as_str(), "{shown}");
}

#[test]
fn gate_approver_reading_08_an_edit_after_the_approval_keeps_it_and_a_new_one_covers_the_text() {
    let dir = reading();
    let r = dir.path();
    assert_ok(&approve(r));
    let edited = read(r, "a").replace("Social sign-in.", "Social sign-in and SSO.");
    std::fs::write(brief_path(r, "a"), edited).unwrap();
    let shown = brief_state(r);
    assert_eq!(shown["state"], "approved", "{shown}");
    assert_eq!(
        shown["changedContract"]["sections"],
        serde_json::json!(["Out of scope"]),
        "{shown}"
    );

    // The planner records the edit, and the approver reads the new text.
    attribute(r, "a", "a1", "s1");
    assert_ok(&approve(r));
    let shown = brief_state(r);
    assert_eq!(shown["state"], "approved", "{shown}");
    assert!(shown.get("changedContract").is_none(), "{shown}");
}
