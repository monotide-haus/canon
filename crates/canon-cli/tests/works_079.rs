//! Integration tests for canon 0.79.0:
//! - GAP-6: `--run-verify` local runner + self-excluding RFC 8785 JCS `receipt_sha256` & tamper detection
//! - GAP-7: `DiffHygiene` pure code-diff metrics + suppression line detection
//! - GAP-8: `--non-convergence --attempts --escalated-to` escalation closing
//! - `[from --outcome] ` fallback vs explicit `--what-changed` distinction in `works report`
//! - Daily opened/closed work split (`daily`) and workflow skip actor/rationale (`workflowSkips`) on `works report` and `board`
//! - `#527`: External `decision:<ref>` verifier (`file:` and HTTP) failing closed with `WORK_RESULT_INVALID`
//! - Structural `fix`-vs-new-feature closing guard (zero prose word lists)
//! - Mutual `handsTo` cycle upload in `canon texts put` for unlocked workflow files
//! - Strict `semver` parsing in `works settle-released`

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/works_shop.rs"]
mod works_shop;

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

use canon_model::paths;
use serde_json::{Value, json};
use works_shop::*;

fn commit_all(repo: &Path, message: &str) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", message]);
    git(repo, &["rev-parse", "HEAD"])
}

fn head_sha(repo: &Path) -> String {
    git(repo, &["rev-parse", "HEAD"])
}

fn find_report_item<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["attention"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(report["verified"].as_array().into_iter().flatten())
        .find(|it| it["id"] == json!(id))
        .unwrap_or_else(|| panic!("closed work {id} not found in report: {report:#}"))
}

#[test]
fn gap6_run_verify_seals_receipt_and_detects_tampering() {
    let shop = shop();
    let head = head_sha(shop.repo());
    let work = shop.opened("ada", &["design#login"]);

    let closed = shop.ok(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &format!("code={head}"),
            "--what-changed",
            "Added retry backoff to sync client",
            "--run-verify",
            "echo verify-ok-42",
            "--observation-surface",
            "repo-test",
        ],
    );
    assert_eq!(closed["id"], json!(work));

    let report = shop.ok("ada", &["works", "report"]);
    let item = find_report_item(&report, &work);
    assert!(
        !item["receiptTampered"].as_bool().unwrap_or(false),
        "{item:#}"
    );
    let changed = item["changed"].as_array().unwrap();
    assert_eq!(changed[0]["command"], json!("echo verify-ok-42"));
    assert_eq!(changed[0]["exit_code"], json!(0));
    assert!(
        changed[0]["output_excerpt"]
            .as_str()
            .unwrap_or("")
            .contains("verify-ok-42"),
        "{changed:#?}"
    );
    let seal = changed[0]["receipt_sha256"]
        .as_str()
        .expect("receipt_sha256 present");
    assert!(seal.starts_with("sha256:"), "{seal}");
    assert_eq!(report["summary"]["receiptTampered"], json!(0));

    // Also test `--run-verify` on `works verify` from an independent session
    let verified = shop.ok(
        "bo",
        &[
            "works",
            "verify",
            &work,
            "--verdict",
            "confirmed",
            "--note",
            "Re-ran verification command independently",
            "--run-verify",
            "echo independent-ok",
            "--observation-surface",
            "user-live",
        ],
    );
    assert_eq!(verified["selfOnly"], json!(false));

    // Simulate a writer forging `output_excerpt` while re-sealing the record's envelope JCS digest
    // and partition filename; the self-excluding `receipt_sha256` seal must still detect the tamper
    // and raise `receipt_tampered`.
    let ledger_root = shop.repo().join(paths::LEDGER_DIR);
    let ledger_dir = ledger_root.join("kind=work_event");
    let mut tampered = false;
    for folder in fs::read_dir(&ledger_dir).unwrap() {
        for entry in fs::read_dir(folder.unwrap().path()).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                let text = fs::read_to_string(&path).unwrap();
                if text.contains("verify-ok-42") {
                    let mut val: Value =
                        serde_json::from_str(&text.replace("verify-ok-42", "tampered-output"))
                            .unwrap();
                    let new_digest = canon_model::jcs::record_jcs_digest(&val).unwrap();
                    val["digest"] = json!(new_digest);
                    let rel = canon_store::partition::expected_relative_path(
                        canon_model::RecordKind::WorkEvent,
                        &val,
                    )
                    .unwrap();
                    let new_path = ledger_root.join(rel);
                    fs::remove_file(&path).unwrap();
                    fs::create_dir_all(new_path.parent().unwrap()).unwrap();
                    fs::write(&new_path, serde_json::to_vec_pretty(&val).unwrap()).unwrap();
                    tampered = true;
                }
            }
        }
    }
    assert!(tampered, "expected to tamper with work_event json");

    let after = shop.ok("ada", &["works", "report"]);
    let item_after = find_report_item(&after, &work);
    assert_eq!(item_after["receiptTampered"], json!(true), "{item_after:#}");
    assert!(
        item_after["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "receipt_tampered"),
        "{item_after:#}"
    );
    assert_eq!(after["summary"]["receiptTampered"], json!(1));
}

#[test]
fn gap7_diff_hygiene_records_suppression_lines_and_code_metrics() {
    let shop = shop();
    let work = shop.opened("ada", &["design#login"]);

    write(
        shop.repo(),
        "src/retry.rs",
        "#[allow(dead_code)]\npub fn backoff() -> u64 {\n    42\n}\n",
    );
    let commit = commit_all(shop.repo(), "add retry helper");

    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &format!("code={commit}"),
            "--what-changed",
            "Added retry helper module",
            "--verified-at",
            &commit,
            "--observation-surface",
            "repo-test",
        ],
    );

    let report = shop.ok("ada", &["works", "report"]);
    let item = find_report_item(&report, &work);
    let hygiene = &item["diffHygiene"];
    assert!(
        hygiene["added_suppressions"].as_u64().unwrap_or(0) >= 1,
        "{hygiene:#}"
    );
    assert!(
        hygiene["suppression_lines"]
            .as_array()
            .is_some_and(|lines| lines
                .iter()
                .any(|l| l.as_str().unwrap_or("").contains("allow(dead_code)"))),
        "{hygiene:#}"
    );
    assert!(
        item["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "hygiene_suppressions"),
        "{item:#}"
    );
}

#[test]
fn gap8_non_convergence_closes_and_flags_escalation() {
    let shop = shop();
    let head = head_sha(shop.repo());
    let work = shop.opened("ada", &["design#login"]);

    // Missing --attempts and --escalated-to must be refused
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &format!("code={head}"),
            "--non-convergence",
            "ci/e2e-flake",
        ],
        "WORK_RESULT_INVALID",
    );

    // Full GAP-8 escalation closes without requiring --what-changed
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &work,
            "--delivered",
            &format!("code={head}"),
            "--non-convergence",
            "ci/e2e-flake",
            "--attempts",
            "3",
            "--escalated-to",
            "GT-2026",
        ],
    );

    let report = shop.ok("ada", &["works", "report"]);
    let item = find_report_item(&report, &work);
    assert_eq!(item["nonConvergence"]["unmet_gate"], json!("ci/e2e-flake"));
    assert_eq!(item["nonConvergence"]["attempts"], json!(3));
    assert_eq!(item["nonConvergence"]["escalated_to"], json!("GT-2026"));
    assert!(
        item["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "non_convergence"),
        "{item:#}"
    );
    assert_eq!(report["summary"]["nonConvergence"], json!(1));
}

#[test]
fn outcome_fallback_distinguished_from_explicit_what_changed_and_daily_counts_reported() {
    let shop = shop();
    let head = head_sha(shop.repo());
    let w_fallback = shop.opened("ada", &["design#login"]);
    let w_explicit = shop.opened("bo", &["design#payment"]);

    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &w_fallback,
            "--delivered",
            &format!("code={head}"),
            "--what-changed",
            "[from --outcome] Carried over legacy handoff outcome",
            "--verified-at",
            &head,
            "--observation-surface",
            "repo-test",
        ],
    );
    shop.ok(
        "bo",
        &[
            "works",
            "close",
            &w_explicit,
            "--delivered",
            &format!("code={head}"),
            "--what-changed",
            "Refactored payment webhook signature parser",
            "--verified-at",
            &head,
            "--observation-surface",
            "repo-test",
        ],
    );

    let report = shop.ok("ada", &["works", "report"]);
    assert_eq!(report["summary"]["outcomeFallback"], json!(1), "{report:#}");
    assert_eq!(
        report["summary"]["explicitWhatChanged"],
        json!(1),
        "{report:#}"
    );
    let fallback_item = find_report_item(&report, &w_fallback);
    assert_eq!(fallback_item["fromOutcome"], json!(true));
    assert!(
        fallback_item["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "outcome_fallback")
    );

    let explicit_item = find_report_item(&report, &w_explicit);
    assert!(!explicit_item["fromOutcome"].as_bool().unwrap_or(false));

    // Daily counts appear on both `works report` and `board`
    let report_daily = report["daily"].as_array().expect("daily on works report");
    assert!(!report_daily.is_empty(), "{report:#}");
    let total_opened: u64 = report_daily
        .iter()
        .filter_map(|d| d["opened"].as_u64())
        .sum();
    let total_closed: u64 = report_daily
        .iter()
        .filter_map(|d| d["closed"].as_u64())
        .sum();
    assert_eq!(total_opened, 2);
    assert_eq!(total_closed, 2);

    let board = shop.ok("ada", &["board"]);
    let board_daily = board["daily"].as_array().expect("daily on board");
    assert_eq!(board_daily, report_daily);
}

#[test]
fn issue_527_decision_ref_verifier_rejects_fake_and_accepts_existing_via_file_and_http() {
    let shop = shop();

    // 1. File-backed decision verifier
    let registry = shop.repo().join("decisions.txt");
    fs::write(&registry, "GT-1234\nADR-007\n").unwrap();

    let w1 = shop.opened("ada", &["design#login"]);
    let mut cmd_bad = shop.command(
        "ada",
        &[
            "works",
            "close",
            &w1,
            "--delivered",
            "code=decision:GT-99999999",
            "--what-changed",
            "Attempted close with fake decision ref",
            "--json",
        ],
    );
    cmd_bad.env(
        "CANON_DECISION_VERIFIER",
        format!("file:{}", registry.display()),
    );
    let out_bad = cmd_bad.output().unwrap();
    assert!(!out_bad.status.success());
    let doc_bad: Value = serde_json::from_slice(&out_bad.stdout).unwrap();
    assert_eq!(
        doc_bad["error"]["code"],
        json!("WORK_RESULT_INVALID"),
        "{doc_bad:#}"
    );

    let mut cmd_ok = shop.command(
        "ada",
        &[
            "works",
            "close",
            &w1,
            "--delivered",
            "code=decision:GT-1234",
            "--what-changed",
            "Closed with verified decision ref",
            "--json",
        ],
    );
    cmd_ok.env(
        "CANON_DECISION_VERIFIER",
        format!("file:{}", registry.display()),
    );
    let out_ok = cmd_ok.output().unwrap();
    assert!(
        out_ok.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out_ok.stdout),
        String::from_utf8_lossy(&out_ok.stderr)
    );

    // 2. HTTP-backed decision verifier (local mock server returning 200 for GT-555, 404 otherwise)
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_thread = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let status = if req.contains("GT-555") {
                "200 OK"
            } else {
                "404 Not Found"
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
        }
    });

    let w2 = shop.opened("bo", &["design#payment"]);
    let url = format!("http://{addr}/decisions/{{ref}}");
    let mut http_bad = shop.command(
        "bo",
        &[
            "works",
            "close",
            &w2,
            "--delivered",
            "code=decision:GT-404",
            "--what-changed",
            "Attempted close with unknown HTTP decision",
            "--json",
        ],
    );
    http_bad.env("CANON_DECISION_VERIFIER", &url);
    let out_http_bad = http_bad.output().unwrap();
    assert!(!out_http_bad.status.success());
    let doc_http_bad: Value = serde_json::from_slice(&out_http_bad.stdout).unwrap();
    assert_eq!(
        doc_http_bad["error"]["code"],
        json!("WORK_RESULT_INVALID"),
        "{doc_http_bad:#}"
    );

    let mut http_ok = shop.command(
        "bo",
        &[
            "works",
            "close",
            &w2,
            "--delivered",
            "code=decision:GT-555",
            "--what-changed",
            "Closed with verified HTTP decision",
            "--json",
        ],
    );
    http_ok.env("CANON_DECISION_VERIFIER", &url);
    let out_http_ok = http_ok.output().unwrap();
    assert!(out_http_ok.status.success());
    server_thread.join().unwrap();

    // 3. Untrusted repo `canon.yaml` trust-boundary hardening:
    //    - shell command verifier in `canon.yaml` is refused even in local CLI mode
    //    - `file:` path traversal escaping repo root in `canon.yaml` is refused
    //    - in-repo `file:` verifier works cleanly
    let base_yaml = fs::read_to_string(shop.repo().join("canon.yaml")).unwrap();

    // 3a. Shell command in canon.yaml is refused
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{base_yaml}\nworks:\n  decision_verifier: \"true\"\n"),
    );
    let after_w1 = format!("after:{w1}");
    let w3 = shop.opened("ada", &["design#login", "--because", &after_w1]);
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &w3,
            "--delivered",
            "code=decision:GT-1234",
            "--what-changed",
            "Attempt shell verifier from repo config",
        ],
        "WORK_RESULT_INVALID",
    );

    // 3b. file: path escaping repo root in canon.yaml is refused
    let outside_dir = tempfile::tempdir().unwrap();
    let outside_registry = outside_dir.path().join("outside-decisions.txt");
    fs::write(&outside_registry, "GT-1234\n").unwrap();
    write(
        shop.repo(),
        "canon.yaml",
        &format!(
            "{base_yaml}\nworks:\n  decision_verifier: \"file:{}\"\n",
            outside_registry.display()
        ),
    );
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &w3,
            "--delivered",
            "code=decision:GT-1234",
            "--what-changed",
            "Attempt out-of-repo file verifier from repo config",
        ],
        "WORK_RESULT_INVALID",
    );

    // 3c. In-repo file: allowlist in canon.yaml succeeds for known refs and rejects unknown refs
    write(shop.repo(), "decisions.txt", "GT-777\n");
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{base_yaml}\nworks:\n  decision_verifier: \"file:decisions.txt\"\n"),
    );
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &w3,
            "--delivered",
            "code=decision:GT-999",
            "--what-changed",
            "Unknown ref against in-repo allowlist",
        ],
        "WORK_RESULT_INVALID",
    );
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &w3,
            "--delivered",
            "code=decision:GT-777",
            "--what-changed",
            "Known ref against in-repo allowlist",
        ],
    );
}

#[test]
fn structural_fix_guard_blocks_large_new_feature_fix_without_word_lists() {
    let shop = shop();

    let wf = "\
schema: workflow/1
id: owner-build
version: 1.0.0
title: Owner Build
steps:
  - id: survey
    title: Survey
    requires: []
    evidence: { required: false, kind: path }
    skippable: false
    next: [build]
  - id: build
    title: Build
    requires: [survey]
    evidence: { required: false, kind: path }
    next: []
";
    let scale = "\
schema: scale/1
version: 1.0.0
levels:
  - id: standard
    title: Standard change
    criteria:
      - { id: touches-users, text: Does the change touch what users see?, yes: true }
    steps: all
";
    write(shop.repo(), ".canon/workflows/owner-build/1.0.0.yaml", wf);
    write(shop.repo(), ".canon/scale.yaml", scale);
    let existing = fs::read_to_string(shop.repo().join("canon.yaml")).unwrap();
    write(
        shop.repo(),
        "canon.yaml",
        &format!(
            "{existing}\nworkflows:\n  root: .canon/workflows\n  scale: .canon/scale.yaml\n  required: true\n"
        ),
    );
    shop.ok("ada", &["workflows", "lock"]);
    commit_all(shop.repo(), "enable required workflow");

    // 1. Small genuine fix closes without a workflow
    let w_small = shop.opened(
        "ada",
        &[
            "design#login",
            "--work-kind",
            "fix",
            "--title",
            "Fix off-by-one in retry timer",
        ],
    );
    write(
        shop.repo(),
        "src/small_fix.rs",
        "pub fn ok() -> bool { true }\n",
    );
    let small_commit = commit_all(shop.repo(), "small genuine fix");
    shop.ok(
        "ada",
        &[
            "works",
            "close",
            &w_small,
            "--delivered",
            &format!("code={small_commit}"),
            "--what-changed",
            "Fixed off-by-one boundary condition",
        ],
    );

    // 2. Large new-feature disguised as `--work-kind fix` (3+ new non-test source files AND >=200 lines)
    // is refused with WORKFLOW_REQUIRED purely on structural git diff metrics (no word blocklist)
    let w_large = shop.opened(
        "ada",
        &[
            "design#payment",
            "--work-kind",
            "fix",
            "--title",
            "Routine patch",
        ],
    );
    for idx in 1..=3 {
        let mut body = String::new();
        for line in 0..80 {
            body.push_str(&format!("pub fn f_{idx}_{line}() -> usize {{ {line} }}\n"));
        }
        write(shop.repo(), &format!("src/new_feature_{idx}.rs"), &body);
    }
    let large_commit = commit_all(shop.repo(), "large new feature disguised as fix");
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &w_large,
            "--delivered",
            &format!("code={large_commit}"),
            "--what-changed",
            "Added three new modules under fix work kind",
        ],
        "WORKFLOW_REQUIRED",
    );

    // 3. Signal 1: even a 1-line commit is refused as `work_kind: fix` when its linked change
    // targets a subject that has never been `shipped` or `adopted` (e.g. `proposed`).
    shop.ok(
        "ada",
        &[
            "subjects",
            "create",
            "--id",
            "new-billing",
            "--title",
            "New Billing",
            "--summary",
            "Brand new billing subsystem",
            "--domain",
            "dev",
            "--owner-role",
            "implementer",
        ],
    );
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
            "add-billing",
            "--title",
            "Add Billing",
            "--subject",
            "new-billing",
        ],
    );
    let after_small = format!("after:{w_small}");
    let w_unshipped = shop.opened(
        "ada",
        &[
            "design#login",
            "--because",
            &after_small,
            "--work-kind",
            "fix",
            "--title",
            "Tiny change on unshipped subject",
        ],
    );
    write(shop.repo(), "src/tiny.rs", "pub fn tiny() -> u8 { 1 }\n");
    let tiny_commit = commit_all(shop.repo(), "tiny commit on unshipped subject");
    shop.refused(
        "ada",
        &[
            "works",
            "close",
            &w_unshipped,
            "--change",
            "add-billing",
            "--delivered",
            &format!("code={tiny_commit}"),
            "--what-changed",
            "Tiny change on unshipped subject",
        ],
        "WORKFLOW_REQUIRED",
    );
}

#[test]
fn unlocked_hands_to_workflow_pair_uploads_one_by_one_via_texts_put_and_locks() {
    let shop = shop();
    let existing = fs::read_to_string(shop.repo().join("canon.yaml")).unwrap();
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{existing}\nworkflows:\n  root: .canon/workflows\n"),
    );
    commit_all(shop.repo(), "configure workflows root");

    let wf_a = "\
schema: workflow/1
id: wf-alpha
version: 1.0.0
title: Alpha
steps:
  - id: start
    title: Start
    requires: []
    outputs: [report]
    evidence: { required: false, kind: path }
    handsTo:
      - { workflow: wf-beta@1.0.0, step: review, output: report }
    next: []
";
    let wf_b = "\
schema: workflow/1
id: wf-beta
version: 1.0.0
title: Beta
steps:
  - id: review
    title: Review
    requires: []
    inputs: [report]
    evidence: { required: false, kind: path }
    next: []
";

    // First upload succeeds even though wf-beta@1.0.0 is not saved yet, warning about awaited handsTo target
    let put_a = shop.answer(
        "ada",
        &[
            "texts",
            "put",
            ".canon~workflows~wf-alpha~1.0.0.yaml",
            "--content",
            wf_a,
            "--expected",
            "none",
        ],
    );
    assert!(
        put_a["meta"]["warnings"]
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .any(|w| w["message"]
                .as_str()
                .unwrap_or("")
                .contains("wf-beta@1.0.0")),
        "expected warning naming missing peer workflow: {put_a:#}"
    );

    // Second upload completes the pair cleanly
    shop.ok(
        "ada",
        &[
            "texts",
            "put",
            ".canon~workflows~wf-beta~1.0.0.yaml",
            "--content",
            wf_b,
            "--expected",
            "none",
        ],
    );

    shop.ok("ada", &["workflows", "lock"]);
    let check = shop.ok("ada", &["workflows", "check"]);
    assert_eq!(check["problems"], json!([]), "{check:#}");
}

#[test]
fn workflow_skip_surfaces_actor_and_rationale_on_board_and_works_report() {
    let shop = shop();
    let wf = "\
schema: workflow/1
id: skip-demo
version: 1.0.0
title: Skip Demo
steps:
  - id: design
    title: Design
    requires: []
    evidence: { required: false, kind: path }
    skippable: true
    next: [build]
  - id: build
    title: Build
    requires: [design]
    evidence: { required: false, kind: path }
    next: []
";
    let existing = fs::read_to_string(shop.repo().join("canon.yaml")).unwrap();
    write(
        shop.repo(),
        "canon.yaml",
        &format!("{existing}\nworkflows:\n  root: .canon/workflows\n"),
    );
    write(shop.repo(), ".canon/workflows/skip-demo/1.0.0.yaml", wf);
    shop.ok("ada", &["workflows", "lock"]);
    shop.ok(
        "ada",
        &[
            "subjects",
            "create",
            "--id",
            "sub-skip",
            "--domain",
            "dev",
            "--title",
            "Skip Demo Subject",
        ],
    );
    shop.ok(
        "ada",
        &[
            "changes",
            "create",
            "--id",
            "ch-skip-demo",
            "--subject",
            "sub-skip",
            "--title",
            "Skip Demo Change",
        ],
    );
    commit_all(shop.repo(), "add skip-demo workflow and change");

    shop.ok(
        "ada",
        &[
            "workflows",
            "skip",
            "ch-skip-demo",
            "--workflow",
            "skip-demo@1.0.0",
            "--step",
            "design",
            "--rationale",
            "Pure CLI flag change with no UI surface",
        ],
    );

    let report = shop.ok("ada", &["works", "report"]);
    let skips = report["workflowSkips"]
        .as_array()
        .expect("workflowSkips on works report");
    assert_eq!(skips.len(), 1, "{report:#}");
    assert_eq!(skips[0]["change"], json!("ch-skip-demo"));
    assert_eq!(skips[0]["step"], json!("design"));
    assert_eq!(skips[0]["actor"], json!("ada"));
    assert_eq!(
        skips[0]["rationale"],
        json!("Pure CLI flag change with no UI surface")
    );

    let board = shop.ok("ada", &["board"]);
    assert_eq!(board["workflowSkips"], report["workflowSkips"], "{board:#}");
}

#[test]
fn settle_released_enforces_strict_semver() {
    let shop = shop();
    for bad in ["01.2.3", "1.0.0+", "not-a-version"] {
        shop.refused(
            "ada",
            &[
                "works",
                "settle-released",
                "--release-repo",
                "acme/shop",
                "--release-version",
                bad,
            ],
            "INPUT_INVALID",
        );
    }
}
