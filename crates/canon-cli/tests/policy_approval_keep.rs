//! `canon briefs approve` keeps a policy approval of the current policy digest, co-approves a policy that was never approved
//! (0.61 `canon-0-61-policy-approval-keep`, #324) and leaves a changed one to `canon policy approve` (`canon-0-63-1-policy-alone`),
//! against the built `canon` binary: scenarios `format.approvals.03-06`, `.09` and `.10`. The tests
//! read machine values (codes, fields, exit values, bytes, record counts) and the policy clause of the approval line.
//!
//! Tests are named by scenario id (`format_approvals_03_…` proves `format.approvals.03`). The dashboard half of `format.approvals.04`
//! is in `dashboard_briefs.rs`, next to the server it starts.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{Actor, Envelope, RecordKind, RoleId, Subject, SubjectId, SubjectStatus};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use serde_json::Value;
use tempfile::TempDir;

type Files = Vec<(String, Vec<u8>)>;

/// The policy approval file, the record a brief approval must keep, or write when the policy was never approved.
const APPROVAL: &str = ".canon/policy.approval.json";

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

fn run_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    hermetic::canon()
        .args(args)
        .envs(env.iter().copied())
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn run(repo: &Path, args: &[&str]) -> Output {
    run_env(repo, args, &[])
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

/// The line `canon briefs approve` prints for one id, with its policy clause.
fn approve_line(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .find(|line| line.starts_with("canon briefs approve: "))
        .unwrap_or_else(|| panic!("no approval line: {}", text(o)))
        .to_string()
}

fn brief() -> &'static str {
    "# Change\n\n\
## Intent\n\nChange\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie. ==**F1 is the happy path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n"
}

fn brief_path(repo: &Path, change: &str) -> PathBuf {
    repo.join(format!(".canon/changes/{change}/brief.md"))
}

fn digest(repo: &Path, change: &str) -> String {
    json(&ok(repo, &["briefs", "get", change, "--body", "--json"]))["data"]["digest"]
        .as_str()
        .expect("a digest")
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

/// The ledger records of `kind`, wherever their partition puts them.
fn records(repo: &Path, kind: &str) -> usize {
    let marker = format!("/kind={kind}/");
    tree(&repo.join(".canon/ledger"))
        .iter()
        .filter(|(path, _)| {
            path.contains(&marker) && !path.contains("/_staging/") && path.ends_with(".json")
        })
        .count()
}

fn approval(repo: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(repo.join(APPROVAL)).unwrap()).unwrap()
}

fn policy_digest(repo: &Path) -> String {
    canon_cli::policy_approval::policy_digest(
        &std::fs::read(repo.join(".canon/policy.yaml")).unwrap(),
    )
}

/// A git work tree with `canon init` and the subject `s`; `delegation` puts a `brief-approve` delegation to the orchestrator, by
/// `journey`, in the policy.
fn repo(delegation: bool) -> TempDir {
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
    if delegation {
        let path = r.join(".canon/policy.yaml");
        let current = std::fs::read_to_string(&path).unwrap();
        let base = current.split("\ndelegation:").next().unwrap().trim_end();
        std::fs::write(
            &path,
            format!("{base}\n\ndelegation:\n  - approver: journey\n    to: orchestrator\n    acts: [brief-approve]\n    requires: clean-plan-review\n"),
        )
        .unwrap();
    }
    dir
}

/// The change `change`, created and attributed by `a1` in session `s1`, with a clean brief.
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
            "a1",
            "--session",
            "s1",
            "--json",
        ],
    );
    std::fs::write(brief_path(r, change), brief()).unwrap();
    ok(
        r,
        &[
            "briefs",
            "attribute",
            change,
            "--actor",
            "a1",
            "--session",
            "s1",
            "--json",
        ],
    );
}

fn direct(r: &Path, change: &str, by: &str, note: &str, json: bool) -> Output {
    let mut args = vec![
        "briefs",
        "approve",
        change,
        "--approver",
        by,
        "--note",
        note,
    ];
    if json {
        args.push("--json");
    }
    run(r, &args)
}

/// The relayed approval of `change` for `by`, asked in chat (`guillotine:1`), recorded by the planner `plan-1`.
fn relayed(r: &Path, change: &str, by: &str, note: &str) -> Output {
    let shown = format!("{change}={}", digest(r, change));
    run(
        r,
        &[
            "briefs",
            "approve",
            change,
            "--approver",
            by,
            "--note",
            note,
            "--relayed-via",
            "chat",
            "--relay-ref",
            "guillotine:1",
            "--as",
            "planner",
            "--actor",
            "plan-1",
            "--digest",
            &shown,
        ],
    )
}

/// format.approvals.03 (F1): on a policy approved by `journey` for its current digest, a direct approval by `secretariat`, a relayed one
/// and a delegated one each record the brief approval and leave the policy approval byte for byte as it was; the direct and relayed
/// lines carry no policy clause and the delegated one its own; a repeat is `unchanged`; a read-only approval file refuses nothing.
#[test]
fn format_approvals_03_an_approval_of_the_current_policy_digest_is_kept_by_every_brief_approval() {
    let dir = repo(true);
    let r = dir.path();
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "journey",
            "--note",
            "guillotine #1024",
        ],
    );
    for change in ["a", "b", "c"] {
        create_change(r, change);
    }
    let kept = std::fs::read(r.join(APPROVAL)).unwrap();
    assert_eq!(approval(r)["approved_by"], "journey");
    assert_eq!(approval(r)["policy_digest"], policy_digest(r).as_str());

    let out = direct(r, "b", "secretariat", "go", false);
    assert!(out.status.success(), "{}", text(&out));
    let line = approve_line(&out);
    assert!(line.contains("approved by `secretariat`"), "{line}");
    assert!(
        !line.contains("policy"),
        "a kept policy approval is not mentioned: {line}"
    );
    assert_eq!(std::fs::read(r.join(APPROVAL)).unwrap(), kept, "direct");

    let ledger = tree(&r.join(".canon/ledger"));
    let out = direct(r, "b", "secretariat", "go", false);
    assert!(out.status.success(), "{}", text(&out));
    let line = approve_line(&out);
    assert!(line.contains("already approved, unchanged"), "{line}");
    assert!(!line.contains("policy"), "{line}");
    assert_eq!(
        tree(&r.join(".canon/ledger")),
        ledger,
        "a repeat writes nothing"
    );
    assert_eq!(std::fs::read(r.join(APPROVAL)).unwrap(), kept, "repeat");

    let out = relayed(r, "c", "secretariat", "go");
    assert!(out.status.success(), "{}", text(&out));
    let line = approve_line(&out);
    assert!(line.contains("approved by `secretariat`"), "{line}");
    assert!(
        !line.contains("policy"),
        "a kept policy approval is not mentioned: {line}"
    );
    assert_eq!(std::fs::read(r.join(APPROVAL)).unwrap(), kept, "relayed");

    let shown = format!("a={}", digest(r, "a"));
    ok(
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
            "approve",
            "--digest",
            &shown,
            "--json",
        ],
    );
    let out = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "o2",
            "--session",
            "s2",
            "--delegated",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let line = approve_line(&out);
    assert!(
        line.ends_with("; a delegated approval records no policy approval"),
        "{line}"
    );
    assert_eq!(std::fs::read(r.join(APPROVAL)).unwrap(), kept, "delegated");
    for change in ["a", "b", "c"] {
        assert!(
            std::fs::read_to_string(brief_path(r, change))
                .unwrap()
                .contains("\nApproved: "),
            "{change} is approved"
        );
    }

    let file = r.join(APPROVAL);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    let out = direct(r, "b", "secretariat", "go again", true);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(json(&out)["data"]["policyApproved"], true, "{}", text(&out));
    assert_eq!(std::fs::read(&file).unwrap(), kept, "read-only");
}

/// format.approvals.04 (F1, failure path): an approval file that is not JSON, and one that breaks its schema, refuse a single-id direct
/// `briefs approve` with `POLICY_APPROVAL_CORRUPT`, exit 2, every time, writing nothing: the message names the file and there is no
/// `field` (the file is no input of the call); a call with several ids reports it for each, with the restore hint in every entry.
#[test]
fn format_approvals_04_an_approval_file_that_does_not_read_refuses_the_brief_approval_and_writes_nothing(
) {
    let dir = repo(false);
    let r = dir.path();
    ok(
        r,
        &["policy", "approve", "--approver", "journey", "--note", "ok"],
    );
    create_change(r, "b");
    create_change(r, "c");
    let schema_breaking = serde_json::json!({
        "policy_digest": policy_digest(r),
        "approved_at": "2026-12-21T00:00:00Z",
        "note": null
    })
    .to_string();
    for broken in ["{not json", schema_breaking.as_str()] {
        std::fs::write(r.join(APPROVAL), broken).unwrap();
        let state = || {
            (
                std::fs::read(r.join(APPROVAL)).unwrap(),
                std::fs::read(brief_path(r, "b")).unwrap(),
                tree(&r.join(".canon/ledger")),
            )
        };
        let before = state();
        for attempt in ["first", "repeat"] {
            let out = direct(r, "b", "secretariat", "go", true);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{broken} {attempt}: {}",
                text(&out)
            );
            let error = &json(&out)["error"];
            assert_eq!(
                error["code"], "POLICY_APPROVAL_CORRUPT",
                "{broken} {attempt}: {error}"
            );
            assert_names_the_file(error);
            assert_eq!(state(), before, "{broken} {attempt}: nothing is written");
        }
        let out = run(
            r,
            &[
                "briefs",
                "approve",
                "b",
                "c",
                "--approver",
                "secretariat",
                "--note",
                "go",
                "--json",
            ],
        );
        assert_eq!(out.status.code(), Some(2), "{broken}: {}", text(&out));
        let error = &json(&out)["error"];
        assert_eq!(
            error["code"], "POLICY_APPROVAL_CORRUPT",
            "{broken}: {error}"
        );
        let details = error["details"].as_array().expect("one detail per id");
        assert_eq!(details.len(), 2, "{error}");
        for refusal in std::iter::once(error).chain(details) {
            assert_eq!(refusal["code"], "POLICY_APPROVAL_CORRUPT", "{error}");
            assert_names_the_file(refusal);
            assert_restore_hint(refusal);
        }
        assert_eq!(state(), before, "{broken}: nothing is written");
    }
}

/// A refusal over an approval file that does not read names the file in its message and carries no `field`: the file is no part of
/// the call's input (ATIP-0002 1.1).
fn assert_names_the_file(refusal: &Value) {
    assert!(refusal.get("field").is_none(), "{refusal}");
    assert!(
        refusal["message"]
            .as_str()
            .unwrap_or_default()
            .contains(APPROVAL),
        "{refusal}"
    );
}

/// The hint of a refusal over an approval file that does not read: restore it from git, or have a person approve the policy.
fn assert_restore_hint(refusal: &Value) {
    let hint = refusal["hint"]["text"].as_str().unwrap_or_default();
    assert!(
        hint.contains("restore .canon/policy.approval.json from git")
            && hint.contains("canon policy approve"),
        "{refusal}"
    );
}

/// format.approvals.04 (F1, failure path): an approval file that does not read refuses a direct approval ahead of the policy keys held
/// back (a policy that declares `delegation` holds that key while its approval does not read), and a delegated call over it is
/// refused by the same code (0.61.6); neither writes anything.
#[test]
fn format_approvals_04_an_unreadable_approval_comes_before_held_keys_and_before_the_delegation_check(
) {
    let dir = repo(true);
    let r = dir.path();
    ok(
        r,
        &["policy", "approve", "--approver", "journey", "--note", "ok"],
    );
    create_change(r, "a");
    create_change(r, "b");
    let shown = format!("a={}", digest(r, "a"));
    ok(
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
            "approve",
            "--digest",
            &shown,
            "--json",
        ],
    );
    std::fs::write(r.join(APPROVAL), "{not json").unwrap();
    let state = || {
        (
            std::fs::read(r.join(APPROVAL)).unwrap(),
            tree(&r.join(".canon/changes")),
            tree(&r.join(".canon/ledger")),
        )
    };
    let before = state();

    let out = direct(r, "b", "secretariat", "go", true);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let error = &json(&out)["error"];
    assert_eq!(error["code"], "POLICY_APPROVAL_CORRUPT", "{error}");
    assert_names_the_file(error);
    assert_eq!(state(), before, "held keys or not, nothing is written");

    let out = run(
        r,
        &[
            "briefs",
            "approve",
            "a",
            "--as",
            "orchestrator",
            "--actor",
            "o2",
            "--session",
            "s2",
            "--delegated",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let error = &json(&out)["error"];
    assert_eq!(error["code"], "POLICY_APPROVAL_CORRUPT", "{error}");
    assert_names_the_file(error);
    assert_restore_hint(error);
    assert_eq!(state(), before, "a delegated call writes nothing");
}

/// format.approvals.04 (F1, failure path): an approval file this user may not read refuses a single-id direct approval with
/// `POLICY_APPROVAL_DENIED`, exit 2, its hint naming read permission, and nothing is written. Skipped where the mode does not stop the
/// read (root).
#[test]
fn format_approvals_04_an_approval_file_this_user_may_not_read_is_policy_approval_denied() {
    let dir = repo(false);
    let r = dir.path();
    ok(
        r,
        &["policy", "approve", "--approver", "journey", "--note", "ok"],
    );
    create_change(r, "b");
    let file = r.join(APPROVAL);
    let kept = std::fs::read(&file).unwrap();
    let before = (
        std::fs::read(brief_path(r, "b")).unwrap(),
        tree(&r.join(".canon/ledger")),
    );
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        eprintln!("skipping: the approval file reads despite mode 0000 (running as root)");
        return;
    }
    let out = direct(r, "b", "secretariat", "go", true);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let error = &json(&out)["error"];
    assert_eq!(error["code"], "POLICY_APPROVAL_DENIED", "{error}");
    assert_names_the_file(error);
    let hint = error["hint"]["text"].as_str().unwrap_or_default();
    assert!(
        hint.contains("read permission") && !hint.contains("canon policy approve"),
        "{error}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), kept);
    assert_eq!(
        (
            std::fs::read(brief_path(r, "b")).unwrap(),
            tree(&r.join(".canon/ledger")),
        ),
        before,
        "nothing is written"
    );
}

/// Appends a line to the policy, so that its approval covers other bytes than the policy's.
fn change_policy(r: &Path) {
    let policy = r.join(".canon/policy.yaml");
    let mut changed = std::fs::read_to_string(&policy).unwrap();
    changed.push_str("# read again after the first approval\n");
    std::fs::write(&policy, changed).unwrap();
}

/// What the approval line says of a policy that needs an approval of its own.
const WAITS: &str = "; the policy needs its own approval: ";

/// format.approvals.05 (F2): with no approval file a direct approval of the first brief writes it with the brief's approver and prints
/// the policy clause.
#[test]
fn format_approvals_05_a_policy_never_approved_is_approved_with_the_first_brief() {
    let dir = repo(false);
    let r = dir.path();
    create_change(r, "b");
    assert!(!r.join(APPROVAL).exists());

    let out = direct(r, "b", "Ana", "go", false);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        approve_line(&out).ends_with("; policy approval recorded too"),
        "{}",
        text(&out)
    );
    let written = approval(r);
    assert_eq!(written["approved_by"], "Ana", "{written}");
    assert_eq!(written["note"], "go", "{written}");
    assert_eq!(
        written["policy_digest"],
        policy_digest(r).as_str(),
        "{written}"
    );
}

/// format.approvals.09 (F1): after an approved policy changes, a direct approval, a relayed one and one of two briefs at once each
/// approve the brief, leave the policy approval byte for byte and say that the policy needs its own, naming the command in the form the
/// caller can run; in JSON `policyApproved` is false and the answer warns `POLICY_CHANGED_SINCE_APPROVAL`.
#[test]
fn format_approvals_09_a_changed_policy_is_approved_along_with_no_brief() {
    let dir = repo(false);
    let r = dir.path();
    for change in ["a", "b", "c", "d", "e"] {
        create_change(r, change);
    }
    assert!(direct(r, "a", "journey", "yes", false).status.success());
    change_policy(r);
    let kept = std::fs::read(r.join(APPROVAL)).unwrap();

    let out = direct(r, "b", "Ana", "go", false);
    assert!(out.status.success(), "{}", text(&out));
    let line = approve_line(&out);
    assert!(
        line.contains(WAITS) && line.contains("canon policy approve --approver <human> --note"),
        "{line}"
    );
    assert!(!line.contains("--relayed-via"), "{line}");

    let out = relayed(r, "c", "journey", "yes");
    assert!(out.status.success(), "{}", text(&out));
    let line = approve_line(&out);
    assert!(
        line.contains(WAITS) && line.contains("--relayed-via <tool> --relay-ref <source>"),
        "{line}"
    );

    let out = run(
        r,
        &[
            "briefs",
            "approve",
            "d",
            "e",
            "--approver",
            "Ana",
            "--note",
            "go",
            "--json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let answer = json(&out);
    assert_eq!(answer["data"]["policyApproved"], false, "{answer}");
    assert_eq!(
        answer["meta"]["warnings"][0]["code"], "POLICY_CHANGED_SINCE_APPROVAL",
        "{answer}"
    );
    assert_eq!(std::fs::read(r.join(APPROVAL)).unwrap(), kept);
}

/// format.approvals.10 (F1, failure path): the same approval repeated is `unchanged` and still leaves a changed policy, the gate fails
/// over it, and `canon policy approve` is what ends that.
#[test]
fn format_approvals_10_a_repeat_leaves_a_changed_policy_to_canon_policy_approve() {
    let dir = repo(false);
    let r = dir.path();
    create_change(r, "a");
    create_change(r, "b");
    assert!(direct(r, "a", "journey", "yes", false).status.success());
    change_policy(r);
    let kept = std::fs::read(r.join(APPROVAL)).unwrap();
    assert!(direct(r, "b", "Ana", "go", false).status.success());

    let again = direct(r, "b", "Ana", "go", false);
    assert!(again.status.success(), "{}", text(&again));
    let line = approve_line(&again);
    assert!(
        line.contains("already approved, unchanged") && line.contains(WAITS),
        "{line}"
    );
    assert_eq!(std::fs::read(r.join(APPROVAL)).unwrap(), kept);

    let gate = run(r, &["gate", "check", "--json"]);
    assert!(!gate.status.success(), "{}", text(&gate));
    assert!(
        text(&gate).contains("policy changed since approval"),
        "{}",
        text(&gate)
    );
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "journey",
            "--note",
            "read",
        ],
    );
    let gate = run(r, &["gate", "check", "--json"]);
    assert!(
        !text(&gate).contains("policy changed since approval"),
        "{}",
        text(&gate)
    );
}

/// format.approvals.06 (F2, failure path): on an unapproved policy, a crash after the change_state target, and one after the policy
/// target, are reconciled by the next run into one change_state record, one policy approval (one `policy assignment` event) and the
/// `Approved:` line.
#[test]
fn format_approvals_06_a_crash_around_the_policy_target_is_reconciled_into_one_record_of_each() {
    for (target, policy_written) in [("after-target-0", false), ("after-target-1", true)] {
        let dir = repo(false);
        let r = dir.path();
        create_change(r, "b");
        let events = records(r, "preservation_event");
        let crashed = run_env(
            r,
            &[
                "briefs",
                "approve",
                "b",
                "--approver",
                "Ana",
                "--note",
                "go",
                "--json",
            ],
            &[("CANON_TEST_FAIL_OP_AT", target)],
        );
        assert!(!crashed.status.success(), "{target}: {}", text(&crashed));
        assert_eq!(records(r, "change_state"), 1, "{target}");
        assert_eq!(r.join(APPROVAL).exists(), policy_written, "{target}");
        assert!(
            !std::fs::read_to_string(brief_path(r, "b"))
                .unwrap()
                .contains("\nApproved: "),
            "{target}: the crash came before the line"
        );

        let out = direct(r, "b", "Ana", "go", true);
        assert!(out.status.success(), "{target}: {}", text(&out));
        assert_eq!(json(&out)["data"]["policyApproved"], true, "{target}");
        assert_eq!(
            records(r, "change_state"),
            1,
            "{target}: one change_state record"
        );
        assert_eq!(
            records(r, "preservation_event"),
            events + 1,
            "{target}: one policy approval event"
        );
        let written = approval(r);
        assert_eq!(written["approved_by"], "Ana", "{target}: {written}");
        assert_eq!(
            written["policy_digest"],
            policy_digest(r).as_str(),
            "{target}"
        );
        assert!(
            std::fs::read_to_string(brief_path(r, "b"))
                .unwrap()
                .contains("\nApproved: Ana "),
            "{target}: the display line"
        );
    }
}

/// Every place that meets an approval file that does not read, on a `verifying` subject `s` with the change `b`: the refusals
/// of `subjects move`, `briefs approve` and its delegated form as `(code, hint without the command's name)`, then what
/// `gate check` and `policy get` print.
fn met_by_every_reader(r: &Path) -> (Vec<(String, String)>, Vec<String>) {
    let refusal = |out: Output, command: &str| {
        assert_eq!(out.status.code(), Some(2), "{}", text(&out));
        let error = &json(&out)["error"];
        assert_names_the_file(error);
        (
            error["code"].as_str().unwrap().to_string(),
            error["hint"]["text"]
                .as_str()
                .unwrap_or_default()
                .replace(command, "<command>"),
        )
    };
    let refusals = vec![
        refusal(
            run(r, &["subjects", "move", "s", "--to", "shipped", "--json"]),
            "canon subjects move",
        ),
        refusal(
            direct(r, "b", "secretariat", "go", true),
            "canon briefs approve",
        ),
        refusal(
            run(
                r,
                &[
                    "briefs",
                    "approve",
                    "b",
                    "--as",
                    "orchestrator",
                    "--actor",
                    "o2",
                    "--session",
                    "s2",
                    "--delegated",
                    "--json",
                ],
            ),
            "canon briefs approve",
        ),
    ];
    let reports = ["gate check", "policy get"]
        .map(|command| text(&run(r, &command.split(' ').collect::<Vec<_>>())))
        .to_vec();
    (refusals, reports)
}

/// A repository whose policy is approved, with the subject `s` at `verifying` and the change `b`; the approval file's mode is
/// `0000`. `None` where the mode does not stop the read (root).
fn denied_approval() -> Option<TempDir> {
    let dir = repo(true);
    let r = dir.path();
    create_change(r, "b");
    for to in ["specced", "building", "verifying"] {
        ok(r, &["subjects", "move", "s", "--to", to]);
    }
    ok(
        r,
        &["policy", "approve", "--approver", "journey", "--note", "ok"],
    );
    let file = r.join(APPROVAL);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        eprintln!("skipping: the approval file reads despite mode 0000 (running as root)");
        return None;
    }
    Some(dir)
}

/// format.approvals.07 (0.61.6 F4): with read permission restored the command uses the approval already there, byte for byte.
#[test]
fn format_approvals_07_with_read_permission_restored_the_approval_on_file_is_used() {
    let Some(dir) = denied_approval() else {
        return;
    };
    let r = dir.path();
    let file = r.join(APPROVAL);
    let refused = direct(r, "b", "secretariat", "go", true);
    assert_eq!(json(&refused)["error"]["code"], "POLICY_APPROVAL_DENIED");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let kept = std::fs::read(&file).unwrap();
    let out = direct(r, "b", "secretariat", "go", true);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(std::fs::read(&file).unwrap(), kept);
}

/// format.approvals.08 (0.61.6 F4, failure path): for an unreadable file `subjects move`, `briefs approve` and its delegated
/// form give one code and hint, and neither they nor `gate check` and `policy get` advise a new approval.
#[test]
fn format_approvals_08_an_unreadable_file_is_answered_alike_and_no_reader_advises_a_new_approval() {
    let Some(dir) = denied_approval() else {
        return;
    };
    let (refusals, reports) = met_by_every_reader(dir.path());
    std::fs::set_permissions(
        dir.path().join(APPROVAL),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    for refusal in &refusals {
        assert_eq!(refusal, &refusals[0]);
    }
    assert_eq!(refusals[0].0, "POLICY_APPROVAL_DENIED");
    assert!(refusals[0].1.contains("read permission"), "{refusals:?}");
    for said in reports.iter().chain([&refusals[0].1]) {
        assert!(said.contains("read permission"), "{said}");
        assert!(!said.contains("canon policy approve"), "{said}");
    }
}

/// format.approvals.08 (0.61.6 F4, failure path): the move out of `shipped` is refused over an unreadable file as the move
/// into it is, and moves nothing.
#[test]
fn format_approvals_08_the_move_out_of_shipped_is_refused_as_the_move_into_it() {
    let Some(dir) = denied_approval() else {
        return;
    };
    let r = dir.path();
    let shipped = Subject::new(
        Envelope::current(
            RecordKind::Subject,
            chrono::Utc::now(),
            Actor::new("canon", RoleId::parse("implementer").unwrap()),
        ),
        SubjectId::parse("t").unwrap(),
        "Seeded",
        "t",
        "dev",
        SubjectStatus::Shipped,
        RoleId::parse("implementer").unwrap(),
    );
    GitTier::new(r.join(".canon/ledger"))
        .write(&shipped)
        .unwrap();
    let before = tree(&r.join(".canon/ledger"));
    let refusal = |args: &[&str]| {
        let out = run(r, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", text(&out));
        let error = json(&out)["error"].clone();
        assert_names_the_file(&error);
        (error["code"].clone(), error["hint"]["text"].clone())
    };
    let into = refusal(&["subjects", "move", "s", "--to", "shipped", "--json"]);
    let out_of = refusal(&[
        "subjects",
        "move",
        "t",
        "--to",
        "verifying",
        "--reason",
        "a gap",
        "--json",
    ]);
    std::fs::set_permissions(r.join(APPROVAL), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(out_of, into);
    assert_eq!(out_of.0, "POLICY_APPROVAL_DENIED");
    assert_eq!(tree(&r.join(".canon/ledger")), before, "nothing moved");
}

/// #398 point 6: a policy file that is no YAML document is approved as before and said, by both ways of approving a
/// policy; a valid policy draws no warning.
#[test]
fn a_policy_that_is_no_document_is_approved_with_a_warning() {
    let warned = |out: &Output| {
        json(out)["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|warning| warning["code"] == "POLICY_UNREADABLE")
    };
    let approve = ["policy", "approve", "--approver", "journey", "--json"];
    let dir = repo(false);
    let r = dir.path();
    assert!(!warned(&ok(r, &approve)));
    std::fs::write(r.join(".canon/policy.yaml"), "spec_coverage: [\n").unwrap();
    assert!(warned(&ok(r, &approve)));
    assert_eq!(approval(r)["policy_digest"], policy_digest(r).as_str());

    create_change(r, "a");
    // a brief's approval approves a policy only while the policy was never approved
    std::fs::remove_file(r.join(APPROVAL)).unwrap();
    std::fs::write(r.join(".canon/policy.yaml"), "advisory: [\n").unwrap();
    let out = direct(r, "a", "journey", "Go.", true);
    assert!(out.status.success(), "{}", text(&out));
    assert!(warned(&out), "{}", text(&out));
}
