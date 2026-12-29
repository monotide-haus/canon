//! End-to-end 0.58a format redesign contract tests (F1–F6, `canon-0-58-format`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use canon_model::jcs::record_jcs_digest;
use canon_model::RecordKind;
use canon_store::git_tier::GitTier;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn canon_as(repo: &Path, role: &str, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .env("CANON_ROLE", role)
        .current_dir(repo)
        .output()
        .expect("spawn canon")
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?} failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "invalid json ({e}):\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn write_file(repo: &Path, rel: &str, content: &str) {
    let p = repo.join(rel);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(p, content).unwrap();
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut entries = Vec::new();
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.file_name().and_then(|n| n.to_str()) == Some(".git") {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.is_file() {
                let rel = p.strip_prefix(base).unwrap().to_path_buf();
                if rel.to_string_lossy().ends_with(".lock") || records::is_derived_index(&rel) {
                    continue;
                }
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    walk(root, root, &mut entries);
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn complete_brief() -> &'static str {
    "# Add Login\n\n\
## Intent\n\nAdd Login\n\nUsers need to authenticate.\n\n\
## Desired outcome\n\nUsers sign in cleanly. ==**Every sign-in issues a session.**==\n\n\
## User flow\n\n1. F1 User submits credentials → session opens. ==**Only valid credentials open a session.**==\n\n\
## Step detail\n\n### F1 Submit\n\nValidate credentials and issue token. ==**Invalid passwords fail closed.**==\n\n\
## Acceptance\n\n- F1: valid credentials open a session; invalid fail closed. ==**Both paths are tested.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nOAuth.\n"
}

fn seed_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    write_file(
        r,
        "canon.yaml",
        "storage:\n  attachments: git\nwrite:\n  promote: auto\n",
    );
    policy::put(r, "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n");
    write_file(
        r,
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\
  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n\
  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\
  @subject:auth\n\
  @flow:add-login.F1\n\
  @auth.login.01\n\
  Scenario: Valid credentials open a session\n\
    When the user submits valid credentials\n\
    Then a session is opened\n\n\
  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\
  @subject:auth\n\
  @flow:add-login.F1\n\
  @case:failure\n\
  @auth.login.02\n\
  Scenario: Invalid password is refused\n\
    When the user submits an invalid password\n\
    Then the sign-in is refused\n",
    );
    write_file(
        r,
        "src/auth.rs",
        "fn a() {}\nfn login() {\n    verify();\n}\nfn b() {}\n",
    );
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "seed"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "auth", "--domain", "app", "--title", "Auth",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "add-login",
            "--subject",
            "auth",
            "--title",
            "Add Login",
            "--actor",
            "author-1",
            "--session",
            "sess-author",
        ],
    );
    write_file(r, ".canon/changes/add-login/brief.md", complete_brief());
    ok(
        r,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Approved.",
        ],
    );
    ok(r, &["inventory", "sync"]);
    git(r, &["add", "-A"]);
    git(r, &["commit", "-q", "-m", "approved"]);
    dir
}

fn ledger_files(repo: &Path, kind: &str) -> Vec<PathBuf> {
    records::record_files(&repo.join(".canon/ledger").join(format!("kind={kind}")))
}

/// The bytes of a file that holds `record` alone: one line for evidence, indented JSON for any other kind.
fn file_bytes(record: &Value) -> Vec<u8> {
    if record["kind"] == "evidence" {
        format!("{record}\n").into_bytes()
    } else {
        serde_json::to_vec_pretty(record).unwrap()
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn shown_digest(repo: &Path, change: &str) -> String {
    let out = ok(repo, &["briefs", "get", change, "--body", "--json"]);
    json_of(&out)["data"]["digest"]
        .as_str()
        .unwrap()
        .to_string()
}

// ── F1: Envelope (digest, authority, activity) ──

#[test]
fn format_envelope_01_digest_authority_activity_and_tamper_failure() {
    let dir = seed_repo();
    let r = dir.path();

    let policy_bytes = std::fs::read(r.join(".canon/policy.yaml")).unwrap();
    let policy_sha = format!("sha256:{:x}", Sha256::digest(&policy_bytes));

    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test auth_login_01",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--verification",
            "faithful",
            "--summary",
            "login verified",
        ],
    );

    let files = ledger_files(r, "evidence");
    assert_eq!(files.len(), 1);
    let rec = read_json(&files[0]);
    assert_eq!(
        rec["schema"],
        RecordKind::Evidence.schema_version(),
        "newest evidence generation: {rec}"
    );
    assert_eq!(rec["activity"], "verification", "{rec}");
    assert_eq!(rec["authority"], format!("policy:{policy_sha}"), "{rec}");
    assert_eq!(rec["verification"], "faithful", "{rec}");
    assert!(rec.get("verdict").is_none(), "{rec}");
    let expected_digest = record_jcs_digest(&rec).unwrap();
    assert_eq!(rec["digest"].as_str(), Some(expected_digest.as_str()));

    // Failure path 1: edit policy after approval -> new record carries `unapproved-policy`.
    write_file(
        r,
        ".canon/policy.yaml",
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n# edited\n",
    );
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.02",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test auth_login_02",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--verification",
            "faithful",
            "--summary",
            "failure path verified",
        ],
    );
    let second = ledger_files(r, "evidence")
        .into_iter()
        .map(|p| read_json(&p))
        .find(|v| v["scenario_id"] == "auth.login.02")
        .expect("second evidence");
    assert_eq!(second["authority"], "unapproved-policy", "{second}");

    // Failure path 2: tamper committed record body -> gate check reports `record-digest-mismatch`.
    let mut tampered = rec;
    tampered["evidence_note"]["summary"] = json!("tampered summary");
    let tampered_bytes = file_bytes(&tampered);
    std::fs::write(&files[0], &tampered_bytes).unwrap();
    let gate_out = canon(r, &["gate", "check", "--json"]);
    assert!(!gate_out.status.success());
    let gate_json = json_of(&gate_out);
    let text = gate_json.to_string();
    assert!(
        text.contains("record-digest-mismatch"),
        "expected record-digest-mismatch: {gate_json}"
    );
}

#[test]
fn format_envelope_02_legacy_generations_pass_and_malformed_fail_closed() {
    let dir = seed_repo();
    let r = dir.path();

    // Plant valid legacy gen-1 evidence (no digest/authority/activity, uses `verdict`).
    let tier = GitTier::new(r.join(".canon/ledger"));
    let legacy = json!({
        "schema": 1,
        "kind": "evidence",
        "at": "2026-10-10T00:00:00Z",
        "actor": {"agent_id": "impl-legacy", "role": "implementer"},
        "project_id": "root",
        "scenario_id": "auth.login.01",
        "verdict": "faithful",
        "evidence": {"kind": "test-run", "ref": "cargo test"},
        "run_seq": 1
    });
    let rel =
        canon_store::partition::expected_relative_path(RecordKind::Evidence, &legacy).unwrap();
    let abs = r.join(".canon/ledger").join(&rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    std::fs::write(&abs, file_bytes(&legacy)).unwrap();

    // Also satisfy auth.login.02 so gate passes cleanly.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.02",
            "--project",
            "root",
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
            "--verification",
            "faithful",
        ],
    );
    let clean_gate = canon(r, &["gate", "check", "--json"]);
    assert!(
        clean_gate.status.success(),
        "legacy + newest should pass gate: {}",
        String::from_utf8_lossy(&clean_gate.stdout)
    );

    // Failure path: 3 malformed records -> `record-malformed` in gate check.
    let cases = [
        (
            "DIGEST_MISSING",
            RecordKind::Evidence,
            json!({
                "schema": 2,
                "kind": "evidence",
                "at": "2026-10-11T00:00:00Z",
                "actor": {"agent_id": "a", "role": "implementer"},
                "authority": "unapproved-policy",
                "activity": "verification",
                "project_id": "root",
                "scenario_id": "auth.login.01",
                "verification": "faithful",
                "run_seq": 2
            }),
        ),
        (
            "HYBRID_FIELDS",
            RecordKind::Evidence,
            json!({
                "schema": 1,
                "kind": "evidence",
                "at": "2026-10-11T00:00:01Z",
                "actor": {"agent_id": "a", "role": "implementer"},
                "digest": format!("sha256:{}", "0".repeat(64)),
                "project_id": "root",
                "scenario_id": "auth.login.01",
                "verdict": "faithful",
                "run_seq": 3
            }),
        ),
        (
            "UNKNOWN_GENERATION",
            RecordKind::Review,
            json!({
                "schema": 4,
                "kind": "review",
                "at": "2026-10-11T00:00:02Z",
                "actor": {"agent_id": "rev", "role": "reviewer"},
                "project_id": "root",
                "scenario_id": "auth.login.01",
                "reviewer": "rev",
                "pin": "abc",
                "original_spec_ref": "spec"
            }),
        ),
    ];

    for (reason, kind, body) in cases {
        let p = canon_store::partition::expected_relative_path(kind, &body).unwrap();
        let bytes = file_bytes(&body);

        // 1) Ledger route: gate check -> record-malformed, query -> RECORD_CORRUPT with reason.
        let target = r.join(".canon/ledger").join(&p);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, &bytes).unwrap();

        let out = canon(r, &["gate", "check", "--json"]);
        assert!(!out.status.success(), "{reason} must fail gate");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("record-malformed") && text.contains(reason),
            "expected record-malformed + {reason}: {text}"
        );
        let q = canon(r, &["query", "--kind", kind.as_str(), "--json"]);
        assert_eq!(
            q.status.code(),
            Some(2),
            "{reason} query must refuse: {}",
            String::from_utf8_lossy(&q.stdout)
        );
        let qj = json_of(&q);
        assert_eq!(qj["error"]["code"], "RECORD_CORRUPT", "{qj}");
        assert_eq!(qj["error"]["reason"], reason, "{qj}");
        std::fs::remove_file(&target).unwrap();

        // 2) Archive route: query --history refuses with RECORD_CORRUPT + reason.
        let arch = r.join(".canon/archive").join(&p);
        std::fs::create_dir_all(arch.parent().unwrap()).unwrap();
        std::fs::write(&arch, &bytes).unwrap();
        let qa = canon(
            r,
            &["query", "--kind", kind.as_str(), "--history", "--json"],
        );
        assert_eq!(
            qa.status.code(),
            Some(2),
            "{reason} archive query must refuse: {}",
            String::from_utf8_lossy(&qa.stdout)
        );
        let qaj = json_of(&qa);
        assert_eq!(qaj["error"]["code"], "RECORD_CORRUPT", "{qaj}");
        assert_eq!(qaj["error"]["reason"], reason, "{qaj}");
        std::fs::remove_file(&arch).unwrap();

        // 3) Staging route (evidence/finding/divergence): gate promote refuses with RECORD_CORRUPT + reason and writes nothing.
        if matches!(
            kind,
            RecordKind::Evidence | RecordKind::Finding | RecordKind::Divergence
        ) {
            let staged = r.join(".canon/ledger/_staging").join(&p);
            std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
            std::fs::write(&staged, &bytes).unwrap();
            let pr = canon(r, &["gate", "promote", "--json"]);
            assert_eq!(
                pr.status.code(),
                Some(2),
                "{reason} promote must refuse: {}",
                String::from_utf8_lossy(&pr.stdout)
            );
            let prj = json_of(&pr);
            assert_eq!(prj["error"]["code"], "RECORD_CORRUPT", "{prj}");
            assert_eq!(prj["error"]["reason"], reason, "{prj}");
            assert!(
                !target.exists(),
                "refused promotion must write nothing to ledger"
            );
            std::fs::remove_file(&staged).unwrap();
        }
    }
    // Also verify UNKNOWN_GENERATION on the staging route with a gen-99 Evidence record.
    let staged_unknown = json!({
        "schema": 99,
        "kind": "evidence",
        "at": "2026-06-01T00:00:00Z",
        "actor": {"agent_id": "bad", "role": "implementer"},
        "authority": "unapproved-policy",
        "activity": "verification",
        "project_id": "root",
        "scenario_id": "auth.login.01",
        "verification": "faithful",
        "surface": ["src/auth.rs"],
        "run_seq": 1,
        "round": 1
    });
    let staged_p =
        canon_store::partition::expected_relative_path(RecordKind::Evidence, &staged_unknown)
            .unwrap();
    let staged_path = r.join(".canon/ledger/_staging").join(&staged_p);
    std::fs::create_dir_all(staged_path.parent().unwrap()).unwrap();
    std::fs::write(&staged_path, file_bytes(&staged_unknown)).unwrap();
    let pr_u = canon(r, &["gate", "promote", "--json"]);
    assert_eq!(
        pr_u.status.code(),
        Some(2),
        "UNKNOWN_GENERATION promote must refuse"
    );
    let pr_uj = json_of(&pr_u);
    assert_eq!(pr_uj["error"]["code"], "RECORD_CORRUPT", "{pr_uj}");
    assert_eq!(pr_uj["error"]["reason"], "UNKNOWN_GENERATION", "{pr_uj}");
    std::fs::remove_file(&staged_path).unwrap();
    let _ = tier;
}

#[test]
fn format_envelope_02_overlay_optional_digest_and_tamper_failure() {
    let dir = seed_repo();
    let r = dir.path();
    let tier = GitTier::new(r.join(".canon/ledger"));

    // Valid overlay with JCS digest passes `scan_namespaced_kind`.
    let mut overlay = json!({
        "schema": 1,
        "kind": "demo.note",
        "at": "2026-10-10T00:00:00Z",
        "actor": {"agent_id": "plugin"},
        "project_id": "root",
        "scenario_id": "auth.login.01",
        "note": "hello"
    });
    let dig = record_jcs_digest(&overlay).unwrap();
    overlay["digest"] = json!(dig);
    let join_keys = vec!["root".to_string(), "auth.login.01".to_string()];
    let loc = tier
        .write_namespaced(
            "demo.note",
            &join_keys,
            canon_model::RawRecord(overlay.clone()),
        )
        .unwrap()
        .location;
    let (recs, viols) = tier.scan_namespaced_kind("demo.note").unwrap();
    assert_eq!(recs.len(), 1);
    assert!(viols.is_empty(), "{viols:?}");

    // Tamper the overlay body AND rename filename to match new body hash so only JCS `digest` fails.
    let mut bad = overlay;
    bad["note"] = json!("tampered");
    let bad_path = r.join(".canon/ledger").join(&loc);
    std::fs::remove_file(&bad_path).unwrap();
    let new_loc = tier
        .write_namespaced("demo.note", &join_keys, canon_model::RawRecord(bad))
        .unwrap()
        .location;
    assert!(!new_loc.is_empty());

    let gate = canon(r, &["gate", "check", "--json"]);
    assert!(!gate.status.success());
    let text = String::from_utf8_lossy(&gate.stdout);
    assert!(
        text.contains("record-digest-mismatch"),
        "expected overlay record-digest-mismatch: {text}"
    );
}

// ── F2: Decision provenance, format-2 sidecar, crash recovery ──

#[test]
fn format_provenance_01_relayed_brief_format2_crash_recovery_and_failures() {
    let dir = seed_repo();
    let r = dir.path();
    // Create a fresh unapproved change.
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "add-mfa",
            "--subject",
            "auth",
            "--title",
            "Add MFA",
            "--actor",
            "author-1",
            "--session",
            "sess-author",
        ],
    );
    write_file(r, ".canon/changes/add-mfa/brief.md", complete_brief());
    let digest = shown_digest(r, "add-mfa");
    let digest_arg = format!("add-mfa={digest}");

    // Failure path: missing --relay-ref -> QUOTE_REQUIRED, writes nothing.
    let before = snapshot_tree(r);
    let missing_ref = canon_as(
        r,
        "planner",
        &[
            "briefs",
            "approve",
            "add-mfa",
            "--approver",
            "Ana",
            "--note",
            "Ship MFA.",
            "--relayed-via",
            "ask",
            "--actor",
            "plan-1",
            "--digest",
            &digest_arg,
            "--json",
        ],
    );
    assert_eq!(missing_ref.status.code(), Some(2));
    assert_eq!(json_of(&missing_ref)["error"]["reason"], "QUOTE_REQUIRED");
    assert_eq!(snapshot_tree(r), before);

    // Failure path: invalid --relay-ref -> QUOTE_INVALID, writes nothing.
    let bad_ref = canon_as(
        r,
        "planner",
        &[
            "briefs",
            "approve",
            "add-mfa",
            "--approver",
            "Ana",
            "--note",
            "Ship MFA.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "not-a-source",
            "--actor",
            "plan-1",
            "--digest",
            &digest_arg,
            "--json",
        ],
    );
    assert_eq!(bad_ref.status.code(), Some(2));
    assert_eq!(json_of(&bad_ref)["error"]["reason"], "QUOTE_INVALID");
    assert_eq!(snapshot_tree(r), before);

    // Happy path: valid relayed approval writes format-2 sidecar + `(approval)` marker on line.
    let approved = canon_as(
        r,
        "planner",
        &[
            "briefs",
            "approve",
            "add-mfa",
            "--approver",
            "Ana",
            "--note",
            "Ship MFA.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "session:sess-human#4",
            "--actor",
            "plan-1",
            "--digest",
            &digest_arg,
            "--json",
        ],
    );
    assert!(
        approved.status.success(),
        "{}",
        String::from_utf8_lossy(&approved.stdout)
    );
    let brief_text = std::fs::read_to_string(r.join(".canon/changes/add-mfa/brief.md")).unwrap();
    assert!(brief_text.contains("(approval)"), "{brief_text}");
    // 0.58b F4: relayed provenance lives directly on the `change_state` `approved` record, not `approval-relay.json`.
    assert!(!r
        .join(".canon/changes/add-mfa/approval-relay.json")
        .exists());
    let cs_records: Vec<Value> = ledger_files(r, "change_state")
        .iter()
        .map(|p| read_json(p))
        .filter(|v| v["change_id"] == "add-mfa" && v["state"] == "approved")
        .collect();
    assert_eq!(cs_records.len(), 1, "{cs_records:?}");
    assert_eq!(cs_records[0]["on_behalf_of"], "Ana");
    assert_eq!(
        cs_records[0]["quoted_from"]["source"],
        "session:sess-human#4"
    );
    assert_eq!(cs_records[0]["quoted_from"]["via"], "ask");
    assert_eq!(cs_records[0]["quoted_from"]["exact"], "Ship MFA.");

    // Digest is identical with or without `(approval)`.
    let without_approval_mark = brief_text.replace(" (approval)", "");
    assert_eq!(
        canon_cli::brief_bind::bind(r, &brief_text).unwrap().0,
        canon_cli::brief_bind::bind(r, &without_approval_mark)
            .unwrap()
            .0
    );

    // Display-line repair: removing `Approved:` from brief.md leaves the `change_state` approved record intact,
    // and rerunning `briefs approve` repairs the display line without duplicating `change_state`.
    write_file(r, ".canon/changes/add-mfa/brief.md", complete_brief());
    let recover = canon_as(
        r,
        "planner",
        &[
            "briefs",
            "approve",
            "add-mfa",
            "--approver",
            "Ana",
            "--note",
            "Ship MFA.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "session:sess-human#4",
            "--actor",
            "plan-1",
            "--digest",
            &digest_arg,
            "--json",
        ],
    );
    assert!(
        recover.status.success(),
        "{}",
        String::from_utf8_lossy(&recover.stdout)
    );
    let recovered_brief =
        std::fs::read_to_string(r.join(".canon/changes/add-mfa/brief.md")).unwrap();
    assert!(
        recovered_brief.contains("(approval)"),
        "recovery repairs display line: {recovered_brief}"
    );
}

#[test]
fn format_provenance_02_relayed_change_state_and_policy_provenance_failures() {
    let dir = seed_repo();
    let r = dir.path();

    // Relayed defer without --relay-ref -> QUOTE_REQUIRED.
    let before = snapshot_tree(r);
    let no_ref = canon_as(
        r,
        "planner",
        &[
            "changes",
            "defer",
            "add-login",
            "--reason",
            "Waiting on SSO.",
            "--ref",
            "https://example.com/issues/9",
            "--approver",
            "Ana",
            "--relayed-via",
            "ask",
            "--actor",
            "plan-1",
            "--json",
        ],
    );
    assert_eq!(no_ref.status.code(), Some(2));
    assert_eq!(json_of(&no_ref)["error"]["reason"], "QUOTE_REQUIRED");
    assert_eq!(snapshot_tree(r), before);

    // Relayed defer with valid --relay-ref -> writes on_behalf_of + authority: decision:<source> + quoted_from.
    let deferred = canon_as(
        r,
        "planner",
        &[
            "changes",
            "defer",
            "add-login",
            "--reason",
            "Waiting on SSO.",
            "--ref",
            "https://example.com/issues/9",
            "--approver",
            "Ana",
            "--relayed-via",
            "ask",
            "--relay-ref",
            "issue:9",
            "--actor",
            "plan-1",
            "--json",
        ],
    );
    assert!(
        deferred.status.success(),
        "{}",
        String::from_utf8_lossy(&deferred.stdout)
    );
    let cs_files = ledger_files(r, "change_state");
    assert_eq!(
        cs_files.len(),
        2,
        "approved + deferred change_state records"
    );
    let cs = cs_files
        .iter()
        .map(|p| read_json(p))
        .find(|v| v["state"] == "deferred")
        .expect("deferred change_state record");
    assert_eq!(cs["on_behalf_of"], "Ana");
    assert_eq!(cs["authority"], "decision:issue:9");
    assert_eq!(cs["activity"], "deferral");
    assert_eq!(cs["quoted_from"]["source"], "issue:9");
    assert_eq!(cs["quoted_from"]["exact"], "Waiting on SSO.");

    // Relayed changes defer/drop/reopen with blank --reason refuse with QUOTE_REQUIRED at `/reason`.
    for verb in ["defer", "drop", "reopen"] {
        let blank = canon_as(
            r,
            "planner",
            &[
                "changes",
                verb,
                "add-login",
                "--approver",
                "Ana",
                "--reason",
                "   ",
                "--ref",
                "issue:11",
                "--relayed-via",
                "chat",
                "--relay-ref",
                "issue:11",
                "--actor",
                "agent-1",
                "--json",
            ],
        );
        assert_eq!(
            blank.status.code(),
            Some(2),
            "relayed changes {verb} blank reason must refuse"
        );
        let j = json_of(&blank);
        assert_eq!(j["error"]["code"], "INPUT_INVALID", "{j}");
        assert_eq!(j["error"]["reason"], "QUOTE_REQUIRED", "{j}");
        assert_eq!(j["error"]["field"], "/reason", "{j}");
    }

    // Relayed divergences accept missing --relay-ref refuses with QUOTE_REQUIRED.
    let div_bad = canon_as(
        r,
        "reviewer",
        &[
            "divergences",
            "accept",
            "auth.login.01",
            "--reason",
            "Known gap",
            "--tracking",
            "issue:55",
            "--actor",
            "agent-1",
            "--role",
            "reviewer",
            "--approver",
            "Ana",
            "--note",
            "Accepted.",
            "--relayed-via",
            "chat",
            "--json",
        ],
    );
    assert_eq!(
        div_bad.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&div_bad.stdout)
    );
    assert_eq!(json_of(&div_bad)["error"]["reason"], "QUOTE_REQUIRED");
    // Direct policy approve writes meaning: approval with no relay.
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "Looks good.",
        ],
    );
    let pol = read_json(&r.join(".canon/policy.approval.json"));
    assert_eq!(pol["format"], 2);
    // Reopen deferred `add-login` via relayed `changes reopen`, then verify
    // `briefs approve` rerun with a different --relay-ref refuses with APPROVAL_PROVENANCE_CONFLICT.
    let reopened = canon_as(
        r,
        "planner",
        &[
            "changes",
            "reopen",
            "add-login",
            "--approver",
            "Ana",
            "--reason",
            "SSO ready.",
            "--ref",
            "issue:12",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "issue:12",
            "--actor",
            "agent-1",
            "--json",
        ],
    );
    assert!(
        reopened.status.success(),
        "{}",
        String::from_utf8_lossy(&reopened.stdout)
    );
    let digest = shown_digest(r, "add-login");
    let d_arg = format!("add-login={digest}");
    let first_ok = canon_as(
        r,
        "planner",
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Ship login.",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "issue:100",
            "--actor",
            "agent-1",
            "--digest",
            &d_arg,
            "--json",
        ],
    );
    assert!(
        first_ok.status.success(),
        "{}",
        String::from_utf8_lossy(&first_ok.stdout)
    );
    let conflict = canon_as(
        r,
        "planner",
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Ship login.",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "issue:999",
            "--actor",
            "agent-1",
            "--digest",
            &d_arg,
            "--json",
        ],
    );
    assert_eq!(
        conflict.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&conflict.stdout)
    );
    let cj = json_of(&conflict);
    assert_eq!(cj["error"]["code"], "INPUT_INVALID", "{cj}");
    assert_eq!(
        cj["error"]["reason"], "APPROVAL_PROVENANCE_CONFLICT",
        "{cj}"
    );
}

// ── F3: Verification vs. Validation, ALCOA+, Ranged --file-ref ──

#[test]
fn format_evidence_01_verification_validation_decision_table_and_refusals() {
    let dir = seed_repo();
    let r = dir.path();

    // Failure path: --verdict is refused as unknown argument.
    let old_flag = canon(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--verdict",
            "faithful",
            "--json",
        ],
    );
    assert_eq!(old_flag.status.code(), Some(2));
    assert_eq!(json_of(&old_flag)["error"]["code"], "INPUT_INVALID");
    assert_eq!(json_of(&old_flag)["error"]["field"], "/verdict");

    // Failure path: --validation with --verification is refused and writes nothing.
    let before = snapshot_tree(r);
    let both = canon(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "device-check",
            "--ref",
            "manual",
            "--role",
            "reviewer",
            "--verification",
            "faithful",
            "--validation",
            "faithful",
            "--json",
        ],
    );
    assert_eq!(both.status.code(), Some(2));
    assert_eq!(json_of(&both)["error"]["code"], "INPUT_INVALID");
    assert_eq!(snapshot_tree(r), before);

    // Validation-only divergent scenario reads uncovered (never divergent/validated/accepted).
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "device-check",
            "--ref",
            "iphone check",
            "--role",
            "reviewer",
            "--actor",
            "qa-1",
            "--session",
            "sess-qa",
            "--validation",
            "divergent",
            "--summary",
            "button clipped",
        ],
    );
    let st = json_of(&ok(r, &["status", "--json"]))["data"].clone();
    assert_eq!(st["statusVersion"], 6);
    let subj = st["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "auth")
        .unwrap();
    assert_eq!(subj["evidenced"], 0);
    assert_eq!(subj["divergent"], 0);
    assert_eq!(subj["validated"], 0);

    // Accept the divergent validation while scenario has no verification yet.
    ok(
        r,
        &[
            "divergences",
            "accept",
            "auth.login.01",
            "--project",
            "root",
            "--actor",
            "rev-1",
            "--session",
            "sess-rev",
            "--role",
            "reviewer",
            "--reason",
            "Known layout issue",
            "--tracking",
            "https://example.com/issues/55",
        ],
    );
    // Still uncovered until verified.
    let st2 = json_of(&ok(r, &["status", "--json"]))["data"].clone();
    let subj2 = st2["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "auth")
        .unwrap();
    assert_eq!(subj2["evidenced"], 0);
    assert_eq!(subj2["divergent"], 0);

    // Now add faithful verification: unexpired validation acceptance covers the divergent validation.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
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
            "--verification",
            "faithful",
        ],
    );
    let st3 = json_of(&ok(r, &["status", "--json"]))["data"].clone();
    let subj3 = st3["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "auth")
        .unwrap();
    assert_eq!(subj3["evidenced"], 1);
    assert_eq!(subj3["divergent"], 0);
    assert_eq!(subj3["validated"], 0);

    // Add faithful validation for auth.login.02 + verification -> counted in `validated`.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.02",
            "--project",
            "root",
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
            "--verification",
            "faithful",
        ],
    );
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.02",
            "--project",
            "root",
            "--class",
            "device-check",
            "--ref",
            "device run",
            "--role",
            "reviewer",
            "--actor",
            "qa-1",
            "--session",
            "sess-qa",
            "--validation",
            "faithful",
        ],
    );
    let st4 = json_of(&ok(r, &["status", "--json"]))["data"].clone();
    let subj4 = st4["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "auth")
        .unwrap();
    assert_eq!(subj4["evidenced"], 2);
    assert_eq!(subj4["validated"], 1);
}

#[test]
fn format_evidence_02_alcoa_summary_and_ranged_file_ref_failures() {
    let dir = seed_repo();
    let r = dir.path();

    // Flip verification on the same code tree -> `evidence-inconsistent` advisory + ALCOA+ counts.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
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
            "--verification",
            "divergent",
            "--summary",
            "first failed",
        ],
    );
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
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
            "--verification",
            "faithful",
            "--summary",
            "passed on same tree",
        ],
    );
    let gate = json_of(&canon(r, &["gate", "check", "--json"]));
    assert!(
        gate["data"]["alcoa"]["original"]["noBoundSource"]
            .as_u64()
            .unwrap_or(0)
            >= 2,
        "ALCOA+ original summary missing: {gate}"
    );
    assert!(
        gate.to_string().contains("evidence-inconsistent"),
        "expected evidence-inconsistent advisory: {gate}"
    );

    // Ranged --file-ref stores file_quote; out-of-bounds refuses with FILE_REF_UNREADABLE.
    let bad_range = canon(
        r,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "bad range",
            "--file-ref",
            "src/auth.rs:99-105",
            "--json",
        ],
    );
    assert_eq!(bad_range.status.code(), Some(2));
    assert_eq!(
        json_of(&bad_range)["error"]["reason"],
        "FILE_REF_UNREADABLE"
    );

    ok(
        r,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "check verify call",
            "--file-ref",
            "src/auth.rs:2-3",
        ],
    );
    let listed = json_of(&ok(
        r,
        &["findings", "list", "--change", "add-login", "--json"],
    ));
    let f0 = &listed["data"]["items"][0];
    assert_eq!(f0["fileRef"], "src/auth.rs:2-3", "{listed}");
    assert!(
        f0["fileQuote"]["exact"]
            .as_str()
            .unwrap_or("")
            .contains("fn login()"),
        "expected fileQuote.exact: {f0}"
    );
}

// ── F4: Kind registry ──

#[test]
fn format_registry_01_kinds_registry_lists_stable_and_withdrawn_kinds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let schemas_dir = root.join("crates/canon-model/schemas");
    let kinds = read_json(&schemas_dir.join("kinds.json"));
    let list = kinds["kinds"].as_array().expect("kinds array");
    let stable: Vec<&Value> = list.iter().filter(|k| k["state"] == "stable").collect();
    let withdrawn: Vec<&str> = list
        .iter()
        .filter(|k| k["state"] == "withdrawn")
        .filter_map(|k| k["id"].as_str())
        .collect();
    assert_eq!(stable.len(), 13, "expected 13 stable closed kinds");
    assert_eq!(withdrawn, vec!["session", "event", "handoff"]);
    for entry in &stable {
        let schema_path = entry["schema"]["path"].as_str().expect("schema.path");
        let bytes = std::fs::read(root.join(schema_path)).unwrap();
        let actual = format!("sha256:{:x}", Sha256::digest(&bytes));
        assert_eq!(entry["schema_digest"].as_str(), Some(actual.as_str()));
        assert_eq!(
            entry["decision"].as_str(),
            Some(canon_model::kind_registry::LAST_KIND_DECISION)
        );
    }
    assert!(kinds.get("dublin_core").is_some());
}

#[test]
fn format_registry_02_incompatible_schema_changes_fail_stability_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let review_base = read_json(&root.join("crates/canon-model/schemas/review.schema.json"));
    let mut review_req = review_base.clone();
    review_req["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("brand_new_required"));
    assert!(
        !canon_model::kind_registry::check_schema_compatibility(&review_base, &review_req)
            .is_empty(),
        "adding a required field in review must fail structural stability"
    );

    let closed_base = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "status": { "type": "string", "enum": ["a", "b"] }
        }
    });
    let mut closed_prop = closed_base.clone();
    closed_prop["properties"]["extra"] = json!({ "type": "string" });
    assert!(
        !canon_model::kind_registry::check_schema_compatibility(&closed_base, &closed_prop)
            .is_empty(),
        "adding a property to a closed object must fail structural stability"
    );
    let mut enum_added = closed_base.clone();
    enum_added["properties"]["status"]["enum"] = json!(["a", "b", "c"]);
    assert!(
        !canon_model::kind_registry::check_schema_compatibility(&closed_base, &enum_added)
            .is_empty(),
        "adding a variant to a closed enum must fail structural stability"
    );
}

// ── F5: Locations as JSON Pointers ──

#[test]
fn format_pointer_02_finding_pointer_resolves_across_archive_and_refuses_bad_targets() {
    let dir = seed_repo();
    let r = dir.path();

    // Write two evidence records so the first moves to archive on compact.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test 1",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--verification",
            "divergent",
            "--summary",
            "first run",
        ],
    );
    let first_path = ledger_files(r, "evidence").remove(0);
    let first_rel = first_path
        .strip_prefix(r)
        .unwrap()
        .to_string_lossy()
        .to_string();
    let first_digest = read_json(&first_path)["digest"]
        .as_str()
        .unwrap()
        .to_string();

    // Failure path 1: unresolved pointer -> POINTER_UNRESOLVED, writes nothing.
    let before = snapshot_tree(r);
    let bad_ptr = canon(
        r,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "bad pointer",
            "--pointer",
            &format!("{first_rel}#/does/not/exist"),
            "--json",
        ],
    );
    assert_eq!(bad_ptr.status.code(), Some(2));
    assert_eq!(json_of(&bad_ptr)["error"]["reason"], "POINTER_UNRESOLVED");
    assert_eq!(snapshot_tree(r), before);

    // Failure path 1b: parent traversal, absolute paths, and non-record JSON outside kind=* refuse.
    write_file(
        r,
        "outside.json",
        &serde_json::to_string(&json!({ "digest": first_digest, "x": 1 })).unwrap(),
    );
    for bad_target in [
        format!("../{first_rel}#/verification"),
        format!("{}#/verification", first_path.display()),
        "outside.json#/x".to_string(),
    ] {
        let refused = canon(
            r,
            &[
                "findings",
                "create",
                "--change",
                "add-login",
                "--round",
                "1",
                "--seq",
                "1",
                "--severity",
                "blocker",
                "--introduced-unknown",
                "--actor",
                "rev-1",
                "--summary",
                "bad pointer path",
                "--pointer",
                &bad_target,
                "--json",
            ],
        );
        assert_eq!(refused.status.code(), Some(2), "{bad_target}");
        assert_eq!(
            json_of(&refused)["error"]["reason"],
            "POINTER_UNRESOLVED",
            "{bad_target}"
        );
    }
    std::fs::remove_file(r.join("outside.json")).unwrap();

    // Failure path 2: pointer into legacy gen-1 record -> POINTER_TARGET_LEGACY.
    let legacy = json!({
        "schema": 1,
        "kind": "evidence",
        "at": "2026-10-09T00:00:00Z",
        "actor": {"agent_id": "legacy", "role": "implementer"},
        "project_id": "root",
        "scenario_id": "auth.login.02",
        "verdict": "faithful",
        "run_seq": 1
    });
    let leg_rel =
        canon_store::partition::expected_relative_path(RecordKind::Evidence, &legacy).unwrap();
    let leg_abs = r.join(".canon/ledger").join(&leg_rel);
    std::fs::create_dir_all(leg_abs.parent().unwrap()).unwrap();
    std::fs::write(&leg_abs, file_bytes(&legacy)).unwrap();
    let leg_arg = format!(".canon/ledger/{}#/verdict", leg_rel.display());
    let legacy_ptr = canon(
        r,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "legacy target",
            "--pointer",
            &leg_arg,
            "--json",
        ],
    );
    assert_eq!(legacy_ptr.status.code(), Some(2));
    assert_eq!(
        json_of(&legacy_ptr)["error"]["reason"],
        "POINTER_TARGET_LEGACY"
    );

    // Happy path: create finding pointing at first record's `/verification`, then archive first record and close finding.
    ok(
        r,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "blocker",
            "--introduced-unknown",
            "--actor",
            "rev-1",
            "--summary",
            "pointer works",
            "--pointer",
            &format!("{first_rel}#/verification"),
        ],
    );
    // Supersede first evidence so it moves to archive.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test 2",
            "--role",
            "implementer",
            "--actor",
            "impl-1",
            "--session",
            "sess-impl",
            "--verification",
            "faithful",
            "--summary",
            "second run",
        ],
    );
    // Close finding and verify pointer round-trips and target digest stays intact across archive.
    ok(
        r,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "fixed by rerun",
            "--actor",
            "rev-1",
        ],
    );
    let listed = json_of(&ok(
        r,
        &["findings", "list", "--change", "add-login", "--json"],
    ));
    let f = &listed["data"]["items"][0];
    assert_eq!(f["pointer"]["digest"], first_digest, "{listed}");
    assert_eq!(f["pointer"]["pointer"], "/verification");
    assert_eq!(f["pointer"]["path"], first_rel);
    // Target was compacted to `.canon/archive/`, so `first_rel` no longer exists in ledger,
    // yet `findings list` resolves the pointer by `digest` across archive.
    assert!(
        !r.join(&first_rel).exists(),
        "compacted target should be out of live ledger"
    );
    assert_eq!(f["pointerResolved"]["archived"], true, "{listed}");
    assert!(
        f["pointerResolved"]["path"]
            .as_str()
            .is_some_and(|p| p.starts_with(".canon/archive/")),
        "expected archive path: {listed}"
    );
    assert_eq!(f["pointerResolved"]["value"], "divergent", "{listed}");
}

#[test]
fn format_pointer_01_json_pointer_fields_and_schema_walk() {
    let dir = seed_repo();
    let r = dir.path();

    // Single-argument refusal uses JSON Pointer `/session`.
    let bad_session = canon(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--session",
            " ",
            "--json",
        ],
    );
    assert_eq!(bad_session.status.code(), Some(2));
    assert_eq!(json_of(&bad_session)["error"]["field"], "/session");

    // Third batch item uses `/2/session`.
    let batch = json!([
        {"scenario": "auth.login.01", "project": "root", "class": "test-run", "ref": "t", "role": "implementer"},
        {"scenario": "auth.login.02", "project": "root", "class": "test-run", "ref": "t", "role": "implementer"},
        {"scenario": "auth.login.01", "project": "root", "class": "test-run", "ref": "t", "role": "implementer", "session": " "}
    ]);
    let bad_batch = canon(
        r,
        &["evidence", "add", "--input", &batch.to_string(), "--json"],
    );
    assert_eq!(bad_batch.status.code(), Some(2));
    assert_eq!(json_of(&bad_batch)["error"]["field"], "/2/session");

    // Nested key with `/` escapes to `~1`.
    let escaped = atip::pointer(["a/b", "c~d"]);
    assert_eq!(escaped, "/a~1b/c~0d");

    // Schema walk: every operation in `docs/cli/canon.cli.json` declares camelCase argument names
    // (never `--flag` spellings) and every error/validator in the spec is valid JSON Pointer targetable.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let spec = read_json(&root.join("docs/cli/canon.cli.json"));
    let answers = spec["answers"].as_array().expect("answers");
    let mut ops_checked = 0usize;
    for answer in answers {
        let data = &answer["data"];
        if data["kind"] != "operation" {
            continue;
        }
        ops_checked += 1;
        if let Some(args) = data["arguments"].as_array() {
            for arg in args {
                if let Some(obj) = arg.as_object() {
                    let name = obj["name"].as_str().expect("arg name");
                    assert!(
                        !name.starts_with('-'),
                        "argument name must not be a flag spelling: {name}"
                    );
                }
            }
        }
    }
    assert!(
        ops_checked > 50,
        "expected full CLI operation walk, got {ops_checked}"
    );
}

// ── F6: Mixed 0.57 / 0.58a fixture & caller audit ──

#[test]
fn format_consumer_01_mixed_057_058a_fixture_and_caller_audit() {
    let dir = seed_repo();
    let r = dir.path();

    // 1. Legacy 0.57 gen-1 evidence (`verdict: faithful`) for auth.login.01.
    let legacy_ev = json!({
        "schema": 1,
        "kind": "evidence",
        "at": "2026-10-10T00:00:00Z",
        "actor": {"agent_id": "impl-057", "role": "implementer"},
        "project_id": "root",
        "scenario_id": "auth.login.01",
        "verdict": "faithful",
        "evidence": {"kind": "test-run", "ref": "cargo test 057"},
        "run_seq": 1
    });
    let leg_rel =
        canon_store::partition::expected_relative_path(RecordKind::Evidence, &legacy_ev).unwrap();
    let leg_abs = r.join(".canon/ledger").join(&leg_rel);
    std::fs::create_dir_all(leg_abs.parent().unwrap()).unwrap();
    std::fs::write(&leg_abs, file_bytes(&legacy_ev)).unwrap();

    // 2. New 0.58a gen-2 verification + validation for auth.login.02.
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.02",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "cargo test 058a",
            "--role",
            "implementer",
            "--actor",
            "impl-058a",
            "--session",
            "sess-058a",
            "--verification",
            "faithful",
        ],
    );
    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.02",
            "--project",
            "root",
            "--class",
            "device-check",
            "--ref",
            "device 058a",
            "--role",
            "reviewer",
            "--actor",
            "qa-058a",
            "--session",
            "sess-qa",
            "--validation",
            "faithful",
        ],
    );

    // 3. `canon status`, `canon query --kind evidence`, `canon briefs get --body`, `canon gate check` all pass.
    let status = json_of(&ok(r, &["status", "--json"]))["data"].clone();
    assert_eq!(status["statusVersion"], 6);
    let subj = status["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "auth")
        .unwrap();
    assert_eq!(subj["evidenced"], 2);
    assert_eq!(subj["validated"], 1);

    let queried = json_of(&ok(r, &["query", "--kind", "evidence", "--json"]))["data"].clone();
    assert_eq!(queried["count"], 3);
    assert!(ok(r, &["gate", "check", "--json"]).status.success());

    // 4. Caller audit across skills, docs, and CHANGELOG.md.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let changelog = std::fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    assert!(
        changelog.contains("### Breaking")
            && changelog.contains("--verification")
            && changelog.contains("--relay-ref")
            && changelog.contains("statusVersion")
            && changelog.contains("0.58b"),
        "CHANGELOG.md must document all 0.58a Breaking items and 0.58b handoff"
    );

    let skill_files = [
        "canon/skills/SKILL.src.md",
        "canon/skills/reference/role-implementer.md",
        "canon/skills/reference/role-orchestrator.md",
        "canon/skills/reference/role-planner.md",
        "canon/skills/reference/role-reviewer.md",
        "packages/website/src/content/docs/getting-started.mdx",
        "packages/website/src/content/docs/ko/getting-started.mdx",
        "packages/website/src/content/docs/concepts/trust-spine.mdx",
        "packages/website/src/content/docs/ko/concepts/trust-spine.mdx",
    ];
    for rel in skill_files {
        let body = std::fs::read_to_string(root.join(rel)).unwrap();
        for (idx, line) in body.lines().enumerate() {
            assert!(
                !(line.contains("evidence add") && line.contains("--verdict")),
                "{rel}:{} still references `--verdict` on `evidence add`: {line}",
                idx + 1
            );
        }
    }
}

#[test]
fn format_consumer_02_mixed_generation_corrupt_record_fails_gate_and_query() {
    let dir = seed_repo();
    let r = dir.path();
    // Write a corrupted 0.57 evidence record that carries a 0.58a field (`digest`) -> HYBRID_FIELDS.
    let ledger_dir = r.join(".canon/ledger/kind=evidence/month=2026-06");
    std::fs::create_dir_all(&ledger_dir).unwrap();
    let bad = json!({
        "schema": 1,
        "kind": "evidence",
        "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "at": "2026-06-01T00:00:00Z",
        "actor": {"agent_id": "legacy", "role": "implementer"},
        "project_id": "root",
        "scenario_id": "auth.login.01",
        "verdict": "faithful",
        "surface": ["src/auth.rs"],
        "run_seq": 1,
        "round": 1
    });
    let bad_path = ledger_dir.join("20260601t000000000z_11112222.jsonl");
    std::fs::write(&bad_path, file_bytes(&bad)).unwrap();

    let gate = canon(r, &["gate", "check", "--json"]);
    assert!(
        !gate.status.success(),
        "corrupt mixed-generation record must fail gate check"
    );
    let gate_json = json_of(&gate);
    assert!(
        gate_json.to_string().contains("record-malformed"),
        "expected record-malformed violation: {gate_json}"
    );

    let stale = canon(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "auth.login.01",
            "--verdict",
            "faithful",
            "--json",
        ],
    );
    assert_eq!(
        stale.status.code(),
        Some(2),
        "removed --verdict must refuse with exit 2"
    );
    assert_eq!(json_of(&stale)["error"]["code"], "INPUT_INVALID");
}

// ── The ticket spelling `GT-<number>` as a relayed source (`canon-0-61-5-ticket-notation`, `review.ticket-ref.*`) ──

/// `canon briefs approve add-login` relayed by a planner with `source` as `--relay-ref`. `seed_repo` approved the change
/// in the human's shell, so the brief is edited and this approves the new text.
fn relayed_approval(repo: &Path, source: &str) -> Output {
    let digest = format!("add-login={}", shown_digest(repo, "add-login"));
    canon_as(
        repo,
        "planner",
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Ship login.",
            "--relayed-via",
            "ask",
            "--relay-ref",
            source,
            "--actor",
            "plan-1",
            "--digest",
            &digest,
            "--json",
        ],
    )
}

/// [`seed_repo`] with the brief changed since its approval, so it waits for a new one.
fn repo_awaiting_approval() -> TempDir {
    let dir = seed_repo();
    write_file(
        dir.path(),
        ".canon/changes/add-login/brief.md",
        &complete_brief().replace("OAuth.", "OAuth and passkeys."),
    );
    dir
}

/// `canon changes <verb> add-login` relayed by a planner with `source` as `--relay-ref`.
fn relayed_change(repo: &Path, verb: &str, source: &str) -> Output {
    canon_as(
        repo,
        "planner",
        &[
            "changes",
            verb,
            "add-login",
            "--approver",
            "Ana",
            "--reason",
            "Decided.",
            "--ref",
            "issue:12",
            "--relayed-via",
            "chat",
            "--relay-ref",
            source,
            "--actor",
            "plan-1",
            "--json",
        ],
    )
}

fn succeeded(out: &Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// The relayed sources of the `change_state` records in `state`, sorted.
fn sources_of(repo: &Path, state: &str) -> Vec<String> {
    let mut sources: Vec<String> = ledger_files(repo, "change_state")
        .iter()
        .map(|path| read_json(path))
        .filter(|record| record["state"] == state)
        .filter_map(|record| record["quoted_from"]["source"].as_str().map(str::to_string))
        .collect();
    sources.sort();
    sources
}

/// The classes of the `gate check` violations that say a record is invalid.
fn invalid_records(repo: &Path) -> Vec<Value> {
    json_of(&canon(repo, &["gate", "check", "--json"]))["data"]["violations"]
        .as_array()
        .expect("violations")
        .iter()
        .filter(|v| v["class"].as_str().unwrap().starts_with("record-"))
        .cloned()
        .collect()
}

#[test]
fn review_ticket_ref_05_an_approval_relayed_from_a_gt_ticket_reads_back_and_passes_the_gate() {
    let dir = repo_awaiting_approval();
    let r = dir.path();
    succeeded(&relayed_approval(r, "GT-1263"));
    assert_eq!(sources_of(r, "approved"), ["GT-1263"]);
    let read = ok(r, &["query", "--kind", "change_state", "--json"]);
    assert!(String::from_utf8_lossy(&read.stdout).contains("decision:GT-1263"));
    assert_eq!(invalid_records(r), Vec::<Value>::new());
}

#[test]
fn review_ticket_ref_06_a_small_gt_relay_ref_is_recorded_in_capitals() {
    let dir = repo_awaiting_approval();
    let r = dir.path();
    succeeded(&relayed_approval(r, "gt-1263"));
    // The same answer typed in capitals is the same provenance, not a conflicting one.
    succeeded(&relayed_approval(r, "GT-1263"));
    assert_eq!(sources_of(r, "approved"), ["GT-1263"]);
    succeeded(&relayed_change(r, "defer", "gt-7"));
    assert_eq!(sources_of(r, "deferred"), ["GT-7"]);
    succeeded(&canon_as(
        r,
        "planner",
        &[
            "policy",
            "approve",
            "--approver",
            "Ana",
            "--note",
            "Looks good.",
            "--relayed-via",
            "chat",
            "--relay-ref",
            "gt-8",
            "--actor",
            "plan-1",
        ],
    ));
    let policy = read_json(&r.join(".canon/policy.approval.json"));
    assert_eq!(policy["quoted_from"]["source"], "GT-8", "{policy}");
}

#[test]
fn review_ticket_ref_07_the_older_relay_ref_shapes_are_recorded_as_given() {
    let dir = seed_repo();
    let r = dir.path();
    succeeded(&relayed_change(r, "defer", "session:sess-human#4"));
    succeeded(&relayed_change(r, "reopen", "issue:9"));
    assert_eq!(sources_of(r, "deferred"), ["session:sess-human#4"]);
    succeeded(&relayed_change(
        r,
        "defer",
        "https://example.com/decision/1",
    ));
    assert_eq!(
        sources_of(r, "deferred"),
        ["https://example.com/decision/1", "session:sess-human#4"]
    );
}

#[test]
fn review_ticket_ref_08_a_malformed_ticket_relay_ref_is_refused_and_nothing_is_written() {
    let dir = repo_awaiting_approval();
    let r = dir.path();
    let before = snapshot_tree(r);
    for source in ["GT-", "GT-0", "GT-012", "GT-12x", "gt-0", "guillotine#1263"] {
        for out in [
            relayed_approval(r, source),
            relayed_change(r, "defer", source),
        ] {
            let body = json_of(&out);
            assert_eq!(
                (out.status.code(), &body["error"]["reason"]),
                (Some(2), &json!("QUOTE_INVALID")),
                "{source}: {body}"
            );
            let message = body["error"]["message"].to_string();
            assert!(message.contains("GT-<number>"), "{source}: {message}");
        }
    }
    // White space inside is outside the option's domain, which refuses it before the source grammar reads it.
    for out in [
        relayed_approval(r, "GT 1263"),
        relayed_change(r, "defer", "GT 1263"),
    ] {
        assert_eq!(out.status.code(), Some(2), "{}", json_of(&out));
    }
    assert_eq!(snapshot_tree(r), before);
}

#[test]
fn review_ticket_ref_11_a_stored_malformed_ticket_source_is_reported_as_an_invalid_source() {
    let dir = repo_awaiting_approval();
    let r = dir.path();
    succeeded(&relayed_approval(r, "GT-1263"));
    let (path, record) = ledger_files(r, "change_state")
        .into_iter()
        .map(|path| (path.clone(), read_json(&path)))
        .find(|(_, record)| record["quoted_from"]["source"] == "GT-1263")
        .expect("the relayed approval");
    for source in ["GT-0", "gt-1263"] {
        // Sealed again, so the source is the only thing wrong with the record.
        let mut stored = record.clone();
        stored["quoted_from"]["source"] = json!(source);
        stored["digest"] = json!(record_jcs_digest(&stored).unwrap());
        std::fs::write(&path, serde_json::to_vec_pretty(&stored).unwrap()).unwrap();
        let out = canon(r, &["gate", "check", "--json"]);
        let report = String::from_utf8_lossy(&out.stdout);
        assert!(!out.status.success(), "{source}: {report}");
        assert!(
            report.contains("record-malformed") && report.contains("carries an invalid source"),
            "{source}: {report}"
        );
    }
}
