//! Integration tests for `canon-0-58-scenario-lifecycle` (issues #219, #285).
//!
//! Each test is named after its scenario id (`scenario.retire.01..02`,
//! `scenario.supersede.01..02`, `evidence.test-target.01..02`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{
    Actor, Envelope, ProjectId, RecordKind, ScenarioDecision, ScenarioId, ScenarioState,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use serde_json::Value;
use tempfile::TempDir;

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn run_env(repo: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = hermetic::canon();
    cmd.args(args).current_dir(repo);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn canon binary")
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

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn ledger_files(repo: &Path, kind: &str) -> Vec<PathBuf> {
    records::record_files(&repo.join(".canon/ledger").join(format!("kind={kind}")))
}

fn init_repo(policy_yaml: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(
        repo.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\nwrite:\n  promote: auto\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, policy_yaml);
    std::fs::write(
        repo.join(".gitignore"),
        ".canon/progress.db*\n.canon/audit/\n.canon/ledger/kind=scenario/\n.canon/archive/kind=scenario/\n.canon/index/\n.canon/*.lock\n",
    )
    .unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "init"]);
    let approve = run(
        repo,
        &["policy", "approve", "--approver", "Alice", "--json"],
    );
    assert!(approve.status.success(), "{}", text(&approve));
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "approve policy"]);
    dir
}

fn create_scenario(repo: &Path, id: &str, case: &str) {
    let out = run(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            id,
            "--title",
            id,
            "--case",
            case,
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--json",
        ],
    );
    assert!(out.status.success(), "{id}: {}", text(&out));
}

fn write_sealed_scenario_state(
    repo: &Path,
    project: &str,
    scenario: &str,
    state: ScenarioDecision,
    reason: &str,
    superseded_by: &[&str],
) {
    let mut env = Envelope::current(
        RecordKind::ScenarioState,
        Utc::now(),
        Actor::new_unattributed("Alice"),
    )
    .with_authority("decision:direct");
    env.digest = None;
    let rec = ScenarioState::new(
        env,
        ProjectId::parse(project).unwrap(),
        ScenarioId::parse(scenario).unwrap(),
        state,
        reason,
        vec!["https://example.com/pr/1".to_string()],
        "Alice",
        superseded_by
            .iter()
            .map(|s| ScenarioId::parse(*s).unwrap())
            .collect(),
    );
    let mut val = serde_json::to_value(&rec).unwrap();
    canon_store::seal_record(RecordKind::ScenarioState, &mut val).unwrap();
    let sealed: ScenarioState = serde_json::from_value(val).unwrap();
    let tier = GitTier::new(repo.join(".canon/ledger"));
    tier.write(&sealed).unwrap();
}

/// scenario.retire.01 (F1 happy path): retiring a scenario writes a committed `scenario_state`,
/// keeps historical evidence intact, moves evidence out of `dangling` into `retired`, skips closed
/// scenarios in `canon gate check` (including `ArtifactStoreCheck` when a working-tree attachment
/// is deleted), and returns `unchanged: true` on identical repeat.
#[test]
fn scenario_retire_01_commits_state_excludes_from_gate_and_moves_out_of_dangling() {
    let dir = init_repo(
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
    );
    let repo = dir.path();

    create_scenario(repo, "demo.one.01", "happy");
    create_scenario(repo, "demo.one.02", "failure");
    std::fs::write(repo.join("trace.log"), b"legacy-trace").unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenarios"]);

    for (id, with_art) in [("demo.one.01", true), ("demo.one.02", false)] {
        let mut args = vec![
            "evidence",
            "add",
            "--scenario",
            id,
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--json",
        ];
        if with_art {
            args.extend(["--artifact", "trace.log"]);
        }
        let out = run(repo, &args);
        assert!(out.status.success(), "{id}: {}", text(&out));
    }

    // Remove the stored artifact blob so `demo.one.01` relies on the working-tree copy alone.
    let artifacts_dir = repo.join(".canon/artifacts/sha256");
    if artifacts_dir.is_dir() {
        std::fs::remove_dir_all(&artifacts_dir).unwrap();
    }

    // Delete `demo.one.01` from its `.feature` file (leaving only `demo.one.02`).
    let feature_path = repo.join(".canon/specs/kind=feature/area=demo/one.feature");
    let feature_text = std::fs::read_to_string(&feature_path).unwrap();
    let idx02 = feature_text
        .find("@case:failure")
        .expect("demo.one.02 block");
    let header_end = feature_text.find("@case:happy").expect("demo.one.01 block");
    let kept_feature = format!("{}{}", &feature_text[..header_end], &feature_text[idx02..]);
    std::fs::write(&feature_path, kept_feature).unwrap();
    git(repo, &["add", "-A"]);
    git(
        repo,
        &["commit", "-q", "-m", "delete demo.one.01 from feature"],
    );

    // Before retire, `canon query --kind evidence` counts `demo.one.01` as dangling.
    let q_before = json(&run(repo, &["query", "--kind", "evidence", "--json"]));
    assert_eq!(q_before["data"]["dangling"]["count"], 1, "{q_before}");

    // Retire `demo.one.01` intentionally.
    let retire = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "behavior removed by decision",
            "--ref",
            "https://example.com/pr/10",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(retire.status.success(), "{}", text(&retire));
    let retire_json = json(&retire);
    assert_eq!(retire_json["data"]["state"], "retired");
    assert_eq!(retire_json["data"]["scenarioId"], "demo.one.01");
    assert_eq!(retire_json["data"]["recordsKept"]["evidence"], 1);
    assert!(retire_json["data"].get("unchanged").is_none());
    assert_eq!(ledger_files(repo, "scenario_state").len(), 1);

    // Identical repeat is an idempotent no-op (`unchanged: true`).
    let repeat = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "behavior removed by decision",
            "--ref",
            "https://example.com/pr/10",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(repeat.status.success(), "{}", text(&repeat));
    assert_eq!(json(&repeat)["data"]["unchanged"], true);
    assert_eq!(ledger_files(repo, "scenario_state").len(), 1);

    // Commit scenario_state so committed-source reference scans see it.
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "retire demo.one.01"]);

    // Now `dangling.count` is 0 and `retired.count` is 1 in both `query` and `status`.
    let q_after = json(&run(repo, &["query", "--kind", "evidence", "--json"]));
    assert_eq!(q_after["data"]["dangling"]["count"], 0, "{q_after}");
    assert_eq!(
        q_after["data"]["dangling"]["retired"]["count"], 1,
        "{q_after}"
    );
    assert_eq!(
        q_after["data"]["dangling"]["retired"]["byState"]["retired"], 1,
        "{q_after}"
    );

    let st = json(&run(repo, &["status", "--json"]));
    assert_eq!(st["data"]["danglingReferences"]["count"], 0, "{st}");
    assert_eq!(
        st["data"]["danglingReferences"]["retired"]["count"], 1,
        "{st}"
    );

    // Deleting the retired scenario's working-tree-only attachment keeps `canon gate check` clean.
    std::fs::remove_file(repo.join("trace.log")).unwrap();
    let gate = run(repo, &["gate", "check", "--json"]);
    assert!(gate.status.success(), "{}", text(&gate));
    assert_eq!(json(&gate)["data"]["clean"], true);

    // Retiring the last remaining scenario (`demo.one.02`, `@case:failure`) succeeds because the
    // whole surface closes (`remaining_active` is empty), and `canon gate check` stays clean.
    let retire_last = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.02",
            "--reason",
            "surface retired completely",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(retire_last.status.success(), "{}", text(&retire_last));
    let gate2 = run(repo, &["gate", "check", "--json"]);
    assert!(gate2.status.success(), "{}", text(&gate2));
}

/// scenario.retire.02 (F1 failure path): refuses retiring the last failure case of an active
/// surface, retiring unknown scenarios, unrelayed agent roles, conflicting re-retires, reusing a
/// closed id in `scenarios create` / `evidence add`, and ensures `brief_check::flow_scenarios`
/// excludes retired scenarios even while `.feature` lines remain.
#[test]
fn scenario_retire_02_refuses_last_failure_unknown_unrelayed_reuse_and_flow_bypass() {
    let dir = init_repo(
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
    );
    let repo = dir.path();

    create_scenario(repo, "demo.one.01", "happy");
    create_scenario(repo, "demo.one.02", "failure");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenarios"]);

    // 1. Retiring the last `@case:failure` while `demo.one.01` is active refuses.
    let last_fail = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.02",
            "--reason",
            "dropping failure test",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(last_fail.status.code(), Some(2), "{}", text(&last_fail));
    let j = json(&last_fail);
    assert_eq!(j["error"]["code"], "SCENARIO_CONFLICT", "{j}");
    assert_eq!(j["error"]["reason"], "MISSING_REQUIRED_CASE", "{j}");
    assert!(ledger_files(repo, "scenario_state").is_empty());

    // 2. Retiring an unknown scenario refuses with `SCENARIO_NOT_FOUND`.
    let missing = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.99",
            "--reason",
            "not there",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(missing.status.code(), Some(2), "{}", text(&missing));
    assert_eq!(json(&missing)["error"]["code"], "SCENARIO_NOT_FOUND");

    // 3. Agent role without `--relayed-via` refuses with `ACTOR_DENIED`.
    let unrelayed = run_env(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "agent trying alone",
            "--approver",
            "Alice",
            "--json",
        ],
        &[("CANON_ROLE", "implementer")],
    );
    assert_eq!(unrelayed.status.code(), Some(2), "{}", text(&unrelayed));
    assert_eq!(json(&unrelayed)["error"]["code"], "ACTOR_DENIED");

    // 4. Relayed agent succeeds for `demo.one.01`.
    let relayed = run_env(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "human approved removal",
            "--approver",
            "Alice",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "issue:219",
            "--actor",
            "impl-1",
            "--json",
        ],
        &[("CANON_ROLE", "implementer")],
    );
    assert!(relayed.status.success(), "{}", text(&relayed));

    // 5. Conflicting re-retire, `scenarios create`, and `evidence add` on closed id refuse with
    // `SCENARIO_CONFLICT` (`ALREADY_CLOSED`).
    let conflict = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "different reason",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(conflict.status.code(), Some(2), "{}", text(&conflict));
    assert_eq!(json(&conflict)["error"]["code"], "SCENARIO_CONFLICT");
    assert_eq!(json(&conflict)["error"]["reason"], "ALREADY_CLOSED");

    let reuse = run(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "demo.one.01",
            "--title",
            "reused",
            "--case",
            "happy",
            "--json",
        ],
    );
    assert_eq!(reuse.status.code(), Some(2), "{}", text(&reuse));
    assert_eq!(json(&reuse)["error"]["code"], "SCENARIO_CONFLICT");
    assert_eq!(json(&reuse)["error"]["reason"], "ALREADY_CLOSED");

    let ev_closed = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.one.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(ev_closed.status.code(), Some(2), "{}", text(&ev_closed));
    assert_eq!(json(&ev_closed)["error"]["code"], "SCENARIO_CONFLICT");
    assert_eq!(json(&ev_closed)["error"]["reason"], "ALREADY_CLOSED");

    // 6. `brief_check::flow_scenarios` excludes retired scenarios even while `.feature` still
    // contains them (preventing ship-guard bypass).
    let subj = run(
        repo,
        &[
            "subjects",
            "create",
            "--id",
            "demo-subj",
            "--title",
            "Demo",
            "--domain",
            "dev",
            "--owner-role",
            "implementer",
            "--json",
        ],
    );
    assert!(subj.status.success(), "{}", text(&subj));
    let chg = run(
        repo,
        &[
            "changes",
            "create",
            "--id",
            "demo-change",
            "--subject",
            "demo-subj",
            "--title",
            "Demo change",
            "--actor",
            "planner-1",
            "--session",
            "sess-plan",
            "--json",
        ],
    );
    assert!(chg.status.success(), "{}", text(&chg));
    std::fs::write(
        repo.join(".canon/changes/demo-change/brief.md"),
        "---\nkind: feature\ntouches: []\n---\n# Demo change\n\nSource: issue #1.\n\n## Intent\n\nCover demo flow.\n\n## Desired outcome\n\n==**Demo flow works.**==\n\n## User flow\n\n1. F1 User runs demo -> sees result.\n\n## Step detail\n\n### F1 Demo\n\nRun demo.\n\n## Acceptance\n\n- F1 Scenario: happy and failure paths pass.\n\n## Questions and assumptions\n\n- Assumption: single root.\n\n## Out of scope\n\n- None.\n",
    )
    .unwrap();
    let sc_flow = run(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "demo.flow.01",
            "--title",
            "Demo flow failure",
            "--subject",
            "demo-subj",
            "--case",
            "failure",
            "--flow",
            "F1",
            "--change",
            "demo-change",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--json",
        ],
    );
    assert!(sc_flow.status.success(), "{}", text(&sc_flow));

    let flow_before = canon_cli::brief_check::flow_scenarios(
        repo,
        &canon_model::ChangeId::parse("demo-change").unwrap(),
    )
    .unwrap();
    assert_eq!(flow_before.get("F1").map(Vec::len), Some(1));

    // Retire `demo.flow.01` while leaving its `.feature` lines untouched.
    let ret_flow = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.flow.01",
            "--reason",
            "retired flow scenario",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(ret_flow.status.success(), "{}", text(&ret_flow));

    let flow_after = canon_cli::brief_check::flow_scenarios(
        repo,
        &canon_model::ChangeId::parse("demo-change").unwrap(),
    )
    .unwrap();
    assert!(
        flow_after.get("F1").is_none_or(Vec::is_empty),
        "retired scenario must be excluded from flow_scenarios: {flow_after:?}"
    );
}

/// scenario.supersede.01 (F2 happy path): superseding a scenario with validated active
/// replacements records committed lineage, removes old evidence from `dangling`, lists under
/// `canon query --kind scenario_state --status superseded`, and links old and new in `canon trace`.
#[test]
fn scenario_supersede_01_validates_replacements_and_exposes_query_and_trace() {
    let dir = init_repo(
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
    );
    let repo = dir.path();

    create_scenario(repo, "demo.old.01", "happy");
    create_scenario(repo, "demo.old.02", "failure");
    create_scenario(repo, "demo.new.01", "happy");
    create_scenario(repo, "demo.new.02", "failure");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenarios"]);

    for id in ["demo.old.01", "demo.old.02", "demo.new.01", "demo.new.02"] {
        let ev = run(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                id,
                "--class",
                "test-run",
                "--ref",
                "cargo test",
                "--role",
                "implementer",
                "--json",
            ],
        );
        assert!(ev.status.success(), "{id}: {}", text(&ev));
    }

    let sup = run(
        repo,
        &[
            "scenarios",
            "supersede",
            "demo.old.01",
            "--by",
            "demo.new.01",
            "--by",
            "demo.new.02",
            "--reason",
            "recut into demo.new",
            "--ref",
            "https://example.com/pr/285",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(sup.status.success(), "{}", text(&sup));
    let sj = json(&sup);
    assert_eq!(sj["data"]["state"], "superseded");
    assert_eq!(
        sj["data"]["supersededBy"],
        serde_json::json!(["demo.new.01", "demo.new.02"])
    );

    // Superseding a failure scenario with a new failure scenario on the same surface passes.
    create_scenario(repo, "demo.old.03", "failure");
    let ev3 = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.old.03",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert!(ev3.status.success(), "{}", text(&ev3));
    let sup_fail = run(
        repo,
        &[
            "scenarios",
            "supersede",
            "demo.old.02",
            "--by",
            "demo.old.03",
            "--reason",
            "replaced failure scenario on same surface",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(sup_fail.status.success(), "{}", text(&sup_fail));

    git(repo, &["add", "-A"]);
    git(
        repo,
        &["commit", "-q", "-m", "supersede demo.old.01 and 02"],
    );

    // Query `--kind scenario_state --status superseded`.
    let q = json(&run(
        repo,
        &[
            "query",
            "--kind",
            "scenario_state",
            "--status",
            "superseded",
            "--json",
        ],
    ));
    assert_eq!(q["data"]["count"], 2, "{q}");

    // Evidence query reports 0 dangling and 2 superseded in `retired`.
    let qe = json(&run(repo, &["query", "--kind", "evidence", "--json"]));
    assert_eq!(qe["data"]["dangling"]["count"], 0, "{qe}");
    assert_eq!(
        qe["data"]["dangling"]["retired"]["byState"]["superseded"], 2,
        "{qe}"
    );

    // `canon trace` traverses from `demo.old.01` to `demo.new.01` via the `scenario_state` node.
    let tr = run(repo, &["trace", "demo.old.01", "--json"]);
    assert!(tr.status.success(), "{}", text(&tr));
    let tr_text = text(&tr);
    assert!(
        tr_text.contains("demo.new.01"),
        "expected trace of demo.old.01 to include replacement demo.new.01: {tr_text}"
    );

    let gate = run(repo, &["gate", "check", "--json"]);
    assert!(gate.status.success(), "{}", text(&gate));
}

/// scenario.supersede.02 (F2 failure path): refuses self-supersession, undeclared replacement,
/// already-closed replacement, forked `scenario_state`, and supersession cycles.
#[test]
fn scenario_supersede_02_refuses_self_undeclared_closed_forked_and_cycles() {
    let dir = init_repo("lint: {}\n");
    let repo = dir.path();

    create_scenario(repo, "demo.one.01", "happy");
    create_scenario(repo, "demo.one.02", "failure");
    create_scenario(repo, "demo.two.01", "happy");
    create_scenario(repo, "demo.two.02", "failure");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenarios"]);

    // 1. Self-supersession.
    let self_sup = run(
        repo,
        &[
            "scenarios",
            "supersede",
            "demo.one.01",
            "--by",
            "demo.one.01",
            "--reason",
            "self",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(self_sup.status.code(), Some(2));
    assert_eq!(json(&self_sup)["error"]["code"], "SCENARIO_CONFLICT");
    assert_eq!(json(&self_sup)["error"]["reason"], "SELF_SUPERSEDE");

    // 2. Undeclared replacement.
    let undef = run(
        repo,
        &[
            "scenarios",
            "supersede",
            "demo.one.01",
            "--by",
            "demo.missing.01",
            "--reason",
            "missing",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(undef.status.code(), Some(2));
    assert_eq!(json(&undef)["error"]["code"], "SCENARIO_NOT_FOUND");

    // 3. Closed replacement.
    let ret = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.two.01",
            "--reason",
            "retired first",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(ret.status.success(), "{}", text(&ret));
    let closed_rep = run(
        repo,
        &[
            "scenarios",
            "supersede",
            "demo.one.01",
            "--by",
            "demo.two.01",
            "--reason",
            "pointing at retired",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(closed_rep.status.code(), Some(2));
    assert_eq!(json(&closed_rep)["error"]["code"], "SCENARIO_CONFLICT");
    assert_eq!(
        json(&closed_rep)["error"]["reason"],
        "REPLACEMENT_NOT_ACTIVE"
    );

    // 4. Forked `scenario_state` (two conflicting sealed records for `(root, demo.two.01)`).
    write_sealed_scenario_state(
        repo,
        "root",
        "demo.two.01",
        ScenarioDecision::Superseded,
        "competing branch supersede",
        &["demo.one.01"],
    );
    let gate_fork = run(repo, &["gate", "check", "--json"]);
    assert!(!gate_fork.status.success(), "fork must fail gate check");
    let gf = json(&gate_fork);
    assert!(
        gf["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"
                && v["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("conflicting scenario_state")),
        "{gf}"
    );
    let write_fork = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.two.01",
            "--reason",
            "another write",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert_eq!(write_fork.status.code(), Some(2));
    assert_eq!(json(&write_fork)["error"]["code"], "SCENARIO_CONFLICT");
    assert_eq!(json(&write_fork)["error"]["reason"], "FORKED_STATE");

    // 5. Hand-crafted supersession cycle (`demo.cyc.01 -> demo.cyc.02 -> demo.cyc.01`).
    for f in ledger_files(repo, "scenario_state") {
        std::fs::remove_file(f).unwrap();
    }
    write_sealed_scenario_state(
        repo,
        "root",
        "demo.cyc.01",
        ScenarioDecision::Superseded,
        "cycle a",
        &["demo.cyc.02"],
    );
    write_sealed_scenario_state(
        repo,
        "root",
        "demo.cyc.02",
        ScenarioDecision::Superseded,
        "cycle b",
        &["demo.cyc.01"],
    );
    let gate_cycle = run(repo, &["gate", "check", "--json"]);
    assert!(!gate_cycle.status.success(), "cycle must fail gate check");
    let gc = json(&gate_cycle);
    assert!(
        gc["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "malformed-evidence"
                && v["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("supersession cycle")),
        "{gc}"
    );
}

/// evidence.test-target.01 (F3 happy path): auto-extracts `test_file` from JUnit/Cucumber/Swift
/// reports and explicit `--test-file`, records bind-time-verified specific `test_symbol`
/// (skipping short generic names like `"ok"` in favor of scenario id), and keeps `canon gate check`
/// clean while intact or after closing the scenario and deleting its test.
#[test]
fn evidence_test_target_01_binds_report_and_explicit_test_file_with_specific_symbol() {
    let dir = init_repo(
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    evidence-stale: off\n    case-missing: { level: error, options: { cases: [failure] } }\n",
    );
    let repo = dir.path();

    create_scenario(repo, "demo.one.01", "happy");
    create_scenario(repo, "demo.one.02", "failure");
    create_scenario(repo, "demo.cuke.01", "happy");
    create_scenario(repo, "demo.cuke.02", "failure");
    create_scenario(repo, "demo.swift.01", "happy");
    create_scenario(repo, "demo.swift.02", "failure");
    std::fs::create_dir_all(repo.join("tests")).unwrap();
    std::fs::write(
        repo.join("tests/nested.spec.ts"),
        "describe('demo.one.01', () => { it('ok', () => expect(1).toBe(1)); });\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("tests/rust_suite.rs"),
        "#[test]\nfn demo_one_02_refuses_bad_input() { assert!(true); }\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("tests/cuke.feature"),
        "@demo.cuke.01\nScenario: demo.cuke.01 cucumber scenario passes\n  Given ok\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("tests/SwiftSuiteTests.swift"),
        "@Test func demo_swift_01_validates_payload() {}\n",
    )
    .unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenarios and tests"]);

    // 1. JUnit with `file="..."` and nested short case name `"ok"`: prefers `demo.one.01`.
    let reports_dir = TempDir::new().unwrap();
    let junit_ts = reports_dir.path().join("ts.xml");
    std::fs::write(
        &junit_ts,
        "<testsuite file=\"tests/nested.spec.ts\"><testcase classname=\"demo.one.01\" name=\"ok\"/></testsuite>",
    )
    .unwrap();
    let add1 = run(
        repo,
        &[
            "evidence",
            "add-all",
            "--report",
            &format!("junit:{}", junit_ts.display()),
            "--ref",
            "bun test",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert!(add1.status.success(), "{}", text(&add1));

    // 2. Explicit `--test-file` for Rust JUnit report omitting `file="..."`.
    let junit_rs = reports_dir.path().join("rs.xml");
    std::fs::write(
        &junit_rs,
        "<testsuite name=\"suite\"><testcase classname=\"my_crate::rust_suite\" name=\"demo_one_02_refuses_bad_input\"/></testsuite>",
    )
    .unwrap();
    let add2 = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.one.02",
            "--report",
            &format!("junit:{}", junit_rs.display()),
            "--test-file",
            "tests/rust_suite.rs",
            "--ref",
            "cargo nextest",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert!(add2.status.success(), "{}", text(&add2));

    // 3. Cucumber JSON auto-extracts `uri` -> `test_file`.
    let cucumber_json = reports_dir.path().join("cuke.json");
    std::fs::write(
        &cucumber_json,
        r#"[{"uri":"tests/cuke.feature","elements":[{"name":"demo.cuke.01 cucumber scenario passes","tags":[{"name":"@demo.cuke.01"}],"steps":[{"result":{"status":"passed"}}]}]}]"#,
    )
    .unwrap();
    let add3 = run(
        repo,
        &[
            "evidence",
            "add-all",
            "--report",
            &format!("cucumber:{}", cucumber_json.display()),
            "--ref",
            "cucumber",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert!(add3.status.success(), "{}", text(&add3));

    // 4. Swift Testing JSON-lines auto-extracts `sourceLocation.filePath` -> `test_file`.
    let swift_jsonl = reports_dir.path().join("swift.jsonl");
    std::fs::write(
        &swift_jsonl,
        concat!(
            r#"{"kind":"test","payload":{"kind":"function","id":"SwiftSuiteTests/demo_swift_01_validates_payload()","name":"demo_swift_01_validates_payload","sourceLocation":{"filePath":"tests/SwiftSuiteTests.swift","line":1}}}"#,
            "\n",
            r#"{"kind":"event","payload":{"kind":"testStarted","testID":"SwiftSuiteTests/demo_swift_01_validates_payload()"}}"#,
            "\n",
            r#"{"kind":"event","payload":{"kind":"testEnded","testID":"SwiftSuiteTests/demo_swift_01_validates_payload()"}}"#,
            "\n"
        ),
    )
    .unwrap();
    let add4 = run(
        repo,
        &[
            "evidence",
            "add-all",
            "--report",
            &format!("swift-testing:{}", swift_jsonl.display()),
            "--ref",
            "swift test",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert!(add4.status.success(), "{}", text(&add4));

    // Add simple evidence for failure companions so gate check passes cleanly.
    for id in ["demo.cuke.02", "demo.swift.02"] {
        let ev = run(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                id,
                "--class",
                "test-run",
                "--ref",
                "test",
                "--role",
                "implementer",
                "--json",
            ],
        );
        assert!(ev.status.success(), "{id}: {}", text(&ev));
    }

    // Inspect recorded `test_file` and `test_symbol` in ledger JSON.
    let mut found_01 = false;
    let mut found_02 = false;
    let mut found_cuke = false;
    let mut found_swift = false;
    for path in ledger_files(repo, "evidence") {
        let body: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        match body["scenario_id"].as_str() {
            Some("demo.one.01") => {
                let att = &body["attachments"][0];
                assert_eq!(att["test_file"], "tests/nested.spec.ts", "{body}");
                assert_eq!(
                    att["test_symbol"], "demo.one.01",
                    "short generic 'ok' must be skipped in favor of scenario id: {body}"
                );
                found_01 = true;
            }
            Some("demo.one.02") => {
                let att = &body["attachments"][0];
                assert_eq!(att["test_file"], "tests/rust_suite.rs", "{body}");
                assert_eq!(
                    att["test_symbol"], "demo_one_02_refuses_bad_input",
                    "{body}"
                );
                found_02 = true;
            }
            Some("demo.cuke.01") => {
                let att = &body["attachments"][0];
                assert_eq!(att["test_file"], "tests/cuke.feature", "{body}");
                assert_eq!(
                    att["test_symbol"], "demo.cuke.01 cucumber scenario passes",
                    "{body}"
                );
                found_cuke = true;
            }
            Some("demo.swift.01") => {
                let att = &body["attachments"][0];
                assert_eq!(att["test_file"], "tests/SwiftSuiteTests.swift", "{body}");
                assert_eq!(
                    att["test_symbol"], "demo_swift_01_validates_payload",
                    "{body}"
                );
                found_swift = true;
            }
            _ => {}
        }
    }
    assert!(found_01 && found_02 && found_cuke && found_swift);

    // Gate is clean while files and symbols exist.
    let gate_ok = run(repo, &["gate", "check", "--json"]);
    assert!(gate_ok.status.success(), "{}", text(&gate_ok));

    // Retiring `demo.one.01` and deleting its test file still leaves `canon gate check` clean.
    let ret = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "retired test",
            "--approver",
            "Alice",
            "--json",
        ],
    );
    assert!(ret.status.success(), "{}", text(&ret));
    std::fs::remove_file(repo.join("tests/nested.spec.ts")).unwrap();
    let gate_after_retire = run(repo, &["gate", "check", "--json"]);
    assert!(
        gate_after_retire.status.success(),
        "{}",
        text(&gate_after_retire)
    );
}

/// evidence.test-target.02 (F3 failure path): deleting or renaming the bound test file or bound
/// test symbol inside a surviving file fails `canon gate check` with `stale-evidence` (even with
/// `evidence-stale: off`), and invalid `--test-file` arguments fail with the expected ATIP codes.
#[test]
fn evidence_test_target_02_fails_gate_on_deleted_file_or_symbol_and_refuses_bad_flag() {
    let dir = init_repo("lint:\n  rules:\n    evidence-stale: off\n");
    let repo = dir.path();

    create_scenario(repo, "demo.one.01", "happy");
    std::fs::create_dir_all(repo.join("tests")).unwrap();
    let test_file = repo.join("tests/auth.rs");
    std::fs::write(
        &test_file,
        "#[test]\nfn demo_one_01_allows_login() { assert!(true); }\n#[test]\nfn unrelated_test() {}\n",
    )
    .unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenario and test"]);

    let reports_dir = TempDir::new().unwrap();
    let junit = reports_dir.path().join("r.xml");
    std::fs::write(
        &junit,
        "<testsuite><testcase classname=\"auth\" name=\"demo_one_01_allows_login\"/></testsuite>",
    )
    .unwrap();

    // 1. `--test-file` without `--report` -> `INPUT_INVALID`.
    let no_rep = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.one.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--test-file",
            "tests/auth.rs",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(no_rep.status.code(), Some(2), "{}", text(&no_rep));
    assert_eq!(json(&no_rep)["error"]["code"], "INPUT_INVALID");

    // 2. `--test-file` outside repo -> `EVIDENCE_BINDING_DENIED`.
    let outside = reports_dir.path().join("outside.rs");
    std::fs::write(&outside, "fn x() {}").unwrap();
    let out_err = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.one.01",
            "--report",
            &format!("junit:{}", junit.display()),
            "--test-file",
            &outside.display().to_string(),
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(out_err.status.code(), Some(2), "{}", text(&out_err));
    assert_eq!(json(&out_err)["error"]["code"], "EVIDENCE_BINDING_DENIED");

    // 3. Missing `--test-file` -> `EVIDENCE_BINDING_NOT_FOUND`.
    let miss_err = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.one.01",
            "--report",
            &format!("junit:{}", junit.display()),
            "--test-file",
            "tests/does_not_exist.rs",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(miss_err.status.code(), Some(2), "{}", text(&miss_err));
    assert_eq!(
        json(&miss_err)["error"]["code"],
        "EVIDENCE_BINDING_NOT_FOUND"
    );

    // 4. Valid bind -> gate clean.
    let ok = run(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "demo.one.01",
            "--report",
            &format!("junit:{}", junit.display()),
            "--test-file",
            "tests/auth.rs",
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert!(ok.status.success(), "{}", text(&ok));
    let gate_ok = run(repo, &["gate", "check", "--json"]);
    assert!(gate_ok.status.success(), "{}", text(&gate_ok));

    // 5. Delete the specific test function inside the surviving file -> `stale-evidence`!
    std::fs::write(&test_file, "#[test]\nfn unrelated_test() {}\n").unwrap();
    let gate_sym = run(repo, &["gate", "check", "--json"]);
    assert!(!gate_sym.status.success(), "deleted symbol must fail gate");
    let gs = json(&gate_sym);
    assert!(
        gs["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "stale-evidence"
                && v["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("demo_one_01_allows_login")),
        "{gs}"
    );

    // 6. Delete the entire test file -> `stale-evidence` naming `tests/auth.rs`!
    std::fs::remove_file(&test_file).unwrap();
    let gate_file = run(repo, &["gate", "check", "--json"]);
    assert!(!gate_file.status.success(), "deleted file must fail gate");
    let gf = json(&gate_file);
    assert!(
        gf["data"]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["class"] == "stale-evidence"
                && v["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("tests/auth.rs")),
        "{gf}"
    );
}

#[test]
fn scenario_amend_01_appends_approver_correction_keeps_original_and_rejects_fork() {
    let dir = init_repo(
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n",
    );
    let repo = dir.path();

    create_scenario(repo, "demo.one.01", "happy");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenario"]);

    // Retire with wrong approver name.
    let retire = run(
        repo,
        &[
            "scenarios",
            "retire",
            "demo.one.01",
            "--reason",
            "behavior removed",
            "--ref",
            "https://example.com/pr/10",
            "--approver",
            "WrongName",
            "--json",
        ],
    );
    assert!(retire.status.success(), "{}", text(&retire));
    let state_files = ledger_files(repo, "scenario_state");
    assert_eq!(state_files.len(), 1);
    let orig_record: canon_model::ScenarioState = serde_json::from_str(
        &std::fs::read_to_string(&state_files[0]).expect("read scenario_state file"),
    )
    .expect("parse scenario_state");
    let orig_digest = canon_gate::scenario_lifecycle::scenario_state_digest(&orig_record);

    // Amend approver provenance without deleting or rewriting the original record.
    let amend = run(
        repo,
        &[
            "scenarios",
            "amend",
            "demo.one.01",
            "--approver",
            "Alice",
            "--reason",
            "corrected human approver from relay log",
            "--ref",
            "https://example.com/pr/11",
            "--json",
        ],
    );
    assert!(amend.status.success(), "{}", text(&amend));
    let amend_json = json(&amend);
    assert_eq!(amend_json["data"]["state"], "retired", "{amend_json:#}");
    assert_eq!(amend_json["data"]["approver"], "Alice", "{amend_json:#}");
    assert_eq!(
        amend_json["data"]["correctsDigest"], orig_digest,
        "{amend_json:#}"
    );
    assert_eq!(ledger_files(repo, "scenario_state").len(), 2);

    // Identical repeat is an idempotent no-op (`unchanged: true`).
    let repeat = run(
        repo,
        &[
            "scenarios",
            "amend",
            "demo.one.01",
            "--approver",
            "Alice",
            "--reason",
            "corrected human approver from relay log",
            "--ref",
            "https://example.com/pr/11",
            "--json",
        ],
    );
    assert!(repeat.status.success(), "{}", text(&repeat));
    assert_eq!(json(&repeat)["data"]["unchanged"], true);
    assert_eq!(ledger_files(repo, "scenario_state").len(), 2);

    // Chained second amendment (Alice -> Bob) forms a linear chain and passes `gate check`.
    let amend2 = run(
        repo,
        &[
            "scenarios",
            "amend",
            "demo.one.01",
            "--approver",
            "Bob",
            "--reason",
            "final approver sign-off",
            "--json",
        ],
    );
    assert!(amend2.status.success(), "{}", text(&amend2));
    assert_eq!(ledger_files(repo, "scenario_state").len(), 3);

    // Without --history, `canon query --kind scenario_state` folds the amendment chain to the
    // latest row per `(project_id, scenario_id)`; with --history, all 3 versions are returned.
    let q_current = run(
        repo,
        &["query", "--kind", "scenario_state", "--all", "--json"],
    );
    assert!(q_current.status.success(), "{}", text(&q_current));
    let q_current_val: Value = serde_json::from_slice(&q_current.stdout).unwrap();
    let current_rows = q_current_val["data"]["records"].as_array().unwrap();
    assert_eq!(
        current_rows.len(),
        1,
        "expected 1 folded row: {q_current_val:#}"
    );
    assert_eq!(current_rows[0]["approver"], "Bob");

    let q_history = run(
        repo,
        &[
            "query",
            "--kind",
            "scenario_state",
            "--all",
            "--history",
            "--json",
        ],
    );
    assert!(q_history.status.success(), "{}", text(&q_history));
    let q_history_val: Value = serde_json::from_slice(&q_history.stdout).unwrap();
    let history_rows = q_history_val["data"]["records"].as_array().unwrap();
    assert_eq!(
        history_rows.len(),
        3,
        "expected 3 history rows: {q_history_val:#}"
    );

    git(repo, &["add", "-A"]);
    git(
        repo,
        &["commit", "-q", "-m", "amended scenario_state chain"],
    );

    let gate_ok = run(repo, &["gate", "check", "--json"]);
    assert!(
        gate_ok.status.success(),
        "valid linear amendment chain must pass gate check: {}",
        text(&gate_ok)
    );

    // Manually writing a forked amendment pointing to `orig_digest` MUST fail `gate check`.
    let mut env = Envelope::current(
        RecordKind::ScenarioState,
        Utc::now(),
        Actor::new_unattributed("Carol"),
    )
    .with_authority("decision:direct");
    env.digest = None;
    let mut fork = ScenarioState::new(
        env,
        ProjectId::parse("root").unwrap(),
        ScenarioId::parse("demo.one.01").unwrap(),
        ScenarioDecision::Retired,
        "behavior removed",
        vec!["https://example.com/pr/10".to_string()],
        "Carol",
        vec![],
    );
    fork.corrects_digest = Some(orig_digest);
    fork.correction_reason = Some("conflicting fork".to_string());
    let mut val = serde_json::to_value(&fork).unwrap();
    canon_store::seal_record(RecordKind::ScenarioState, &mut val).unwrap();
    let sealed: ScenarioState = serde_json::from_value(val).unwrap();
    let tier = GitTier::new(repo.join(".canon/ledger"));
    tier.write(&sealed).unwrap();

    let gate_fork = run(repo, &["gate", "check", "--json"]);
    assert!(
        !gate_fork.status.success(),
        "forked amendment chain must fail gate check: {}",
        text(&gate_fork)
    );
}
