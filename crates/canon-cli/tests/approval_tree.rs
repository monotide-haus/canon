//! 0.37 `canon-0-37-approval-evidence` (#130) through the real binary: an
//! approval records the code tree of its moment (`(code tree <id>)` before the
//! brief digest, outside it), and a chore whose recorded tree is the current
//! code tree asks for no evidence, only its change-level review. The ship
//! guard (`subject move --to shipped`), `canon status` and `canon gate check`
//! share the rule; an approval with no recorded tree keeps the 0.36 rule.
//! The dashboard's leg is `dashboard_briefs.rs` (`gate.approval-tree.03`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use canon_model::{
    Actor, ApprovalRelay, Change, ChangeId, ChangeStatus, Envelope, RecordKind, RoleId, Subject,
    SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{Duration as Span, SecondsFormat, Utc};
use serde_json::Value;
use tempfile::TempDir;

const FEATURE: &str = ".canon/specs/kind=feature/area=shop/cart.feature";
const REQUIRE_REVIEW: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";
const REPORT_A: &str =
    r#"<testsuite><testcase classname="cart" name="shop.cart.01 adds"/></testsuite>"#;
const REPORT_B: &str =
    r#"<testsuite><testcase classname="cart" name="shop.cart.02 counts"/></testsuite>"#;
const BATCH: &str =
    "canon evidence add-all --report junit:a.xml --report junit:b.xml --role implementer";
const CHORE: &str = "---\nkind: chore\n---\n\n# Bump the client\n\n## Intent\n\nBump the client\n\nThe client is two versions behind.\n\n## Category\n\ndependency\n\n## Invariants\n\n- Nothing changes. ==**No behavior changes.**==\n\n## Checks\n\n- The suite runs again. ==**The suite is the check.**==\n\n## Out of scope\n\nNone.\n";
const CHORE_BRIEF: &str = ".canon/changes/bump-client/brief.md";

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ACTOR", "canon")
        .env_remove("CANON_ROLE")
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn ok(repo: &Path, args: &[&str]) -> String {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
}

fn write(repo: &Path, rel: &str, body: &str) {
    let path = repo.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn read(repo: &Path, rel: &str) -> String {
    std::fs::read_to_string(repo.join(rel)).unwrap()
}

fn commit_all(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
}

fn feature() -> String {
    let stamp = "# canon: {\"schema\":1,\"at\":\"2026-10-12T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}";
    let mut text = format!("Feature: shop cart\n  {stamp}\n");
    for n in 1..=2 {
        text.push_str(&format!("\n  {stamp}\n  @subject:demo\n  @shop.cart.0{n}\n  Scenario: Cart behavior {n}\n    When the shopper acts\n    Then it works\n"));
    }
    text
}

fn actor(id: &str, role: &str) -> Actor {
    Actor::new(id, RoleId::parse(role).unwrap())
}

/// A git repo with code, two scenarios of subject `demo` evidenced by the
/// reports `a.xml` and `b.xml` and reviewed, the subject `verifying`, the
/// chore change `bump-client` adopted with an unapproved brief, and the whole
/// thing committed. `generated/**` is not code.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@example.com"]);
    ok(r, &["init", "--repo", ".", "--no-policy"]);
    let config = read(r, "canon.yaml");
    write(
        r,
        "canon.yaml",
        &format!("{config}\ncode:\n  exclude: [\"docs/**\", \"*.md\", \"generated/**\"]\n"),
    );
    policy::put(r, REQUIRE_REVIEW);
    write(r, FEATURE, &feature());
    write(r, "src/lib.rs", "pub fn cart() {}\n");
    write(r, "a.xml", REPORT_A);
    write(r, "b.xml", REPORT_B);
    ok(r, &["inventory", "sync"]);

    let ledger = GitTier::new(r.join(".canon/ledger"));
    let at = Utc::now() - Span::seconds(600);
    for change in ["add-cart", "bump-client"] {
        let envelope = Envelope::new(1, RecordKind::Change, at, actor("importer", "planner"));
        ledger
            .write(&Change::new(
                envelope,
                ChangeId::parse(change).unwrap(),
                "Seeded",
                "why",
                ChangeStatus::InProgress,
            ))
            .unwrap();
    }
    let envelope = Envelope::new(1, RecordKind::Subject, at, actor("canon", "implementer"));
    let subject = Subject::new(
        envelope,
        SubjectId::parse("demo").unwrap(),
        "Demo",
        "s",
        "dev",
        SubjectStatus::Verifying,
        RoleId::parse("implementer").unwrap(),
    )
    .with_change_ids(
        ["add-cart", "bump-client"]
            .iter()
            .map(|c| ChangeId::parse(*c).unwrap())
            .collect(),
    );
    ledger.write(&subject).unwrap();
    let seeded_brief = "## Why\n\nSeeded.\n\nApproved: Journey 2026-10-12 — \"go\"\n";
    write(r, ".canon/changes/add-cart/brief.md", seeded_brief);
    write_approved_change_state(
        r,
        "add-cart",
        seeded_brief,
        chrono::DateTime::parse_from_rfc3339("2026-10-12T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc),
        None,
    );
    write(r, CHORE_BRIEF, CHORE);
    write(r, ".canon/format", "0.58\n");
    commit_all(r, "setup");

    ok(
        r,
        &[
            "evidence",
            "add-all",
            "--report",
            "junit:a.xml",
            "--report",
            "junit:b.xml",
            "--role",
            "implementer",
        ],
    );
    for scenario in ["shop.cart.01", "shop.cart.02"] {
        ok(
            r,
            &[
                "reviews",
                "scenario",
                scenario,
                "--actor",
                "reviewer-2",
                "--session",
                "sess-reviewer-2",
                "--role",
                "reviewer",
                "--original-spec-ref",
                "docs/prd.md",
            ],
        );
    }
    commit_all(r, "baseline");
    dir
}

/// Another change edits the code after the scenarios' evidence: their latest
/// evidence is on an older code tree than the current one.
fn other_change_edits_code(repo: &Path) {
    write(
        repo,
        "src/lib.rs",
        "pub fn cart() { /* another change */ }\n",
    );
    commit_all(repo, "another change");
}

/// The human approves the chore with `canon brief approve`, at least a second
/// after the evidence (an approval's time is to the second).
fn approve(repo: &Path) {
    std::thread::sleep(Duration::from_millis(1100));
    ok(
        repo,
        &[
            "briefs",
            "approve",
            "bump-client",
            "--approver",
            "Journey",
            "--note",
            "go",
        ],
    );
}

/// Write a gen-3 `change_state` `approved` record with `code_tree: None` (0.58b F4).
fn write_approved_change_state(
    repo: &Path,
    change: &str,
    brief_text: &str,
    at: chrono::DateTime<Utc>,
    relay: Option<&ApprovalRelay>,
) {
    let (digest, read) = canon_cli::brief_bind::bind(repo, brief_text).unwrap();
    let ledger = GitTier::new(repo.join(".canon/ledger"));
    let existing = ledger
        .read(&canon_store::tier::TierQuery::kind(RecordKind::ChangeState))
        .map_or_default(|r| r.records);
    let supersedes = existing
        .iter()
        .filter_map(|raw| serde_json::from_value::<canon_model::ChangeState>(raw.0.clone()).ok())
        .filter(|cs| cs.change_id.as_str() == change)
        .max_by_key(|cs| cs.envelope.at)
        .and_then(|cs| cs.envelope.digest);
    let mut env = Envelope::current(
        RecordKind::ChangeState,
        at,
        Actor::new("Journey", RoleId::parse("human").unwrap()),
    );
    env.authority = Some("decision:direct".to_string());
    env.activity = Some(canon_model::RecordActivity::Approval);
    let mut cs = canon_model::ChangeState::new(
        env,
        ChangeId::parse(change).unwrap(),
        canon_model::ChangeDecision::Approved,
        "go",
        Vec::new(),
        "Journey",
    );
    cs.brief_digest = Some(digest);
    cs.brief_read = Some(read);
    cs.words = Some("go".to_string());
    cs.meaning = Some(canon_model::ApprovalMeaning::Approval);
    cs.supersedes = supersedes;
    cs.relay = relay.cloned();
    ledger.write(&cs).unwrap();
}

/// A chore approval written with no recorded code tree (as pre-0.37 approvals).
fn approve_as_before_0_37(repo: &Path) {
    let dt = Utc::now() + Span::seconds(3);
    let at = dt.to_rfc3339_opts(SecondsFormat::Secs, true);
    let approved = format!("{CHORE}\nApproved: Journey {at} — \"go\"\n");
    write(repo, CHORE_BRIEF, &approved);
    write_approved_change_state(repo, "bump-client", &approved, dt, None);
}

fn approval_line(brief: &str) -> String {
    brief
        .lines()
        .find_map(|l| l.strip_prefix("Approved: "))
        .unwrap_or_else(|| panic!("no Approved: line in {brief}"))
        .to_string()
}

fn code_tree_now(repo: &Path) -> String {
    canon_cli::git_rev::code_tree(repo, None)
        .expect("the code tree")
        .tree
}

fn ship(repo: &Path) -> Output {
    canon(repo, &["subjects", "move", "demo", "--to", "shipped"])
}

fn subject_status(repo: &Path) -> String {
    let report: Value =
        serde_json::from_str(&ok(repo, &["query", "--kind", "subject", "--json"])).unwrap();
    report["data"]["records"][0]["status"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The steps `canon status` lists about this subject, from its human form: a
/// step that holds a `<placeholder>` is not a `meta.next` entry in JSON mode.
fn status_steps(repo: &Path) -> Vec<Value> {
    let out = canon(repo, &["status"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let text = text(&out.stdout);
    let Some((_, block)) = text.split_once("\nnext:\n") else {
        return Vec::new();
    };
    let mut steps = Vec::new();
    let mut why = None;
    for line in block.lines() {
        if let Some(reason) = line.strip_prefix("  # ") {
            why = Some(reason.to_string());
        } else if let (Some(command), Some(reason)) = (line.strip_prefix("  "), why.take()) {
            let (actor, command) = command
                .strip_prefix("human: ")
                .map_or(("agent", command), |rest| ("human", rest));
            if reason.starts_with("demo") {
                steps.push(serde_json::json!({"actor": actor, "command": command, "why": reason}));
            }
        }
    }
    steps
}

fn evidence_steps(steps: &[Value]) -> Vec<&Value> {
    steps
        .iter()
        .filter(|s| s["command"].as_str().unwrap().contains("evidence add"))
        .collect()
}

/// The `uncovered-cell` violations `canon gate check` names for subject `demo`.
fn gate_evidence_violations(repo: &Path) -> Vec<String> {
    let out = canon(repo, &["gate", "check", "--json"]);
    let report: Value = serde_json::from_str(&text(&out.stdout)).unwrap_or_else(|e| {
        panic!(
            "gate check --json: {e}: {}{}",
            text(&out.stdout),
            text(&out.stderr)
        )
    });
    report["data"]["violations"]
        .as_array()
        .unwrap_or_else(|| panic!("data.violations[]: {report}"))
        .iter()
        .filter(|v| v["class"] == "uncovered-cell" && v["subject"] == "demo")
        .map(|v| v["message"].as_str().unwrap().to_string())
        .collect()
}

/// The `unreviewed-promotion` violations `canon gate check` names for subject `demo`.
fn gate_review_violations(repo: &Path) -> Vec<String> {
    let out = canon(repo, &["gate", "check", "--json"]);
    let report: Value = serde_json::from_str(&text(&out.stdout)).unwrap();
    report["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["class"] == "unreviewed-promotion" && v["subject"] == "demo")
        .map(|v| v["message"].as_str().unwrap().to_string())
        .collect()
}

fn status_json(repo: &Path) -> Value {
    serde_json::from_str(&ok(repo, &["status", "--json"])).unwrap()
}

/// The `briefs[]` entry of the chore in subject `demo`.
fn chore_entry(status: &Value) -> Value {
    let demo = status["data"]["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "demo")
        .unwrap_or_else(|| panic!("no subject demo: {status}"));
    demo["briefs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["change"] == "bump-client")
        .unwrap_or_else(|| panic!("no brief of bump-client: {demo}"))
        .clone()
}

const REVIEW_CMD: &str = "canon reviews change bump-client";
const GAP_CMD: &str = "evidence add";

/// gate.approval-tree.01: the approval records the code tree of its moment
/// outside the digest; the same approval over the same code writes nothing;
/// approving over other code (uncommitted too) records the new tree.
#[test]
fn gate_approval_tree_01_approving_records_the_code_tree_outside_the_digest_and_again_the_new_one()
{
    let dir = repo();
    let r = dir.path();
    approve(r);
    let brief = read(r, CHORE_BRIEF);
    let line = approval_line(&brief);
    let first = canon_cli::git_rev::code_tree(r, None).unwrap().tree;
    assert_eq!(
        canon_cli::brief::approval_tree(&line),
        Some(first.as_str()),
        "{line}"
    );
    let digest = canon_cli::brief_bind::bind(r, &brief).unwrap().0;
    assert!(
        line.ends_with(&format!("(code tree {first}) (brief {digest})")),
        "the marker sits before the digest: {line}"
    );
    assert!(
        matches!(
            canon_cli::brief::approval_of(&brief),
            canon_cli::brief::Approval::Bound { .. }
        ),
        "{line}"
    );
    // The marker is outside the digest: the brief without it binds the same digest.
    let without = brief.replace(&format!(" (code tree {first})"), "");
    assert_eq!(canon_cli::brief_bind::bind(r, &without).unwrap().0, digest);
    assert!(matches!(
        canon_cli::brief::approval_of(&without),
        canon_cli::brief::Approval::Bound { .. }
    ));

    // The same approval over the same code writes nothing, a second later too.
    std::thread::sleep(Duration::from_millis(1100));
    ok(
        r,
        &[
            "briefs",
            "approve",
            "bump-client",
            "--approver",
            "Journey",
            "--note",
            "go",
        ],
    );
    assert_eq!(
        read(r, CHORE_BRIEF),
        brief,
        "a repeat over the same code writes nothing"
    );

    // Other code, not even committed: the approval records the tree it saw.
    write(
        r,
        "src/lib.rs",
        "pub fn cart() { /* edited, uncommitted */ }\n",
    );
    ok(
        r,
        &[
            "briefs",
            "approve",
            "bump-client",
            "--approver",
            "Journey",
            "--note",
            "go",
        ],
    );
    let again = read(r, CHORE_BRIEF);
    let second = code_tree_now(r);
    assert_ne!(first, second);
    assert_eq!(
        canon_cli::brief::approval_tree(&approval_line(&again)),
        Some(second.as_str()),
        "{again}"
    );
    assert_eq!(
        again.matches("\nApproved: ").count(),
        1,
        "re-approving leaves exactly one line: {again}"
    );
    assert!(canon_cli::brief::approval_of(&again).approved());
}

/// gate.approval-tree.02: no git work tree, or no commit, records no tree and
/// raises no error.
#[test]
fn gate_approval_tree_02_an_approval_without_a_git_work_tree_or_a_commit_records_no_tree() {
    for init_git in [false, true] {
        let dir = TempDir::new().unwrap();
        let r = dir.path();
        if init_git {
            git(r, &["init", "-q", "-b", "main"]);
        }
        ok(r, &["init", "--no-harness"]);
        ok(
            r,
            &[
                "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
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
                "bump-client",
                "--subject",
                "demo",
                "--title",
                "Bump the client",
                "--change-kind",
                "chore",
            ],
        );
        write(r, CHORE_BRIEF, CHORE);
        let out = canon(
            r,
            &[
                "briefs",
                "approve",
                "bump-client",
                "--approver",
                "Journey",
                "--note",
                "go",
            ],
        );
        assert!(
            out.status.success(),
            "git work tree: {init_git}: {}{}",
            text(&out.stdout),
            text(&out.stderr)
        );
        let brief = read(r, CHORE_BRIEF);
        let line = approval_line(&brief);
        assert!(
            !line.contains("(code tree"),
            "git work tree without a commit: {init_git}: {line}"
        );
        assert_eq!(canon_cli::brief::approval_tree(&line), None);
        assert!(
            matches!(
                canon_cli::brief::approval_of(&brief),
                canon_cli::brief::Approval::Bound { .. }
            ),
            "{line}"
        );
    }
}

/// gate.approval-tree.04: the chore is approved over code another change edited after the evidence: the
/// scenarios' evidence is on an older tree, and the chore asks for none of it.
#[test]
fn gate_approval_tree_04_a_chore_over_unchanged_code_asks_for_no_evidence_only_its_change_review() {
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve(r);

    let out = ship(r);
    assert_eq!(
        out.status.code(),
        Some(2),
        "the chore still needs its review: {}",
        text(&out.stderr)
    );
    let err = text(&out.stderr);
    assert!(err.contains(REVIEW_CMD), "{err}");
    assert!(
        !err.contains(GAP_CMD) && !err.contains("shop.cart"),
        "no evidence is asked for, though it is on an older tree: {err}"
    );
    let steps = status_steps(r);
    assert!(
        steps[0]["command"]
            .as_str()
            .unwrap()
            .starts_with("canon reviews change bump-client"),
        "{steps:?}"
    );
    assert!(evidence_steps(&steps).is_empty(), "{steps:?}");

    ok(
        r,
        &[
            "reviews",
            "change",
            "bump-client",
            "--actor",
            "reviewer-3",
            "--session",
            "sess-reviewer-3",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/changes/bump-client/brief.md",
        ],
    );
    let out = ship(r);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(subject_status(r), "shipped");
}

/// gate.approval-tree.05: without the change review the move is refused with
/// exit 2 and the review command leads; a brief edited after the approval needs a new review.
#[test]
fn gate_approval_tree_05_without_the_change_review_the_move_is_refused_with_exit_2_and_the_review_command(
) {
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve(r);

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        err.contains(REVIEW_CMD),
        "the refusal carries the command that records the review: {err}"
    );
    assert!(!err.contains("evidence add"), "{err}");
    let steps = status_steps(r);
    assert!(
        steps[0]["command"]
            .as_str()
            .unwrap()
            .starts_with("canon reviews change bump-client"),
        "{steps:?}"
    );

    // A review of the brief as approved, then the brief is edited and approved again: that review is stale.
    ok(
        r,
        &[
            "reviews",
            "change",
            "bump-client",
            "--actor",
            "reviewer-3",
            "--session",
            "sess-reviewer-3",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/changes/bump-client/brief.md",
        ],
    );
    write(
        r,
        CHORE_BRIEF,
        &read(r, CHORE_BRIEF).replace(
            "The client is two versions behind.",
            "The client is three versions behind.",
        ),
    );
    approve(r);
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        err.contains(REVIEW_CMD) && !err.contains(GAP_CMD),
        "the edited brief needs a new review and still no evidence: {err}"
    );
}

/// gate.approval-tree.14: the quire shape. A chore is approved, reviewed, its
/// code is committed with no evidence, and the same brief is approved again over
/// that code: the approval records the new tree and asks for no evidence, but the
/// review saw the code before and no longer counts.
#[test]
fn gate_approval_tree_14_a_chore_approved_again_over_code_that_came_after_its_review_asks_for_its_review_again(
) {
    let dir = repo();
    let r = dir.path();
    approve(r);
    let review = [
        "reviews",
        "change",
        "bump-client",
        "--actor",
        "reviewer-3",
        "--session",
        "sess-reviewer-3",
        "--role",
        "reviewer",
        "--original-spec-ref",
        ".canon/changes/bump-client/brief.md",
    ];
    ok(r, &review);
    assert_eq!(chore_entry(&status_json(r))["treeUnchanged"], true);
    assert!(
        status_steps(r).iter().all(|s| !s["command"]
            .as_str()
            .unwrap()
            .starts_with("canon reviews change")),
        "a current review of this code: no review is asked for: {:?}",
        status_steps(r)
    );

    write(
        r,
        "src/lib.rs",
        "pub fn cart() { /* the chore's code, after its review */ }\n",
    );
    commit_all(r, "the chore's code");
    let err = text(&ship(r).stderr);
    assert!(
        err.contains(GAP_CMD),
        "before the re-approval the chore's code asks for the evidence: {err}"
    );

    approve(r);
    assert_eq!(
        canon_cli::brief::approval_tree(&approval_line(&read(r, CHORE_BRIEF))),
        Some(code_tree_now(r).as_str())
    );
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        !err.contains(GAP_CMD),
        "the chore asks for no evidence: {err}"
    );
    assert!(
        err.contains(REVIEW_CMD),
        "the review of other code no longer counts: {err}"
    );
    let gate = gate_review_violations(r);
    assert!(
        gate.len() == 1,
        "gate check names the same review: {gate:?}"
    );
    assert!(gate_evidence_violations(r).is_empty());
    let steps = status_steps(r);
    assert!(
        steps[0]["command"]
            .as_str()
            .unwrap()
            .starts_with("canon reviews change bump-client"),
        "{steps:?}"
    );
    assert_eq!(chore_entry(&status_json(r))["treeUnchanged"], true);

    ok(r, &review);
    assert_eq!(chore_entry(&status_json(r))["treeUnchanged"], true);
    assert!(
        status_steps(r).iter().all(|s| !s["command"]
            .as_str()
            .unwrap()
            .starts_with("canon reviews change")),
        "{:?}",
        status_steps(r)
    );
    let out = ship(r);
    assert!(
        out.status.success(),
        "a review of the new code stands: {}",
        text(&out.stderr)
    );
    assert_eq!(subject_status(r), "shipped");
}

/// gate.approval-tree.06: code changed after the approval: the scenarios and
/// one batch command; the command closes the gap.
#[test]
fn gate_approval_tree_06_a_code_change_after_the_approval_asks_for_the_scenarios_with_one_batch_command(
) {
    let dir = repo();
    let r = dir.path();
    approve(r);
    write(
        r,
        "src/lib.rs",
        "pub fn cart() { /* edited after the approval */ }\n",
    );

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        err.contains(GAP_CMD) && err.contains("`shop.cart.01`") && err.contains("`shop.cart.02`"),
        "{err}"
    );
    let hint = err
        .lines()
        .find(|l| l.starts_with("  hint: "))
        .unwrap_or_else(|| panic!("a refusal carries a hint: {err}"));
    assert!(
        hint.contains(&format!("`{BATCH}`")),
        "the hint leads with the batch command: {hint}"
    );
    assert!(
        !err.contains("--scenario"),
        "never a per-scenario loop: {err}"
    );
    let steps = status_steps(r);
    assert_eq!(steps[0]["command"], BATCH, "{steps:?}");

    let words: Vec<&str> = BATCH.split(' ').skip(1).collect();
    ok(r, &words);
    let err = text(&ship(r).stderr);
    assert!(!err.contains(GAP_CMD), "the batch closed the gap: {err}");
    assert!(
        err.contains(REVIEW_CMD),
        "what remains is the chore's review: {err}"
    );
}

/// gate.approval-tree.07: one edited file after the approval brings the
/// requirement back; a change confined to what `code.exclude` drops does not.
#[test]
fn gate_approval_tree_07_one_changed_file_brings_the_requirement_back_and_an_excluded_one_does_not()
{
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve(r);
    write(
        r,
        "src/lib.rs",
        &format!("{}// one more line\n", read(r, "src/lib.rs")),
    );
    let err = text(&ship(r).stderr);
    assert!(
        err.contains(GAP_CMD) && err.contains("`shop.cart.01`") && err.contains("`shop.cart.02`"),
        "one edited file makes the tree differ: {err}"
    );
    let hint = err.lines().find(|l| l.starts_with("  hint: ")).unwrap();
    assert!(hint.contains(&format!("`{BATCH}`")), "{hint}");

    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve(r);
    write(r, "generated/client.rs", "// generated, not code\n");
    write(r, "docs/changes.md", "# Changes\n");
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        err.contains(REVIEW_CMD) && !err.contains(GAP_CMD),
        "files code.exclude drops leave the tree as it was: {err}"
    );
}

/// gate.approval-tree.08: an approval with no recorded tree is judged as in
/// 0.36: over code that changed since the evidence it asks for every scenario,
/// over the evidence's own code tree it asks for none.
#[test]
fn gate_approval_tree_08_an_approval_with_no_recorded_tree_is_judged_as_in_0_36() {
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve_as_before_0_37(r);
    let err = text(&ship(r).stderr);
    assert!(
        err.contains(GAP_CMD) && err.contains("`shop.cart.01`") && err.contains("`shop.cart.02`"),
        "evidence on an older tree is asked for, as 0.36 did: {err}"
    );
    let hint = err.lines().find(|l| l.starts_with("  hint: ")).unwrap();
    assert!(hint.contains(&format!("`{BATCH}`")), "{hint}");

    let dir = repo();
    let r = dir.path();
    approve_as_before_0_37(r);
    write(r, "docs/guide.md", "# Guide\n");
    let err = text(&ship(r).stderr);
    assert!(
        err.contains(REVIEW_CMD) && !err.contains(GAP_CMD),
        "evidence on the current tree needs nothing, as in 0.36: {err}"
    );
}

/// gate.approval-tree.09: lines written before 0.37 (with a digest, relayed
/// or not) are read by status and gate check with no error and no tree.
#[test]
fn gate_approval_tree_09_a_line_from_before_0_37_is_read_with_no_error_and_no_new_information() {
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    let dt = Utc::now() + Span::seconds(3);
    let at = dt.to_rfc3339_opts(SecondsFormat::Secs, true);
    for (idx, relay) in [
        None,
        Some(ApprovalRelay {
            role: "planner".into(),
            actor: "plan-1".into(),
            tool: "ask".into(),
            approver: None,
            answer: None,
        }),
    ]
    .into_iter()
    .enumerate()
    {
        let approved = canon_cli::brief_approve::approved_text(
            CHORE,
            "Journey",
            &at,
            "go",
            relay.as_ref(),
            None,
            None,
            &canon_cli::brief_bind::bind(r, CHORE).unwrap().0,
            &[],
        )
        .unwrap();
        write(r, CHORE_BRIEF, &approved);
        write_approved_change_state(
            r,
            "bump-client",
            &approved,
            dt + Span::seconds(i64::try_from(idx).unwrap()),
            relay.as_ref(),
        );
        assert!(!approval_line(&approved).contains("code tree"));

        let status = status_json(r);
        let entry = chore_entry(&status);
        assert_eq!(entry["status"], "approved", "{entry}");
        assert!(entry.get("treeUnchanged").is_none(), "{entry}");
        assert_eq!(
            entry["relay"]
                .get("role")
                .map(|v| v.as_str().unwrap().to_string()),
            relay.as_ref().map(|x| x.role.clone()),
            "{entry}"
        );
        let human = ok(r, &["status"]);
        assert!(!human.contains("(code tree"), "{human}");

        let gate = canon(r, &["gate", "check", "--json"]);
        let report: Value = serde_json::from_str(&text(&gate.stdout)).unwrap();
        assert_eq!(
            report["data"]["clean"], false,
            "the evidence gap of a 0.36 line stands: {report}"
        );
        assert!(
            gate.status.code() == Some(1) && report["error"]["code"] == "GATE_CHECK_FAILED",
            "{report}"
        );
    }
}

/// gate.approval-tree.10: the move to shipped, status and gate check state
/// the same requirement.
#[test]
fn gate_approval_tree_10_ship_status_and_gate_check_state_the_same_requirement() {
    // Over unchanged code: none of the three asks for evidence; each asks for the review.
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve(r);
    let err = text(&ship(r).stderr);
    assert!(err.contains(REVIEW_CMD) && !err.contains(GAP_CMD), "{err}");
    assert!(
        evidence_steps(&status_steps(r)).is_empty(),
        "{:?}",
        status_steps(r)
    );
    let status = status_json(r);
    let next: Vec<Value> = status["meta"]
        .get("next")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        next.iter()
            .all(|n| n["operation"] != "evidence.add" && n["operation"] != "evidence.add-all"),
        "{status}"
    );
    assert!(
        gate_evidence_violations(r).is_empty(),
        "{:?}",
        gate_evidence_violations(r)
    );
    assert!(
        gate_review_violations(r)
            .iter()
            .any(|m| m.contains("bump-client")),
        "{:?}",
        gate_review_violations(r)
    );

    // After a code change: all three name the same scenarios and the same batch command.
    write(
        r,
        "src/lib.rs",
        "pub fn cart() { /* the chore touched code after all */ }\n",
    );
    let err = text(&ship(r).stderr);
    let violations = gate_evidence_violations(r);
    assert_eq!(violations.len(), 1, "{violations:?}");
    for scenario in ["`shop.cart.01`", "`shop.cart.02`"] {
        assert!(
            err.contains(scenario) && violations[0].contains(scenario),
            "{scenario}: {err} / {violations:?}"
        );
    }
    assert!(
        err.contains(&format!("`{BATCH}`")) && violations[0].contains(&format!("`{BATCH}`")),
        "{err} / {violations:?}"
    );
    let steps = status_steps(r);
    assert_eq!(steps[0]["command"], BATCH, "{steps:?}");
    assert_eq!(evidence_steps(&steps).len(), 1, "{steps:?}");
    assert_batch_step(&status_json(r)["meta"]["next"][0]);
}

/// gate.approval-tree.11: status says why a chore asks for nothing, and says
/// nothing of the kind over changed code.
#[test]
fn gate_approval_tree_11_status_marks_a_chore_over_unchanged_code_and_not_over_changed_code() {
    let dir = repo();
    let r = dir.path();
    other_change_edits_code(r);
    approve(r);
    let entry = chore_entry(&status_json(r));
    assert_eq!(entry["treeUnchanged"], true, "{entry}");
    assert!(
        entry["approval"].as_str().unwrap().contains("(code tree "),
        "the approval line is shown whole: {entry}"
    );

    write(
        r,
        "src/lib.rs",
        "pub fn cart() { /* edited after the approval */ }\n",
    );
    let status = status_json(r);
    assert!(
        chore_entry(&status).get("treeUnchanged").is_none(),
        "{status}"
    );
    assert_batch_step(&status["meta"]["next"][0]);
}

fn assert_batch_step(step: &Value) {
    assert_eq!(step["operation"], "evidence.add-all", "{step}");
    assert_eq!(
        step["arguments"],
        serde_json::json!({"report": ["junit:a.xml", "junit:b.xml"], "role": "implementer"}),
        "{step}"
    );
}

/// One approval computes the code tree of the working files once, and git is asked for the size of no record file
/// (`canon-0-61-6-code-tree-paths`). A `git` in front of the real one on `PATH` writes down every call, and what the size
/// question is fed.
#[cfg(unix)]
#[test]
fn an_approval_reads_the_working_tree_once_and_asks_the_size_of_no_record() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = repo();
    let r = dir.path();
    let listed = Command::new("git")
        .current_dir(r)
        .args(["ls-files", "-s", "--", ".canon/ledger", ".canon/archive"])
        .output()
        .expect("spawn git");
    let records: Vec<String> = text(&listed.stdout)
        .lines()
        .filter_map(|line| line.split(' ').nth(1))
        .map(str::to_string)
        .collect();
    assert!(!records.is_empty(), "the fixture commits records");

    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let bin = TempDir::new().unwrap();
    let (calls, sizes) = (bin.path().join("calls"), bin.path().join("sizes"));
    let shim = bin.path().join("git");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{calls}'\ncase \" $* \" in\n  *' --batch-check=%(objectsize) '*) tee -a '{sizes}' | '{real}' \"$@\" ;;\n  *) exec '{real}' \"$@\" ;;\nesac\n",
        calls = calls.display(),
        sizes = sizes.display(),
        real = real.display(),
    );
    std::fs::write(&shim, script).unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut dirs = vec![bin.path().to_path_buf()];
    dirs.extend(std::env::split_paths(&path));

    std::thread::sleep(Duration::from_millis(1100));
    let out = hermetic::canon()
        .args(["briefs", "approve", "bump-client"])
        .args(["--approver", "Journey", "--note", "go"])
        .env("CANON_ACTOR", "canon")
        .env("PATH", std::env::join_paths(dirs).unwrap())
        .current_dir(r)
        .output()
        .expect("spawn canon");
    assert!(out.status.success(), "{}", text(&out.stderr));

    let calls = std::fs::read_to_string(calls).unwrap();
    let read_into_an_index = calls.lines().filter(|c| c.contains(" add -A ")).count();
    assert_eq!(read_into_an_index, 1, "{calls}");
    assert!(
        !calls
            .lines()
            .any(|c| c.contains(" ls-tree ") && c.contains(" -l ")),
        "{calls}"
    );
    let asked = std::fs::read_to_string(sizes).expect("the sizes of the code files are asked");
    assert!(
        !asked.lines().any(|id| records.iter().any(|r| r == id)),
        "{asked}"
    );
}
