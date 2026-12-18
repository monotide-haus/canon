//! Integration tests for `canon gate check/task/promote/install-hooks/
//! selftest` (S5 wave-2-part2), invoking the actually-built `canon`
//! binary (`env!("CARGO_BIN_EXE_canon")`) — never `canon_cli::gate`'s
//! library functions in-process, matching `tests/context.rs`'s own
//! discipline (that file's own module doc: subprocess-level behavior,
//! exit codes, and real-filesystem side effects need the real binary
//! boundary; pure logic is already unit-tested inside `canon-gate`
//! itself and `crates/canon-cli/src/gate.rs`'s own formatting helpers).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_model::approval::{
    dsse_pae, ed25519_spki_der, ed25519_spki_fingerprint, ApprovalKey, DsseEnvelope,
    DsseSignature, RiskApprovalStatement, ED25519_ALGORITHM, RISK_APPROVAL_PAYLOAD_TYPE,
};
use canon_model::{
    Actor, Envelope, EvidenceApproval, EvidenceRecord, EvidenceVerdict, ProjectId, RawRecord,
    RecordKind, RoleId, RunId, Sha, TaskId,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::{RawWrite, Tier};
use chrono::{Duration, Utc};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};

fn run_canon(args: &[&str], cwd: &Path) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn canon binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_evidence(ledger_root: &Path, task_id: &str, role: &str, verdict: EvidenceVerdict) {
    let envelope = Envelope::current(
        RecordKind::Evidence,
        Utc::now(),
        Actor::new("it-agent", RoleId::parse(role).unwrap()),
    );
    let record = EvidenceRecord::new(
        envelope,
        Some(TaskId::parse(task_id).unwrap()),
        None,
        None,
        verdict,
    );
    GitTier::new(ledger_root)
        .write(&record)
        .expect("write evidence record");
}

/// The smallest `canon.yaml` a repo needs for `canon gate check` to run in it: without one the gate refuses (`CONFIG_REQUIRED`).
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

fn write_canon_yaml(dir: &Path) {
    std::fs::write(
        dir.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    let _ = std::fs::create_dir_all(dir.join(".canon"));
    let _ = std::fs::write(dir.join(".canon/format"), "0.58\n");
}

// ── canon gate check ──

/// A repo with no scenario, subject, change or evidence gave the gate nothing
/// to be right about: `unverifiable`, exit 1, never clean (D3).
#[test]
fn gate_check_on_an_empty_repo_is_unverifiable_not_clean() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path());
    let output = run_canon(&["gate", "check", "--repo", ".", "--json"], dir.path());
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    let body: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("one JSON document");
    assert_eq!(body["error"]["code"], "UNVERIFIABLE");
    assert_eq!(body["data"]["unverifiable"], true);
    assert_eq!(body["data"]["clean"], false);
    assert_eq!(body["meta"]["coverage"]["scenarios"], 0, "{body}");
}

/// A present `canon.yaml` canon cannot parse is a usage error naming the
/// file, exactly like `canon inventory sync` — never a silent fallback to
/// the default ledger that then reports whatever happens to live there.
#[test]
fn gate_check_refuses_an_unparseable_canon_yaml() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("canon.yaml"), "storage:\n  mode: [local\n").unwrap();
    // Evidence at the default ledger path: the old fallback would read
    // it and gate green.
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "seed-change#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    for verb in [
        &["gate", "check", "--repo", "."][..],
        &["gate", "promote", "--repo", "."][..],
    ] {
        let output = run_canon(verb, dir.path());
        assert_eq!(
            output.status.code(),
            Some(2),
            "{verb:?}: stdout: {}\nstderr: {}",
            stdout(&output),
            stderr(&output)
        );
        assert!(
            stdout(&output).is_empty(),
            "{verb:?} must not report a gate result: {}",
            stdout(&output)
        );
        let err = stderr(&output);
        assert!(
            err.contains("canon.yaml"),
            "{verb:?} must name the file: {err}"
        );
    }
}

/// A record that is valid JSON at its own layout path but fails the
/// evidence schema is reported against its ledger file, the same as an
/// unparseable one.
#[test]
fn gate_check_names_the_file_of_a_schema_invalid_evidence_record() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path());
    let ledger_root = dir.path().join(".canon/ledger");
    let envelope = Envelope::new(
        1,
        RecordKind::Evidence,
        Utc::now(),
        Actor::new("it-agent", RoleId::parse("implementer").unwrap()),
    );
    let record = EvidenceRecord::new(
        envelope,
        Some(TaskId::parse("seed-change#1").unwrap()),
        None,
        None,
        EvidenceVerdict::Faithful,
    );
    let mut body = serde_json::to_value(&record).unwrap();
    body["verdict"] = serde_json::json!("maybe");
    let relative =
        canon_store::partition::expected_relative_path(RecordKind::Evidence, &body).unwrap();
    std::fs::create_dir_all(ledger_root.join(&relative).parent().unwrap()).unwrap();
    std::fs::write(
        ledger_root.join(&relative),
        serde_json::to_vec_pretty(&body).unwrap(),
    )
    .unwrap();

    let output = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(output.status.code(), Some(1), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains(&format!("malformed-evidence {}", relative.display())),
        "{text}"
    );
    assert!(!text.contains("<candidate>"), "{text}");
}

#[test]
fn gate_check_exits_gate_red_on_a_seeded_uncovered_cell_violation() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path());
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "risk_routing:\n  reviewer: true\n",
    )
    .unwrap();
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "seed-change#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(
        output.status.code(),
        Some(1),
        "an uncovered-cell violation must gate-red (exit 1); stdout: {}",
        stdout(&output)
    );
    let text = stdout(&output);
    assert!(text.contains("uncovered-cell"), "{text}");
    assert!(text.contains("seed-change#1"), "{text}");
}

/// A misspelled top-level `policy.yaml` key fails the gate, naming the
/// key and the known keys, instead of silently reading as "not opted in";
/// a file using only known keys gates green.
#[test]
fn gate_check_fails_on_an_unknown_top_level_policy_key() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path());
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  test-run: agent\nspec_coverag:\n  require_evidence: true\n",
    )
    .unwrap();

    let output = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    let text = stdout(&output);
    assert!(text.contains("uncovered-cell spec_coverag"), "{text}");

    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  test-run: agent\nquery:\n  allow_sensitive: false\n",
    )
    .unwrap();
    let output = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert!(
        !stdout(&output).contains("uncovered-cell"),
        "known keys raise no violation; stdout: {}",
        stdout(&output)
    );
}

#[test]
fn gate_check_release_flag_engages_release_trust_check_but_ordinary_run_stays_silent_on_it() {
    let dir = tempfile::tempdir().unwrap();
    write_canon_yaml(dir.path());
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  p1: human\n",
    )
    .unwrap();

    // A `reviewed` record tagged class `p1` with no matching review
    // record: `TrustLadderCheck` reports `unreviewed-promotion` either
    // way; `trust-below-required` needs the release-scoped check.
    // `lifecycle`/`flagged` are native `EvidenceRecord` fields (s15
    // P3b); `class` stays a raw companion key (never migrated).
    let ledger_root = dir.path().join(".canon/ledger");
    std::fs::create_dir_all(&ledger_root).unwrap();
    let envelope = Envelope::new(
        1,
        RecordKind::Evidence,
        Utc::now(),
        Actor::new("it-agent", RoleId::parse("implementer").unwrap()),
    );
    let record = EvidenceRecord::new(
        envelope,
        Some(TaskId::parse("seed-change#1").unwrap()),
        None,
        None,
        EvidenceVerdict::Faithful,
    )
    .with_lifecycle(canon_model::TrustLifecycle::Reviewed);
    let mut body = serde_json::to_value(&record).unwrap();
    body.as_object_mut()
        .unwrap()
        .insert("class".to_string(), serde_json::json!("p1"));
    GitTier::new(&ledger_root)
        .write(&canon_store::tier::RawWrite(canon_model::RawRecord(body)))
        .unwrap();

    let ordinary = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(
        ordinary.status.code(),
        Some(1),
        "unreviewed-promotion alone still gate-reds an ordinary run"
    );
    assert!(stdout(&ordinary).contains("unreviewed-promotion"));
    assert!(
        !stdout(&ordinary).contains("trust-below-required"),
        "ordinary (non-release) evaluation must never surface trust-below-required:\n{}",
        stdout(&ordinary)
    );

    let release = run_canon(&["gate", "check", "--repo", ".", "--release"], dir.path());
    assert_eq!(release.status.code(), Some(1));
    let release_text = stdout(&release);
    assert!(
        release_text.contains("unreviewed-promotion"),
        "TrustLadderCheck must still be present under --release:\n{release_text}"
    );
    assert!(
        release_text.lines().any(|line| line.trim_start().starts_with("trust-below-required seed-change#1")),
        "the release run must report trust-below-required for the seeded p1 record:\n{release_text}"
    );
}

/// D7/task 1.4-equivalent for `canon gate`: run from a SUBDIRECTORY of a
/// fixture repo with no `--repo` flag — clap's `.` default applies —
/// resolves the nearest ANCESTOR `canon.yaml` as the repo root (matching
/// `canon context`'s own `context_from_a_subdirectory_resolves_the_
/// ancestor_repo_root_policy` test) and surfaces THAT root's real
/// `.canon/policy.yaml` + `.canon/ledger`, never a subdirectory-relative
/// default.
#[test]
fn gate_check_from_a_subdirectory_resolves_the_ancestor_repo_root() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(
        repo.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.path().join(".canon")).unwrap();
    std::fs::write(
        repo.path().join(".canon/policy.yaml"),
        "risk_routing:\n  reviewer: true\n",
    )
    .unwrap();
    write_evidence(
        &repo.path().join(".canon/ledger"),
        "seed-change#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let subdir = repo.path().join("nested").join("deep");
    std::fs::create_dir_all(&subdir).unwrap();

    let output = run_canon(&["gate", "check"], &subdir);
    assert_eq!(
        output.status.code(),
        Some(1),
        "canon gate check run from a subdirectory must still surface the repo ROOT's uncovered-cell violation; stdout: {}",
        stdout(&output)
    );
    assert!(
        stdout(&output).contains("uncovered-cell"),
        "{}",
        stdout(&output)
    );
}
// ── risk approval integration ──

/// Which task, artifact, run and moment a record or approval is written for.
struct Stamp<'a> {
    task: &'a str,
    artifact: &'a str,
    run_id: RunId,
    at: chrono::DateTime<Utc>,
}

struct TestSignerKey {
    keypair: Ed25519KeyPair,
    spki_b64: String,
    fingerprint: String,
}

impl TestSignerKey {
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
}

struct RiskRepo {
    root: tempfile::TempDir,
    alice: TestSignerKey,
    bob: TestSignerKey,
    initial_sha: String,
    auth_sha: String,
    docs_sha: String,
}

impl RiskRepo {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let alice = TestSignerKey::generate();
        let bob = TestSignerKey::generate();

        git(root.path(), &["init", "-q"]);
        git(
            root.path(),
            &["config", "user.email", "risk-integration@example.test"],
        );
        git(root.path(), &["config", "user.name", "Risk Integration"]);

        write_canon_yaml(root.path());
        std::fs::create_dir_all(root.path().join(".canon")).unwrap();
        std::fs::write(root.path().join(".canon/format"), "0.58\n").unwrap();
        std::fs::create_dir_all(root.path().join("src/auth")).unwrap();
        std::fs::create_dir_all(root.path().join("docs")).unwrap();
        std::fs::write(
            root.path().join(".canon/policy.yaml"),
            "risk_tiers:\n  high:\n    rank: 1\n    paths:\n      - src/auth/**\n    effects: []\n    min_human_approvals: 2\napproval:\n  allowed_signers: .canon/allowed-signers.json\n",
        )
        .unwrap();
        let signers_json = serde_json::json!([
            { "principal": "alice", "algorithm": ED25519_ALGORITHM, "public_key": &alice.spki_b64 },
            { "principal": "bob", "algorithm": ED25519_ALGORITHM, "public_key": &bob.spki_b64 },
        ]);
        std::fs::write(
            root.path().join(".canon/allowed-signers.json"),
            serde_json::to_vec_pretty(&signers_json).unwrap(),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            root.path().join(".canon/allowed-signers.json"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert_eq!(
            std::fs::metadata(root.path().join(".canon/allowed-signers.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "the verifier file must be owner-protected",
        );

        std::fs::write(root.path().join("docs/README.md"), "initial docs\n").unwrap();
        std::fs::write(
            root.path().join("src/auth/login.rs"),
            "pub fn login() { /* initial */ }\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("src/auth/password.rs"),
            "pub fn password() { /* initial */ }\n",
        )
        .unwrap();
        git(root.path(), &["add", "."]);
        git(root.path(), &["commit", "-q", "-m", "initial"]);
        let initial_sha = git_text(root.path(), &["rev-parse", "HEAD"]);

        std::fs::write(
            root.path().join("src/auth/login.rs"),
            "pub fn login() { /* hardened */ }\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("src/auth/password.rs"),
            "pub fn password() { /* hardened */ }\n",
        )
        .unwrap();
        git(
            root.path(),
            &["add", "src/auth/login.rs", "src/auth/password.rs"],
        );
        git(root.path(), &["commit", "-q", "-m", "auth change"]);
        let auth_sha = git_text(root.path(), &["rev-parse", "HEAD"]);

        std::fs::write(root.path().join("docs/README.md"), "updated docs only\n").unwrap();
        git(root.path(), &["add", "docs/README.md"]);
        git(root.path(), &["commit", "-q", "-m", "docs update"]);
        let docs_sha = git_text(root.path(), &["rev-parse", "HEAD"]);

        Self {
            root,
            alice,
            bob,
            initial_sha,
            auth_sha,
            docs_sha,
        }
    }

    fn ledger(&self) -> PathBuf {
        self.root.path().join(".canon/ledger")
    }

    fn reset_ledger(&self) {
        let _ = std::fs::remove_dir_all(self.ledger());
    }

    fn gate(&self) -> Output {
        run_canon(&["gate", "check", "--repo", "."], self.root.path())
    }

    fn write_record(
        &self,
        stamp: Stamp<'_>,
        verdict: EvidenceVerdict,
        surface: Vec<String>,
        approvals: Vec<EvidenceApproval>,
    ) {
        let Stamp {
            task,
            artifact,
            run_id,
            at,
        } = stamp;
        let approvals = if approvals.is_empty() {
            vec![None]
        } else {
            approvals.into_iter().map(Some).collect()
        };
        for approval in approvals {
            let mut record = EvidenceRecord::new(
                Envelope::current(
                    RecordKind::Evidence,
                    at,
                    Actor::new("risk-test", RoleId::parse("implementer").unwrap()),
                ),
                Some(TaskId::parse(task).unwrap()),
                None,
                Some(run_id),
                verdict,
            )
            .with_project_id(ProjectId::parse("risk-project").unwrap())
            .with_evidence_sha(Sha::parse(artifact).unwrap())
            .with_surface_ref(surface.clone());
            if let Some(approval) = approval {
                record = record.with_approval(approval);
            }
            GitTier::new(self.ledger())
                .write(&record)
                .expect("write risk evidence record");
        }
    }

    #[expect(clippy::unused_self, reason = "test fixture helper method")]
    fn approval(
        &self,
        signer: &str,
        key: &TestSignerKey,
        stamp: Stamp<'_>,
        surface: &[String],
    ) -> EvidenceApproval {
        let Stamp {
            task: subject,
            artifact,
            run_id,
            at,
        } = stamp;
        let project = "risk-project";
        let effects: Vec<String> = Vec::new();
        let stmt = RiskApprovalStatement {
            signer: signer.to_string(),
            signed_at: at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
            meaning: "approval".to_string(),
            key: ApprovalKey {
                algorithm: ED25519_ALGORITHM.to_string(),
                fingerprint: key.fingerprint.clone(),
            },
            subject: subject.to_string(),
            project: Some(project.to_string()),
            artifact_sha: artifact.to_string(),
            run: Some(run_id.to_string()),
            surface: surface.to_vec(),
            effects: effects.clone(),
            role: "human".to_string(),
        };
        let payload_bytes = stmt.jcs_bytes().expect("statement JCS");
        let pae = dsse_pae(RISK_APPROVAL_PAYLOAD_TYPE, &payload_bytes);
        let sig = key.keypair.sign(&pae);
        let envelope = DsseEnvelope {
            payload_type: RISK_APPROVAL_PAYLOAD_TYPE.to_string(),
            payload: BASE64_STANDARD.encode(&payload_bytes),
            signatures: vec![DsseSignature {
                keyid: key.fingerprint.clone(),
                sig: BASE64_STANDARD.encode(sig.as_ref()),
            }],
        };
        EvidenceApproval {
            approver: signer.to_string(),
            role: RoleId::parse("human").unwrap(),
            at,
            verified: false,
            signature: None,
            envelope: Some(envelope),
            retired: None,
            operation_id: None,
            subject: Some(subject.to_string()),
            project_id: Some(ProjectId::parse(project).unwrap()),
            artifact_sha: Some(Sha::parse(artifact).unwrap()),
            run_id: Some(run_id),
            surface: surface.to_vec(),
            effects,
        }
    }
}

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args(args)
        .output()
        .expect("spawn git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn git_text(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args(args)
        .output()
        .expect("spawn git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn changed_paths(repo: &Path, sha: &str) -> Vec<String> {
    let output = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args([
            "diff-tree",
            "--root",
            "--no-commit-id",
            "-r",
            "-m",
            "--no-renames",
            "--name-only",
            sha,
        ])
        .output()
        .expect("spawn git");
    assert!(
        output.status.success(),
        "git diff-tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut paths: Vec<String> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

fn normalized_for_signature(paths: &[String]) -> Vec<String> {
    let mut normalized = paths.to_vec();
    normalized.reverse();
    if let Some(first) = paths.first() {
        normalized.push(first.clone());
    }
    normalized
}

#[test]
fn risk_gate_rejects_zero_and_one_signer_then_accepts_two_distinct_ssh_signers() {
    let repo = RiskRepo::new();
    let task = "risk-auth#1";
    let run = RunId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
    let paths = changed_paths(repo.root.path(), &repo.auth_sha);
    let signed_paths = normalized_for_signature(&paths);

    repo.reset_ledger();
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: Utc::now(),
        },
        EvidenceVerdict::Faithful,
        paths.clone(),
        Vec::new(),
    );
    let zero = repo.gate();
    assert_eq!(
        zero.status.code(),
        Some(1),
        "zero approvals must gate-red: {}",
        stdout(&zero)
    );
    assert!(
        stdout(&zero).contains("uncovered-cell"),
        "{}",
        stdout(&zero)
    );

    repo.reset_ledger();
    let one_at = Utc::now();
    let alice = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: one_at,
        },
        &signed_paths,
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: one_at,
        },
        EvidenceVerdict::Faithful,
        paths.clone(),
        vec![alice],
    );
    let one = repo.gate();
    assert_eq!(
        one.status.code(),
        Some(1),
        "one approval must gate-red: {}",
        stdout(&one)
    );
    assert!(stdout(&one).contains("uncovered-cell"), "{}", stdout(&one));

    repo.reset_ledger();
    let agent_at = Utc::now();
    let mut agent = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: agent_at,
        },
        &signed_paths,
    );
    agent.role = RoleId::parse("agent").unwrap();
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: agent_at,
        },
        EvidenceVerdict::Faithful,
        paths.clone(),
        vec![agent],
    );
    let agent_only = repo.gate();
    assert_eq!(
        agent_only.status.code(),
        Some(1),
        "agent approval must not satisfy the human tier: {}",
        stdout(&agent_only)
    );
    assert!(
        stdout(&agent_only).contains("uncovered-cell"),
        "{}",
        stdout(&agent_only)
    );

    // Two distinct records from one signer: Ed25519 signatures are
    // deterministic, so the second approval is signed a second later —
    // otherwise both records are byte-identical and collapse into one.
    repo.reset_ledger();
    let duplicate_at = Utc::now();
    let alice_one = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: duplicate_at,
        },
        &signed_paths,
    );
    let alice_two = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: duplicate_at + chrono::Duration::seconds(1),
        },
        &signed_paths,
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: duplicate_at,
        },
        EvidenceVerdict::Faithful,
        paths.clone(),
        vec![alice_one, alice_two],
    );
    let duplicate = repo.gate();
    assert_eq!(
        duplicate.status.code(),
        Some(1),
        "the same signer twice must not satisfy distinct approvals: {}",
        stdout(&duplicate)
    );
    assert!(
        stdout(&duplicate).contains("uncovered-cell"),
        "{}",
        stdout(&duplicate)
    );

    repo.reset_ledger();
    let two_at = Utc::now();
    let alice = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: two_at,
        },
        &signed_paths,
    );
    let bob = repo.approval(
        "bob",
        &repo.bob,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: two_at,
        },
        &signed_paths,
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: two_at,
        },
        EvidenceVerdict::Faithful,
        paths,
        vec![alice, bob],
    );
    let two = repo.gate();
    assert!(
        two.status.success(),
        "two distinct authenticated signers must pass: stdout={} stderr={}",
        stdout(&two),
        stderr(&two)
    );
    assert!(stdout(&two).contains("clean"), "{}", stdout(&two));
}

#[test]
fn risk_gate_rejects_tampered_signature_old_artifact_and_divergent_generation() {
    let repo = RiskRepo::new();
    let run = RunId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap();

    let task = "risk-tampered#1";
    let paths = changed_paths(repo.root.path(), &repo.auth_sha);
    let signed_paths = normalized_for_signature(&paths);
    let at = Utc::now();
    let mut alice = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at,
        },
        &signed_paths,
    );
    let sig = &mut alice.envelope.as_mut().unwrap().signatures[0].sig;
    let replacement = if sig.as_bytes()[0] == b'A' { "B" } else { "A" };
    sig.replace_range(0..=0, replacement);
    let bob = repo.approval(
        "bob",
        &repo.bob,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at,
        },
        &signed_paths,
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at,
        },
        EvidenceVerdict::Faithful,
        paths,
        vec![alice, bob],
    );
    let tampered = repo.gate();
    assert_eq!(
        tampered.status.code(),
        Some(1),
        "tampered signature must gate-red: {}",
        stdout(&tampered)
    );
    assert!(
        stdout(&tampered).contains("uncovered-cell"),
        "{}",
        stdout(&tampered)
    );

    repo.reset_ledger();
    let task = "risk-old#1";
    let old_paths = changed_paths(repo.root.path(), &repo.initial_sha);
    let old_signed_paths = normalized_for_signature(&old_paths);
    let old_at = Utc::now();
    let alice = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.initial_sha,
            run_id: run,
            at: old_at,
        },
        &old_signed_paths,
    );
    let bob = repo.approval(
        "bob",
        &repo.bob,
        Stamp {
            task,
            artifact: &repo.initial_sha,
            run_id: run,
            at: old_at,
        },
        &old_signed_paths,
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.initial_sha,
            run_id: run,
            at: old_at,
        },
        EvidenceVerdict::Faithful,
        old_paths,
        vec![alice, bob],
    );
    let old = repo.gate();
    assert_eq!(
        old.status.code(),
        Some(1),
        "old artifact must gate-red: {}",
        stdout(&old)
    );
    assert!(stdout(&old).contains("stale-evidence"), "{}", stdout(&old));

    repo.reset_ledger();
    let task = "risk-divergent#1";
    let paths = changed_paths(repo.root.path(), &repo.auth_sha);
    let signed_paths = normalized_for_signature(&paths);
    let divergent_at = Utc::now();
    let faithful_at = divergent_at - Duration::seconds(1);
    let alice = repo.approval(
        "alice",
        &repo.alice,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: faithful_at,
        },
        &signed_paths,
    );
    let bob = repo.approval(
        "bob",
        &repo.bob,
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: faithful_at,
        },
        &signed_paths,
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: faithful_at,
        },
        EvidenceVerdict::Faithful,
        paths.clone(),
        vec![alice, bob],
    );
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.auth_sha,
            run_id: run,
            at: divergent_at,
        },
        EvidenceVerdict::Divergent,
        paths,
        Vec::new(),
    );
    let divergent = repo.gate();
    assert_eq!(
        divergent.status.code(),
        Some(1),
        "divergent generation must gate-red: {}",
        stdout(&divergent)
    );
    assert!(
        stdout(&divergent).contains("uncovered-cell"),
        "{}",
        stdout(&divergent)
    );
}

#[test]
fn risk_gate_accepts_a_known_unaffected_docs_artifact_without_approvals() {
    let repo = RiskRepo::new();
    let task = "risk-docs#1";
    let run = RunId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAX").unwrap();
    let paths = changed_paths(repo.root.path(), &repo.docs_sha);
    repo.write_record(
        Stamp {
            task,
            artifact: &repo.docs_sha,
            run_id: run,
            at: Utc::now(),
        },
        EvidenceVerdict::Faithful,
        paths,
        Vec::new(),
    );
    let output = repo.gate();
    assert!(
        output.status.success(),
        "known unaffected docs must be accepted without risk approvals: stdout={} stderr={}",
        stdout(&output),
        stderr(&output)
    );
    assert!(stdout(&output).contains("clean"), "{}", stdout(&output));
}

// ── canon gate task ──

/// `body` as the `tasks.md` of canon's own change `change_id` (with the `brief.md` that makes the directory a change), and, in a
/// repo with no `canon.yaml` yet, a `canon.yaml` with no `plans:` key.
fn write_tasks_md(repo: &Path, change_id: &str, body: &str) -> PathBuf {
    let config = repo.join("canon.yaml");
    if !config.exists() {
        std::fs::write(&config, "storage:\n  mode: local\n  attachments: git\n").unwrap();
    }
    let dir = repo.join(".canon/changes").join(change_id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("brief.md"), format!("# {change_id}\n")).unwrap();
    let path = dir.join("tasks.md");
    std::fs::write(&path, body).unwrap();
    path
}

/// `body` as the `tasks.md` of a change directory under `plans/`, a place no reader looks at unless `plans.sources` names it.
fn write_external_tasks(repo: &Path, change_id: &str, body: &str) -> PathBuf {
    let dir = repo.join("plans").join(change_id);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tasks.md");
    std::fs::write(&path, body).unwrap();
    path
}

#[test]
fn gate_task_flip_is_blocked_with_no_evidence_record() {
    let dir = tempfile::tempdir().unwrap();
    let tasks_path = write_tasks_md(dir.path(), "it-task-flip", "- [ ] 1 Do the thing\n");

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-task-flip",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "no evidence must block the flip; stdout: {}",
        stdout(&output)
    );
    assert!(
        stderr(&output).contains("unevidenced-flip"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        "- [ ] 1 Do the thing\n",
        "the row must stay byte-unchanged when the flip is blocked"
    );
}

#[test]
fn gate_task_flip_succeeds_with_clean_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let tasks_path = write_tasks_md(dir.path(), "it-task-flip-ok", "- [ ] 1 Do the thing\n");
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "it-task-flip-ok#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-task-flip-ok",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert!(
        output.status.success(),
        "clean evidence must flip the row; stderr: {}",
        stderr(&output)
    );
    let flipped = std::fs::read_to_string(&tasks_path).unwrap();
    assert!(flipped.starts_with("- [x] 1 Do the thing"), "{flipped}");

    // Idempotent on a second run.
    let second = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-task-flip-ok",
            "--repo",
            ".",
            "--json",
        ],
        dir.path(),
    );
    assert!(second.status.success());
    let shown: serde_json::Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(shown["data"]["unchanged"], true, "{shown}");
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        flipped,
        "a second gate_task call on an already-flipped row must be a byte-identical no-op"
    );
}

#[test]
fn gate_task_flip_is_blocked_on_a_divergent_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let tasks_path = write_tasks_md(
        dir.path(),
        "it-task-flip-divergent",
        "- [ ] 1 Do the thing\n",
    );
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "it-task-flip-divergent#1",
        "implementer",
        EvidenceVerdict::Divergent,
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-task-flip-divergent",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "a Divergent verdict is no evidence; stdout: {}",
        stdout(&output)
    );
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        "- [ ] 1 Do the thing\n"
    );
}

#[test]
fn gate_task_reports_an_unknown_task_id_as_a_usage_failure() {
    let dir = tempfile::tempdir().unwrap();
    write_tasks_md(dir.path(), "it-task-unknown", "- [ ] 1 Do the thing\n");

    let output = run_canon(
        &[
            "tasks",
            "done",
            "99",
            "--parent",
            "it-task-unknown",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("PLAN_DOCUMENT_INVALID"),
        "{}",
        stderr(&output)
    );
}

// ── canon gate task: s35 dialect-seam plan-source resolution ──

/// plans.release052.11 (#178): a `canon.yaml` with no `plans:` key names no external plan, so a `tasks.md` under
/// `plans/<change>/` is not read: `canon tasks done` refuses with `TASK_NOT_FOUND` (exit 2), as 0.51 did for
/// `plans: { sources: [] }`, and the row is left as it was.
#[test]
fn plans_release052_11_tasks_done_reads_no_external_source_without_a_plans_key() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    let tasks_path = write_external_tasks(dir.path(), "it-no-plans-key", "- [ ] 1 Do the thing\n");
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "it-no-plans-key#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-no-plans-key",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(output.status.code(), Some(2), "stdout: {}", stdout(&output));
    let err = stderr(&output);
    assert!(err.contains("TASK_NOT_FOUND"), "{err}");
    assert!(
        !err.contains("plans/"),
        "no external source is consulted: {err}"
    );
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        "- [ ] 1 Do the thing\n",
        "the row must stay byte-unchanged"
    );
}

/// s35: no configured source locates the task -> loud usage failure
/// (exit 2) naming that the sources were consulted, never a silent
/// success or a misleading gate-red.
#[test]
fn gate_task_reports_when_no_plan_source_locates_the_task() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();

    let output = run_canon(
        &["tasks", "done", "1", "--parent", "it-ghost", "--repo", "."],
        dir.path(),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "no source located it — a usage failure; stdout: {}",
        stdout(&output)
    );
    assert!(
        stderr(&output).contains("TASK_NOT_FOUND"),
        "{}",
        stderr(&output)
    );
}

/// A repo that declares `plans.sources: []` — exactly what `canon init`
/// scaffolds — has configured a plan corpus and declared it empty: the
/// failure says "this repo configures no plan sources" rather than
/// blaming a dialect the operator never named. Matches `canon dispatch
/// begin --task`'s `NoPlanSources` refusal.
#[test]
fn gate_task_refuses_without_naming_a_dialect_when_plan_sources_is_explicitly_empty() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nplans:\n  sources: []\n",
    )
    .unwrap();
    // A tasks.md sitting where an external source at the repo root would read it.
    let tasks_path = write_external_tasks(dir.path(), "it-empty-sources", "- [ ] 1 Do the thing\n");
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "it-empty-sources#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-empty-sources",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "an explicitly empty plan corpus is a usage failure; stdout: {}",
        stdout(&output)
    );
    let err = stderr(&output);
    assert!(
        err.contains("TASK_NOT_FOUND"),
        "must name the real cause: {err}"
    );
    assert!(
        !err.contains("dialect"),
        "must not blame an unconfigured dialect: {err}"
    );
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        "- [ ] 1 Do the thing\n",
        "the row must stay byte-unchanged"
    );
}

// ── canon gate task: typed evidence path (S10 part2, design.md D4) ──

fn write_tasks_vocab(repo: &Path, change_id: &str, yaml: &str) -> PathBuf {
    let dir = repo.join(".canon/changes").join(change_id);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tasks.vocab.yaml");
    std::fs::write(&path, yaml).unwrap();
    path
}

/// A minimal, self-contained `canon.core` vocabulary plugin — one `task`
/// directive, one `task-status` enum — independent of this repo's real
/// checked-in `.canon/vocab/canon.core/` (mirrors `src/context.rs`'s own
/// `seed_vocab` test fixture).
fn seed_vocab_core(repo: &Path) {
    let core = repo.join(".canon/vocab/canon.core");
    std::fs::create_dir_all(core.join("directives")).unwrap();
    std::fs::write(core.join("plugin.yaml"), "id: canon.core\nversion: \"0.1.0\"\nkind: core\nexports:\n  directives: directives/\n  enums: enums.yaml\n").unwrap();
    std::fs::write(
        core.join("directives/task.yaml"),
        "directives:\n  - name: task\n    attrs:\n      - name: desc\n        type: string\n        required: true\n      - name: status\n        type: { domain: task-status }\n        required: true\n      - name: evidence\n        type: evidence\n        required: true\n",
    )
    .unwrap();
    std::fs::write(
        core.join("enums.yaml"),
        "enums:\n  task-status:\n    - open\n    - done\n",
    )
    .unwrap();
}

/// An `EvidenceRecord` carrying the D4 typed-evidence companion — an extra
/// top-level `evidence: {kind, ref}` key on the raw ledger JSON, mirroring
/// the atom's own `evidence` attr shape (`crate::gate::raw_evidence_kind_ref`'s
/// own doc: silently dropped by `EvidenceRecord`'s strict `Deserialize`,
/// same established companion pattern as `trust_ladder`/`evidence_sha`).
fn write_typed_evidence(
    ledger_root: &Path,
    task_id: &str,
    role: &str,
    verdict: EvidenceVerdict,
    kind: &str,
    evidence_ref: &str,
) {
    let envelope = Envelope::current(
        RecordKind::Evidence,
        Utc::now(),
        Actor::new("it-agent", RoleId::parse(role).unwrap()),
    );
    let record = EvidenceRecord::new(
        envelope,
        Some(TaskId::parse(task_id).unwrap()),
        None,
        None,
        verdict,
    );
    let mut body = serde_json::to_value(&record).unwrap();
    body.as_object_mut().unwrap().insert(
        "evidence".to_string(),
        serde_json::json!({"kind": kind, "ref": evidence_ref}),
    );
    canon_store::seal_record(RecordKind::Evidence, &mut body).unwrap();
    GitTier::new(ledger_root)
        .write(&RawWrite(RawRecord(body)))
        .unwrap();
}

/// [`write_typed_evidence`] plus an `evidence_note` companion (`summary`,
/// no `command_result`) — the SEPARATE raw-JSON key
/// `canon_gate::evidence_note_of` reads, independent of the `evidence:
/// {kind, ref}` typed-path companion `write_typed_evidence` itself adds.
fn write_typed_evidence_with_note(
    ledger_root: &Path,
    task_id: &str,
    role: &str,
    verdict: EvidenceVerdict,
    kind: &str,
    evidence_ref: &str,
    note_summary: &str,
) {
    let envelope = Envelope::current(
        RecordKind::Evidence,
        Utc::now(),
        Actor::new("it-agent", RoleId::parse(role).unwrap()),
    );
    let record = EvidenceRecord::new(
        envelope,
        Some(TaskId::parse(task_id).unwrap()),
        None,
        None,
        verdict,
    );
    let mut body = serde_json::to_value(&record).unwrap();
    let obj = body.as_object_mut().unwrap();
    obj.insert(
        "evidence".to_string(),
        serde_json::json!({"kind": kind, "ref": evidence_ref}),
    );
    obj.insert(
        "evidence_note".to_string(),
        serde_json::json!({"summary": note_summary}),
    );
    canon_store::seal_record(RecordKind::Evidence, &mut body).unwrap();
    GitTier::new(ledger_root)
        .write(&RawWrite(RawRecord(body)))
        .unwrap();
}

fn task_atom_yaml(id: &str, kind: &str, evidence_ref: &str) -> String {
    format!("- id: {id}\n  tag: task\n  attrs:\n    desc: \"typed pilot task\"\n    status: open\n    evidence:\n      kind: {kind}\n      ref: \"{evidence_ref}\"\n")
}

#[test]
fn gate_task_typed_path_passes_with_a_matching_typed_evidence_record() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  test-run: agent\n",
    )
    .unwrap();
    seed_vocab_core(dir.path());

    let tasks_path = write_tasks_md(dir.path(), "it-typed-gate", "- [ ] 1 Do the typed thing\n");
    write_tasks_vocab(
        dir.path(),
        "it-typed-gate",
        &task_atom_yaml("it-typed-gate#1", "test-run", "cargo test -p it"),
    );
    write_typed_evidence(
        &dir.path().join(".canon/ledger"),
        "it-typed-gate#1",
        "implementer",
        EvidenceVerdict::Faithful,
        "test-run",
        "cargo test -p it",
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-typed-gate",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert!(
        output.status.success(),
        "a matching typed evidence.kind/ref must flip the row; stderr: {}",
        stderr(&output)
    );
    assert!(std::fs::read_to_string(&tasks_path)
        .unwrap()
        .starts_with("- [x] 1 Do the typed thing"));
}

/// Proves the typed path genuinely NARROWS by kind — not merely "some
/// evidence exists for this task_id" (the free path's own, weaker bar):
/// the only evidence record on the ledger names a DIFFERENT kind than the
/// typed atom declares, so it must be ignored and the flip blocked with
/// the same stable `unevidenced-flip` failure class the free path uses
/// for "no evidence at all".
#[test]
fn gate_task_typed_path_blocks_on_a_wrong_kind_evidence_record() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  test-run: agent\n  manual-review: human\n",
    )
    .unwrap();
    seed_vocab_core(dir.path());

    let tasks_path = write_tasks_md(
        dir.path(),
        "it-typed-gate-wrong-kind",
        "- [ ] 1 Do the typed thing\n",
    );
    write_tasks_vocab(
        dir.path(),
        "it-typed-gate-wrong-kind",
        &task_atom_yaml("it-typed-gate-wrong-kind#1", "test-run", "cargo test -p it"),
    );
    // Wrong kind: the atom declared `test-run`, this record is `manual-review`.
    write_typed_evidence(
        &dir.path().join(".canon/ledger"),
        "it-typed-gate-wrong-kind#1",
        "implementer",
        EvidenceVerdict::Faithful,
        "manual-review",
        "reviewer sign-off",
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-typed-gate-wrong-kind",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "a wrong-kind evidence record must not satisfy the typed requirement; stdout: {}",
        stdout(&output)
    );
    assert!(
        stderr(&output).contains("unevidenced-flip"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        "- [ ] 1 Do the typed thing\n",
        "the row must stay byte-unchanged when the typed flip is blocked"
    );
}

/// ReviewS10Part2 fix: the typed path's `EvidenceNote` companions must be
/// derived from the SAME raw records the kind/ref filter matched — never
/// from every raw record sharing `task_id`. Seeds a stale/wrong-kind
/// record for this task_id carrying its OWN (different) `evidence_note`,
/// alongside the correctly-typed matching record carrying its OWN note;
/// the flip must succeed using ONLY the matching record's note text, and
/// the wrong-kind record must neither block the flip nor leak its note
/// onto the flipped row.
#[test]
fn gate_task_typed_path_pairs_notes_with_only_the_matching_typed_record() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  test-run: agent\n  manual-review: human\n",
    )
    .unwrap();
    seed_vocab_core(dir.path());

    let tasks_path = write_tasks_md(
        dir.path(),
        "it-typed-gate-note-pairing",
        "- [ ] 1 Do the typed thing\n",
    );
    write_tasks_vocab(
        dir.path(),
        "it-typed-gate-note-pairing",
        &task_atom_yaml(
            "it-typed-gate-note-pairing#1",
            "test-run",
            "cargo test -p it",
        ),
    );
    // Stale/wrong-kind record for the SAME task_id, carrying its OWN
    // note — must be excluded from both evidence AND notes.
    write_typed_evidence_with_note(
        &dir.path().join(".canon/ledger"),
        "it-typed-gate-note-pairing#1",
        "reviewer",
        EvidenceVerdict::Faithful,
        "manual-review",
        "reviewer sign-off",
        "WRONG stale note — must never appear on the flipped row",
    );
    // The correctly-typed matching record, with its own note.
    write_typed_evidence_with_note(
        &dir.path().join(".canon/ledger"),
        "it-typed-gate-note-pairing#1",
        "implementer",
        EvidenceVerdict::Faithful,
        "test-run",
        "cargo test -p it",
        "cargo test -p it: 12 passed",
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-typed-gate-note-pairing",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert!(
        output.status.success(),
        "the matching typed record must flip the row; stderr: {}",
        stderr(&output)
    );
    let flipped = std::fs::read_to_string(&tasks_path).unwrap();
    assert!(
        flipped.contains("cargo test -p it: 12 passed"),
        "the matching record's own note must supply the evidence text: {flipped}"
    );
    assert!(
        !flipped.contains("WRONG stale note"),
        "the wrong-kind record's note must never leak into the flip: {flipped}"
    );
}

/// D4's Risks-section mitigation: gate time re-resolves the vocabulary
/// fresh, so an atom whose declared `evidence.kind` is OUTSIDE the
/// policy-derived domain fails closed with the checker's own diagnostic —
/// never a silent pass.
#[test]
fn gate_task_typed_path_rejects_an_evidence_kind_outside_the_policy_domain() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
    std::fs::write(
        dir.path().join(".canon/policy.yaml"),
        "trust_required:\n  test-run: agent\n",
    )
    .unwrap();
    seed_vocab_core(dir.path());

    let tasks_path = write_tasks_md(
        dir.path(),
        "it-typed-gate-bad-kind",
        "- [ ] 1 Do the typed thing\n",
    );
    write_tasks_vocab(
        dir.path(),
        "it-typed-gate-bad-kind",
        &task_atom_yaml("it-typed-gate-bad-kind#1", "not-a-real-kind", "whatever"),
    );
    write_typed_evidence(
        &dir.path().join(".canon/ledger"),
        "it-typed-gate-bad-kind#1",
        "implementer",
        EvidenceVerdict::Faithful,
        "not-a-real-kind",
        "whatever",
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-typed-gate-bad-kind",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "an out-of-domain evidence kind must fail closed; stdout: {}",
        stdout(&output)
    );
    assert!(
        stderr(&output).contains("E-BAD-EVIDENCE-KIND"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        std::fs::read_to_string(&tasks_path).unwrap(),
        "- [ ] 1 Do the typed thing\n"
    );
}

/// Additive (design.md Non-Goals): a change with NO `tasks.vocab.yaml` at
/// all still gates through the untyped free path exactly as before this
/// change — any non-`Divergent` `EvidenceRecord` for the task_id, no
/// `evidence.kind`/`ref` companion required.
#[test]
fn gate_task_falls_back_to_the_free_path_with_no_typed_atom_for_this_task_id() {
    let dir = tempfile::tempdir().unwrap();
    seed_vocab_core(dir.path());
    // A tasks.vocab.yaml exists for this change, but declares a DIFFERENT
    // task_id (`#2`) than the one being gated (`#1`) — `#1` must still
    // fall through to the free path untouched.
    let tasks_path = write_tasks_md(
        dir.path(),
        "it-typed-gate-fallback",
        "- [ ] 1 Do the untyped thing\n",
    );
    write_tasks_vocab(
        dir.path(),
        "it-typed-gate-fallback",
        &task_atom_yaml("it-typed-gate-fallback#2", "test-run", "n/a"),
    );
    write_evidence(
        &dir.path().join(".canon/ledger"),
        "it-typed-gate-fallback#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(
        &[
            "tasks",
            "done",
            "1",
            "--parent",
            "it-typed-gate-fallback",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert!(
        output.status.success(),
        "an untyped task_id must still flip via the free path; stderr: {}",
        stderr(&output)
    );
    assert!(std::fs::read_to_string(&tasks_path)
        .unwrap()
        .starts_with("- [x] 1 Do the untyped thing"));
}

// ── canon gate promote ──

#[test]
fn gate_promote_assigns_a_run_seq_and_lands_the_record_in_the_committed_tier() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_root = dir.path().join(".canon/ledger");
    write_evidence(
        &ledger_root.join("_staging"),
        "it-promote#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(&["gate", "promote", "--repo", "."], dir.path());
    assert!(
        output.status.success(),
        "a well-formed staging record must promote cleanly; stdout: {}",
        stdout(&output)
    );
    let text = stdout(&output);
    assert!(text.contains("run_seq=1"), "{text}");

    let committed = GitTier::new(&ledger_root)
        .read(&canon_store::tier::TierQuery::kind(RecordKind::Evidence))
        .expect("read committed tier");
    assert_eq!(
        committed.records.len(),
        1,
        "the promoted record must land in the committed tier"
    );

    let staged_remaining = GitTier::new(ledger_root.join("_staging"))
        .read(&canon_store::tier::TierQuery::kind(RecordKind::Evidence))
        .expect("read staging tier");
    assert!(
        staged_remaining.records.is_empty(),
        "a promoted staging file must be deleted"
    );
}

#[test]
fn gate_promote_dry_run_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_root = dir.path().join(".canon/ledger");
    write_evidence(
        &ledger_root.join("_staging"),
        "it-promote-dry#1",
        "implementer",
        EvidenceVerdict::Faithful,
    );

    let output = run_canon(&["gate", "promote", "--repo", ".", "--dry-run"], dir.path());
    assert!(output.status.success());

    let committed = GitTier::new(&ledger_root)
        .read(&canon_store::tier::TierQuery::kind(RecordKind::Evidence))
        .expect("read committed tier");
    assert!(
        committed.records.is_empty(),
        "--dry-run must never write to the committed tier"
    );
    let staged = GitTier::new(ledger_root.join("_staging"))
        .read(&canon_store::tier::TierQuery::kind(RecordKind::Evidence))
        .expect("read staging tier");
    assert_eq!(
        staged.records.len(),
        1,
        "--dry-run must never delete the staging file"
    );
}

// ── canon gate install-hooks ──

#[test]
fn gate_install_hooks_is_idempotent_and_seeds_a_pre_commit_script_for_a_fresh_repo() {
    let dir = tempfile::tempdir().unwrap();

    let first = run_canon(&["gate", "install-hooks", "--repo", "."], dir.path());
    assert!(first.status.success(), "stderr: {}", stderr(&first));
    let settings: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join(".claude/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"], serde_json::json!("canon tasks done"), "the default install-hooks command must be the evidence-gated task-flip entry point, not the read-only check");
    let script_path = dir.path().join(".canon/scripts/canon-gate-pre-commit.sh");
    assert!(
        script_path.is_file(),
        "a fresh repo with no canon-gate hook entries must get the generic pre-commit script"
    );

    let first_bytes = std::fs::read(&script_path).unwrap();
    let settings_bytes_first = std::fs::read(dir.path().join(".claude/settings.json")).unwrap();

    let second = run_canon(&["gate", "install-hooks", "--repo", "."], dir.path());
    assert!(second.status.success());
    assert_eq!(
        std::fs::read(&script_path).unwrap(),
        first_bytes,
        "a second run must not rewrite the pre-commit script"
    );
    assert_eq!(
        std::fs::read(dir.path().join(".claude/settings.json")).unwrap(),
        settings_bytes_first,
        "a second run must not rewrite settings.json"
    );
}

#[test]
fn gate_install_hooks_with_no_command_flag_wires_the_evidence_gated_task_flip() {
    // gated-task-completion spec.md "Hook-seam wiring generation": the
    // installed hook-seam entry MUST invoke `canon gate task` (the
    // evidence-gated flip entry point), never the read-only `canon gate
    // check`, when `--command` is omitted entirely.
    let dir = tempfile::tempdir().unwrap();

    let output = run_canon(&["gate", "install-hooks", "--repo", "."], dir.path());
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    let settings: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join(".claude/settings.json")).unwrap(),
    )
    .unwrap();
    let command = settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert_eq!(
        command, "canon tasks done",
        "the documented install path must wire the evidence-gated flip, not check-only"
    );
}

// ── canon gate selftest ──

#[test]
fn gate_selftest_exits_zero_against_the_shipped_fixture_corpus() {
    let dir = tempfile::tempdir().unwrap();
    let output = run_canon(&["selftest", "--json"], dir.path());
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        stdout(&output),
        stderr(&output)
    );
    let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["data"]["clean"], true, "{doc}");
    let suites = doc["data"]["suites"].as_array().unwrap();
    assert!(!suites.is_empty());
    for suite in suites {
        assert_eq!(
            suite["clean"], true,
            "suite {} not clean: {suite}",
            suite["name"]
        );
        assert!(suite["failures"].as_array().unwrap().is_empty(), "{suite}");
    }
    let one = run_canon(
        &["selftest", "--suite", "trust-spine-gate", "--json"],
        dir.path(),
    );
    assert!(one.status.success(), "{}", stderr(&one));
    let one: serde_json::Value = serde_json::from_slice(&one.stdout).unwrap();
    assert_eq!(one["data"]["suites"].as_array().unwrap().len(), 1, "{one}");
}

// ── s44 spec-derived worklist: `spec_coverage` ──

/// A repo with a two-scenario spec corpus indexed into the ledger, and
/// no `spec_coverage` section. `canon inventory sync` is invoked
/// through the real binary so the Scenario rows are exactly what a
/// consumer's would be, provenance comments and all.
fn repo_with_spec_corpus() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git_seed(dir.path());
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nspecs:\n  roots:\n    - id: core\n      root: specs\n",
    )
    .unwrap();
    let features = dir.path().join("specs/kind=feature/area=core");
    std::fs::create_dir_all(&features).unwrap();
    const PROV: &str = r#"  # canon: {"schema":1,"at":"2026-07-14T19:26:44.332203Z","actor":{"agent_id":"canon-scaffold"}}"#;
    std::fs::write(
        features.join("login.feature"),
        format!(
            "Feature: core login\n{PROV}\n\n  @core.login.01\n  Scenario: A user signs in\n{PROV}\n    Given a registered user\n    When they submit valid credentials\n    Then they reach the dashboard\n\n  @core.login.02\n  Scenario: A wrong password is refused\n{PROV}\n    Given a registered user\n    When they submit a wrong password\n    Then they see an error\n"
        ),
    )
    .unwrap();
    let sync = run_canon(&["inventory", "sync", "--repo", "."], dir.path());
    assert!(
        sync.status.success(),
        "fixture sync must succeed: {}",
        stderr(&sync)
    );
    dir
}

fn enable_spec_coverage(repo: &Path, body: &str) {
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    std::fs::write(repo.join(".canon/policy.yaml"), body).unwrap();
}

/// The regression that guards every existing consumer's upgrade: at ONE
/// commit, `canon gate check` over a corpus with no `spec_coverage`
/// section must produce byte-identical output to the same corpus after
/// the section is added and removed again. The three unconditional
/// corpus reads `GateContext::load` gained must be invisible without
/// the policy section — including the malformed-row path, which would
/// otherwise reach `LedgerCheck` as `malformed-evidence`.
#[test]
fn gate_check_output_is_byte_identical_without_a_spec_coverage_section() {
    let dir = repo_with_spec_corpus();
    // A malformed row in each new corpus kind. If any of them reached
    // `ctx.violations` instead of `ctx.corpus_violations`, this repo
    // would go gate-red with no policy change.
    for kind in ["scenario", "subject", "divergence"] {
        let d = dir.path().join(format!(".canon/ledger/kind={kind}"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("broken.json"),
            "{\"schema\":1,\"kind\":\"scenario\"}",
        )
        .unwrap();
    }

    let before = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert!(
        before.status.success(),
        "an opted-out repo must stay green: {}",
        stdout(&before)
    );

    enable_spec_coverage(dir.path(), "spec_coverage:\n  require_evidence: true\n");
    let enabled = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert!(
        !enabled.status.success(),
        "the policy diff ALONE must tighten the gate, with zero corpus edits"
    );

    std::fs::remove_file(dir.path().join(".canon/policy.yaml")).unwrap();
    let after = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(
        stdout(&before),
        stdout(&after),
        "removing the section must restore byte-identical output"
    );
    assert_eq!(before.status.code(), after.status.code());
}

/// The whole point: a `.feature` scenario nobody attested to is work,
/// and before this change no check could see it.
#[test]
fn spec_coverage_reports_every_unevidenced_scenario_in_the_corpus() {
    let dir = repo_with_spec_corpus();
    enable_spec_coverage(dir.path(), "spec_coverage:\n  require_evidence: true\n");

    let out = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(
        out.status.code(),
        Some(1),
        "gate-red, not a usage failure: {}",
        stdout(&out)
    );
    let text = stdout(&out);
    assert!(text.contains("core.login.01"), "{text}");
    assert!(text.contains("core.login.02"), "{text}");
}

/// Whether `canon gate check --json` in `dir` carries the `spec_coverage_off` advisory.
fn coverage_off_advised(dir: &Path) -> bool {
    let out = run_canon(&["gate", "check", "--repo", ".", "--json"], dir);
    let report: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("gate check --json: {e}: {}{}", stdout(&out), stderr(&out)));
    report["data"]["advisories"]
        .as_array()
        .is_some_and(|advisories| {
            advisories
                .iter()
                .any(|advisory| advisory["kind"] == "spec_coverage_off")
        })
}

/// 0.14 D3: with scenarios in the corpus and no `spec_coverage` section,
/// the gate says it is not enforcing — one advisory — and still exits 0.
#[test]
fn gate_check_advises_when_spec_coverage_is_off_without_changing_the_exit_code() {
    let dir = repo_with_spec_corpus();
    let out = run_canon(&["gate", "check", "--repo", "."], dir.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "an advisory never fails the gate: {}",
        stdout(&out)
    );
    assert!(stderr(&out).is_empty(), "{}", stderr(&out));
    assert!(coverage_off_advised(dir.path()));
}

/// The advisory is silent once the section exists (even with
/// `require_evidence: false`) and on an empty corpus.
#[test]
fn gate_check_is_silent_about_coverage_with_the_section_or_without_scenarios() {
    let dir = repo_with_spec_corpus();
    enable_spec_coverage(dir.path(), "spec_coverage:\n  require_evidence: false\n");
    assert!(!coverage_off_advised(dir.path()));

    let empty = tempfile::tempdir().unwrap();
    assert!(!coverage_off_advised(empty.path()));
}

/// End-to-end through the real authoring path: a scenario-keyed
/// attestation clears exactly its own scenario. Before s44 this record
/// was not authorable at all — `--task` was required and no
/// `--project` existed, so the composite join could never close.
#[test]
fn a_scenario_keyed_attestation_clears_exactly_that_scenario() {
    let dir = repo_with_spec_corpus();
    enable_spec_coverage(dir.path(), "spec_coverage:\n  require_evidence: true\n");

    let add = run_canon(
        &[
            "evidence",
            "add",
            "--scenario",
            "core.login.01",
            "--project",
            "core",
            "--class",
            "test-run",
            "--ref",
            "cargo test login",
            "--role",
            "implementer",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert!(add.status.success(), "stderr: {}", stderr(&add));
    let promote = run_canon(&["gate", "promote", "--repo", "."], dir.path());
    assert!(promote.status.success(), "stderr: {}", stderr(&promote));

    let out = run_canon(&["gate", "check", "--repo", "."], dir.path());
    let text = stdout(&out);
    assert!(
        !text.contains("core.login.01"),
        "the attested scenario must clear: {text}"
    );
    assert!(
        text.contains("core.login.02"),
        "the unattested one must remain: {text}"
    );
}

/// A record with neither key is invisible to every gate, so staging one
/// would write an attestation nothing can read back.
#[test]
fn evidence_add_refuses_a_record_with_no_coverage_subject() {
    let dir = repo_with_spec_corpus();
    let out = run_canon(
        &[
            "evidence",
            "add",
            "--class",
            "test-run",
            "--ref",
            "x",
            "--role",
            "implementer",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(2), "stdout: {}", stdout(&out));
    let message = format!("{}{}", stdout(&out), stderr(&out));
    assert!(
        message.contains("EVIDENCE_REQUIRED") && message.contains("field: /task"),
        "the refusal names the keys it will accept: {message}"
    );
    assert_eq!(
        evidence_files(&dir.path().join(".canon/ledger")),
        Vec::<PathBuf>::new(),
        "nothing is staged"
    );
}

/// The composite key is the scenario's identity; with exactly one spec
/// root the project is implied, so a bare `--scenario` still closes
/// the join and stages one record.
#[test]
fn evidence_add_infers_the_project_id_from_the_only_spec_root() {
    let dir = repo_with_spec_corpus();
    let out = run_canon(
        &[
            "evidence",
            "add",
            "--scenario",
            "core.login.01",
            "--class",
            "test-run",
            "--ref",
            "x",
            "--role",
            "implementer",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let record = the_only_staged_record(&dir.path().join(".canon/ledger"));
    assert_eq!(record["project_id"], "core", "{record}");
    assert_eq!(record["scenario_id"], "core.login.01", "{record}");
}

/// Every evidence record file under `ledger_root`, staged (`_staging/`)
/// or committed.
fn evidence_files(ledger_root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.components().any(|c| c.as_os_str() == "kind=evidence") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(ledger_root, &mut out);
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn scenario_add_args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "evidence",
        "add",
        "--scenario",
        "core.login.01",
        "--project",
        "core",
        "--class",
        "test-run",
        "--ref",
        "cargo test login",
        "--role",
        "implementer",
        "--repo",
        ".",
    ];
    args.extend_from_slice(extra);
    args
}

fn the_only_staged_record(ledger_root: &Path) -> serde_json::Value {
    let files = evidence_files(ledger_root);
    assert_eq!(
        files.len(),
        1,
        "exactly one evidence record must be staged: {files:?}"
    );
    assert!(
        files[0].components().any(|c| c.as_os_str() == "_staging"),
        "the record is staged, not committed: {}",
        files[0].display()
    );
    serde_json::from_slice(&std::fs::read(&files[0]).unwrap()).unwrap()
}

/// evidence.add.11 through the real command: a faithful add citing a
/// JUnit report whose matching case failed exits 1 naming that case and
/// stages nothing; once the case passes the staged record carries the
/// report's path, sha256, matched case and passed outcome.
#[test]
fn evidence_add_with_a_report_refuses_a_failed_case_and_binds_a_passing_one() {
    let dir = repo_with_spec_corpus();
    let ledger_root = dir.path().join(".canon/ledger");
    let failing = r#"<testsuites><testsuite name="login"><testcase classname="login" name="core.login.01 signs in"><failure message="boom"/></testcase></testsuite></testsuites>"#;
    std::fs::write(dir.path().join("junit.xml"), failing).unwrap();

    let refused = run_canon(
        &scenario_add_args(&[
            "--report",
            "junit:junit.xml",
            "--verification",
            "faithful",
            "--json",
        ]),
        dir.path(),
    );
    assert_eq!(
        refused.status.code(),
        Some(2),
        "stdout: {}\nstderr: {}",
        stdout(&refused),
        stderr(&refused)
    );
    let error: serde_json::Value =
        serde_json::from_str(stdout(&refused).lines().last().unwrap()).unwrap();
    assert_eq!(
        error["error"]["code"], "EVIDENCE_REPORT_CONFLICT",
        "{error}"
    );
    assert!(
        stdout(&refused).contains("core.login.01 signs in"),
        "the refusal names the failed case: {}",
        stdout(&refused)
    );
    assert_eq!(
        evidence_files(&ledger_root),
        Vec::<PathBuf>::new(),
        "a refused add stages nothing"
    );

    let passing = r#"<testsuites><testsuite name="login"><testcase classname="login" name="core.login.01 signs in"/></testsuite></testsuites>"#;
    std::fs::write(dir.path().join("junit.xml"), passing).unwrap();
    let added = run_canon(
        &scenario_add_args(&["--report", "junit:junit.xml"]),
        dir.path(),
    );
    assert!(added.status.success(), "stderr: {}", stderr(&added));

    let record = the_only_staged_record(&ledger_root);
    assert_eq!(
        record["attachments"],
        serde_json::json!([{
            "path": "junit.xml",
            "sha256": sha256_hex(passing.as_bytes()),
            "format": "junit",
            "case": "core.login.01 signs in",
            "outcome": "passed"
        }]),
        "{record}"
    );
}

/// evidence.add.12 through the real command: an in-repository file binds
/// by its repository-relative path and sha256 (no case, no outcome — it
/// is never run); a file outside the repository is refused as a usage
/// error and stages nothing.
#[test]
fn evidence_add_with_an_artifact_binds_path_and_digest_and_refuses_an_outside_file() {
    let dir = repo_with_spec_corpus();
    let ledger_root = dir.path().join(".canon/ledger");

    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("trace.zip"), b"elsewhere").unwrap();
    let outside_path = outside.path().join("trace.zip");
    let refused = run_canon(
        &scenario_add_args(&["--artifact", outside_path.to_str().unwrap()]),
        dir.path(),
    );
    assert_eq!(
        refused.status.code(),
        Some(2),
        "stdout: {}\nstderr: {}",
        stdout(&refused),
        stderr(&refused)
    );
    assert!(
        stderr(&refused).contains("trace.zip"),
        "stderr: {}",
        stderr(&refused)
    );
    assert_eq!(
        evidence_files(&ledger_root),
        Vec::<PathBuf>::new(),
        "a refused add stages nothing"
    );

    // #62: the refusal says how to get unstuck, and names the flag.
    let refused = run_canon(
        &scenario_add_args(&["--artifact", outside_path.to_str().unwrap(), "--json"]),
        dir.path(),
    );
    let error: serde_json::Value =
        serde_json::from_str(stdout(&refused).lines().last().unwrap()).unwrap();
    assert_eq!(error["error"]["code"], "EVIDENCE_BINDING_DENIED", "{error}");
    assert_eq!(error["error"]["field"], "/artifact", "{error}");

    std::fs::create_dir_all(dir.path().join("traces")).unwrap();
    std::fs::write(dir.path().join("traces/run.zip"), b"trace-bytes").unwrap();
    let added = run_canon(
        &scenario_add_args(&["--artifact", "traces/run.zip"]),
        dir.path(),
    );
    assert!(added.status.success(), "stderr: {}", stderr(&added));

    let record = the_only_staged_record(&ledger_root);
    assert_eq!(
        record["attachments"],
        serde_json::json!([{ "path": "traces/run.zip", "sha256": sha256_hex(b"trace-bytes") }]),
        "{record}"
    );
}

/// `--task` stays fully supported and unchanged — this change widens
/// the command, it does not migrate it.
#[test]
fn evidence_add_still_accepts_a_task_keyed_record() {
    let dir = tempfile::tempdir().unwrap();
    git_seed(dir.path());
    // `canon evidence add --task` admits the id through the PLAN
    // corpus (`dispatch::validate_task_binding`): canon's own
    // `.canon/changes` is read with no `plans:` entry.
    std::fs::write(
        dir.path().join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\n",
    )
    .unwrap();
    let change = dir.path().join(".canon/changes/it-task-keyed");
    std::fs::create_dir_all(&change).unwrap();
    std::fs::write(
        change.join("brief.md"),
        "# it-task-keyed\n\n## Why\n\nTo exercise the task path.\n",
    )
    .unwrap();
    std::fs::write(change.join("tasks.md"), "- [ ] 1 Do the thing\n").unwrap();

    let out = run_canon(
        &[
            "evidence",
            "add",
            "--task",
            "it-task-keyed#1",
            "--class",
            "test-run",
            "--ref",
            "cargo test",
            "--role",
            "implementer",
            "--repo",
            ".",
        ],
        dir.path(),
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
}

/// s44 task 4.2 asserted canon's OWN `.canon/policy.yaml` resolved
/// `spec_coverage` to `None`, and said enabling it would be "a separate,
/// deliberate act". s47 is that act, so this test now guards the
/// enabled shape instead — the deliberate-act guard did its job by
/// failing loud when the section appeared, and the reason it appeared
/// is recorded here.
///
/// # Why it was off, and what changed
/// It was never that canon failed its specs. canon had none: its only
/// configured `specs.roots[]` entry was `examples/platformer/specs`, a
/// demo browser game, so the check could only ever have measured a
/// platformer. s47 adds a second root (`canon`) carrying canon's own
/// `.feature` corpus, which is the first thing the check can honestly
/// point at.
///
/// # Why `scope` is asserted, and not just `require_evidence`
/// `scope` is what makes an incomplete corpus honest rather than
/// silently green: an area with no Subject at `building`/`verifying`
/// blocks nothing and is VISIBLY absent. Drop the scope and every
/// platformer scenario becomes blocking, which would push an author
/// toward attesting a demo game to get back to green — the exact
/// fabricated-evidence shape the gate exists to refuse. So the scope is
/// part of the contract, not a tuning knob, and its removal must fail
/// here.
#[test]
fn canons_own_policy_enables_spec_coverage_against_its_own_corpus() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();

    let resolution =
        canon_gate::PolicyResolution::resolve(repo, &canon_policy::SchemaRegistry::load());
    let Some(canon_gate::SpecCoverage::Active {
        require_evidence,
        scope,
        require_review,
        ..
    }) = resolution.spec_coverage.clone()
    else {
        panic!(
            "canon's own policy must resolve spec_coverage to Active, got {:?}",
            resolution.spec_coverage
        );
    };
    assert!(require_evidence, "the section exists to require evidence; a false here would be a section that enforces nothing");
    // 0.12 plan R6 kept review off until a separate, deliberate
    // dogfooding change; 0.13 RV3 is that change: canon's own 257
    // scenarios were independently reviewed, then `require_review: {}`
    // was switched on with its defaults.
    assert_eq!(
        require_review,
        Some(canon_gate::RequireReview {
            scope: vec![
                canon_model::SubjectStatus::Verifying,
                canon_model::SubjectStatus::Shipped
            ],
            distinct_actor: true,
            block_on_findings: true,
        }),
        "canon's own policy enables spec_coverage.require_review with its defaults since 0.13 RV3"
    );
    assert_eq!(
        scope,
        vec![canon_model::SubjectStatus::Building, canon_model::SubjectStatus::Verifying],
        "the scope is part of the contract: widening it makes a demo corpus blocking, and narrowing it makes canon's own underway work invisible"
    );

    let canon_yaml =
        std::fs::read_to_string(repo.join("canon.yaml")).expect("canon's own canon.yaml");
    assert!(
        canon_yaml.contains("id: canon"),
        "spec_coverage is only meaningful against a corpus that describes canon; without the `canon` spec root it would measure the platformer demo"
    );
}

/// A repository where two distinct signers approved the `auth_sha` change, under `staleness.mode` `mode`; the gate is clean. Then a commit changes
/// the paths the approval covers, and the gate's output is returned.
fn risk_gate_after_a_commit_changed_the_approved_paths(mode: &str) -> String {
    let repo = RiskRepo::new();
    let policy = repo.root.path().join(".canon/policy.yaml");
    let mut text = std::fs::read_to_string(&policy).unwrap();
    text.push_str(&format!("staleness:\n  mode: {mode}\n"));
    std::fs::write(&policy, text).unwrap();
    git(repo.root.path(), &["add", ".canon/policy.yaml"]);
    git(repo.root.path(), &["commit", "-q", "-m", "staleness mode"]);

    let task = "risk-auth#1";
    let run = RunId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
    let paths = changed_paths(repo.root.path(), &repo.auth_sha);
    let signed_paths = normalized_for_signature(&paths);
    repo.reset_ledger();
    let at = Utc::now();
    let stamp = || Stamp {
        task,
        artifact: &repo.auth_sha,
        run_id: run,
        at,
    };
    let alice = repo.approval("alice", &repo.alice, stamp(), &signed_paths);
    let bob = repo.approval("bob", &repo.bob, stamp(), &signed_paths);
    repo.write_record(stamp(), EvidenceVerdict::Faithful, paths, vec![alice, bob]);
    let before = repo.gate();
    assert!(
        before.status.success(),
        "the two approvals count while nothing moved: {}",
        stdout(&before)
    );

    std::fs::write(
        repo.root.path().join("src/auth/login.rs"),
        "pub fn login() { /* changed after the approvals */ }\n",
    )
    .unwrap();
    git(repo.root.path(), &["add", "src/auth/login.rs"]);
    git(
        repo.root.path(),
        &["commit", "-q", "-m", "auth changed again"],
    );
    let after = repo.gate();
    assert_eq!(after.status.code(), Some(1), "{}", stdout(&after));
    stdout(&after)
}

/// gate.staleness-off.05 (F1, failure path): with `risk_tiers` declared and `mode: off`, an approval made before a commit that changed its paths does not count: the
/// gate fails through the risk check, and the staleness check reports nothing.
#[test]
fn gate_staleness_off_05_an_approval_older_than_a_commit_that_changed_its_paths_does_not_count_under_off(
) {
    let out = risk_gate_after_a_commit_changed_the_approved_paths("off");
    assert!(
        out.contains("uncovered-cell") && out.contains("risk tier `high` requires at least 2"),
        "{out}"
    );
    assert!(!out.contains("stale-evidence"), "{out}");
}

/// gate.staleness-off.06 (F2, failure path): the same repository under `mode: warn` fails the gate through the risk check, as under `require`.
#[test]
fn gate_staleness_off_06_an_approval_older_than_a_commit_that_changed_its_paths_does_not_count_under_warn(
) {
    let out = risk_gate_after_a_commit_changed_the_approved_paths("warn");
    assert!(
        out.contains("uncovered-cell") && out.contains("risk tier `high` requires at least 2"),
        "{out}"
    );
    assert!(!out.contains("stale-evidence"), "{out}");
    let required = risk_gate_after_a_commit_changed_the_approved_paths("require");
    assert!(
        required.contains("risk tier `high` requires at least 2")
            && required.contains("stale-evidence"),
        "{required}"
    );
}
