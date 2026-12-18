//! Integration tests for `canon-0-58-fixes` (issues #297, #288, #293, #287, #290).
//!
//! Each test is named after its scenario id (`evidence.external-report.01..02`,
//! `finding.reclose-sha.01..02`, `review.session-guard.01..02`,
//! `gate.finding-conflict.01..02`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::{Actor, ChangeId, Envelope, Finding, FindingSeverity, RecordKind, RoleId, Sha};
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
    let dir = repo.join(".canon/ledger").join(format!("kind={kind}"));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    paths
}

fn archive_files(repo: &Path, kind: &str) -> Vec<PathBuf> {
    let dir = repo.join(".canon/archive").join(format!("kind={kind}"));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    paths
}

/// Initializes a 0.58b-ready repo with one subject (`demo`), one scenario (`demo.flow.01`),
/// and `spec_coverage` review policy enabled.
fn init_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "tester"]);
    git(r, &["config", "user.email", "tester@example.com"]);

    std::fs::write(r.join("README.md"), "demo\n").unwrap();
    std::fs::write(
        r.join("canon.yaml"),
        "storage:\n  mode: local\nwrite:\n  promote: auto\nspecs:\n  roots:\n    - id: app\n      root: .canon/specs\n",
    )
    .unwrap();
    std::fs::create_dir_all(r.join(".canon/specs/kind=feature/area=demo")).unwrap();
    std::fs::write(r.join(".canon/format"), "0.58\n").unwrap();
    std::fs::write(
        r.join(".canon/policy.yaml"),
        "spec_coverage:\n  require_evidence: true\n  require_review:\n    distinct_actor: true\n    block_on_findings: true\n",
    )
    .unwrap();
    std::fs::write(
        r.join(".canon/specs/kind=feature/area=demo/flow.feature"),
        "Feature: demo flow\n  # canon: {\"schema\":1,\"at\":\"2026-12-18T00:00:00Z\",\"actor\":{\"agent_id\":\"seed\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-12-18T00:00:00Z\",\"actor\":{\"agent_id\":\"seed\"}}\n  @subject:demo\n  @case:happy\n  @demo.flow.01\n  Scenario: Demo happy path\n    Given a demo setup\n    When it runs\n    Then it passes\n",
    )
    .unwrap();
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "initial"]);

    let sub = run(
        r,
        &[
            "subjects",
            "create",
            "--id",
            "demo",
            "--domain",
            "app",
            "--title",
            "Demo",
            "--owner-role",
            "implementer",
            "--json",
        ],
    );
    assert!(sub.status.success(), "subjects create: {}", text(&sub));
    for next_status in ["specced", "building"] {
        let mv = run(
            r,
            &["subjects", "move", "demo", "--to", next_status, "--json"],
        );
        assert!(
            mv.status.success(),
            "subjects move {next_status}: {}",
            text(&mv)
        );
    }

    let inv = run(r, &["inventory", "sync", "--json"]);
    assert!(inv.status.success(), "inventory sync: {}", text(&inv));
    dir
}

fn junit_passing(test_name: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="suite" tests="1" failures="0">
  <testcase classname="canon_058_fixes" name="{test_name}" time="0.01"/>
</testsuite>
"#
    )
}

#[test]
fn evidence_external_report_01_outside_report_stores_blob_and_records_basename_only() {
    let dir = init_repo();
    let r = dir.path();
    let outside = TempDir::new().unwrap();
    let report_path = outside.path().join("junit-results.xml");
    let xml = junit_passing("demo_flow_01_passes");
    std::fs::write(&report_path, &xml).unwrap();
    let report_spec = format!("junit:{}", report_path.display());

    // 1. `canon evidence add` accepts an external `--report`, copies bytes into `.canon/artifacts/sha256/`,
    // and stores only the basename (`junit-results.xml`) without leaking host directory components.
    let add = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--report",
            &report_spec,
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--session",
            "sess-impl-1",
            "--json",
        ],
    );
    assert!(add.status.success(), "evidence add failed: {}", text(&add));

    let ev_files = ledger_files(r, "evidence");
    assert_eq!(ev_files.len(), 1, "expected 1 evidence record");
    let ev_body: Value = serde_json::from_slice(&std::fs::read(&ev_files[0]).unwrap()).unwrap();
    let attachments = ev_body["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 1);
    let stored_path = attachments[0]["path"].as_str().unwrap();
    let stored_sha = attachments[0]["sha256"].as_str().unwrap();
    assert_eq!(
        stored_path, "junit-results.xml",
        "external report must store basename only, never host directory"
    );
    assert!(
        !stored_path.contains('/'),
        "host directory prefix leaked into attachment path: {stored_path}"
    );
    let blob_path = r.join(".canon/artifacts/sha256").join(stored_sha);
    assert!(
        blob_path.is_file(),
        "report bytes must be stored at {}",
        blob_path.display()
    );
    assert_eq!(std::fs::read(&blob_path).unwrap(), xml.as_bytes());

    // 2. `canon evidence add-all` also accepts an external `--report` and stores basename only.
    let report_path_2 = outside.path().join("batch-report.xml");
    std::fs::write(&report_path_2, &xml).unwrap();
    let report_spec_2 = format!("junit:{}", report_path_2.display());
    let add_all = run(
        r,
        &[
            "evidence",
            "add-all",
            "--project",
            "app",
            "--report",
            &report_spec_2,
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--session",
            "sess-impl-1",
            "--json",
        ],
    );
    assert!(
        add_all.status.success(),
        "evidence add-all failed: {}",
        text(&add_all)
    );
    let add_all_json = json(&add_all);
    assert_eq!(
        add_all_json["data"]["reports"][0]["path"].as_str(),
        Some("batch-report.xml")
    );

    // 3. In-repository `--report` continues to record its repository-relative path.
    std::fs::create_dir_all(r.join("reports")).unwrap();
    std::fs::write(r.join("reports/in-repo.xml"), &xml).unwrap();
    let in_repo = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--report",
            "junit:reports/in-repo.xml",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--session",
            "sess-impl-1",
            "--json",
        ],
    );
    assert!(
        in_repo.status.success(),
        "in-repo evidence add failed: {}",
        text(&in_repo)
    );
    let has_rel = ledger_files(r, "evidence").into_iter().any(|p| {
        let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        v["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["path"].as_str() == Some("reports/in-repo.xml"))
    });
    assert!(has_rel, "in-repo report must keep repo-relative path");

    // 4. Independent review + `canon gate check` stays clean (artifact store check passes).
    let rev = run(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--session",
            "sess-rev-1",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
    );
    assert!(rev.status.success(), "review failed: {}", text(&rev));
    let mv = run(
        r,
        &["subjects", "move", "demo", "--to", "verifying", "--json"],
    );
    assert!(
        mv.status.success(),
        "subjects move verifying: {}",
        text(&mv)
    );
    let gate = run(r, &["gate", "check", "--json"]);
    assert!(gate.status.success(), "gate check failed: {}", text(&gate));
}

#[test]
fn evidence_external_report_02_external_artifacts_denied_and_colliding_or_missing_reports_refuse() {
    let dir = init_repo();
    let r = dir.path();
    let outside_a = TempDir::new().unwrap();
    let outside_b = TempDir::new().unwrap();

    // 1. External `--artifact` stays refused with `EVIDENCE_BINDING_DENIED`.
    let ext_art = outside_a.path().join("trace.zip");
    std::fs::write(&ext_art, b"trace-bytes").unwrap();
    let art_res = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--artifact",
            ext_art.to_str().unwrap(),
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(art_res.status.code(), Some(2), "{}", text(&art_res));
    assert_eq!(
        json(&art_res)["error"]["code"].as_str(),
        Some("EVIDENCE_BINDING_DENIED")
    );
    assert!(ledger_files(r, "evidence").is_empty());

    // 2. JUnit `[[ATTACHMENT|<outside>]]` stays refused with `EVIDENCE_BINDING_DENIED`.
    let ext_shot = outside_a.path().join("shot.png");
    std::fs::write(&ext_shot, b"png-bytes").unwrap();
    let report_with_ext_attach = outside_a.path().join("with-attach.xml");
    std::fs::write(
        &report_with_ext_attach,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="suite" tests="1" failures="0">
  <testcase classname="demo" name="demo_flow_01_with_attach" time="0.01">
    <system-out>[[ATTACHMENT|shot.png]]</system-out>
  </testcase>
</testsuite>
"#,
    )
    .unwrap();
    let attach_res = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--report",
            &format!("junit:{}", report_with_ext_attach.display()),
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(attach_res.status.code(), Some(2), "{}", text(&attach_res));
    assert_eq!(
        json(&attach_res)["error"]["code"].as_str(),
        Some("EVIDENCE_BINDING_DENIED")
    );
    assert!(ledger_files(r, "evidence").is_empty());

    // 3. Two distinct external `--report` files sharing one basename refuse with `EVIDENCE_BINDING_INVALID`.
    let dup_a = outside_a.path().join("report.xml");
    let dup_b = outside_b.path().join("report.xml");
    std::fs::write(&dup_a, junit_passing("demo_flow_01_a")).unwrap();
    std::fs::write(&dup_b, junit_passing("demo_flow_01_b")).unwrap();
    for cmd_args in [
        vec![
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--report",
            &format!("junit:{}", dup_a.display()),
            "--report",
            &format!("junit:{}", dup_b.display()),
            "--role",
            "implementer",
            "--json",
        ],
        vec![
            "evidence",
            "add-all",
            "--project",
            "app",
            "--report",
            &format!("junit:{}", dup_a.display()),
            "--report",
            &format!("junit:{}", dup_b.display()),
            "--role",
            "implementer",
            "--json",
        ],
    ] {
        let dup_res = run(r, &cmd_args);
        assert_eq!(dup_res.status.code(), Some(2), "{}", text(&dup_res));
        assert_eq!(
            json(&dup_res)["error"]["code"].as_str(),
            Some("EVIDENCE_BINDING_INVALID")
        );
        assert!(ledger_files(r, "evidence").is_empty());
    }

    // 4. Missing external `--report` refuses with `EVIDENCE_BINDING_NOT_FOUND` and writes nothing.
    let missing = outside_a.path().join("does-not-exist.xml");
    let miss_res = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--report",
            &format!("junit:{}", missing.display()),
            "--role",
            "implementer",
            "--json",
        ],
    );
    assert_eq!(miss_res.status.code(), Some(2), "{}", text(&miss_res));
    assert_eq!(
        json(&miss_res)["error"]["code"].as_str(),
        Some("EVIDENCE_BINDING_NOT_FOUND")
    );
    assert!(ledger_files(r, "evidence").is_empty());
}

fn setup_fixed_blocker_repo() -> (TempDir, String) {
    let dir = init_repo();
    let r = dir.path();

    // Create change & link to subject `demo`, approve its brief so evidence is allowed.
    let chg = run(
        r,
        &[
            "changes",
            "create",
            "--id",
            "fix-demo",
            "--subject",
            "demo",
            "--title",
            "Fix demo",
            "--change-kind",
            "chore",
            "--actor",
            "planner",
            "--session",
            "sess-plan",
            "--json",
        ],
    );
    assert!(chg.status.success(), "changes create: {}", text(&chg));
    std::fs::write(
        r.join(".canon/changes/fix-demo/brief.md"),
        "---\nkind: chore\n---\n# Fix demo\n\n## Intent\n\nSerialize teardown to fix the blocker.\n\n## Category\n\nrefactor\n\n## Invariants\n\n- Demo behavior stays unchanged.\n\n## Checks\n\n- Run the demo test suite.\n\n## Out of scope\n\n- Nothing else.\n",
    )
    .unwrap();
    let app = run(
        r,
        &[
            "briefs",
            "approve",
            "fix-demo",
            "--approver",
            "owner",
            "--note",
            "approved",
            "--json",
        ],
    );
    assert!(app.status.success(), "briefs approve: {}", text(&app));

    // Raise a blocker finding on `fix-demo` round 1 seq 1.
    let create = run(
        r,
        &[
            "findings",
            "create",
            "--change",
            "fix-demo",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--actor",
            "rev-agent",
            "--summary",
            "race condition on teardown",
            "--introduced-unknown",
            "--scenario",
            "demo.flow.01",
            "--json",
        ],
    );
    assert!(
        create.status.success(),
        "findings create: {}",
        text(&create)
    );

    // Make a fix commit on the branch and close the finding as `fixed`.
    std::fs::create_dir_all(r.join("src")).unwrap();
    std::fs::write(r.join("src/lib.rs"), "pub fn teardown() { /* fixed */ }\n").unwrap();
    git(r, &["add", "src/lib.rs"]);
    git(r, &["commit", "-q", "-m", "fix teardown"]);
    let branch_sha = git(r, &["rev-parse", "HEAD"]);

    let close = run(
        r,
        &[
            "findings",
            "close",
            "fix-demo_1_1",
            "--disposition",
            "fixed",
            "--resolution-rev",
            &branch_sha,
            "--actor",
            "impl-agent",
            "--reason",
            "serialized teardown",
            "--json",
        ],
    );
    assert!(close.status.success(), "findings close: {}", text(&close));

    // Record post-fix evidence and an independent review; `canon gate check` must be clean.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let ev = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--session",
            "sess-impl",
            "--json",
        ],
    );
    assert!(ev.status.success(), "evidence add: {}", text(&ev));

    let rev = run(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--session",
            "sess-rev",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
    );
    assert!(rev.status.success(), "reviews scenario: {}", text(&rev));
    let mv = run(
        r,
        &["subjects", "move", "demo", "--to", "verifying", "--json"],
    );
    assert!(
        mv.status.success(),
        "subjects move verifying: {}",
        text(&mv)
    );

    let gate = run(r, &["gate", "check", "--json"]);
    assert!(
        gate.status.success(),
        "baseline gate check must pass: {}",
        text(&gate)
    );
    (dir, branch_sha)
}

#[test]
fn finding_reclose_sha_01_squash_merge_sha_preserves_fixed_at_and_keeps_gate_clean() {
    let (dir, branch_sha) = setup_fixed_blocker_repo();
    let r = dir.path();

    // Capture the original fixed finding's timestamp.
    let before_files = ledger_files(r, "finding");
    assert_eq!(before_files.len(), 1);
    let before_body: Value =
        serde_json::from_slice(&std::fs::read(&before_files[0]).unwrap()).unwrap();
    let original_fixed_at = before_body["at"].as_str().unwrap().to_string();
    assert_eq!(
        before_body["resolution_sha"].as_str(),
        Some(branch_sha.as_str())
    );

    // Simulate a squash-merge commit with the exact same tree as `branch_sha` (different commit SHA).
    std::thread::sleep(std::time::Duration::from_millis(20));
    git(r, &["commit", "-q", "--allow-empty", "-m", "squash merge"]);
    let merge_sha = git(r, &["rev-parse", "HEAD"]);
    assert_ne!(merge_sha, branch_sha);

    let reclose = run(
        r,
        &[
            "findings",
            "close",
            "fix-demo_1_1",
            "--disposition",
            "fixed",
            "--resolution-rev",
            &merge_sha,
            "--actor",
            "impl-agent",
            "--json",
        ],
    );
    assert!(
        reclose.status.success(),
        "reclose with merge sha failed: {}",
        text(&reclose)
    );
    let reclose_json = json(&reclose);
    assert_eq!(reclose_json["data"]["from"].as_str(), Some("fixed"));
    assert_eq!(reclose_json["data"]["disposition"].as_str(), Some("fixed"));
    assert_ne!(reclose_json["data"]["unchanged"].as_bool(), Some(true));

    // Active ledger has 1 finding carrying `merge_sha`, preserved `fixed_at`, and preserved `reason`;
    // earlier branch-head version is archived alongside the initial `open` record.
    let after_files = ledger_files(r, "finding");
    assert_eq!(after_files.len(), 1);
    let after_body: Value =
        serde_json::from_slice(&std::fs::read(&after_files[0]).unwrap()).unwrap();
    assert_eq!(
        after_body["resolution_sha"].as_str(),
        Some(merge_sha.as_str())
    );
    assert_eq!(
        after_body["fixed_at"].as_str(),
        Some(original_fixed_at.as_str()),
        "fixed_at must preserve the original close timestamp when resolution_code_tree matches"
    );
    assert_eq!(
        after_body["reason"].as_str(),
        Some("serialized teardown"),
        "existing reason must carry over when --reason is omitted"
    );
    assert!(
        archive_files(r, "finding").len() >= 2,
        "earlier open and branch-head fixed records must be archived"
    );

    // `canon gate check` stays clean WITHOUT re-recording evidence!
    let gate = run(r, &["gate", "check", "--json"]);
    assert!(
        gate.status.success(),
        "gate check must stay clean after squash-merge SHA update: {}",
        text(&gate)
    );
}

#[test]
fn finding_reclose_sha_02_same_sha_noop_different_tree_advances_boundary_and_unknown_rev_refuses() {
    let (dir, branch_sha) = setup_fixed_blocker_repo();
    let r = dir.path();

    // 1. Repeating the same commit SHA is an unchanged no-op.
    let same = run(
        r,
        &[
            "findings",
            "close",
            "fix-demo_1_1",
            "--disposition",
            "fixed",
            "--resolution-rev",
            &branch_sha,
            "--actor",
            "impl-agent",
            "--json",
        ],
    );
    assert!(same.status.success(), "same-sha reclose: {}", text(&same));
    let same_json = json(&same);
    assert_eq!(same_json["data"]["unchanged"].as_bool(), Some(true));
    assert!(same_json["data"].get("from").is_none());

    // 2. Omitting `--resolution-rev` is also an unchanged no-op (even if HEAD moved).
    std::fs::write(
        r.join("src/lib.rs"),
        "pub fn teardown() { /* modified again */ }\n",
    )
    .unwrap();
    git(r, &["add", "src/lib.rs"]);
    git(r, &["commit", "-q", "-m", "new code change"]);
    let new_code_sha = git(r, &["rev-parse", "HEAD"]);

    let omitted = run(
        r,
        &[
            "findings",
            "close",
            "fix-demo_1_1",
            "--disposition",
            "fixed",
            "--actor",
            "impl-agent",
            "--json",
        ],
    );
    assert!(
        omitted.status.success(),
        "omitted-rev reclose: {}",
        text(&omitted)
    );
    assert_eq!(json(&omitted)["data"]["unchanged"].as_bool(), Some(true));

    // 3. Unresolvable `--resolution-rev` refuses with `COMMIT_REQUIRED` and writes nothing.
    let before_archive_count = archive_files(r, "finding").len();
    let bad_rev = run(
        r,
        &[
            "findings",
            "close",
            "fix-demo_1_1",
            "--disposition",
            "fixed",
            "--resolution-rev",
            "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
            "--actor",
            "impl-agent",
            "--json",
        ],
    );
    assert_eq!(bad_rev.status.code(), Some(2), "{}", text(&bad_rev));
    assert_eq!(
        json(&bad_rev)["error"]["code"].as_str(),
        Some("COMMIT_REQUIRED")
    );
    assert_eq!(archive_files(r, "finding").len(), before_archive_count);

    // 4. Explicit `--resolution-rev` pointing to a commit with a DIFFERENT code tree updates
    // `resolution_sha`, omits `fixed_at`, and advances the re-verification boundary so
    // `canon gate check` fails with `open-blocker` until fresh evidence is recorded.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let diff_tree = run(
        r,
        &[
            "findings",
            "close",
            "fix-demo_1_1",
            "--disposition",
            "fixed",
            "--resolution-rev",
            &new_code_sha,
            "--actor",
            "impl-agent",
            "--json",
        ],
    );
    assert!(
        diff_tree.status.success(),
        "diff-tree reclose: {}",
        text(&diff_tree)
    );
    let after_files = ledger_files(r, "finding");
    assert_eq!(after_files.len(), 1);
    let after_body: Value =
        serde_json::from_slice(&std::fs::read(&after_files[0]).unwrap()).unwrap();
    assert_eq!(
        after_body["resolution_sha"].as_str(),
        Some(new_code_sha.as_str())
    );
    assert!(
        after_body.get("fixed_at").is_none(),
        "fixed_at must be omitted when resolution_code_tree differs"
    );

    let gate = run(r, &["gate", "check", "--json"]);
    assert_eq!(
        gate.status.code(),
        Some(1),
        "gate check must demand fresh evidence when code tree changed: {}",
        text(&gate)
    );
    let violations = json(&gate)["data"]["violations"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        violations
            .iter()
            .any(|v| v["class"].as_str() == Some("open-blocker")),
        "expected open-blocker violation: {violations:?}"
    );
}

#[test]
fn review_session_guard_01_harness_session_auto_resolution_and_independent_signed_reviews() {
    let dir = init_repo();
    let r = dir.path();
    let outside = TempDir::new().unwrap();
    let report = outside.path().join("r.xml");
    std::fs::write(&report, junit_passing("demo_flow_01_harness")).unwrap();

    // 1. With `PI_SESSION_ID=sess-impl` and NO `--session`, `evidence add` records `actor.session_id`.
    let add = run_env(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-impl")],
    );
    assert!(add.status.success(), "evidence add: {}", text(&add));
    let ev_files = ledger_files(r, "evidence");
    assert_eq!(ev_files.len(), 1);
    let ev_body: Value = serde_json::from_slice(&std::fs::read(&ev_files[0]).unwrap()).unwrap();
    assert_eq!(
        ev_body["actor"]["session_id"].as_str(),
        Some("sess-impl"),
        "PI_SESSION_ID must populate actor.session_id on evidence add"
    );

    // 2. `evidence add-all` also reads `PI_SESSION_ID` automatically.
    let add_all = run_env(
        r,
        &[
            "evidence",
            "add-all",
            "--project",
            "app",
            "--report",
            &format!("junit:{}", report.display()),
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-impl")],
    );
    assert!(
        add_all.status.success(),
        "evidence add-all: {}",
        text(&add_all)
    );
    let all_have_session = ledger_files(r, "evidence").into_iter().all(|p| {
        let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        v["actor"]["session_id"].as_str() == Some("sess-impl")
    });
    assert!(
        all_have_session,
        "evidence add-all must stamp PI_SESSION_ID"
    );

    // 3. Independent reviewer with `PI_SESSION_ID=sess-rev` records signed `reviews scenario`
    // and passes `canon gate check`.
    let rev_scen = run_env(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-rev")],
    );
    assert!(
        rev_scen.status.success(),
        "independent reviews scenario: {}",
        text(&rev_scen)
    );
    let rev_files = ledger_files(r, "review");
    assert_eq!(rev_files.len(), 1);
    let rev_body: Value = serde_json::from_slice(&std::fs::read(&rev_files[0]).unwrap()).unwrap();
    assert_eq!(rev_body["actor"]["session_id"].as_str(), Some("sess-rev"));

    let mv = run(
        r,
        &["subjects", "move", "demo", "--to", "verifying", "--json"],
    );
    assert!(
        mv.status.success(),
        "subjects move verifying: {}",
        text(&mv)
    );
    let gate = run(r, &["gate", "check", "--json"]);
    assert!(gate.status.success(), "gate check: {}", text(&gate));

    // 4. Independent reviewer with `CANON_SESSION=sess-chore-rev` succeeds on chore `reviews change`.
    let chg = run_env(
        r,
        &[
            "changes",
            "create",
            "--id",
            "chore-clean",
            "--subject",
            "demo",
            "--title",
            "Chore clean",
            "--change-kind",
            "chore",
            "--actor",
            "planner",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-plan")],
    );
    assert!(chg.status.success(), "changes create chore: {}", text(&chg));
    let rev_chg = run_env(
        r,
        &[
            "reviews",
            "change",
            "chore-clean",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/changes/chore-clean/brief.md",
            "--json",
        ],
        &[("CANON_SESSION", "sess-chore-rev")],
    );
    assert!(
        rev_chg.status.success(),
        "independent reviews change: {}",
        text(&rev_chg)
    );
}

#[test]
fn review_session_guard_02_signed_reviews_refuse_missing_same_and_mismatched_session() {
    let dir = init_repo();
    let r = dir.path();

    // 1. Record sessionless evidence (`session_id: None`).
    let ev_none = run(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--json",
        ],
    );
    assert!(
        ev_none.status.success(),
        "sessionless evidence: {}",
        text(&ev_none)
    );

    // 2. Signed `reviews scenario` with NO session MUST refuse unconditionally with
    // `REVIEW_DENIED` (`SESSION_REQUIRED`) even though the backing evidence has `session_id: None`.
    let no_sess_scen = run(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
    );
    assert_eq!(
        no_sess_scen.status.code(),
        Some(2),
        "{}",
        text(&no_sess_scen)
    );
    assert_eq!(
        json(&no_sess_scen)["error"]["code"].as_str(),
        Some("REVIEW_DENIED")
    );
    assert_eq!(
        json(&no_sess_scen)["error"]["reason"].as_str(),
        Some("SESSION_REQUIRED")
    );
    assert!(ledger_files(r, "review").is_empty());

    // 3. Create a chore change authored by `sess-author`; signed `reviews change` with no session
    // refuses with `REVIEW_DENIED` (`SESSION_REQUIRED`), and same session refuses with `SELF_REVIEW`.
    let chg = run_env(
        r,
        &[
            "changes",
            "create",
            "--id",
            "chore-guard",
            "--subject",
            "demo",
            "--title",
            "Chore guard",
            "--change-kind",
            "chore",
            "--actor",
            "planner",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-author")],
    );
    assert!(chg.status.success(), "changes create: {}", text(&chg));

    let no_sess_chg = run(
        r,
        &[
            "reviews",
            "change",
            "chore-guard",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/changes/chore-guard/brief.md",
            "--json",
        ],
    );
    assert_eq!(no_sess_chg.status.code(), Some(2), "{}", text(&no_sess_chg));
    assert_eq!(
        json(&no_sess_chg)["error"]["code"].as_str(),
        Some("REVIEW_DENIED")
    );
    assert_eq!(
        json(&no_sess_chg)["error"]["reason"].as_str(),
        Some("SESSION_REQUIRED")
    );

    let same_sess_chg = run_env(
        r,
        &[
            "reviews",
            "change",
            "chore-guard",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/changes/chore-guard/brief.md",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-author")],
    );
    assert_eq!(
        same_sess_chg.status.code(),
        Some(2),
        "{}",
        text(&same_sess_chg)
    );
    assert_eq!(
        json(&same_sess_chg)["error"]["code"].as_str(),
        Some("REVIEW_DENIED")
    );
    assert_eq!(
        json(&same_sess_chg)["error"]["reason"].as_str(),
        Some("SELF_REVIEW")
    );
    assert!(ledger_files(r, "review").is_empty());

    // 4. Record evidence under `PI_SESSION_ID=sess-impl`, then attempt signed `reviews scenario`
    // from the same session (via `PI_SESSION_ID` or `--session`) -> `REVIEW_DENIED` (`SELF_REVIEW`).
    std::thread::sleep(std::time::Duration::from_millis(20));
    let ev_impl = run_env(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test --all",
            "--role",
            "implementer",
            "--actor",
            "impl-agent",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-impl")],
    );
    assert!(ev_impl.status.success(), "ev_impl: {}", text(&ev_impl));

    let same_env = run_env(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-impl")],
    );
    assert_eq!(same_env.status.code(), Some(2), "{}", text(&same_env));
    assert_eq!(
        json(&same_env)["error"]["code"].as_str(),
        Some("REVIEW_DENIED")
    );
    assert_eq!(
        json(&same_env)["error"]["reason"].as_str(),
        Some("SELF_REVIEW")
    );

    let same_flag = run(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--session",
            "sess-impl",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
    );
    assert_eq!(same_flag.status.code(), Some(2), "{}", text(&same_flag));
    assert_eq!(
        json(&same_flag)["error"]["code"].as_str(),
        Some("REVIEW_DENIED")
    );
    assert_eq!(
        json(&same_flag)["error"]["reason"].as_str(),
        Some("SELF_REVIEW")
    );

    // 5. Passing `--session sess-fake` while `PI_SESSION_ID=sess-impl` is set refuses with
    // `INPUT_INVALID` (`VALIDATOR`) on both `evidence add` and `reviews scenario`.
    let mismatch_ev = run_env(
        r,
        &[
            "evidence",
            "add",
            "--project",
            "app",
            "--scenario",
            "demo.flow.01",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--session",
            "sess-fake",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-impl")],
    );
    assert_eq!(mismatch_ev.status.code(), Some(2), "{}", text(&mismatch_ev));
    assert_eq!(
        json(&mismatch_ev)["error"]["code"].as_str(),
        Some("INPUT_INVALID")
    );
    assert_eq!(
        json(&mismatch_ev)["error"]["reason"].as_str(),
        Some("VALIDATOR")
    );

    let mismatch_rev = run_env(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--session",
            "sess-fake",
            "--role",
            "reviewer",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
        &[("PI_SESSION_ID", "sess-impl")],
    );
    assert_eq!(
        mismatch_rev.status.code(),
        Some(2),
        "{}",
        text(&mismatch_rev)
    );
    assert_eq!(
        json(&mismatch_rev)["error"]["code"].as_str(),
        Some("INPUT_INVALID")
    );
    assert_eq!(
        json(&mismatch_rev)["error"]["reason"].as_str(),
        Some("VALIDATOR")
    );
    assert!(ledger_files(r, "review").is_empty());

    // 6. Unsigned outcome (`indeterminate`) is still allowed without a session.
    let unsigned = run(
        r,
        &[
            "reviews",
            "scenario",
            "demo.flow.01",
            "--project",
            "app",
            "--actor",
            "rev-agent",
            "--role",
            "reviewer",
            "--review-outcome",
            "indeterminate",
            "--original-spec-ref",
            ".canon/specs/kind=feature/area=demo/flow.feature",
            "--json",
        ],
    );
    assert!(
        unsigned.status.success(),
        "unsigned review must still succeed without session: {}",
        text(&unsigned)
    );
}

fn minimal_local_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    git(r, &["config", "user.name", "tester"]);
    git(r, &["config", "user.email", "tester@example.com"]);
    std::fs::write(r.join("canon.yaml"), "storage:\n  mode: local\n").unwrap();
    std::fs::create_dir_all(r.join(".canon/ledger")).unwrap();
    std::fs::write(r.join(".canon/format"), "0.58\n").unwrap();
    // Deliberately NO `spec_coverage` / `block_on_findings` policy so we prove
    // `finding-id-conflict` runs unconditionally. Create one subject so `gate check`
    // examines a non-empty corpus (not UNVERIFIABLE).
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "initial"]);
    let sub = run(
        r,
        &[
            "subjects",
            "create",
            "--id",
            "demo",
            "--domain",
            "app",
            "--title",
            "Demo",
            "--owner-role",
            "implementer",
            "--json",
        ],
    );
    assert!(sub.status.success(), "subjects create: {}", text(&sub));
    dir
}

#[test]
fn gate_finding_conflict_01_unique_finding_ids_across_transitions_pass_gate_cleanly() {
    let dir = minimal_local_repo();
    let r = dir.path();
    let tier = GitTier::new(r.join(".canon/ledger"));
    let change = ChangeId::parse("c").unwrap();
    let sha1 = Sha::parse("1111111111111111111111111111111111111111").unwrap();
    let sha2 = Sha::parse("2222222222222222222222222222222222222222").unwrap();
    let t0 = Utc::now();

    // Same finding across open -> fixed -> fixed SHA update (same identity_key) + second finding at seq 2.
    let open = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            t0,
            Actor::new("rev-a", RoleId::parse("reviewer").unwrap()),
        ),
        change.clone(),
        1,
        1,
        FindingSeverity::Blocker,
        "rev-a",
        "missing bounds check",
    );
    let fixed_1 = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            t0 + chrono::Duration::seconds(5),
            Actor::new("impl-a", RoleId::parse("implementer").unwrap()),
        ),
        change.clone(),
        1,
        1,
        FindingSeverity::Blocker,
        "rev-a",
        "missing bounds check",
    )
    .fixed_by(sha1);
    let fixed_2 = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            t0 + chrono::Duration::seconds(10),
            Actor::new("impl-a", RoleId::parse("implementer").unwrap()),
        ),
        change.clone(),
        1,
        1,
        FindingSeverity::Blocker,
        "rev-a",
        "missing bounds check",
    )
    .fixed_by(sha2)
    .with_fixed_at(t0 + chrono::Duration::seconds(5));
    let second = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            t0 + chrono::Duration::seconds(15),
            Actor::new("rev-b", RoleId::parse("reviewer").unwrap()),
        ),
        change,
        1,
        2,
        FindingSeverity::Note,
        "rev-b",
        "rename helper",
    );

    tier.write(&open).unwrap();
    tier.write(&fixed_1).unwrap();
    tier.write(&fixed_2).unwrap();
    tier.write(&second).unwrap();

    let gate = run(r, &["gate", "check", "--json"]);
    assert!(
        gate.status.success(),
        "unique finding ids must pass gate check cleanly: {}",
        text(&gate)
    );
    let violations = json(&gate)["data"]["violations"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        !violations
            .iter()
            .any(|v| v["class"].as_str() == Some("finding-id-conflict")),
        "unexpected finding-id-conflict: {violations:?}"
    );
}

#[test]
fn gate_finding_conflict_02_duplicate_distinct_findings_fail_gate_with_finding_id_conflict() {
    let dir = minimal_local_repo();
    let r = dir.path();
    let tier = GitTier::new(r.join(".canon/ledger"));
    let change = ChangeId::parse("c").unwrap();
    let sha1 = Sha::parse("1111111111111111111111111111111111111111").unwrap();
    let t0 = Utc::now();

    // Two distinct findings sharing `(c, 1, 1)` — both closed `fixed`, and no `block_on_findings` policy!
    let first = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            t0,
            Actor::new("alice", RoleId::parse("reviewer").unwrap()),
        ),
        change.clone(),
        1,
        1,
        FindingSeverity::Note,
        "alice",
        "first colliding finding",
    )
    .fixed_by(sha1.clone());
    let second = Finding::new(
        Envelope::current(
            RecordKind::Finding,
            t0 + chrono::Duration::seconds(2),
            Actor::new("bob", RoleId::parse("reviewer").unwrap()),
        ),
        change,
        1,
        1,
        FindingSeverity::Note,
        "bob",
        "second colliding finding",
    )
    .fixed_by(sha1);

    let first_receipt = tier.write(&first).unwrap();
    let _second_receipt = tier.write(&second).unwrap();

    let gate = run(r, &["gate", "check", "--json"]);
    assert_eq!(
        gate.status.code(),
        Some(1),
        "duplicate finding ids must fail gate check: {}",
        text(&gate)
    );
    let violations = json(&gate)["data"]["violations"]
        .as_array()
        .unwrap()
        .clone();
    let conflict = violations
        .iter()
        .find(|v| v["class"].as_str() == Some("finding-id-conflict"))
        .unwrap_or_else(|| panic!("expected finding-id-conflict in {violations:?}"));
    assert_eq!(conflict["subject"].as_str(), Some("c#1.1"));
    let detail = conflict["message"].as_str().unwrap();
    assert!(detail.contains("alice"), "detail must name alice: {detail}");
    assert!(detail.contains("bob"), "detail must name bob: {detail}");
    assert!(
        detail.contains("c_1_1") && detail.contains("--seq 2"),
        "detail must name id and next free seq: {detail}"
    );

    // Removing one colliding record clears the violation.
    std::fs::remove_file(r.join(".canon/ledger").join(&first_receipt.location)).unwrap();
    let gate_after = run(r, &["gate", "check", "--json"]);
    assert!(
        gate_after.status.success(),
        "removing colliding record must clear finding-id-conflict: {}",
        text(&gate_after)
    );
}
