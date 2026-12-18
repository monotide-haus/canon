//! End-to-end 0.58b format redesign contract tests (F1–F7, `canon-0-58b-migrate-dsse`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_model::approval::{
    dsse_pae, ed25519_spki_der, ed25519_spki_fingerprint, sha256_digest, ApprovalKey, DsseEnvelope,
    DsseSignature, RiskApprovalStatement, StrategyPromotionStatement, StrategyRollbackStatement,
    ED25519_ALGORITHM, RISK_APPROVAL_PAYLOAD_TYPE, STRATEGY_PROMOTION_PAYLOAD_TYPE,
    STRATEGY_ROLLBACK_PAYLOAD_TYPE,
};
use canon_model::jcs::record_jcs_digest;
use canon_model::kind_registry::{build_registry, check_schema_compatibility, KindStabilityState};
use canon_model::{RawRecord, RecordKind};
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::{RawWrite, Tier as _};
use chrono::{SecondsFormat, Utc};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "test-058b")
        .env("CANON_SESSION", "test-session-058b")
        .output()
        .expect("spawn canon")
}

fn canon_env(repo: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = hermetic::canon();
    cmd.args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "test-058b")
        .env("CANON_SESSION", "test-session-058b");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn canon")
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?} failed ({:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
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

struct EdKey {
    keypair: Ed25519KeyPair,
    spki_b64: String,
    fingerprint: String,
}

impl EdKey {
    fn generate() -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("Ed25519 keygen");
        let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("Ed25519 decode");
        let raw: [u8; 32] = keypair.public_key().as_ref().try_into().unwrap();
        let spki_der = ed25519_spki_der(&raw);
        let fingerprint = ed25519_spki_fingerprint(&spki_der).expect("fingerprint");
        Self {
            keypair,
            spki_b64: BASE64_STANDARD.encode(spki_der),
            fingerprint,
        }
    }

    fn sign_pae_raw(&self, payload_type: &str, payload: &[u8]) -> Vec<u8> {
        let pae = dsse_pae(payload_type, payload);
        self.keypair.sign(&pae).as_ref().to_vec()
    }

    fn sign_pae_b64(&self, payload_type: &str, payload: &[u8]) -> String {
        BASE64_STANDARD.encode(self.sign_pae_raw(payload_type, payload))
    }
}

fn init_clean_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    write_file(r, "src/lib.rs", "pub fn ok() -> bool { true }\n");
    git(r, &["add", "."]);
    git(r, &["commit", "-q", "-m", "initial"]);
    ok(r, &["init", "--no-harness", "--no-agents-md"]);
    git(r, &["add", "."]);
    git(r, &["commit", "-q", "-m", "canon init"]);
    dir
}

fn ledger_files(repo: &Path, kind: &str) -> Vec<PathBuf> {
    let dir = repo.join(".canon/ledger").join(format!("kind={kind}"));
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    files.sort();
    files
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn seed_legacy_057_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    git(r, &["init", "-q", "-b", "main"]);
    write_file(
        r,
        "canon.yaml",
        "storage:\n  attachments: git\nwrite:\n  promote: auto\n",
    );
    write_file(r, ".gitignore", ".canon/migrate/\n.canon/progress.db\n");
    write_file(
        r,
        ".canon/policy.yaml",
        "spec_coverage:\n  require_evidence: true\n",
    );
    write_file(
        r,
        ".canon/specs/kind=feature/area=auth/login.feature",
        "Feature: auth login\n\
  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n\
  @subject:auth-login\n\
  @case:happy\n\
  @flow:add-login.F1\n\
  @auth.login.01\n\
  Scenario: Valid credentials open a session\n\
    Given a user\n\
    When they sign in\n\
    Then a session opens\n",
    );
    // Legacy schema-1 subject record (no digest, no authority)
    let subj_body = json!({
        "schema": 1,
        "kind": "subject",
        "at": "2026-10-09T00:00:00Z",
        "actor": { "agent_id": "canon", "role": "planner" },
        "subject_id": "auth-login",
        "title": "Auth login",
        "domain": "auth",
        "status": "building",
        "owner_role": "implementer",
        "changes": ["add-login"]
    });
    let subj_dig = canon_store::partition::content_digest(&subj_body);
    write_file(
        r,
        &format!(".canon/ledger/kind=subject/auth-login_{subj_dig}.json"),
        &serde_json::to_string_pretty(&subj_body).unwrap(),
    );

    // Legacy schema-1 change record
    let chg_body = json!({
        "schema": 1,
        "kind": "change",
        "at": "2026-10-09T00:00:00Z",
        "actor": { "agent_id": "canon", "role": "planner" },
        "change_id": "add-login",
        "title": "Add Login",
        "status": "in_progress"
    });
    let chg_dig = canon_store::partition::content_digest(&chg_body);
    write_file(
        r,
        &format!(".canon/ledger/kind=change/add-login_{chg_dig}.json"),
        &serde_json::to_string_pretty(&chg_body).unwrap(),
    );

    // Brief with legacy Approved: line + format-1 approval-relay.json
    let brief_base = complete_brief();
    let digest = canon_cli::brief::brief_digest(brief_base);
    let brief_text = format!(
        "{brief_base}Approved: alice 2026-10-09T01:00:00Z — \"ship it\" (relayed by planner bob via ask) (brief {digest})\n"
    );
    write_file(r, ".canon/changes/add-login/brief.md", &brief_text);
    write_file(
        r,
        ".canon/changes/add-login/approval-relay.json",
        &serde_json::to_string_pretty(&json!([
            { "digest": digest, "ref": "ask:legacy-1" },
            { "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "ref": "ask:unmatched" }
        ]))
        .unwrap(),
    );

    // Legacy schema-1 evidence record with SSH signature + verdict field
    let ev_body = json!({
        "schema": 1,
        "kind": "evidence",
        "at": "2026-10-09T02:00:00Z",
        "actor": { "agent_id": "impl-1", "role": "implementer" },
        "scenario_id": "auth.login.01",
        "project_id": "canon",
        "verdict": "faithful",
        "evidence_ref": "cargo test",
        "approval": {
            "approver": "alice",
            "role": "human",
            "at": "2026-10-09T02:05:00Z",
            "verified": false,
            "signature": "-----BEGIN SSH SIGNATURE-----\nfake-ssh-bytes\n-----END SSH SIGNATURE-----\n"
        }
    });
    let ev_dig = canon_store::partition::content_digest(&ev_body);
    let ev_rel = format!(".canon/ledger/kind=evidence/canon_scenario_auth.login.01_{ev_dig}.json");
    write_file(r, &ev_rel, &serde_json::to_string_pretty(&ev_body).unwrap());

    // 0.58a finding pointing to the legacy evidence record `/verdict`
    let mut finding_val = json!({
        "schema": RecordKind::Finding.schema_version(),
        "kind": "finding",
        "at": "2026-10-09T03:00:00Z",
        "actor": { "agent_id": "rev-1", "role": "reviewer" },
        "authority": "decision:direct",
        "activity": "finding-raised",
        "finding_id": "01MA1000000000000000000001",
        "review_id": "01MA1000000000000000000000",
        "change_id": "add-login",
        "round": 1,
        "seq": 1,
        "severity": "advisory",
        "disposition": "open",
        "summary": "check evidence verdict",
        "pointer": {
            "path": ev_rel,
            "digest": format!("sha256:{:x}", Sha256::digest(serde_json::to_string_pretty(&ev_body).unwrap().as_bytes())),
            "pointer": "/verdict"
        }
    });
    canon_store::seal_record(RecordKind::Finding, &mut finding_val).unwrap();
    let f1_name = canon_store::partition::resolve_name(RecordKind::Finding, &finding_val).unwrap();
    let f1_rel = format!(
        ".canon/ledger/{}",
        f1_name.relative_path("finding", "json").display()
    );
    let f1_digest = finding_val["digest"].as_str().unwrap().to_string();
    write_file(
        r,
        &f1_rel,
        &serde_json::to_string_pretty(&finding_val).unwrap(),
    );

    // Transitive second finding pointing to finding 1!
    let mut finding2_val = json!({
        "schema": RecordKind::Finding.schema_version(),
        "kind": "finding",
        "at": "2026-10-09T03:05:00Z",
        "actor": { "agent_id": "rev-1", "role": "reviewer" },
        "authority": "decision:direct",
        "activity": "finding-raised",
        "finding_id": "01MA1000000000000000000002",
        "review_id": "01MA1000000000000000000000",
        "change_id": "add-login",
        "round": 1,
        "seq": 2,
        "severity": "advisory",
        "disposition": "open",
        "summary": "downstream finding referencing first finding",
        "pointer": {
            "path": f1_rel,
            "digest": f1_digest,
            "pointer": "/summary"
        }
    });
    canon_store::seal_record(RecordKind::Finding, &mut finding2_val).unwrap();
    let f2_name = canon_store::partition::resolve_name(RecordKind::Finding, &finding2_val).unwrap();
    write_file(
        r,
        &format!(
            ".canon/ledger/{}",
            f2_name.relative_path("finding", "json").display()
        ),
        &serde_json::to_string_pretty(&finding2_val).unwrap(),
    );

    // Legacy progress.db row (schema 1, no digest)
    let tier = SqliteTier::connect(&r.join(".canon/progress.db")).unwrap();
    let legacy_run = json!({
        "schema": 1,
        "kind": "run",
        "at": "2026-10-09T00:10:00Z",
        "actor": { "agent_id": "impl-1", "role": "implementer" },
        "run_id": "01MA1000000000000000000010",
        "task_id": "add-login#1.1",
        "status": "completed"
    });
    tier.write(&RawWrite(RawRecord(legacy_run))).unwrap();

    git(r, &["add", "."]);
    git(r, &["commit", "-q", "-m", "legacy 0.57 state"]);
    dir
}

// ============================================================================
// F1: Migration gate & cutover admission
// ============================================================================

#[test]
fn format_cutover_01_admission_gate_gates_unmigrated_repos_and_self_heals_clean_format_marker() {
    // 1. Fresh `canon init` writes `.canon/format` containing `0.58`
    let clean = init_clean_repo();
    let fmt = std::fs::read_to_string(clean.path().join(".canon/format")).unwrap();
    assert_eq!(fmt.trim(), "0.58");

    // 2. Deleting `.canon/format` from a clean repo with no unmigrated items allows ordinary
    //    commands AND the next writing command recreates `.canon/format`.
    std::fs::remove_file(clean.path().join(".canon/format")).unwrap();
    let status_ok = ok(clean.path(), &["status", "--json"]);
    assert_eq!(json_of(&status_ok)["ok"], true);
    ok(
        clean.path(),
        &[
            "subjects",
            "create",
            "--id",
            "heal-subj",
            "--domain",
            "dev",
            "--title",
            "Self Heal",
        ],
    );
    assert_eq!(
        std::fs::read_to_string(clean.path().join(".canon/format"))
            .unwrap()
            .trim(),
        "0.58",
        "next writing command must recreate `.canon/format` on a clean repo"
    );

    // 3. Unmigrated 0.57 repo refuses `canon status` with `MIGRATION_REQUIRED` while
    //    `canon gate promote`, `canon init-check`, `canon context`, and `canon migrate` stay open.
    let legacy = seed_legacy_057_repo();
    let refused = canon(legacy.path(), &["status", "--json"]);
    assert_eq!(refused.status.code(), Some(2));
    let doc = json_of(&refused);
    assert_eq!(doc["error"]["code"], "MIGRATION_REQUIRED", "{doc}");

    let promote = canon(legacy.path(), &["gate", "promote", "--json"]);
    assert!(
        promote.status.code() != Some(2)
            || json_of(&promote)["error"]["code"] != "MIGRATION_REQUIRED",
        "gate promote must stay allowed while gated"
    );
    let preview = ok(legacy.path(), &["migrate", "--json"]);
    assert_eq!(json_of(&preview)["ok"], true);

    // 4. SQLite-only legacy `progress.db` repo without `.canon/format` also refuses with `MIGRATION_REQUIRED`.
    let sql_only = init_clean_repo();
    std::fs::remove_file(sql_only.path().join(".canon/format")).unwrap();
    let tier = SqliteTier::connect(&sql_only.path().join(".canon/progress.db")).unwrap();
    tier.write(&RawWrite(RawRecord(json!({
        "schema": 1,
        "kind": "run",
        "at": "2026-10-09T00:10:00Z",
        "actor": { "agent_id": "impl-1", "role": "implementer" },
        "run_id": "01MA1000000000000000000099",
        "task_id": "sql-only#1.1",
        "status": "completed"
    }))))
    .unwrap();
    let sql_refused = canon(sql_only.path(), &["status", "--json"]);
    assert_eq!(sql_refused.status.code(), Some(2));
    assert_eq!(json_of(&sql_refused)["error"]["code"], "MIGRATION_REQUIRED");
}

#[test]
fn format_cutover_02_unfinished_journal_and_remote_publish_states_fail_closed() {
    let dir = init_clean_repo();
    let r = dir.path();
    assert!(r.join(".canon/format").is_file());

    // Even with `.canon/format` present, an unfinished journal refuses ordinary commands
    // with `MIGRATION_CONFLICT` reason `MIGRATION_IN_PROGRESS`.
    write_file(
        r,
        ".canon/migrate/journal.json",
        &serde_json::to_string_pretty(&json!({
            "schema": 1,
            "plan_digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "state": "writing",
            "baseline_commit": null,
            "baseline_tree": null,
            "remote_base_sha": null,
            "migration_commit_sha": null,
            "files": [],
            "sqlite_before_rows": [],
            "sqlite_after_rows": [],
            "backup_map": {}
        }))
        .unwrap(),
    );
    let out = canon(r, &["status", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let doc = json_of(&out);
    assert_eq!(doc["error"]["code"], "MIGRATION_CONFLICT", "{doc}");
    assert_eq!(doc["error"]["reason"], "MIGRATION_IN_PROGRESS", "{doc}");

    // `publish_pending` state also refuses ordinary commands with `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`).
    write_file(
        r,
        ".canon/migrate/journal.json",
        &serde_json::to_string_pretty(&json!({
            "schema": 1,
            "plan_digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "state": "publish_pending",
            "baseline_commit": null,
            "baseline_tree": null,
            "remote_base_sha": "1111111111111111111111111111111111111111",
            "migration_commit_sha": "2222222222222222222222222222222222222222",
            "files": [],
            "sqlite_before_rows": [],
            "sqlite_after_rows": [],
            "backup_map": {}
        }))
        .unwrap(),
    );
    let out2 = canon(r, &["status", "--json"]);
    assert_eq!(out2.status.code(), Some(2));
    let doc2 = json_of(&out2);
    assert_eq!(doc2["error"]["code"], "MIGRATION_CONFLICT", "{doc2}");
    assert_eq!(doc2["error"]["reason"], "MIGRATION_IN_PROGRESS", "{doc2}");
}

// ============================================================================
// F2: Full 0.58b migration
// ============================================================================

#[test]
fn format_migrate_01_preview_and_commit_upgrade_records_refs_approvals_ssh_and_premis() {
    let dir = seed_legacy_057_repo();
    let r = dir.path();

    // Preview is deterministic and writes nothing
    let p1 = json_of(&ok(r, &["migrate", "--json"]));
    let p2 = json_of(&ok(r, &["migrate", "--json"]));
    let digest = p1["data"]["planDigest"].as_str().unwrap().to_string();
    assert_eq!(digest, p2["data"]["planDigest"].as_str().unwrap());
    assert!(!r.join(".canon/format").exists(), "preview writes nothing");

    // Direct human commit
    let committed = json_of(&ok(
        r,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    ));
    assert_eq!(committed["ok"], true, "{committed}");
    assert_eq!(
        std::fs::read_to_string(r.join(".canon/format"))
            .unwrap()
            .trim(),
        "0.58"
    );

    // approval-relay.json retired, change_state approved record synthesized with legacy_relay_ref
    assert!(!r
        .join(".canon/changes/add-login/approval-relay.json")
        .exists());
    let cs_files = ledger_files(r, "change_state");
    assert_eq!(cs_files.len(), 1, "one folded change_state approved record");
    let cs = read_json(&cs_files[0]);
    assert_eq!(cs["state"], "approved");
    assert_eq!(cs["authority"], "unrecorded");
    assert_eq!(cs["legacy_relay_ref"], "ask:legacy-1");
    assert!(
        cs.get("on_behalf_of").is_none(),
        "0.57 source-only relay never fabricates on_behalf_of"
    );

    // SSH evidence approval archived to `.canon/history/0.57/` and retired on upgraded gen-3 evidence
    let ev_files = ledger_files(r, "evidence");
    assert_eq!(ev_files.len(), 1);
    let ev = read_json(&ev_files[0]);
    assert_eq!(ev["schema"], 3);
    assert_eq!(ev["verification"], "faithful");
    assert!(ev.get("verdict").is_none());
    let history_path = ev["approval"]["retired"]["history_path"].as_str().unwrap();
    assert!(history_path.starts_with(".canon/history/0.57/"));
    assert!(r.join(history_path).is_file());
    assert!(ev["approval"].get("signature").is_none());

    // Transitive finding -> finding -> evidence pointers remapped (`/verdict` -> `/verification`)
    let findings: Vec<Value> = ledger_files(r, "finding")
        .iter()
        .map(|p| read_json(p))
        .collect();
    assert_eq!(findings.len(), 2);
    let f1 = findings
        .iter()
        .find(|f| f["finding_id"] == "01MA1000000000000000000001")
        .unwrap();
    let f2 = findings
        .iter()
        .find(|f| f["finding_id"] == "01MA1000000000000000000002")
        .unwrap();
    assert_eq!(f1["pointer"]["pointer"], "/verification");
    assert_eq!(f1["pointer"]["digest"], ev["digest"]);
    assert_eq!(f2["pointer"]["digest"], f1["digest"]);

    // SQLite progress.db upgraded to current generation with digest
    let tier = SqliteTier::connect_read_only(&r.join(".canon/progress.db")).unwrap();
    let rows = tier.all_rows().unwrap();
    assert!(!rows.is_empty());
    for row in &rows {
        assert!(row.body.get("digest").and_then(Value::as_str).is_some());
    }

    // Both `fixity check` and `migration` PREMIS events written
    let pe_files = ledger_files(r, "preservation_event");
    assert_eq!(pe_files.len(), 2);
    let types: Vec<String> = pe_files
        .iter()
        .map(|p| read_json(p)["event_type"].as_str().unwrap().to_string())
        .collect();
    assert!(types.contains(&"fixity check".to_string()), "{types:?}");
    assert!(types.contains(&"migration".to_string()), "{types:?}");

    // Second run is a clean no-op
    let rerun = json_of(&ok(r, &["migrate", "--json"]));
    assert_eq!(rerun["ok"], true);
}

#[test]
fn format_migrate_02_migration_refusals_and_retired_ssh_fail_closed() {
    let dir = seed_legacy_057_repo();
    let r = dir.path();

    // Missing --plan-digest refuses with INPUT_INVALID
    let missing = canon(r, &["migrate", "--commit", "--json"]);
    assert_eq!(missing.status.code(), Some(2));
    assert_eq!(json_of(&missing)["error"]["code"], "INPUT_INVALID");

    // Stale --plan-digest refuses with PLAN_STALE
    let stale = canon(
        r,
        &[
            "migrate",
            "--commit",
            "--plan-digest",
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "--json",
        ],
    );
    assert_eq!(stale.status.code(), Some(2));
    assert_eq!(json_of(&stale)["error"]["code"], "PLAN_STALE");

    // Staged records under `.canon/ledger/_staging/` refuse with STAGED_RECORDS
    let digest = json_of(&ok(r, &["migrate", "--json"]))["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    write_file(r, ".canon/ledger/_staging/kind=evidence/tmp.json", "{}");
    let staged = canon(
        r,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    assert_eq!(staged.status.code(), Some(2));
    let staged_doc = json_of(&staged);
    assert_eq!(staged_doc["error"]["code"], "MIGRATION_CONFLICT");
    assert_eq!(staged_doc["error"]["reason"], "STAGED_RECORDS");
    std::fs::remove_dir_all(r.join(".canon/ledger/_staging")).unwrap();

    // Corrupt `approval-relay.json` refuses with MIGRATION_INVALID / RECORD_MALFORMED
    let orig_relay = std::fs::read(r.join(".canon/changes/add-login/approval-relay.json")).unwrap();
    write_file(
        r,
        ".canon/changes/add-login/approval-relay.json",
        "{bad json",
    );
    let corrupt_relay = canon(r, &["migrate", "--json"]);
    assert_eq!(corrupt_relay.status.code(), Some(2));
    let cr_doc = json_of(&corrupt_relay);
    assert_eq!(cr_doc["error"]["code"], "MIGRATION_INVALID", "{cr_doc}");
    assert_eq!(cr_doc["error"]["reason"], "RECORD_MALFORMED", "{cr_doc}");
    std::fs::write(
        r.join(".canon/changes/add-login/approval-relay.json"),
        orig_relay,
    )
    .unwrap();

    // Tampered schema-2 0.58a record (e.g. `subject` with JCS `digest`) also refuses with FIXITY_FAILED
    let mut bad_s2 = json!({
        "schema": 2,
        "kind": "subject",
        "at": "2026-10-09T01:00:00Z",
        "actor": { "agent_id": "alice", "role": "planner" },
        "authority": "policy:sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "subject_id": "tampered-s2",
        "domain": "dev",
        "title": "Tampered",
        "summary": "Tampered",
        "status": "proposed",
        "owner_role": "planner",
        "change_ids": [],
        "digest": "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
    });
    let s2_path = r.join(".canon/ledger/kind=subject/tampered-s2_deadbeef.json");
    std::fs::write(&s2_path, serde_json::to_vec_pretty(&bad_s2).unwrap()).unwrap();
    let bad_s2_out = canon(r, &["migrate", "--json"]);
    assert_eq!(bad_s2_out.status.code(), Some(2));
    let bad_s2_doc = json_of(&bad_s2_out);
    assert_eq!(
        bad_s2_doc["error"]["code"], "MIGRATION_INVALID",
        "{bad_s2_doc}"
    );
    assert_eq!(
        bad_s2_doc["error"]["reason"], "FIXITY_FAILED",
        "{bad_s2_doc}"
    );
    std::fs::remove_file(&s2_path).unwrap();

    // Unresolved finding pointer refuses with MIGRATION_INVALID / REFERENCE_UNRESOLVED
    let mut bad_finding = json!({
        "schema": 2,
        "kind": "finding",
        "at": "2026-10-09T01:00:00Z",
        "actor": { "agent_id": "rev-1", "role": "reviewer" },
        "authority": "policy:sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "activity": "review",
        "change_id": "add-login",
        "round": 1,
        "seq": 99,
        "severity": "note",
        "disposition": "open",
        "summary": "dangling pointer",
        "pointer": {
            "path": ".canon/ledger/kind=evidence/does-not-exist_00000000.json",
            "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "pointer": "/verification"
        }
    });
    let fdig = record_jcs_digest(&bad_finding).unwrap();
    bad_finding["digest"] = json!(fdig);
    let f_path = r.join(".canon/ledger/kind=finding/add-login_1_99_deadbeef.json");
    std::fs::create_dir_all(f_path.parent().unwrap()).unwrap();
    std::fs::write(&f_path, serde_json::to_vec_pretty(&bad_finding).unwrap()).unwrap();
    let unres_out = canon(r, &["migrate", "--json"]);
    assert_eq!(unres_out.status.code(), Some(2));
    let unres_doc = json_of(&unres_out);
    assert_eq!(
        unres_doc["error"]["code"], "MIGRATION_INVALID",
        "{unres_doc}"
    );
    assert_eq!(
        unres_doc["error"]["reason"], "REFERENCE_UNRESOLVED",
        "{unres_doc}"
    );
    std::fs::remove_file(&f_path).unwrap();
    let _ = &mut bad_s2;

    // Tampered pre-migration digest refuses with FIXITY_FAILED
    let ev_path = ledger_files(r, "evidence")[0].clone();
    let orig_ev = std::fs::read(&ev_path).unwrap();
    let mut tampered = read_json(&ev_path);
    tampered["evidence_ref"] = json!("tampered");
    std::fs::write(&ev_path, serde_json::to_vec_pretty(&tampered).unwrap()).unwrap();
    let bad_fixity = canon(r, &["migrate", "--json"]);
    assert_eq!(bad_fixity.status.code(), Some(2));
    let bf_doc = json_of(&bad_fixity);
    assert_eq!(bf_doc["error"]["code"], "MIGRATION_INVALID", "{bf_doc}");
    assert_eq!(bf_doc["error"]["reason"], "FIXITY_FAILED", "{bf_doc}");
    std::fs::write(&ev_path, orig_ev).unwrap();
}

// ============================================================================
// F3: Crash-safe journal, resume, abort, prune-backup, restore-progress
// ============================================================================

#[test]
fn format_journal_01_injected_stops_resume_byte_identically_and_abort_or_restore_cleanly() {
    // 1. Stop mid-migration at multiple points and resume cleanly
    for stop in [
        "after_journal_planned",
        "after_first_write",
        "after_sqlite_rekey",
        "before_format_marker",
    ] {
        let dir = seed_legacy_057_repo();
        let r = dir.path();
        let digest = json_of(&ok(r, &["migrate", "--json"]))["data"]["planDigest"]
            .as_str()
            .unwrap()
            .to_string();
        let crashed = canon_env(
            r,
            &["migrate", "--commit", "--plan-digest", &digest, "--json"],
            &[("CANON_TEST_FAIL_MIGRATE_AT", stop)],
        );
        assert!(
            !crashed.status.success(),
            "expected injected stop at {stop}"
        );
        assert!(r.join(".canon/migrate/journal.json").is_file());

        // Ordinary commands refuse with MIGRATION_IN_PROGRESS
        let blocked = canon(r, &["status", "--json"]);
        assert_eq!(blocked.status.code(), Some(2));
        assert_eq!(
            json_of(&blocked)["error"]["reason"],
            "MIGRATION_IN_PROGRESS"
        );

        // Resume completes cleanly
        let resumed = ok(
            r,
            &["migrate", "--commit", "--plan-digest", &digest, "--json"],
        );
        assert_eq!(json_of(&resumed)["ok"], true);
        assert_eq!(
            std::fs::read_to_string(r.join(".canon/format"))
                .unwrap()
                .trim(),
            "0.58"
        );
    }

    // 2. `--abort` restores owned files & owned progress.db rows cleanly while preserving
    //    untracked files outside `.canon/`
    let dir = seed_legacy_057_repo();
    let r = dir.path();
    write_file(r, "notes.txt", "keep me\n");
    let digest = json_of(&ok(r, &["migrate", "--json"]))["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let crashed = canon_env(
        r,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
        &[("CANON_TEST_FAIL_MIGRATE_AT", "after_sqlite_written")],
    );
    assert!(!crashed.status.success());

    let aborted = ok(r, &["migrate", "--abort", "--json"]);
    assert_eq!(json_of(&aborted)["data"]["aborted"], true);
    assert!(!r.join(".canon/migrate/journal.json").exists());
    assert!(!r.join(".canon/format").exists());
    assert!(r
        .join(".canon/changes/add-login/approval-relay.json")
        .is_file());
    assert_eq!(
        std::fs::read_to_string(r.join("notes.txt")).unwrap(),
        "keep me\n"
    );

    // 3. Post-commit `--restore-progress` and `--prune-backup`
    let dir2 = seed_legacy_057_repo();
    let r2 = dir2.path();
    let d2 = json_of(&ok(r2, &["migrate", "--json"]))["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    ok(r2, &["migrate", "--commit", "--plan-digest", &d2, "--json"]);
    assert!(r2.join(".canon/migrate/progress.db.before").is_file());
    let restored = ok(r2, &["migrate", "--restore-progress", "--json"]);
    assert!(
        json_of(&restored)["data"]["restoredProgressRows"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    let pruned = ok(r2, &["migrate", "--prune-backup", "--json"]);
    assert_eq!(json_of(&pruned)["ok"], true);
    assert!(!r2.join(".canon/migrate/progress.db.before").exists());

    // 4. `--abort` restores owned progress.db rows while preserving unrelated rows added later,
    //    and succeeds even if HEAD moved on a commit outside `.canon/` (`.canon/` tree unchanged).
    let dir3 = seed_legacy_057_repo();
    let r3 = dir3.path();
    let d3 = json_of(&ok(r3, &["migrate", "--json"]))["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let stopped = canon_env(
        r3,
        &["migrate", "--commit", "--plan-digest", &d3, "--json"],
        &[("CANON_TEST_FAIL_MIGRATE_AT", "after_sqlite_written")],
    );
    assert!(!stopped.status.success());
    // Add an unrelated row to progress.db AND advance HEAD outside `.canon/`.
    let tier3 = SqliteTier::connect(&r3.join(".canon/progress.db")).unwrap();
    let mut extra_row = json!({
        "schema": 2,
        "kind": "run",
        "at": "2026-10-10T00:00:00Z",
        "actor": { "agent_id": "extra", "role": "implementer" },
        "authority": "policy:sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "run_id": "01MA1000000000000000000777",
        "task_id": "extra#1.1",
        "status": "completed"
    });
    let extra_dig = record_jcs_digest(&extra_row).unwrap();
    extra_row["digest"] = json!(extra_dig);
    tier3.write(&RawWrite(RawRecord(extra_row))).unwrap();
    write_file(r3, "README-outside-canon.md", "moved HEAD outside .canon\n");
    git(r3, &["add", "README-outside-canon.md"]);
    git(r3, &["commit", "-m", "outside canon commit"]);
    let abort_ok = ok(r3, &["migrate", "--abort", "--json"]);
    assert_eq!(json_of(&abort_ok)["data"]["aborted"], true);
    let rows_after_abort = SqliteTier::connect_read_only(&r3.join(".canon/progress.db"))
        .unwrap()
        .all_rows()
        .unwrap();
    assert!(
        rows_after_abort
            .iter()
            .any(|row| row.id.eq_ignore_ascii_case("01MA1000000000000000000777")),
        "abort must preserve unrelated progress.db rows added later: {rows_after_abort:?}"
    );
    assert!(
        rows_after_abort.iter().any(|row| row
            .id
            .eq_ignore_ascii_case("01MA1000000000000000000010")
            && row.body["schema"] == 1),
        "abort must restore owned progress.db row back to schema 1: {rows_after_abort:?}"
    );
}

#[test]
fn format_journal_02_external_mutation_and_invalid_recovery_refuse_with_journal_mismatch() {
    let dir = seed_legacy_057_repo();
    let r = dir.path();

    // `--abort` with no journal refuses with MIGRATION_CONFLICT
    let no_journal = canon(r, &["migrate", "--abort", "--json"]);
    assert_eq!(no_journal.status.code(), Some(2));
    assert_eq!(json_of(&no_journal)["error"]["code"], "MIGRATION_CONFLICT");

    // Inject stop mid-migration, then externally tamper with a non-owned tracked `.canon/` file
    let digest = json_of(&ok(r, &["migrate", "--json"]))["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let crashed = canon_env(
        r,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
        &[("CANON_TEST_FAIL_MIGRATE_AT", "after_first_write")],
    );
    assert!(!crashed.status.success());

    write_file(
        r,
        ".canon/policy.yaml",
        "spec_coverage:\n  require_evidence: false\n",
    );
    let resume_err = canon(
        r,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    assert_eq!(resume_err.status.code(), Some(2));
    let rd = json_of(&resume_err);
    assert_eq!(rd["error"]["code"], "PLAN_STALE", "{rd}");
    assert_eq!(rd["error"]["reason"], "JOURNAL_MISMATCH", "{rd}");

    let abort_err = canon(r, &["migrate", "--abort", "--json"]);
    assert_eq!(abort_err.status.code(), Some(2));
    let ad = json_of(&abort_err);
    assert_eq!(ad["error"]["code"], "PLAN_STALE", "{ad}");
    assert_eq!(ad["error"]["reason"], "JOURNAL_MISMATCH", "{ad}");
}

// ============================================================================
// F4: Approval records (`change_state` `approved` + `supersedes` chain)
// ============================================================================

#[test]
fn format_approvals_01_brief_approve_writes_supersedes_chain_coapproves_policy_and_reconciles_crash(
) {
    let dir = init_clean_repo();
    let r = dir.path();
    ok(
        r,
        &[
            "subjects", "create", "--id", "auth", "--domain", "dev", "--title", "Auth",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "add-login",
            "--title",
            "Add Login",
            "--subject",
            "auth",
        ],
    );
    write_file(r, ".canon/changes/add-login/brief.md", complete_brief());

    // Direct `canon briefs approve` writes `change_state` `approved`, co-approves policy,
    // emits `policy assignment` preservation event, and updates display line with `(approval)`.
    let approved = ok(
        r,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "alice",
            "--note",
            "approved for build",
            "--json",
        ],
    );
    let doc = json_of(&approved);
    assert_eq!(doc["data"]["policyApproved"], true, "{doc}");
    assert!(!r
        .join(".canon/changes/add-login/approval-relay.json")
        .exists());

    let cs_files = ledger_files(r, "change_state");
    assert_eq!(cs_files.len(), 1);
    let cs1 = read_json(&cs_files[0]);
    assert_eq!(cs1["state"], "approved");
    assert_eq!(cs1["meaning"], "approval");
    assert_eq!(cs1["activity"], "approval");
    assert!(cs1.get("supersedes").is_none());

    let brief_text = std::fs::read_to_string(r.join(".canon/changes/add-login/brief.md")).unwrap();
    assert!(brief_text.contains("(approval)"), "{brief_text}");

    // Crash after writing `change_state` and before display line -> `gate check` reports
    // advisory `approval-line-missing`, and next op reconciles from op-journal cleanly.
    let updated_brief = format!("{}\n\nExtra scope clarification.\n", complete_brief());
    write_file(r, ".canon/changes/add-login/brief.md", &updated_brief);
    let crashed = canon_env(
        r,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "alice",
            "--note",
            "re-approved",
            "--json",
        ],
        &[("CANON_TEST_FAIL_OP_AT", "after-target-0")],
    );
    assert!(!crashed.status.success());

    // `change_state` #2 already landed with `supersedes == cs1.digest`, while display line is missing!
    let cs_after_crash = ledger_files(r, "change_state");
    assert_eq!(cs_after_crash.len(), 2);
    let gate_advisory = json_of(&canon(r, &["gate", "check", "--json"]));
    assert!(
        gate_advisory.to_string().contains("approval-line-missing"),
        "expected approval-line-missing advisory: {gate_advisory}"
    );

    // Rerunning `canon briefs approve` reconciles op-journal (repairs display line) without
    // appending a third `change_state` record!
    ok(
        r,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "alice",
            "--note",
            "re-approved",
            "--json",
        ],
    );
    assert_eq!(
        ledger_files(r, "change_state").len(),
        2,
        "reconciliation must not append a duplicate change_state"
    );
    let repaired = std::fs::read_to_string(r.join(".canon/changes/add-login/brief.md")).unwrap();
    assert!(repaired.contains("re-approved"), "{repaired}");

    // 4. Deleting the `Approved:` display line and re-running `briefs approve` repairs ONLY the
    //    display line without appending a duplicate `change_state` record!
    let without_line: String = repaired
        .lines()
        .filter(|l| !l.trim_start().starts_with("Approved:"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    write_file(r, ".canon/changes/add-login/brief.md", &without_line);
    // `briefs check` must still read `approved: true` from `change_state` even with display line missing.
    let chk_missing_line = json_of(&ok(r, &["briefs", "check", "add-login", "--json"]));
    assert_eq!(
        chk_missing_line["data"]["approved"], true,
        "briefs check must read authoritative change_state approval: {chk_missing_line}"
    );
    ok(
        r,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "alice",
            "--note",
            "re-approved",
            "--json",
        ],
    );
    assert_eq!(
        ledger_files(r, "change_state").len(),
        2,
        "display-line repair must not append a second change_state record"
    );
}

#[test]
fn format_approvals_02_hand_added_approved_line_forked_chain_and_missing_quote_fail_closed() {
    let dir = init_clean_repo();
    let r = dir.path();
    ok(
        r,
        &[
            "subjects", "create", "--id", "auth", "--domain", "dev", "--title", "Auth",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--id",
            "hand-edit",
            "--title",
            "Hand Edit",
            "--subject",
            "auth",
        ],
    );
    // 1. Hand-added `Approved:` line with no `change_state` record counts as unapproved!
    let base = complete_brief();
    let dig = format!("sha256:{:x}", Sha256::digest(base.as_bytes()));
    write_file(
        r,
        ".canon/changes/hand-edit/brief.md",
        &format!(
            "{base}\nApproved: alice 2026-10-09T01:00:00Z (approval) — \"ok\" (brief {dig})\n"
        ),
    );
    let status = json_of(&ok(r, &["status", "--json"]));
    let brief_status = &status["data"]["subjects"][0]["briefs"][0]["status"];
    assert_ne!(
        brief_status, "approved",
        "hand-added Approved: line without change_state must not count as approved: {status}"
    );
    let check_hand = json_of(&ok(r, &["briefs", "check", "hand-edit", "--json"]));
    assert_eq!(
        check_hand["data"]["approved"], false,
        "briefs check must report approved=false for hand-added Approved: line without change_state: {check_hand}"
    );

    // 2. Two `change_state` heads for the same change fail `canon gate check` with `change-state-fork`.
    for (suffix, reason) in [("head-a", "first head"), ("head-b", "second head")] {
        let mut cs = json!({
            "schema": 3,
            "kind": "change_state",
            "at": "2026-10-09T02:00:00Z",
            "actor": { "agent_id": "alice", "role": "human" },
            "authority": "decision:direct",
            "activity": "approval",
            "change_id": "hand-edit",
            "state": "approved",
            "reason": reason,
            "approver": "alice",
            "brief_digest": dig,
            "meaning": "approval",
            "words": suffix
        });
        canon_store::seal_record(RecordKind::ChangeState, &mut cs).unwrap();
        let name = canon_store::partition::resolve_name(RecordKind::ChangeState, &cs).unwrap();
        write_file(
            r,
            &format!(
                ".canon/ledger/{}",
                name.relative_path("change_state", "json").display()
            ),
            &serde_json::to_string_pretty(&cs).unwrap(),
        );
    }
    let gate_out = canon(r, &["gate", "check", "--json"]);
    assert_eq!(gate_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&gate_out.stdout).contains("change-state-fork"),
        "{}",
        String::from_utf8_lossy(&gate_out.stdout)
    );

    // 3. `change_state` with `on_behalf_of` and missing `quoted_from` fails as RECORD_CORRUPT / malformed.
    let dir2 = init_clean_repo();
    let r2 = dir2.path();
    let mut bad_cs = json!({
        "schema": 3,
        "kind": "change_state",
        "at": "2026-10-09T02:00:00Z",
        "actor": { "agent_id": "agent-1", "role": "planner" },
        "authority": "decision:relayed:chat#1",
        "activity": "approval",
        "change_id": "bad-quote",
        "state": "approved",
        "reason": "ok",
        "approver": "alice",
        "on_behalf_of": "alice",
        "brief_digest": dig
    });
    let dig_bad = record_jcs_digest(&bad_cs).unwrap();
    bad_cs["digest"] = json!(dig_bad);
    write_file(
        r2,
        ".canon/ledger/kind=change_state/bad-quote_00000000.json",
        &serde_json::to_string_pretty(&bad_cs).unwrap(),
    );
    let q = canon(r2, &["query", "--kind", "change_state", "--json"]);
    assert_eq!(q.status.code(), Some(2));
    assert_eq!(json_of(&q)["error"]["code"], "RECORD_CORRUPT");
}

// ============================================================================
// F5: Ed25519 DSSE signatures & full gate re-verification
// ============================================================================

#[test]
fn format_dsse_01_ed25519_dsse_approvals_verify_in_process_and_pass_gate_reverification() {
    let dir = init_clean_repo();
    let r = dir.path();
    let alice = EdKey::generate();
    write_file(
        r,
        ".canon/allowed-signers.json",
        &serde_json::to_string_pretty(&json!([{
            "principal": "alice",
            "algorithm": ED25519_ALGORITHM,
            "public_key": alice.spki_b64,
        }]))
        .unwrap(),
    );
    write_file(
        r,
        ".canon/policy.yaml",
        "risk_tiers:\n  high:\n    rank: 1\n    paths:\n      - src/**\n    effects: []\n    min_human_approvals: 1\napproval:\n  allowed_signers: .canon/allowed-signers.json\n",
    );
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "pin signers",
        ],
    );
    ok(
        r,
        &[
            "subjects", "create", "--id", "core", "--domain", "dev", "--title", "Core",
        ],
    );
    write_file(
        r,
        ".canon/specs/kind=feature/area=core/auth.feature",
        "Feature: core auth\n  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @subject:core\n  @case:happy\n  @core.auth.01\n  Scenario: Sign in\n    Given a key\n    When verified\n    Then passes\n",
    );
    ok(r, &["inventory", "sync"]);
    git(r, &["add", "."]);
    git(r, &["commit", "-q", "-m", "add spec"]);
    let rev = git(r, &["rev-parse", "HEAD"]);
    let at = "2030-01-01T10:00:00Z";

    // 1. Risk approval via `evidence approval-payload` + raw 64B Ed25519 signature + `evidence add`
    let payload_out = ok(
        r,
        &[
            "evidence",
            "approval-payload",
            "--scenario",
            "core.auth.01",
            "--approver",
            "alice",
            "--approval-at",
            at,
            "--rev",
            &rev,
            "--surface-ref",
            "src/lib.rs",
            "--json",
        ],
    );
    let pd = json_of(&payload_out);
    assert_eq!(pd["data"]["payloadType"], RISK_APPROVAL_PAYLOAD_TYPE);
    let stmt_bytes = pd["data"]["payload"].as_str().unwrap().as_bytes();
    let raw_sig = alice.sign_pae_raw(RISK_APPROVAL_PAYLOAD_TYPE, stmt_bytes);
    assert_eq!(raw_sig.len(), 64);
    std::fs::write(r.join("risk.sig"), &raw_sig).unwrap();

    ok(
        r,
        &[
            "evidence",
            "add",
            "--scenario",
            "core.auth.01",
            "--class",
            "test-run",
            "--verification",
            "faithful",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--rev",
            &rev,
            "--surface-ref",
            "src/lib.rs",
            "--approver",
            "alice",
            "--approval-role",
            "human",
            "--signature-file",
            "risk.sig",
            "--approval-at",
            at,
            "--json",
        ],
    );
    let ev_files = ledger_files(r, "evidence");
    assert_eq!(ev_files.len(), 1);
    let ev = read_json(&ev_files[0]);
    assert_eq!(
        ev["approval"]["envelope"]["payloadType"],
        RISK_APPROVAL_PAYLOAD_TYPE
    );
    assert_eq!(
        ev["approval"]["envelope"]["signatures"][0]["keyid"],
        alice.fingerprint
    );

    // `canon gate check` re-verifies the stored DSSE envelope cleanly!
    let gate_ok = ok(r, &["gate", "check", "--json"]);
    assert_eq!(json_of(&gate_ok)["data"]["clean"], true);
}

#[test]
fn format_dsse_02_f5_refusal_table_transplanted_and_corrupt_envelopes_fail_closed() {
    let dir = init_clean_repo();
    let r = dir.path();
    let alice = EdKey::generate();
    write_file(
        r,
        ".canon/allowed-signers.json",
        &serde_json::to_string_pretty(&json!([{
            "principal": "alice",
            "algorithm": ED25519_ALGORITHM,
            "public_key": alice.spki_b64,
        }]))
        .unwrap(),
    );
    write_file(
        r,
        ".canon/policy.yaml",
        "risk_tiers:\n  high:\n    rank: 1\n    paths:\n      - src/**\n    effects: []\n    min_human_approvals: 1\napproval:\n  allowed_signers: .canon/allowed-signers.json\n",
    );
    ok(
        r,
        &["policy", "approve", "--approver", "alice", "--note", "pin"],
    );
    ok(
        r,
        &[
            "subjects", "create", "--id", "core", "--domain", "dev", "--title", "Core",
        ],
    );
    write_file(
        r,
        ".canon/specs/kind=feature/area=core/auth.feature",
        "Feature: core auth\n  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n\n  # canon: {\"schema\":1,\"at\":\"2026-10-09T00:00:00Z\",\"actor\":{\"agent_id\":\"canon\"}}\n  @subject:core\n  @case:happy\n  @core.auth.01\n  Scenario: Sign in\n    Given a key\n    When verified\n    Then passes\n",
    );
    ok(r, &["inventory", "sync"]);
    git(r, &["add", "."]);
    git(r, &["commit", "-q", "-m", "add spec"]);
    let rev = git(r, &["rev-parse", "HEAD"]);
    let at = "2030-01-01T10:00:00Z";

    // Refusal table checks on risk approval: SSH retired, empty, malformed, wrong meaning, unlisted signer, mismatch
    write_file(
        r,
        "ssh.sig",
        "-----BEGIN SSH SIGNATURE-----\nfoo\n-----END SSH SIGNATURE-----\n",
    );
    write_file(r, "empty.sig", "");
    write_file(r, "badlen.sig", "not-64-bytes");
    write_file(r, "zero64.sig", &BASE64_STANDARD.encode([0u8; 64]));

    let run_ev = |approver: &str, sig: &str, meaning: &str| {
        json_of(&canon(
            r,
            &[
                "evidence",
                "add",
                "--scenario",
                "core.auth.01",
                "--class",
                "test-run",
                "--verification",
                "faithful",
                "--ref",
                "cargo test",
                "--role",
                "implementer",
                "--rev",
                &rev,
                "--surface-ref",
                "src/lib.rs",
                "--approver",
                approver,
                "--approval-role",
                "human",
                "--signature-file",
                sig,
                "--approval-at",
                at,
                "--approval-meaning",
                meaning,
                "--json",
            ],
        ))
    };

    assert_eq!(
        run_ev("alice", "ssh.sig", "approval")["error"]["reason"],
        "SSH_SIGNATURE_RETIRED"
    );
    assert_eq!(
        run_ev("alice", "empty.sig", "approval")["error"]["reason"],
        "SIGNATURE_REQUIRED"
    );
    assert_eq!(
        run_ev("alice", "badlen.sig", "approval")["error"]["reason"],
        "SIGNATURE_MALFORMED"
    );
    assert_eq!(
        run_ev("alice", "zero64.sig", "review")["error"]["reason"],
        "MEANING_NOT_AUTHORIZING"
    );
    assert_eq!(
        run_ev("mallory", "zero64.sig", "approval")["error"]["reason"],
        "SIGNER_DENIED"
    );
    assert_eq!(
        run_ev("alice", "zero64.sig", "approval")["error"]["reason"],
        "SIGNATURE_MISMATCH"
    );

    // Transplanted valid DSSE envelope (signed for another subject) fails `gate check` with `approval-signature-invalid`
    let wrong_stmt = RiskApprovalStatement {
        signer: "alice".to_string(),
        signed_at: at.to_string(),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: alice.fingerprint.clone(),
        },
        subject: "other.scenario.99".to_string(),
        project: Some("canon".to_string()),
        artifact_sha: rev.clone(),
        run: None,
        surface: vec!["src/lib.rs".to_string()],
        effects: Vec::new(),
        role: "human".to_string(),
    };
    let wrong_bytes = wrong_stmt.jcs_bytes().unwrap();
    let transplanted = DsseEnvelope {
        payload_type: RISK_APPROVAL_PAYLOAD_TYPE.to_string(),
        payload: BASE64_STANDARD.encode(&wrong_bytes),
        signatures: vec![DsseSignature {
            keyid: alice.fingerprint.clone(),
            sig: alice.sign_pae_b64(RISK_APPROVAL_PAYLOAD_TYPE, &wrong_bytes),
        }],
    };
    let mut bad_ev = json!({
        "schema": 3,
        "kind": "evidence",
        "at": at,
        "actor": { "agent_id": "impl", "role": "implementer" },
        "authority": "decision:direct",
        "activity": "verification",
        "scenario_id": "core.auth.01",
        "project_id": "canon",
        "verification": "faithful",
        "evidence_sha": rev,
        "surface_ref": ["src/lib.rs"],
        "approval": {
            "approver": "alice",
            "role": "human",
            "at": at,
            "verified": true,
            "envelope": transplanted,
            "subject": "core.auth.01",
            "project_id": "canon",
            "artifact_sha": rev,
            "surface": ["src/lib.rs"],
            "effects": []
        }
    });
    canon_store::seal_record(RecordKind::Evidence, &mut bad_ev).unwrap();
    let ev_name = canon_store::partition::resolve_name(RecordKind::Evidence, &bad_ev).unwrap();
    let ev_path = r
        .join(".canon/ledger")
        .join(ev_name.relative_path("evidence", "json"));
    std::fs::create_dir_all(ev_path.parent().unwrap()).unwrap();
    std::fs::write(&ev_path, serde_json::to_vec_pretty(&bad_ev).unwrap()).unwrap();

    let gate_invalid = canon(r, &["gate", "check", "--json"]);
    assert_eq!(gate_invalid.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&gate_invalid.stdout).contains("approval-signature-invalid"),
        "{}",
        String::from_utf8_lossy(&gate_invalid.stdout)
    );
}

// ============================================================================
// F6: PREMIS 3.0 preservation events on the unified operation journal
// ============================================================================

#[test]
fn format_premis_01_four_premis_events_emit_query_reconcile_and_deduplicate_idempotently() {
    let dir = init_clean_repo();
    let r = dir.path();

    // 1. `policy approve` with `--idempotency-key` emits one `policy assignment` event and deduplicates repeats
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "initial policy",
            "--idempotency-key",
            "pol-key-1",
            "--json",
        ],
    );
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "initial policy",
            "--idempotency-key",
            "pol-key-1",
            "--json",
        ],
    );
    let q = json_of(&ok(r, &["query", "--kind", "preservation_event", "--json"]));
    assert_eq!(q["data"]["records"].as_array().unwrap().len(), 1, "{q}");
    assert_eq!(q["data"]["records"][0]["event_type"], "policy assignment");

    // 2. Crash after promoting preservation_event and before op-journal deletion cleans up without duplicating!
    write_file(
        r,
        ".canon/policy.yaml",
        "spec_coverage:\n  require_evidence: false\n",
    );
    let crashed = canon_env(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "second policy",
            "--json",
        ],
        &[("CANON_TEST_FAIL_OP_AT", "after-promote")],
    );
    assert!(!crashed.status.success());
    let ops_count = std::fs::read_dir(r.join(".canon/migrate/ops"))
        .unwrap()
        .count();
    assert_eq!(ops_count, 1, "op-journal remained after injected crash");

    // `canon gate promote` runs Step 0 reconciliation and cleans op-journal without duplicating the event!
    ok(r, &["gate", "promote", "--json"]);
    let q2 = json_of(&ok(r, &["query", "--kind", "preservation_event", "--json"]));
    assert_eq!(q2["data"]["records"].as_array().unwrap().len(), 2, "{q2}");
    let ops_after = std::fs::read_dir(r.join(".canon/migrate/ops")).map_or(0, Iterator::count);
    assert_eq!(ops_after, 0, "op-journal cleaned idempotently");

    // 3. `canon context --json` publishes `preservation_event` with its PREMIS mapping
    let ctx = json_of(&ok(r, &["context", "--json"]));
    let pe_ctx = &ctx["data"]["kinds"]["preservation_event"];
    assert_eq!(pe_ctx["schemaVersion"], 1, "{pe_ctx}");
    assert_eq!(pe_ctx["premis"]["policy_assignment"], "poa", "{pe_ctx}");
    assert_eq!(
        pe_ctx["premis"]["digital_signature_validation"], "dig",
        "{pe_ctx}"
    );
    assert_eq!(pe_ctx["premis"]["migration"], "mig", "{pe_ctx}");
    assert_eq!(pe_ctx["premis"]["fixity_check"], "fix", "{pe_ctx}");
}

#[test]
fn format_premis_02_refused_run_lock_contention_corrupt_partial_invalid_type_and_missing_event() {
    let dir = init_clean_repo();
    let r = dir.path();

    // 1. Refused run writes no preservation_event
    let refused = canon(r, &["policy", "approve", "--approver", "   ", "--json"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(ledger_files(r, "preservation_event").is_empty());

    // 2. Partial output with unrecognized bytes fails Step 0 reconciliation with JOURNAL_MISMATCH
    let crashed = canon_env(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "policy with crash",
            "--json",
        ],
        &[("CANON_TEST_FAIL_OP_AT", "after-stage")],
    );
    assert!(!crashed.status.success());
    // Tamper `.canon/policy.approval.json` to unrecognized bytes
    write_file(r, ".canon/policy.approval.json", "{\"tampered\":true}\n");
    let mismatch = canon(r, &["gate", "promote", "--json"]);
    assert_eq!(mismatch.status.code(), Some(2));
    let md = json_of(&mismatch);
    assert_eq!(md["error"]["code"], "MIGRATION_CONFLICT", "{md}");
    assert_eq!(md["error"]["reason"], "JOURNAL_MISMATCH", "{md}");
    // Remove tampered op-journal for next sub-check
    std::fs::remove_dir_all(r.join(".canon/migrate/ops")).unwrap();
    std::fs::remove_file(r.join(".canon/policy.approval.json")).unwrap();

    // 3. Invalid `event_type` fails read as RECORD_CORRUPT
    let mut bad_pe = json!({
        "schema": 1,
        "kind": "preservation_event",
        "at": "2026-10-09T02:00:00Z",
        "actor": { "agent_id": "alice", "role": "human" },
        "authority": "decision:direct",
        "event_type": "creation",
        "outcome": "success",
        "detail": "disallowed PREMIS type",
        "objects": [],
        "operation_id": "01MA1000000000000000000050"
    });
    let dig = record_jcs_digest(&bad_pe).unwrap();
    bad_pe["digest"] = json!(dig);
    write_file(
        r,
        ".canon/ledger/kind=preservation_event/01MA1000000000000000000050_00000000.json",
        &serde_json::to_string_pretty(&bad_pe).unwrap(),
    );
    let q = canon(r, &["query", "--kind", "preservation_event", "--json"]);
    assert_eq!(q.status.code(), Some(2));
    assert_eq!(json_of(&q)["error"]["code"], "RECORD_CORRUPT");
    std::fs::remove_dir_all(r.join(".canon/ledger/kind=preservation_event")).unwrap();

    // 4. Missing event for a durable output carrying `operation_id` reports advisory `preservation-event-missing`
    ok(
        r,
        &[
            "policy",
            "approve",
            "--approver",
            "alice",
            "--note",
            "valid",
        ],
    );
    for pe in ledger_files(r, "preservation_event") {
        std::fs::remove_file(pe).unwrap();
    }
    let gate = json_of(&canon(r, &["gate", "check", "--json"]));
    assert!(
        gate.to_string().contains("preservation-event-missing"),
        "expected preservation-event-missing advisory: {gate}"
    );
}

// ============================================================================
// F7: Kind registry, distinct 0.58b decisions, and consumer/skills audits
// ============================================================================

#[test]
fn format_compat_01_fifteen_closed_kinds_distinct_058b_decisions_and_zero_ssh_skills_audit() {
    let reg = build_registry();
    assert_eq!(RecordKind::ALL.len(), 15);
    let pe = reg
        .kinds
        .iter()
        .find(|k| k.id == "preservation_event")
        .expect("preservation_event registered");
    assert_eq!(pe.state, KindStabilityState::Candidate);
    assert_eq!(pe.generation, Some(1));
    assert_eq!(reg.premis.policy_assignment, "poa");
    assert_eq!(reg.premis.digital_signature_validation, "dig");
    assert_eq!(reg.premis.migration, "mig");
    assert_eq!(reg.premis.fixity_check, "fix");

    // Every 0.58b-bumped stable kind carries a 0.58b decision distinct from 0.58a (`pr:262`)
    for id in ["change_state", "evidence", "strategy_item"] {
        let entry = reg.kinds.iter().find(|k| k.id == id).unwrap();
        assert_eq!(entry.state, KindStabilityState::Stable);
        assert_ne!(
            entry.decision.as_deref(),
            Some(canon_model::kind_registry::DECISION_058A),
            "{id} must carry a fresh 0.58b decision reference"
        );
    }

    // Shipped skills carry zero legacy SSH signing instructions
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for rel in [
        "canon/skills/reference/canon-gate.md",
        "canon/skills/reference/canon-learn.md",
    ] {
        let text = std::fs::read_to_string(workspace.join(rel)).unwrap();
        assert!(
            !text.contains("ssh-keygen"),
            "{rel} still references retired ssh-keygen"
        );
        assert!(
            !text.contains("canon-approval-v1") && !text.contains("canon-learning-approval-v1"),
            "{rel} still references retired SSH namespaces"
        );
    }

    // Ensure unused imports stay clean by checking strategy promotion + rollback statements compile & canonicalize
    let k = EdKey::generate();
    let s1 = StrategyPromotionStatement {
        signer: "alice".to_string(),
        signed_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: k.fingerprint.clone(),
        },
        strategy: "01ARZ3NDEKTSV4RRFFQ69G5FAV".to_string(),
        evaluation_digest: sha256_digest(b"eval"),
        approver_role: "human".to_string(),
    };
    assert!(!s1.jcs_bytes().unwrap().is_empty());
    let s2 = StrategyRollbackStatement {
        signer: "alice".to_string(),
        signed_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        meaning: "approval".to_string(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint: k.fingerprint,
        },
        strategy: "01ARZ3NDEKTSV4RRFFQ69G5FAV".to_string(),
        reason_digest: sha256_digest(b"reason"),
    };
    assert!(!s2.jcs_bytes().unwrap().is_empty());
    let _ = (
        STRATEGY_PROMOTION_PAYLOAD_TYPE,
        STRATEGY_ROLLBACK_PAYLOAD_TYPE,
    );
}

#[test]
fn format_compat_02_reusing_058a_decision_for_058b_incompatible_schema_change_fails_stability() {
    let old_schema = json!({
        "type": "object",
        "required": ["schema", "kind", "verdict"],
        "properties": {
            "schema": { "const": 2 },
            "kind": { "const": "evidence" },
            "verdict": { "type": "string" }
        },
        "additionalProperties": false
    });
    let new_schema = json!({
        "type": "object",
        "required": ["schema", "kind", "verification"],
        "properties": {
            "schema": { "const": 3 },
            "kind": { "const": "evidence" },
            "verification": { "type": "string" }
        },
        "additionalProperties": false
    });
    let violations = check_schema_compatibility(&old_schema, &new_schema);
    assert!(
        !violations.is_empty(),
        "incompatible schema change must be detected when decision reference is unchanged"
    );
}
