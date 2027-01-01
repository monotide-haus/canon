//! Integration tests for `workflows.work_stages.<profile>.stages[].require_receipt_schema_by_actor` (0.84):
//! - `canon works hand --stage <id> --receiver <actor> --receipt <path>` validates against the schema
//!   matching `--receiver` (e.g. human decider requires `mode: "final"`, delegate requires `mode: "provisional"`).
//! - Cross-actor receipt mismatch is refused with `WORK_STAGE_RECEIPT_INVALID`.
//! - Cross-actor `claim` / `take-over` / `check-dispatch` is refused when the sealed receipt schema
//!   does not match the claiming/receiving actor's required schema.
//! - `canon workflows check` validates `require_receipt_schema_by_actor` regexes and schema files.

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

fn setup_screen_repo() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "canon init failed: {body}");

    fs::create_dir_all(dir.path().join(".canon/schemas")).expect("mkdir schemas");
    fs::write(
        dir.path().join(".canon/schemas/approval-final.schema.json"),
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "additionalProperties": false,
            "required": ["mode", "ticketRef", "summary"],
            "properties": {
                "mode": { "const": "final" },
                "ticketRef": { "type": "string", "pattern": "^TICKET-[1-9][0-9]*$" },
                "summary": { "type": "string", "minLength": 5 }
            }
        })
        .to_string(),
    )
    .expect("write final schema");
    fs::write(
        dir.path()
            .join(".canon/schemas/approval-provisional.schema.json"),
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "additionalProperties": false,
            "required": ["mode", "ticketRef", "summary"],
            "properties": {
                "mode": { "const": "provisional" },
                "ticketRef": { "type": "string", "pattern": "^TICKET-[1-9][0-9]*$" },
                "summary": { "type": "string", "minLength": 5 }
            }
        })
        .to_string(),
    )
    .expect("write provisional schema");

    fs::write(
        dir.path().join("canon.yaml"),
        r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  required: false
  work_stages:
    screen:
      stages:
        - id: mockup
          allowed_actors:
            - "(?:agent:)?designer(?:[:/].+)?"
        - id: approval
          allowed_actors:
            - "(?:person:)?alice"
            - "(?:agent:)?delegate(?:[:/].+)?"
          require_receipt_schema_by_actor:
            - actor: "(?:person:)?alice"
              schema: .canon/schemas/approval-final.schema.json
            - actor: "(?:agent:)?delegate(?:[:/].+)?"
              schema: .canon/schemas/approval-provisional.schema.json
        - id: build
          allowed_actors:
            - "(?:agent:)?builder(?:[:/].+)?"
"#,
    )
    .expect("write canon.yaml");

    fs::create_dir_all(dir.path().join("docs")).expect("mkdir docs");
    fs::write(
        dir.path().join("docs/design.md"),
        "# Design\n\n## Home Screen {#home}\n\nDetails.\n\n## Settings Screen {#settings}\n\nSettings details.\n",
    )
    .expect("write design.md");
    fs::write(
        dir.path().join("handover.md"),
        "## Done\nMockup ready.\n\n## Left\nApproval.\n\n## Watch out\nCheck contrast.\n",
    )
    .expect("write handover.md");

    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "init"]);
    dir
}

fn open_screen_work(repo: &Path, item: &str, approver: &str, session: &str) -> String {
    let (code, body) = run_json(
        repo,
        &[
            "works",
            "open",
            item,
            "--work-kind",
            "build",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=agent:designer",
            "--stage-owner",
            &format!("approval={approver}"),
            "--stage-owner",
            "build=agent:builder",
            "--deliver",
            "code=agent:builder",
            "--deliver",
            "text=none",
            "--deliver",
            "tests=none",
            "--deliver",
            "measurement=none",
            "--deliver",
            "review=none",
            "--deliver",
            "release=none",
            "--closest",
            "code=docs/design.md",
            "--actor",
            "agent:designer",
            "--session",
            session,
        ],
    );
    assert_eq!(code, 0, "works open failed: {body:#}");
    body["data"]["id"].as_str().expect("work id").to_string()
}

#[test]
fn actor_scoped_receipt_schema_separates_final_and_provisional_and_blocks_cross_takeover() {
    let repo = setup_screen_repo();

    let final_receipt = repo.path().join("final.json");
    fs::write(
        &final_receipt,
        json!({
            "mode": "final",
            "ticketRef": "TICKET-101",
            "summary": "Direct final approval by person"
        })
        .to_string(),
    )
    .expect("write final.json");

    let prov_receipt = repo.path().join("provisional.json");
    fs::write(
        &prov_receipt,
        json!({
            "mode": "provisional",
            "ticketRef": "TICKET-101",
            "summary": "Provisional delegate approval"
        })
        .to_string(),
    )
    .expect("write provisional.json");

    let handover = repo.path().join("handover.md");

    // --- Work 1: person:alice requires `final` ---
    let w1 = open_screen_work(repo.path(), "design#home", "person:alice", "ses-d1");

    // 1a. Missing receipt refused.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &w1,
            "--receiver",
            "person:alice",
            "--stage",
            "approval",
            "--file",
            handover.to_str().expect("path"),
            "--actor",
            "agent:designer",
            "--session",
            "ses-d1",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED");
    assert_eq!(body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING");

    // 1b. Provisional receipt for person:alice refused.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &w1,
            "--receiver",
            "person:alice",
            "--stage",
            "approval",
            "--receipt",
            prov_receipt.to_str().expect("path"),
            "--file",
            handover.to_str().expect("path"),
            "--actor",
            "agent:designer",
            "--session",
            "ses-d1",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID");

    // 1c. Final receipt for person:alice succeeds and seals approval-final.schema.json.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &w1,
            "--receiver",
            "person:alice",
            "--stage",
            "approval",
            "--receipt",
            final_receipt.to_str().expect("path"),
            "--file",
            handover.to_str().expect("path"),
            "--actor",
            "agent:designer",
            "--session",
            "ses-d1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // 1d. Cross-actor claim/take-over by agent:delegate is refused because sealed schema is final, not provisional.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &w1,
            "--actor",
            "agent:delegate",
            "--session",
            "ses-del",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED");
    assert_eq!(body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING");

    // 1e. person:alice claims successfully.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &w1,
            "--actor",
            "person:alice",
            "--session",
            "ses-alice",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // --- Work 2: agent:delegate requires `provisional` ---
    let w2 = open_screen_work(repo.path(), "design#settings", "agent:delegate", "ses-d2");

    // 2a. Final receipt for agent:delegate refused.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &w2,
            "--receiver",
            "agent:delegate",
            "--stage",
            "approval",
            "--receipt",
            final_receipt.to_str().expect("path"),
            "--file",
            handover.to_str().expect("path"),
            "--actor",
            "agent:designer",
            "--session",
            "ses-d2",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID");

    // 2b. Provisional receipt for agent:delegate succeeds and agent:delegate claims.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &w2,
            "--receiver",
            "agent:delegate",
            "--stage",
            "approval",
            "--receipt",
            prov_receipt.to_str().expect("path"),
            "--file",
            handover.to_str().expect("path"),
            "--actor",
            "agent:designer",
            "--session",
            "ses-d2",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &w2,
            "--actor",
            "agent:delegate",
            "--session",
            "ses-del2",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    // 2c. check-dispatch for person:alice on provisional-sealed work returns allowed: false.
    let (code, body) = run_json(
        repo.path(),
        &["works", "check-dispatch", &w2, "--receiver", "person:alice"],
    );
    assert_eq!(code, 0, "{body:#}");
    assert_eq!(body["data"]["allowed"], false);
    assert_eq!(body["data"]["receiptSealed"], false);
    assert_eq!(
        body["data"]["requiredReceiptSchema"],
        ".canon/schemas/approval-final.schema.json"
    );
}

#[test]
fn a_receipt_of_the_schema_of_the_stage_lets_every_allowed_actor_claim_it() {
    let repo = setup_screen_repo();
    let config = repo.path().join("canon.yaml");
    let text = fs::read_to_string(&config).expect("read canon.yaml");
    let of_alice = r#"          require_receipt_schema_by_actor:
            - actor: "(?:person:)?alice"
              schema: .canon/schemas/approval-final.schema.json
"#;
    assert!(text.contains(of_alice));
    let of_stage = r"          require_receipt_schema: .canon/schemas/approval-final.schema.json
          require_receipt_schema_by_actor:
";
    fs::write(&config, text.replace(of_alice, of_stage)).expect("write canon.yaml");
    git(repo.path(), &["commit", "-qam", "one schema for the stage"]);

    let receipt = repo.path().join("final.json");
    let approval = json!({"mode": "final", "ticketRef": "TICKET-101", "summary": "Approved"});
    fs::write(&receipt, approval.to_string()).expect("write final.json");
    let work = open_screen_work(repo.path(), "design#home", "person:alice", "ses-d1");
    let handover = repo.path().join("handover.md");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work,
            "--receiver",
            "person:alice",
            "--stage",
            "approval",
            "--receipt",
            receipt.to_str().expect("path"),
            "--file",
            handover.to_str().expect("path"),
            "--actor",
            "agent:designer",
            "--session",
            "ses-d1",
        ],
    );
    assert_eq!(code, 0, "{body:#}");

    let asked = [
        "works",
        "check-dispatch",
        &work,
        "--receiver",
        "agent:delegate",
    ];
    let (code, body) = run_json(repo.path(), &asked);
    assert_eq!(code, 0, "{body:#}");
    assert_eq!(body["data"]["receiptSealed"], true, "{body:#}");
    assert_eq!(body["data"]["allowed"], true, "{body:#}");
    let claim = [
        "works",
        "claim",
        &work,
        "--actor",
        "agent:delegate",
        "--session",
        "ses-del",
    ];
    let (code, body) = run_json(repo.path(), &claim);
    assert_eq!(code, 0, "{body:#}");
}
