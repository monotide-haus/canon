//! Integration tests for Canon 0.85.0 works gates & policy integrity:
//! 1. `require_work_order` mechanical gate on profiles (`works open` / `works describe`) and stages
//!    (`works hand`): `allowed_commissioners`, `forbid_self_commission`, `require_ref`, `require_schema`.
//! 2. Directive & part existence verifier (`directives.verifier: file:...` and `registry`):
//!    `DIRECTIVE_NOT_FOUND`, `DIRECTIVE_PART_NOT_FOUND` (e.g. `/97`), fail-open with
//!    `DIRECTIVE_UNVERIFIED` + `unverifiedDirectives` when the verifier is unavailable (e.g. missing
//!    file, HTTP 401/503, unreachable server), and accepting valid `/2` when no works exist on `/2` yet.
//! 3. Stage receipt `approval_verifier` on `works hand`: missing receipt, missing ref, rejected ref,
//!    and approved ref.
//! 4. Missing `.canon/policy.approval.json` after a prior `PolicyAssignment` preservation event
//!    is treated as `POLICY_APPROVAL_CORRUPT` (`Unreadable`), not silently unapproved.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

fn git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(repo)
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed");
}

fn run_json(repo: &Path, args: &[&str]) -> (i32, Value) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .output()
        .expect("spawn canon");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "expected JSON from `canon {:?}` (exit {code}): {e}\nstdout:\n{stdout}\nstderr:\n{}",
            args,
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, parsed)
}

fn init_repo_with_yaml(canon_yaml: &str) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "canon init failed: {body}");
    fs::write(dir.path().join("canon.yaml"), canon_yaml).expect("write canon.yaml");
    fs::create_dir_all(dir.path().join("docs")).expect("mkdir docs");
    fs::write(
        dir.path().join("docs/design.md"),
        "# Design\n\n## Investigation {#trial}\n\nDetails.\n\n## Fallback A {#trial-a}\n\nDetails.\n\n## Fallback B {#trial-b}\n\nDetails.\n\n## Fallback C {#trial-c}\n\nDetails.\n",
    )
    .expect("write design.md");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "init"]);
    dir
}

#[test]
fn work_order_gate_enforces_commissioner_self_commission_and_schema() {
    let repo = init_repo_with_yaml(
        r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  required: false
  work_stages:
    research:
      work_kinds: [research]
      require_work_order:
        allowed_commissioners:
          - "(?:agent:)?product-owner"
          - "(?:person:)?human"
        forbid_self_commission: true
        require_ref: true
        require_schema: .canon/schemas/order.schema.json
      stages:
        - id: research
          role: researcher
        - id: approval
          role: lead
          approval_verifier: file:.canon/approvals.txt
          require_work_order:
            allowed_commissioners:
              - "(?:agent:)?product-owner"
            require_ref: true
"#,
    );

    fs::create_dir_all(repo.path().join(".canon/schemas")).expect("mkdir schemas");
    fs::write(
        repo.path().join(".canon/schemas/order.schema.json"),
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["question", "deadline"],
            "properties": {
                "question": { "type": "string", "minLength": 1 },
                "deadline": { "type": "string", "minLength": 1 }
            }
        })
        .to_string(),
    )
    .expect("write order schema");
    fs::write(
        repo.path().join(".canon/approvals.txt"),
        "APPR-OK=approved\nAPPR-OPEN=open\n",
    )
    .expect("write approvals");

    let valid_order = repo.path().join("order.json");
    fs::write(
        &valid_order,
        json!({ "question": "Does X scale?", "deadline": "2027-01-02" }).to_string(),
    )
    .expect("write valid order");
    let invalid_order = repo.path().join("bad-order.json");
    fs::write(
        &invalid_order,
        json!({ "question": "missing deadline" }).to_string(),
    )
    .expect("write bad order");

    let base_args = [
        "works",
        "open",
        "design#trial",
        "--work-kind",
        "research",
        "--title",
        "Scale study",
        "--deliver",
        "table=researcher",
        "--deliver",
        "decision=none",
        "--looked",
        "table=docs",
        "--words",
        "table=scale",
        "--stage-owner",
        "research=researcher",
        "--stage-owner",
        "approval=lead",
        "--actor",
        "researcher",
        "--session",
        "sess-1",
    ];

    // 1. Missing `--commissioned-by` -> WORK_ORDER_REQUIRED.
    let (code, body) = run_json(repo.path(), &base_args);
    assert_ne!(code, 0, "expected WORK_ORDER_REQUIRED: {body}");
    assert_eq!(body["error"]["code"], "WORK_ORDER_REQUIRED");

    // 2. Disallowed commissioner -> WORK_ORDER_INVALID.
    let mut args = base_args.to_vec();
    args.extend([
        "--commissioned-by",
        "random-agent",
        "--order-ref",
        "order.json",
    ]);
    let (code, body) = run_json(repo.path(), &args);
    assert_ne!(code, 0, "expected WORK_ORDER_INVALID: {body}");
    assert_eq!(body["error"]["code"], "WORK_ORDER_INVALID");
    assert_eq!(body["error"]["field"], "/commissionedBy");

    // 3. Self-commission (actor == commissioned-by) -> WORK_ORDER_INVALID.
    let mut args = base_args.to_vec();
    args.extend([
        "--actor",
        "product-owner",
        "--commissioned-by",
        "product-owner",
        "--order-ref",
        "order.json",
    ]);
    // Override --actor cleanly by rebuilding args with product-owner as actor & no-claim:
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "research",
            "--title",
            "Scale study",
            "--deliver",
            "table=researcher",
            "--deliver",
            "decision=none",
            "--looked",
            "table=docs",
            "--words",
            "table=scale",
            "--stage-owner",
            "research=researcher",
            "--stage-owner",
            "approval=lead",
            "--no-claim",
            "--commissioned-by",
            "product-owner",
            "--order-ref",
            "order.json",
            "--actor",
            "product-owner",
            "--session",
            "sess-self",
        ],
    );
    assert_ne!(code, 0, "self-commission must fail: {body}");
    assert_eq!(body["error"]["code"], "WORK_ORDER_INVALID");

    // 4. Schema mismatch on `--order-ref` -> WORK_ORDER_INVALID.
    let mut args = base_args.to_vec();
    args.extend([
        "--commissioned-by",
        "product-owner",
        "--order-ref",
        "bad-order.json",
    ]);
    let (code, body) = run_json(repo.path(), &args);
    assert_ne!(code, 0, "bad order schema must fail: {body}");
    assert_eq!(body["error"]["code"], "WORK_ORDER_INVALID");
    assert_eq!(body["error"]["field"], "/orderRef");

    // 5. Valid commissioner + valid schema order -> succeeds!
    let mut args = base_args.to_vec();
    args.extend([
        "--commissioned-by",
        "product-owner",
        "--order-ref",
        "order.json",
    ]);
    let (code, opened) = run_json(repo.path(), &args);
    assert_eq!(code, 0, "valid work order failed: {opened}");
    let work_id = opened["data"]["id"].as_str().expect("work id").to_string();

    // 6. Stage-level `require_work_order` + `approval_verifier` on `works hand`:
    let brief_file = repo.path().join("hand-brief.md");
    fs::write(&brief_file, "Ready for approval.\n").expect("write brief");

    // Missing `--commissioned-by` on `works hand --stage approval` -> WORK_ORDER_REQUIRED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "lead",
            "--stage",
            "approval",
            "--file",
            "hand-brief.md",
            "--actor",
            "researcher",
            "--session",
            "sess-1",
        ],
    );
    assert_ne!(code, 0, "missing stage work order must fail: {body}");
    assert_eq!(body["error"]["code"], "WORK_ORDER_REQUIRED");

    // With valid work order but unapproved receipt ticket -> WORK_STAGE_RECEIPT_INVALID.
    let bad_receipt = repo.path().join("receipt-open.json");
    fs::write(&bad_receipt, json!({ "ticket": "APPR-OPEN" }).to_string()).expect("write receipt");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "lead",
            "--stage",
            "approval",
            "--file",
            "hand-brief.md",
            "--commissioned-by",
            "product-owner",
            "--order-ref",
            "msg-123",
            "--receipt",
            "receipt-open.json",
            "--actor",
            "researcher",
            "--session",
            "sess-1",
        ],
    );
    assert_ne!(code, 0, "open receipt approval must fail: {body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID");

    // With approved receipt ticket -> succeeds!
    let ok_receipt = repo.path().join("receipt-ok.json");
    fs::write(&ok_receipt, json!({ "ticket": "APPR-OK" }).to_string()).expect("write receipt");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "lead",
            "--stage",
            "approval",
            "--file",
            "hand-brief.md",
            "--commissioned-by",
            "product-owner",
            "--order-ref",
            "msg-123",
            "--receipt",
            "receipt-ok.json",
            "--actor",
            "researcher",
            "--session",
            "sess-1",
        ],
    );
    assert_eq!(
        code, 0,
        "valid stage hand with approved receipt failed: {body}"
    );
}

#[test]
fn directive_verifier_rejects_nonexistent_directive_and_part_numbers() {
    let repo = init_repo_with_yaml(
        r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
directives:
  verifier: file:.canon/directives-allowlist.txt
"#,
    );
    fs::write(
        repo.path().join(".canon/directives-allowlist.txt"),
        "dir_real=3\n",
    )
    .expect("write allowlist");

    // Valid part `/2` succeeds even though `/1` has no work yet.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--directive",
            "dir_real/2",
            "--actor",
            "dev-a",
            "--session",
            "sess-1",
        ],
    );
    assert_eq!(code, 0, "valid part /2 should succeed: {body}");

    // Nonexistent part `/97` on existing directive -> DIRECTIVE_PART_NOT_FOUND.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--directive",
            "dir_real/97",
            "--actor",
            "dev-b",
            "--session",
            "sess-2",
        ],
    );
    assert_ne!(code, 0, "part /97 must be refused: {body}");
    assert_eq!(body["error"]["code"], "DIRECTIVE_PART_NOT_FOUND");

    // Nonexistent directive -> DIRECTIVE_NOT_FOUND.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--directive",
            "dir_ghost/1",
            "--actor",
            "dev-b",
            "--session",
            "sess-2",
        ],
    );
    assert_ne!(code, 0, "ghost directive must be refused: {body}");
    assert_eq!(body["error"]["code"], "DIRECTIVE_NOT_FOUND");

    // Missing allowlist file -> fail open, record `unverifiedDirectives`, emit `DIRECTIVE_UNVERIFIED`.
    fs::remove_file(repo.path().join(".canon/directives-allowlist.txt")).expect("remove allowlist");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial-a",
            "--directive",
            "dir_real/3",
            "--actor",
            "dev-b",
            "--session",
            "sess-2",
        ],
    );
    assert_eq!(
        code, 0,
        "missing verifier file must fail open and record unverified directive: {body}"
    );
    let warnings = body["meta"]["warnings"]
        .as_array()
        .expect("meta.warnings array");
    assert!(
        warnings.iter().any(|w| w["code"] == "DIRECTIVE_UNVERIFIED"),
        "expected DIRECTIVE_UNVERIFIED warning: {body}"
    );
    assert_eq!(body["data"]["unverifiedDirectives"], json!(["dir_real/3"]));
    let unverified_work_id = body["data"]["id"].as_str().expect("work id");
    let (code, got) = run_json(repo.path(), &["works", "get", unverified_work_id]);
    assert_eq!(code, 0, "works get failed: {got}");
    assert_eq!(got["data"]["unverifiedDirectives"], json!(["dir_real/3"]));

    // Path-escaping repo-config `file:` verifier still fails closed (security boundary).
    fs::write(
        repo.path().join("canon.yaml"),
        "storage:\n  mode: local\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\ndirectives:\n  verifier: file:../outside-allowlist.txt\n",
    )
    .expect("write escaping verifier");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial-b",
            "--directive",
            "dir_real/3",
            "--actor",
            "dev-c",
            "--session",
            "sess-3",
        ],
    );
    assert_ne!(code, 0, "escaping file verifier must stay refused: {body}");
    assert_eq!(body["error"]["code"], "UPSTREAM_UNAVAILABLE");
}

#[test]
fn http_directive_verifier_fails_open_on_auth_and_outage_while_refusing_404() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).expect("read");
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let (status, body) = if first_line.contains("/v1/directives/dir_auth ") {
                ("401 Unauthorized", r#"{"error":"unauthorized"}"#)
            } else {
                ("503 Service Unavailable", r#"{"error":"down"}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).expect("write resp");
        }
    });

    // Reserve and drop a closed loopback port to test connection-refused outage.
    let dead_listener = TcpListener::bind("127.0.0.1:0").expect("bind closed port");
    let dead_addr = dead_listener.local_addr().expect("dead addr");
    drop(dead_listener);

    let repo = init_repo_with_yaml(
        "storage:\n  mode: local\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\n",
    );
    let url = format!("http://{addr}/v1/directives/{{ref}}");
    let dead_url = format!("http://{dead_addr}/v1/directives/{{ref}}");

    let run_open = |verifier_url: &str, item: &str, directive: &str, actor: &str, session: &str| {
        let out = hermetic::canon()
            .args([
                "works",
                "open",
                item,
                "--directive",
                directive,
                "--actor",
                actor,
                "--session",
                session,
                "--json",
            ])
            .current_dir(repo.path())
            .env("CANON_DIRECTIVE_VERIFIER", verifier_url)
            .output()
            .expect("run canon");
        let code = out.status.code().unwrap_or(-1);
        let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "bad json ({e}): stdout={}",
                String::from_utf8_lossy(&out.stdout)
            )
        });
        (code, body)
    };

    // HTTP 401 -> opens with DIRECTIVE_UNVERIFIED warning and persists unverifiedDirectives.
    let (code, body) = run_open(&url, "design#trial", "dir_auth/1", "dev-auth", "sess-auth");
    assert_eq!(code, 0, "HTTP 401 must fail open: {body}");
    assert!(
        body["meta"]["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|item| item["code"] == "DIRECTIVE_UNVERIFIED")),
        "expected DIRECTIVE_UNVERIFIED on HTTP 401: {body}"
    );
    assert_eq!(body["data"]["unverifiedDirectives"], json!(["dir_auth/1"]));
    let auth_id = body["data"]["id"].as_str().expect("work id");
    let (code, got) = run_json(repo.path(), &["works", "get", auth_id]);
    assert_eq!(code, 0, "works get failed: {got}");
    assert_eq!(got["data"]["unverifiedDirectives"], json!(["dir_auth/1"]));

    // HTTP 503 -> opens with DIRECTIVE_UNVERIFIED warning.
    let (code, body) = run_open(
        &url,
        "design#trial-a",
        "dir_down/2",
        "dev-down",
        "sess-down",
    );
    assert_eq!(code, 0, "HTTP 503 must fail open: {body}");
    assert!(
        body["meta"]["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|item| item["code"] == "DIRECTIVE_UNVERIFIED")),
        "expected DIRECTIVE_UNVERIFIED on HTTP 503: {body}"
    );
    assert_eq!(body["data"]["unverifiedDirectives"], json!(["dir_down/2"]));

    server.join().expect("server thread");

    // Unreachable port (connection refused) -> opens with DIRECTIVE_UNVERIFIED warning.
    let (code, body) = run_open(
        &dead_url,
        "design#trial-b",
        "dir_dead/1",
        "dev-dead",
        "sess-dead",
    );
    assert_eq!(code, 0, "connection refused must fail open: {body}");
    assert!(
        body["meta"]["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|item| item["code"] == "DIRECTIVE_UNVERIFIED")),
        "expected DIRECTIVE_UNVERIFIED on connection refused: {body}"
    );
    assert_eq!(body["data"]["unverifiedDirectives"], json!(["dir_dead/1"]));
}

#[test]
fn missing_policy_approval_after_prior_assignment_is_corrupt_not_unapproved() {
    let repo = init_repo_with_yaml("storage:\n  mode: local\n");
    fs::write(
        repo.path().join(".canon/policy.yaml"),
        "delegation:\n  - approver: Human\n    to: planner\n    acts: [brief-approve]\n    requires: approver-reading\n",
    )
    .expect("write policy.yaml");

    let (code, body) = run_json(repo.path(), &["policy", "approve", "--approver", "Human"]);
    assert_eq!(code, 0, "policy approve failed: {body}");
    assert!(repo.path().join(".canon/policy.approval.json").is_file());

    // Remove `.canon/policy.approval.json` while keeping the preservation_event ledger.
    fs::remove_file(repo.path().join(".canon/policy.approval.json"))
        .expect("remove policy.approval.json");

    // Create a change and attempt delegated brief approval -> must report POLICY_APPROVAL_CORRUPT
    // (or Unreadable), NOT silently treat policy as never-approved.
    let (code, body) = run_json(
        repo.path(),
        &[
            "subjects", "create", "--id", "pol-sub", "--domain", "core", "--title", "Policy",
        ],
    );
    assert_eq!(code, 0, "subjects create failed: {body}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "changes",
            "create",
            "--id",
            "pol-chg",
            "--subject",
            "pol-sub",
            "--title",
            "Policy check",
            "--actor",
            "author-a",
            "--session",
            "sess-a",
        ],
    );
    assert_eq!(code, 0, "changes create failed: {body}");
    fs::write(
        repo.path().join(".canon/changes/pol-chg/brief.md"),
        "# Policy check\n\n## Intent\n\nTest.\n\n## Desired outcome\n\nWorks. ==**Returns ok.**==\n\n## User flow\n\n1. F1 Do thing -> works. ==**Works.**==\n\n## Step detail\n\n### F1 Do\n\nRuns cleanly. ==**Never crashes.**==\n\n## Acceptance\n\n- F1: succeeds. ==**Happy path.**==\n\n## Questions and assumptions\n\nNone.\n\n## Out of scope\n\nOther.\n",
    )
    .expect("write brief");

    let (code, body) = run_json(
        repo.path(),
        &[
            "briefs",
            "approve",
            "pol-chg",
            "--delegated",
            "--note",
            "reviewed",
            "--as",
            "planner",
            "--actor",
            "planner-b",
            "--session",
            "sess-b",
        ],
    );
    assert_ne!(code, 0, "missing policy approval must fail: {body}");
    assert_eq!(
        body["error"]["code"], "POLICY_APPROVAL_CORRUPT",
        "expected POLICY_APPROVAL_CORRUPT when prior assignment exists: {body}"
    );
}

#[test]
fn http_directive_verifier_sends_operator_headers_and_checks_demands() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).expect("read");
            let req = String::from_utf8_lossy(&buf[..n]);
            let lower = req.to_ascii_lowercase();
            let has_service = lower.contains("x-service: canon/0.85.0");
            let has_token = lower.contains("x-service-token: test-secret-token");
            let first_line = req.lines().next().unwrap_or("");
            let (status, body) = if !has_service || !has_token {
                ("422 Unprocessable Entity", r#"{"error":"missing headers"}"#)
            } else if first_line.contains("/v1/directives/dir_abc ") {
                (
                    "200 OK",
                    r#"{"ok":true,"data":{"directive":{"id":"dir_abc","demands":[{"number":1,"text":"one"}]}}}"#,
                )
            } else {
                ("404 Not Found", r#"{"ok":false}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).expect("write resp");
        }
    });

    let repo = init_repo_with_yaml(
        "storage:\n  mode: local\nitems:\n  sources:\n    - {id: design, headings: \"docs/*.md\"}\n",
    );
    let token_path = repo.path().join(".token");
    fs::write(&token_path, "test-secret-token\n").expect("write token");
    let url = format!("http://{addr}/v1/directives/{{ref}}");
    let run_with_env = |directive: &str| {
        let out = hermetic::canon()
            .args([
                "works",
                "open",
                "design#trial",
                "--directive",
                directive,
                "--actor",
                "dev-a",
                "--session",
                "sess-1",
                "--json",
            ])
            .current_dir(repo.path())
            .env("CANON_DIRECTIVE_VERIFIER", &url)
            .env(
                "CANON_DIRECTIVE_VERIFIER_HEADERS",
                r#"{"X-Service":"canon/0.85.0"}"#,
            )
            .env("CANON_DIRECTIVE_VERIFIER_TOKEN_HEADER", "X-Service-Token")
            .env("CANON_DIRECTIVE_VERIFIER_TOKEN_FILE", &token_path)
            .output()
            .expect("run canon");
        let code = out.status.code().unwrap_or(-1);
        let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
            panic!(
                "bad json ({e}): stdout={}",
                String::from_utf8_lossy(&out.stdout)
            )
        });
        (code, body)
    };

    let (code, body) = run_with_env("dir_abc/1");
    assert_eq!(
        code, 0,
        "valid part /1 with auth headers must succeed: {body}"
    );

    let (code, body) = run_with_env("dir_abc/97");
    assert_ne!(code, 0, "missing part /97 must be refused: {body}");
    assert_eq!(body["error"]["code"], "DIRECTIVE_PART_NOT_FOUND");

    let (code, body) = run_with_env("dir_missing/1");
    assert_ne!(code, 0, "missing directive must be refused: {body}");
    assert_eq!(body["error"]["code"], "DIRECTIVE_NOT_FOUND");

    server.join().expect("server thread");
}
