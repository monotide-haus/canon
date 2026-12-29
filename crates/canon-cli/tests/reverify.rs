//! Re-verification before shipping (0.22 D2, #72, #77; 0.23 D5), against the
//! built binary: a blocker closed `fixed` and an approved chore each need
//! every evidenced scenario evidenced again before the subject ships. The
//! reviews stay current while verdicts and checks are unchanged, so a
//! chore asks instead for one change-level review of the chore itself. Records carry explicit times so the order is the test's, not the
//! clock's.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::Path;
use std::process::{Command, Output};

use canon_model::{
    Actor, Change, ChangeId, ChangeStatus, Envelope, EvidenceRecord, EvidenceVerdict, Finding,
    FindingSeverity, PinnedSpec, ProjectId, ProvenanceRef, RecordActivity, RecordKind, Review,
    ReviewId, ReviewPins, RoleId, ScenarioId, Sha, SpecDigest, Subject, SubjectId, SubjectStatus,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use tempfile::TempDir;

mod support;

const CANON_YAML: &str = "storage:\n  mode: local\n  attachments: git\n";

const REQUIRE_REVIEW: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n";

/// Makes `repo` a git work tree with one commit, which every revision-bound
/// write needs.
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
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    git_seed(dir.path());
    std::fs::write(dir.path().join("canon.yaml"), CANON_YAML).unwrap();
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    policy::put(dir.path(), REQUIRE_REVIEW);
    dir
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .output()
        .expect("spawn canon binary")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

fn ledger(repo: &Path) -> GitTier {
    GitTier::new(repo.join(".canon/ledger"))
}

fn ago(seconds: i64) -> DateTime<Utc> {
    Utc::now() - Duration::seconds(seconds)
}

fn actor(id: &str, role: &str) -> Actor {
    Actor::new(id, RoleId::parse(role).unwrap())
}

fn seed_subject(repo: &Path, status: SubjectStatus, changes: &[&str], at: DateTime<Utc>) {
    let format_path = repo.join(canon_model::paths::FORMAT_FILE);
    if !format_path.exists() {
        let _ = std::fs::create_dir_all(repo.join(".canon"));
        let _ = std::fs::write(
            &format_path,
            format!("{}\n", canon_model::paths::FORMAT_VERSION),
        );
    }
    let envelope = Envelope::current(RecordKind::Subject, at, actor("canon", "implementer"));
    let subject = Subject::new(
        envelope,
        SubjectId::parse("demo-subject").unwrap(),
        "Seeded",
        "s",
        "dev",
        status,
        RoleId::parse("implementer").unwrap(),
    )
    .with_change_ids(
        changes
            .iter()
            .map(|c| ChangeId::parse(*c).unwrap())
            .collect(),
    );
    ledger(repo).write(&subject).unwrap();
}

fn seed_scenario(repo: &Path, id: &str) {
    seed_scenario_in(repo, "demo", id);
}

/// The scenario lives in `project`'s configured spec root, so the stale-index
/// refresh a reader runs indexes it (and `--project` names a root).
fn seed_scenario_in(repo: &Path, project: &str, id: &str) {
    support::declare_scenario(repo, project, id, Some("demo-subject"));
}

fn seed_change(repo: &Path, id: &str) {
    let envelope = Envelope::current(RecordKind::Change, ago(600), actor("importer", "planner"));
    ledger(repo)
        .write(&Change::new(
            envelope,
            ChangeId::parse(id).unwrap(),
            "Seeded",
            "why",
            ChangeStatus::InProgress,
        ))
        .unwrap();
}

fn seed_evidence(repo: &Path, scenario: &str, at: DateTime<Utc>) {
    let envelope = Envelope::current(RecordKind::Evidence, at, actor("impl-agent", "implementer"))
        .with_activity(RecordActivity::Verification);
    let record = EvidenceRecord::new(
        envelope,
        None,
        Some(ScenarioId::parse(scenario).unwrap()),
        None,
        EvidenceVerdict::Faithful,
    )
    .with_project_id(ProjectId::parse("demo").unwrap());
    ledger(repo).write(&record).unwrap();
}

/// `canon review scenario` for `scenario`: pinned to the evidence and spec as
/// they are now, so newer evidence makes it stale (0.15 D1).
fn review_add(repo: &Path, scenario: &str) {
    let out = run(
        repo,
        &[
            "reviews",
            "scenario",
            scenario,
            "--project",
            "demo",
            "--original-spec-ref",
            "specs/demo.feature",
            "--actor",
            "reviewer-2",
            "--role",
            "reviewer",
            "--session",
            "sess-review",
        ],
    );
    assert!(out.status.success(), "review add: {}", stderr(&out));
}

/// A blocker on `c-demo`: raised at `raised`, and when `fixed` is given,
/// closed `fixed` at that time (a second record of the same natural key).
/// `canon review change`: the chore's change-level review.
fn change_review(repo: &Path, change: &str) -> Output {
    run(
        repo,
        &[
            "reviews",
            "change",
            change,
            "--project",
            "demo",
            "--original-spec-ref",
            ".canon/changes/brief.md",
            "--actor",
            "reviewer-3",
            "--role",
            "reviewer",
            "--session",
            "sess-review",
        ],
    )
}

fn seed_blocker(repo: &Path, raised: DateTime<Utc>, fixed: Option<DateTime<Utc>>) {
    seed_scoped_blocker(repo, raised, fixed, &[]);
}

/// [`seed_blocker`] naming the scenarios the finding is about.
fn seed_scoped_blocker(
    repo: &Path,
    raised: DateTime<Utc>,
    fixed: Option<DateTime<Utc>>,
    scenarios: &[&str],
) {
    let envelope = Envelope::current(RecordKind::Finding, raised, actor("reviewer-2", "reviewer"))
        .with_activity(RecordActivity::FindingRaised);
    let finding = Finding::new(
        envelope,
        ChangeId::parse("c-demo").unwrap(),
        1,
        1,
        FindingSeverity::Blocker,
        "reviewer-2",
        "unbounded subprocess wait",
    )
    .with_scenario_ids(scenarios.iter().map(|id| ScenarioId::parse(*id).unwrap()));
    ledger(repo).write(&finding).unwrap();
    if let Some(at) = fixed {
        let mut closed = finding.fixed_by(Sha::parse("c".repeat(40)).unwrap());
        closed.envelope.at = at;
        closed.envelope.activity = Some(RecordActivity::FindingClosed);
        ledger(repo).write(&closed).unwrap();
    }
}

fn write_brief(repo: &Path, change: &str, text: &str) {
    let dir = repo.join(".canon/changes").join(change);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("brief.md"), text).unwrap();
    if let Some(line) = canon_ingest::markdown::field(text, "Approved:") {
        let at = canon_cli::brief::approved_at(line).unwrap_or_else(Utc::now);
        support::seed_approved_change_state_at(repo, change, text, at);
    }
}

fn feature_brief(repo: &Path) {
    write_brief(
        repo,
        "c-demo",
        "## Why\n\nSeeded.\n\nApproved: Journey 2026-10-12 — \"go\"\n",
    );
}

fn chore_brief(approved: DateTime<Utc>) -> String {
    format!(
        "---\nkind: chore\n---\n\n# Bump the client\n\n## Intent\n\nBump the client\n\nApproved: Journey {} — \"go\"\n",
        approved.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    )
}

fn subject_json(repo: &Path) -> Value {
    let out = run(repo, &["query", "--kind", "subject", "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    serde_json::from_str::<Value>(&stdout(&out)).unwrap()["data"]["records"][0].clone()
}

/// The steps `canon status` lists about this subject, from its human form
/// (`{actor, command, why}`): a step that holds a `<placeholder>` is not a
/// `meta.next` entry in JSON mode, so the printed `next:` block is the full list.
fn status_steps(repo: &Path) -> Vec<Value> {
    let out = run(repo, &["status"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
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
            if reason.starts_with("demo-subject") {
                steps.push(serde_json::json!({"actor": actor, "command": command, "why": reason}));
            }
        }
    }
    steps
}

fn ship(repo: &Path) -> Output {
    run(
        repo,
        &["subjects", "move", "demo-subject", "--to", "shipped"],
    )
}

/// #72: a blocker closed `fixed` keeps the ship refused until the suite
/// is recorded again after the close for every evidenced scenario; the
/// reviews stay current when the verdicts are the same.
#[test]
fn a_fixed_blocker_keeps_blocking_until_the_suite_is_evidenced_again_and_reviewed() {
    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_subject(r, SubjectStatus::Verifying, &["c-demo"], ago(500));
    seed_scenario(r, "world.demo.01");
    seed_scenario(r, "world.demo.02");
    feature_brief(r);
    for scenario in ["world.demo.01", "world.demo.02"] {
        seed_evidence(r, scenario, ago(300));
        review_add(r, scenario);
    }
    seed_blocker(r, ago(200), Some(ago(100)));

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("open-blocker c-demo#1.1"), "{err}");
    assert!(
        err.contains("`world.demo.01`") && err.contains("`world.demo.02`"),
        "{err}"
    );
    assert!(
        err.contains("\n  hint: ") && err.contains("canon evidence add-all"),
        "{err}"
    );
    assert_eq!(subject_json(r)["status"], "verifying");
    let gate = run(r, &["gate", "check"]);
    assert_eq!(
        gate.status.code(),
        Some(1),
        "gate check reports the same: {}",
        stdout(&gate)
    );
    assert!(
        stdout(&gate).contains("open-blocker c-demo#1.1"),
        "{}",
        stdout(&gate)
    );

    // Evidence recorded after the raise but before the close predates the
    // fix and cannot verify it.
    seed_evidence(r, "world.demo.01", ago(150));
    seed_evidence(r, "world.demo.02", ago(150));
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("`world.demo.01`") && stderr(&out).contains("`world.demo.02`"),
        "{}",
        stderr(&out)
    );

    // One scenario evidenced after the close is not enough.
    seed_evidence(r, "world.demo.01", ago(50));
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("(`world.demo.02`)"),
        "only the scenario still without new evidence is named: {}",
        stderr(&out)
    );

    // The rest: the new evidence says the same as the evidence the reviews
    // saw, so the reviews stay current and the subject ships.
    seed_evidence(r, "world.demo.02", ago(30));
    let out = ship(r);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(subject_json(r)["status"], "shipped");
}

/// #72: after a blocker is closed `fixed`, status asks for the batch
/// evidence (never the ship), the same call the refusal names.
#[test]
fn status_names_the_batch_evidence_after_a_blocker_is_closed_fixed() {
    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_subject(r, SubjectStatus::Verifying, &["c-demo"], ago(500));
    seed_scenario(r, "world.demo.01");
    feature_brief(r);
    seed_evidence(r, "world.demo.01", ago(300));
    review_add(r, "world.demo.01");
    seed_blocker(r, ago(200), Some(ago(100)));

    let steps = status_steps(r);
    let first = &steps[0];
    let command = first["command"].as_str().unwrap();
    assert!(
        command.starts_with("canon evidence add-all --project demo"),
        "{first}"
    );
    assert!(
        steps
            .iter()
            .all(|s| !s["command"].as_str().unwrap().contains("--to shipped")),
        "never ship: {steps:?}"
    );
}

/// #77, 0.23 D5: an approved chore on a shipped subject asks for the suite
/// again, then for one change-level review of the chore. Recording the
/// suite again leaves every scenario review current.
#[test]
fn an_approved_chore_on_a_shipped_subject_needs_the_suite_again_then_a_change_review() {
    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_change(r, "bump-client");
    seed_subject(
        r,
        SubjectStatus::Shipped,
        &["c-demo", "bump-client"],
        ago(250),
    );
    seed_scenario(r, "world.demo.01");
    feature_brief(r);
    write_brief(r, "bump-client", &chore_brief(ago(100)));
    seed_evidence(r, "world.demo.01", ago(300));
    review_add(r, "world.demo.01");

    let gate = run(r, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(1), "{}", stdout(&gate));
    assert!(
        stdout(&gate).contains("`bump-client`") && stdout(&gate).contains("evidence add-all"),
        "{}",
        stdout(&gate)
    );
    let steps = status_steps(r);
    assert!(
        steps[0]["command"]
            .as_str()
            .unwrap()
            .starts_with("canon subjects move demo-subject --to verifying --reason"),
        "red shipped subject: reopen first: {steps:?}"
    );

    let out = run(
        r,
        &[
            "subjects",
            "move",
            "demo-subject",
            "--to",
            "verifying",
            "--reason",
            "chore bump-client",
            "--json",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let reopened: Value = serde_json::from_str(&stdout(&out)).unwrap();
    // The evidence step holds placeholders (`<unit>`, `<session>`, `<test command>`), so it is a
    // `next:` line of the human form and no `meta.next` entry.
    let next = reopened["meta"]
        .get("next")
        .map_or_default(|n| n.as_array().unwrap().clone());
    assert!(
        next.iter().all(|s| s["operation"] != "evidence.add"
            && s["operation"] != "evidence.add-all"
            && s["arguments"]["to"] != "shipped"),
        "not ship: {next:?}"
    );
    let steps = status_steps(r);
    assert!(
        steps[0]["command"]
            .as_str()
            .unwrap()
            .starts_with("canon evidence add-all --project demo"),
        "after the reopen: {steps:?}"
    );
    assert!(
        steps
            .iter()
            .all(|s| !s["command"].as_str().unwrap().contains("--to shipped")),
        "not ship: {steps:?}"
    );

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("`bump-client`") && err.contains("`world.demo.01`"),
        "{err}"
    );
    assert!(
        err.contains("\n  hint: ") && err.contains("evidence add-all"),
        "{err}"
    );
    assert_eq!(subject_json(r)["status"], "verifying");

    // The suite again, same verdict: the scenario review stays current, and
    // what the chore still needs is its own review (that review predates
    // this evidence, so it did not look at the chore's result).
    seed_evidence(r, "world.demo.01", ago(0));
    let out = ship(r);
    assert_eq!(
        out.status.code(),
        Some(2),
        "the chore has no review yet: {}",
        stderr(&out)
    );
    let err = stderr(&out);
    assert!(
        err.contains("`bump-client`") && !err.contains("unreviewed-promotion world.demo.01"),
        "{err}"
    );
    let next = status_steps(r);
    assert!(
        next[0]["command"]
            .as_str()
            .unwrap()
            .starts_with("canon reviews change bump-client"),
        "the change review follows: {next:?}"
    );

    let out = change_review(r, "bump-client");
    assert!(out.status.success(), "change review: {}", stderr(&out));
    let out = ship(r);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(subject_json(r)["status"], "shipped");
    let gate = run(r, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(0), "{}", stdout(&gate));
}

/// A chore reviewed scenario by scenario after its evidence, as 0.22
/// required, needs no change-level review: a repo upgraded with such a chore
/// shipped stays green.
#[test]
fn a_chore_reviewed_scenario_by_scenario_after_its_evidence_needs_no_change_review() {
    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_change(r, "bump-client");
    seed_subject(
        r,
        SubjectStatus::Verifying,
        &["c-demo", "bump-client"],
        ago(250),
    );
    seed_scenario(r, "world.demo.01");
    feature_brief(r);
    write_brief(r, "bump-client", &chore_brief(ago(100)));
    seed_evidence(r, "world.demo.01", ago(50));
    review_add(r, "world.demo.01");

    let out = ship(r);
    assert!(
        out.status.success(),
        "reviewed after the chore's evidence: {}",
        stderr(&out)
    );
    let gate = run(r, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(0), "{}", stdout(&gate));
}

/// 0.23 D5: the chore's review pins its brief. Editing the brief stales it,
/// an unsigned outcome never counts, and `--change` refuses a feature change.
#[test]
fn a_chore_review_goes_stale_when_the_brief_changes_and_a_feature_change_is_refused() {
    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_change(r, "bump-client");
    seed_subject(
        r,
        SubjectStatus::Verifying,
        &["c-demo", "bump-client"],
        ago(250),
    );
    seed_scenario(r, "world.demo.01");
    feature_brief(r);
    write_brief(r, "bump-client", &chore_brief(ago(100)));
    seed_evidence(r, "world.demo.01", ago(150));
    review_add(r, "world.demo.01");
    // The chore's run, after the scenario review: no reviewer has looked at
    // it per scenario, so the chore's own review is what covers it.
    seed_evidence(r, "world.demo.01", ago(0));

    let refused = change_review(r, "c-demo");
    assert_eq!(refused.status.code(), Some(2), "{}", stderr(&refused));
    let reviews = |r: &Path| {
        std::fs::read_dir(r.join(".canon/ledger/kind=review")).map_or(0, std::iter::Iterator::count)
    };
    let json = run(
        r,
        &[
            "reviews",
            "change",
            "c-demo",
            "--project",
            "demo",
            "--original-spec-ref",
            ".canon/changes/brief.md",
            "--actor",
            "reviewer-3",
            "--role",
            "reviewer",
            "--session",
            "sess-review",
            "--json",
        ],
    );
    assert_eq!(json.status.code(), Some(2));
    assert!(
        stdout(&json).contains("REVIEW_ARGUMENT_INVALID"),
        "{}",
        stdout(&json)
    );
    let before = reviews(r);

    assert!(change_review(r, "bump-client").status.success());
    assert_eq!(reviews(r), before + 1, "a chore gets exactly one review");
    write_brief(
        r,
        "bump-client",
        &format!("{}\nAlso bump the lockfile.\n", chore_brief(ago(100))),
    );
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains("`bump-client`"), "{}", stderr(&out));

    assert!(
        change_review(r, "bump-client").status.success(),
        "reviewing the edited brief again"
    );
    let out = ship(r);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// A chore brief with its contract sections and `invariant`, approved at `approved`; `materials` is outside the contract.
fn sectioned_chore(approved: DateTime<Utc>, invariant: &str, materials: &str) -> String {
    format!(
        "---\nkind: chore\n---\n\n# Bump the client\n\n## Intent\n\nThe client has a security fix.\n\n## Category\n\ndependency\n\n## Invariants\n\n- {invariant}\n\n## Checks\n\n- The suite runs again.\n\n## Out of scope\n\nThe client's other releases.\n\n{materials}Approved: Journey {} — \"go\"\n",
        approved.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    )
}

const KEPT: &str = "Requests stay byte-identical.";
const NOTES: &str = "## Materials\n\n- The release notes of the client.\n\n";

/// A verifying subject whose chore `bump-client` reads as `brief` and asks for its change-level review alone.
fn chore_awaiting_review(r: &Path, brief: &str) {
    seed_change(r, "c-demo");
    seed_change(r, "bump-client");
    seed_subject(
        r,
        SubjectStatus::Verifying,
        &["c-demo", "bump-client"],
        ago(250),
    );
    seed_scenario(r, "world.demo.01");
    feature_brief(r);
    write_brief(r, "bump-client", brief);
    seed_evidence(r, "world.demo.01", ago(150));
    review_add(r, "world.demo.01");
    seed_evidence(r, "world.demo.01", ago(0));
}

fn chore_brief_file(r: &Path) -> std::path::PathBuf {
    r.join(".canon/changes/bump-client/brief.md")
}

/// brief.contract.37 (F2, failure path): a contract edit stops a chore review counting, the refusal names the section, and the
/// restored text restores it.
#[test]
fn brief_contract_37_a_contract_edit_stops_a_chore_review_counting_until_the_text_is_restored() {
    let dir = repo();
    let r = dir.path();
    let reviewed = sectioned_chore(ago(100), KEPT, "");
    chore_awaiting_review(r, &reviewed);
    assert!(change_review(r, "bump-client").status.success());
    let edited = sectioned_chore(ago(90), "Responses stay byte-identical.", "");
    write_brief(r, "bump-client", &edited);
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains("Invariants"), "{}", stderr(&out));

    write_brief(r, "bump-client", &sectioned_chore(ago(80), KEPT, ""));
    let out = ship(r);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// brief.contract.38 (F1): Materials added to a chore brief keep its approval and its review.
#[test]
fn brief_contract_38_materials_added_to_a_chore_brief_keep_its_review() {
    let dir = repo();
    let r = dir.path();
    let at = ago(100);
    chore_awaiting_review(r, &sectioned_chore(at, KEPT, ""));
    assert!(change_review(r, "bump-client").status.success());
    std::fs::write(chore_brief_file(r), sectioned_chore(at, KEPT, NOTES)).unwrap();
    let out = ship(r);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// brief.contract.44 (F4): a 0.61 chore review of a brief whose Materials were edited stands on its committed version, and is
/// unrecoverable while no commit holds it.
#[test]
fn brief_contract_44_a_0_61_chore_review_stands_on_its_committed_brief_after_a_materials_edit() {
    let dir = repo();
    let r = dir.path();
    let at = ago(100);
    let reviewed = sectioned_chore(at, KEPT, "");
    chore_awaiting_review(r, &reviewed);
    let envelope = Envelope::current(RecordKind::Review, ago(60), actor("reviewer-3", "reviewer"))
        .with_activity(RecordActivity::ChangeReview);
    let mut review = Review::for_change(
        envelope,
        ProjectId::parse("demo").unwrap(),
        ChangeId::parse("bump-client").unwrap(),
        "reviewer-3",
        "a".repeat(40),
        ProvenanceRef::OriginalSpecRef(".canon/changes/bump-client/brief.md".into()),
    )
    .with_review_id(ReviewId::new());
    // The 0.61 pin: the whole file without its `Approved:` line.
    review.pins = Some(ReviewPins {
        scenario_digest: SpecDigest::of(
            canon_ingest::markdown::without_field(&reviewed, "Approved:").as_bytes(),
        ),
        scenario_digest_scope: PinnedSpec::Brief,
        checks: Some(Vec::new()),
        evidence: Vec::new(),
    });
    ledger(r).write(&review).unwrap();

    let edited = sectioned_chore(at, KEPT, NOTES);
    std::fs::write(chore_brief_file(r), &edited).unwrap();
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("cannot be recovered"),
        "{}",
        stderr(&out)
    );

    std::fs::write(chore_brief_file(r), &reviewed).unwrap();
    for args in [&["add", "-A"][..], &["commit", "-q", "-m", "reviewed"]] {
        let out = Command::new("git")
            .args(args)
            .current_dir(r)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    }
    std::fs::write(chore_brief_file(r), &edited).unwrap();
    let out = ship(r);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// #77: a chore whose approval is older than the evidence asks for no new
/// evidence (only its change-level review), and a feature change's approval
/// never asks for anything.
#[test]
fn evidence_recorded_after_the_chore_approval_satisfies_it_and_a_feature_approval_never_asks() {
    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_change(r, "bump-client");
    seed_subject(
        r,
        SubjectStatus::Verifying,
        &["c-demo", "bump-client"],
        ago(250),
    );
    seed_scenario(r, "world.demo.01");
    write_brief(
        r,
        "c-demo",
        "## Why\n\nSeeded.\n\nApproved: Journey 2026-10-12 — \"go\"\n",
    );
    write_brief(r, "bump-client", &chore_brief(ago(100)));
    seed_evidence(r, "world.demo.01", ago(150));
    review_add(r, "world.demo.01");
    // The chore's run, after the scenario review: no reviewer has looked at
    // it per scenario, so the chore's own review is what covers it.
    seed_evidence(r, "world.demo.01", ago(0));
    let out = ship(r);
    assert_eq!(
        out.status.code(),
        Some(2),
        "the chore still needs its review: {}",
        stderr(&out)
    );
    assert!(change_review(r, "bump-client").status.success());
    assert!(ship(r).status.success(), "stderr: {}", stderr(&ship(r)));

    let dir = repo();
    let r = dir.path();
    seed_change(r, "c-demo");
    seed_subject(r, SubjectStatus::Verifying, &["c-demo"], ago(250));
    seed_scenario(r, "world.demo.01");
    feature_brief(r);
    seed_evidence(r, "world.demo.01", ago(300));
    review_add(r, "world.demo.01");
    assert!(
        ship(r).status.success(),
        "a feature approval after the evidence asks for no re-run"
    );
}

/// #77: `change new` on a shipped subject names the reopen, in its output
/// and as a `next:` step. The reopen holds a `<why it reopens>` placeholder,
/// so `meta.next` (runnable commands only) does not carry it.
#[test]
fn change_new_on_a_shipped_subject_names_the_reopen() {
    let dir = repo();
    let r = dir.path();
    seed_subject(r, SubjectStatus::Shipped, &[], ago(250));
    let reopen = "canon subjects move demo-subject --to verifying --reason";

    let out = run(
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
            "demo-subject",
            "--change-kind",
            "chore",
            "--title",
            "Bump the client",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(
        stdout(&out).contains("`demo-subject`") && stdout(&out).contains(reopen),
        "{}",
        stdout(&out)
    );

    let out = run(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "bump-again",
            "--subject",
            "demo-subject",
            "--change-kind",
            "chore",
            "--title",
            "Bump again",
            "--json",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    let next = value["meta"]["next"].as_array().unwrap();
    assert!(
        next.iter().all(|s| s["operation"] != "subjects.move"
            || s["arguments"]["id"] != "demo-subject"
            || s["arguments"]["to"] != "verifying"),
        "a step with a placeholder is no entry: {next:?}"
    );
    assert_eq!(next.len(), 2, "{next:?}");
    for (step, id) in next.iter().zip(["bump-client", "bump-again"]) {
        assert_eq!(step["operation"], "briefs.check", "{step}");
        assert_eq!(step["arguments"], serde_json::json!({"id": id}), "{step}");
    }
    assert!(
        next.iter()
            .all(|s| s["x-canon"]["actor"] == "agent" && s.get("why").is_none()),
        "{next:?}"
    );
    // The human form counts it among the steps after the first one.
    let human = stdout(&run(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "bump-third",
            "--subject",
            "demo-subject",
            "--change-kind",
            "chore",
            "--title",
            "Bump third",
        ],
    ));
    assert!(
        human
            .lines()
            .last()
            .unwrap()
            .starts_with("next: canon briefs check bump-client"),
        "{human}"
    );

    // A subject that is not shipped gets no reopen step.
    let dir = repo();
    seed_subject(dir.path(), SubjectStatus::Building, &[], ago(250));
    let out = run(
        dir.path(),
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
            "demo-subject",
            "--change-kind",
            "chore",
            "--title",
            "Bump the client",
            "--json",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(!stdout(&out).contains("--to verifying"), "{}", stdout(&out));
}

/// A subject with two evidenced, reviewed scenarios (A = `world.demo.01`,
/// B = `world.demo.02`), both evidenced 300s ago.
fn two_scenarios(r: &Path) {
    seed_change(r, "c-demo");
    seed_subject(r, SubjectStatus::Verifying, &["c-demo"], ago(500));
    seed_scenario(r, "world.demo.01");
    seed_scenario(r, "world.demo.02");
    feature_brief(r);
    for scenario in ["world.demo.01", "world.demo.02"] {
        seed_evidence(r, scenario, ago(300));
        review_add(r, scenario);
    }
}

/// #87: a blocker naming scenario A is re-verified by fresh evidence for A
/// alone: B's evidence stays older than the close and shipping and `gate
/// check` both clear. Until then the refusal names A only, and its hint is
/// the per-scenario command, not the whole-suite batch.
#[test]
fn gate_check_97_a_fixed_blocker_naming_a_scenario_is_reverified_by_that_scenarios_evidence_alone()
{
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);
    seed_scoped_blocker(r, ago(200), Some(ago(100)), &["world.demo.01"]);

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("(`world.demo.01`)"), "{err}");
    assert!(!err.contains("world.demo.02"), "B is not named: {err}");
    assert!(
        err.contains("--scenario <id>")
            && err.contains("`world.demo.01`")
            && !err.contains("evidence add-all"),
        "the remedy is the per-scenario command: {err}"
    );
    let gate = run(r, &["gate", "check"]);
    assert_eq!(gate.status.code(), Some(1), "{}", stdout(&gate));
    assert!(
        stdout(&gate).contains("(`world.demo.01`)") && !stdout(&gate).contains("world.demo.02"),
        "gate check names A only: {}",
        stdout(&gate)
    );

    let steps = status_steps(r);
    let command = steps[0]["command"].as_str().unwrap();
    assert!(
        command.starts_with("canon evidence add --project demo --scenario world.demo.01 "),
        "{}",
        steps[0]
    );
    assert!(!command.contains("evidence add-all"), "{command}");

    // Evidence for A recorded before the close does not count.
    seed_evidence(r, "world.demo.01", ago(150));
    assert_eq!(ship(r).status.code(), Some(2));

    // Evidence for A after the close is enough; B's is still 300s old.
    seed_evidence(r, "world.demo.01", ago(50));
    let out = ship(r);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(subject_json(r)["status"], "shipped");
}

/// #87: fresh evidence for B does not re-verify a finding about A.
#[test]
fn gate_check_97_evidence_for_another_scenario_does_not_reverify_a_scoped_finding() {
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);
    seed_scoped_blocker(r, ago(200), Some(ago(100)), &["world.demo.01"]);
    seed_evidence(r, "world.demo.02", ago(50));

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("(`world.demo.01`)") && !stderr(&out).contains("world.demo.02"),
        "{}",
        stderr(&out)
    );
}

/// #87: a finding that names no scenario keeps the 0.22 rule: every
/// evidenced scenario needs evidence after the close.
#[test]
fn gate_check_98_a_fixed_blocker_naming_no_scenario_still_asks_every_evidenced_scenario() {
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);
    seed_scoped_blocker(r, ago(200), Some(ago(100)), &[]);
    seed_evidence(r, "world.demo.01", ago(50));

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("(`world.demo.02`)") && stderr(&out).contains("evidence add-all"),
        "{}",
        stderr(&out)
    );
    seed_evidence(r, "world.demo.02", ago(40));
    assert!(ship(r).status.success());
}

/// #87 through the CLI: `finding add --scenario` names the scenario, the
/// close inherits it (it takes no list of its own), and the ship refusal
/// then names that scenario only.
#[test]
fn finding_close_81_inherits_the_scenarios_the_finding_names() {
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);

    let add = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "c-demo",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "reviewer-2",
            "--summary",
            "double click",
            "--scenario",
            "world.demo.01",
            "--scenario",
            "world.demo.01",
            "--promote",
        ],
    );
    assert!(add.status.success(), "stderr: {}", stderr(&add));
    let close = run(
        r,
        &[
            "findings",
            "close",
            "c-demo_1_1",
            "--disposition",
            "fixed",
            "--promote",
        ],
    );
    assert!(close.status.success(), "stderr: {}", stderr(&close));

    let listed = run(r, &["query", "--kind", "finding", "--json"]);
    let records: Value = serde_json::from_str(&stdout(&listed)).unwrap();
    let fixed: Vec<&Value> = records["data"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["disposition"] == "fixed")
        .collect();
    assert_eq!(fixed.len(), 1, "{records}");
    assert_eq!(
        fixed[0]["scenario_ids"],
        serde_json::json!(["world.demo.01"]),
        "named once, inherited by the close: {}",
        fixed[0]
    );

    // The close is newer than every evidence record seeded above.
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("(`world.demo.01`)") && !stderr(&out).contains("world.demo.02"),
        "{}",
        stderr(&out)
    );
    seed_evidence(r, "world.demo.01", Utc::now() + Duration::seconds(5));
    // The close is of 0.68, so the fix also waits for a look, of the scenario it inherited.
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("canon reviews scenario world.demo.01 ")
            && !stderr(&out).contains("world.demo.02"),
        "{}",
        stderr(&out)
    );
    review_add(r, "world.demo.01");
    let out = ship(r);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
}

/// #87: a `--scenario` no scenario record carries is refused with its
/// code, the flag and a hint, and nothing is staged.
#[test]
fn finding_add_33_refuses_a_scenario_id_the_index_does_not_know() {
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);
    let out = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "c-demo",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "r",
            "--summary",
            "s",
            "--scenario",
            "world.demo.99",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    let body: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(body["error"]["code"], "SCENARIO_NOT_FOUND", "{body}");
    assert_eq!(body["error"]["field"], "/scenario", "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("`world.demo.99`"),
        "{body}"
    );
    assert!(body["error"]["hint"]["text"].is_string(), "{body}");
    assert!(
        !r.join(".canon/ledger/_staging/kind=finding").exists()
            || std::fs::read_dir(r.join(".canon/ledger/_staging/kind=finding"))
                .unwrap()
                .next()
                .is_none(),
        "nothing staged"
    );
}

/// #87: `--scenario` is repeatable; the record carries each id once, in
/// the order given, and a finding without the flag carries no field at all.
#[test]
fn finding_add_32_records_the_scenarios_it_names_once_each() {
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);
    let base = [
        "findings",
        "create",
        "--change",
        "c-demo",
        "--round",
        "1",
        "--actor",
        "r",
        "--summary",
        "s",
        "--severity",
        "should-fix",
        "--introduced-unknown",
        "--promote",
    ];
    let named = [
        &base[..],
        &[
            "--seq",
            "1",
            "--scenario",
            "world.demo.02",
            "--scenario",
            "world.demo.01",
            "--scenario",
            "world.demo.02",
        ],
    ]
    .concat();
    let plain = [&base[..], &["--seq", "2"]].concat();
    for args in [named, plain] {
        let out = run(r, &args);
        assert!(out.status.success(), "stderr: {}", stderr(&out));
    }
    let listed = run(r, &["query", "--kind", "finding", "--json"]);
    let records: Value = serde_json::from_str(&stdout(&listed)).unwrap();
    let by_seq = |seq: u64| {
        records["data"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["seq"] == seq)
            .unwrap()
            .clone()
    };
    assert_eq!(
        by_seq(1)["scenario_ids"],
        serde_json::json!(["world.demo.02", "world.demo.01"]),
        "{records}"
    );
    assert!(
        by_seq(2).get("scenario_ids").is_none(),
        "a finding naming none carries no field: {records}"
    );
}

/// #87: a finding naming scenarios in two spec roots gets one runnable
/// command per root, each with its own `--project` and that root's
/// `--scenario` values; recording each clears the gate.
#[test]
fn gate_check_99_a_scoped_refusal_names_a_command_for_each_spec_root() {
    let dir = repo();
    let r = dir.path();
    two_scenarios(r);
    seed_scenario_in(r, "other", "world.other.01");
    seed_scenario_in(r, "other", "world.other.02");
    let seed_other = |scenario: &str, at: DateTime<Utc>| {
        let envelope =
            Envelope::current(RecordKind::Evidence, at, actor("impl-agent", "implementer"))
                .with_activity(RecordActivity::Verification);
        let record = EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("other").unwrap());
        ledger(r).write(&record).unwrap();
    };
    for scenario in ["world.other.01", "world.other.02"] {
        seed_other(scenario, ago(300));
        let out = run(
            r,
            &[
                "reviews",
                "scenario",
                scenario,
                "--project",
                "other",
                "--original-spec-ref",
                "specs/other.feature",
                "--actor",
                "reviewer-2",
                "--role",
                "reviewer",
                "--session",
                "sess-review",
            ],
        );
        assert!(out.status.success(), "review add: {}", stderr(&out));
    }
    seed_scoped_blocker(
        r,
        ago(200),
        Some(ago(100)),
        &["world.demo.01", "world.other.01", "world.other.02"],
    );

    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("`canon evidence add --project demo --scenario <id> --report")
            && err.contains("`world.demo.01`"),
        "{err}"
    );
    assert!(
        err.contains("`canon evidence add --project other --scenario <id> --report")
            && err.contains("`world.other.01`, `world.other.02`"),
        "{err}"
    );
    assert!(
        !err.contains("world.demo.02") && !err.contains("evidence add-all"),
        "{err}"
    );

    // Each root's command clears its own scenarios and no other's.
    seed_evidence(r, "world.demo.01", ago(50));
    let out = ship(r);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(
        !stderr(&out).contains("world.demo.01")
            && stderr(&out).contains("--project other --scenario <id>")
            && stderr(&out).contains("`world.other.01`"),
        "{}",
        stderr(&out)
    );
    seed_other("world.other.01", ago(40));
    assert_eq!(ship(r).status.code(), Some(2));
    seed_other("world.other.02", ago(30));
    let out = ship(r);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
}
