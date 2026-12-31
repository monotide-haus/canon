//! Integration tests for Canon 0.82.0 mechanical gates:
//! - Stage-entry receipt schema validation (`require_receipt_schema`, `works hand --receipt`)
//! - Work-close receipt schema validation (`require_close_receipt_schema`, `works close --receipt`)
//! - Mechanical stage round cap (`max_rounds`) with human-answer (`works ask` + `works settle`) reset & backward rework
//! - Single-assignee (`workflows.single_assignee`) and unique-directive-work (`workflows.unique_directive_work`) enforcement
//! - `canon works check-dispatch` with sealed receipt verification and directive-only checks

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

fn run_json_env(repo: &Path, envs: &[(&str, &str)], args: &[&str]) -> (i32, Value) {
    let mut cmd = hermetic::canon();
    cmd.args(args).arg("--json").current_dir(repo);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("spawn canon");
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

fn run_json(repo: &Path, args: &[&str]) -> (i32, Value) {
    run_json_env(repo, &[], args)
}

fn write_handoff_brief(repo: &Path) -> String {
    let p = repo.join("handoff-brief.md");
    fs::write(
        &p,
        "## Next\nContinue to next stage.\n\n## Facts\nStage work completed.\n\n## Changes\nUpdated artifacts.\n\n## References\ndocs/design.md\n",
    )
    .expect("write handoff brief");
    p.to_string_lossy().into_owned()
}

fn init_temp_repo() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "canon init failed: {body}");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "init"]);
    dir
}

fn write_082_stage_repo() -> TempDir {
    let repo = init_temp_repo();
    let canon_yaml = r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  root: .canon/workflows
  required: false
  require_surface: true
  work_stages:
    screen:
      require_order: true
      require_close_receipt_schema: .canon/schemas/close-receipt.schema.json
      allowed_requesters:
        - "^(product-owner|domain-owner)$"
      stages:
        - id: flow
          allowed_actors:
            - "^(experience-owner|product-owner)$"
        - id: mockup
          workflow: screen-design@1.0.0
          role: designer
          allowed_actors:
            - "^(design-lead|team/design-.*)$"
          disallow_requester: true
          require_receipt_schema: .canon/schemas/mockup-entry.schema.json
          max_rounds: 3
        - id: approval
          allowed_actors:
            - "^(product-owner|secretariat)$"
        - id: build
          allowed_actors:
            - "^(product-owner|team/product-.*)$"
"#;
    fs::write(repo.path().join("canon.yaml"), canon_yaml).expect("write canon.yaml");
    fs::create_dir_all(repo.path().join(".canon/workflows/screen-design")).expect("mkdir wf");
    fs::write(
        repo.path()
            .join(".canon/workflows/screen-design/1.0.0.yaml"),
        r#"schema: workflow/1
id: screen-design
version: 1.0.0
title: Screen design
roles:
  designer:
    actor: "^(design-lead|team/design-.*)$"
steps:
  - id: mockup
    title: Create mockup
    evidence:
      required: false
      kind: path
    next: []
    role: designer
"#,
    )
    .expect("write workflow");

    fs::create_dir_all(repo.path().join(".canon/schemas")).expect("mkdir schemas");
    fs::write(
        repo.path().join(".canon/schemas/mockup-entry.schema.json"),
        serde_json::to_string_pretty(&json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["workId", "upstreamBrief", "approvedFlow"],
            "properties": {
                "workId": { "type": "string", "minLength": 1 },
                "upstreamBrief": { "type": "string", "minLength": 1 },
                "approvedFlow": { "type": "boolean", "const": true }
            }
        }))
        .expect("serialize mockup schema"),
    )
    .expect("write mockup schema");

    fs::write(
        repo.path().join(".canon/schemas/close-receipt.schema.json"),
        serde_json::to_string_pretty(&json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["workId", "learningRecorded"],
            "properties": {
                "workId": { "type": "string", "minLength": 1 },
                "learningRecorded": { "type": "boolean", "const": true }
            }
        }))
        .expect("serialize close schema"),
    )
    .expect("write close schema");

    fs::create_dir_all(repo.path().join("docs")).expect("mkdir docs");
    fs::write(
        repo.path().join("docs/design.md"),
        "# Design {#design}\n\n## Login {#login}\n\nLogin screen.\n\n## Payment {#payment}\n\nPayment screen.\n",
    )
    .expect("write design doc");
    git(repo.path(), &["add", "-A"]);
    git(
        repo.path(),
        &["commit", "-qm", "configure 0.82 staged repo"],
    );
    let (lock_code, lock_body) = run_json(repo.path(), &["workflows", "lock"]);
    assert_eq!(lock_code, 0, "{lock_body}");
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "lock workflows"]);
    repo
}

fn claim_work(repo: &Path, work_id: &str, actor: &str, session: &str) {
    let (code, body) = run_json(
        repo,
        &[
            "works",
            "claim",
            work_id,
            "--actor",
            actor,
            "--session",
            session,
        ],
    );
    assert_eq!(code, 0, "claim {work_id} as {actor} failed: {body}");
}

fn open_screen_work(repo: &Path, item: &str) -> String {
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
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ord-1",
            "--deliver",
            "code=product-owner",
            "--deliver",
            "tests=product-owner",
            "--deliver",
            "text=none",
            "--deliver",
            "measurement=none",
            "--deliver",
            "release=none",
            "--deliver",
            "review=team/design-alpha",
            "--closest",
            "code=docs/design.md",
            "--closest",
            "tests=docs/design.md",
            "--closest",
            "review=docs/design.md",
            "--stage-owner",
            "flow=product-owner",
            "--stage-owner",
            "mockup=team/design-alpha",
            "--stage-owner",
            "approval=secretariat",
            "--stage-owner",
            "build=product-owner",
            "--actor",
            "product-owner",
            "--session",
            "s-open",
        ],
    );
    assert_eq!(code, 0, "open screen work failed: {body}");
    body["data"]["id"].as_str().expect("work id").to_string()
}

#[test]
fn stage_entry_and_close_receipt_gates_enforce_schema_and_work_id() {
    let repo = write_082_stage_repo();

    // 1. `canon workflows check` validates receipt schemas cleanly.
    let (code, body) = run_json(repo.path(), &["workflows", "check"]);
    assert_eq!(code, 0, "workflows check failed: {body}");

    let work_id = open_screen_work(repo.path(), "design#login");
    let brief = write_handoff_brief(repo.path());

    // 1a. `works list --json` exposes `surface` and `activeStage` on `WorkListed`.
    let (code, body) = run_json(repo.path(), &["works", "list"]);
    assert_eq!(code, 0, "works list failed: {body}");
    let listed = body["data"]["works"]
        .as_array()
        .and_then(|arr| arr.iter().find(|w| w["id"] == work_id))
        .expect("opened work must appear in works list");
    assert_eq!(listed["surface"], "screen", "{listed}");
    assert_eq!(listed["activeStage"], "flow", "{listed}");

    // 1b. Skipping intermediate stages (`flow -> build` without `mockup`/`approval`) is denied by `works check-dispatch`
    // with `allowed: false` and `pendingStages` naming the remaining stages.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "check-dispatch",
            &work_id,
            "--receiver",
            "product-owner",
            "--stage",
            "build",
        ],
    );
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], false, "{body}");
    assert_eq!(body["data"]["activeStage"], "flow", "{body}");
    assert_eq!(
        body["data"]["pendingStages"],
        serde_json::json!(["flow", "mockup", "approval"]),
        "{body}"
    );

    // 1c. `canon texts get` recognizes `work_stages` receipt schemas as `TextKind::Schema`.
    let (code, body) = run_json(
        repo.path(),
        &["texts", "get", ".canon~schemas~mockup-entry.schema.json"],
    );
    assert_eq!(code, 0, "texts get receipt schema failed: {body}");
    assert_eq!(body["data"]["kind"], "schema", "{body}");

    // 2. Before handing with a sealed receipt, `works check-dispatch --stage mockup` denies dispatch.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "check-dispatch",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
        ],
    );
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], false, "{body}");
    assert_eq!(
        body["data"]["requiredReceiptSchema"], ".canon/schemas/mockup-entry.schema.json",
        "{body}"
    );
    assert_eq!(body["data"]["receiptSealed"], false, "{body}");

    // 3. `works hand --stage mockup` without `--receipt` is refused with WORK_STAGE_INPUT_REQUIRED / WORK_STAGE_RECEIPT_MISSING.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--actor",
            "product-owner",
            "--session",
            "s-open",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED", "{body}");
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING",
        "{body}"
    );

    // 4. Receipt that fails schema validation is refused with WORK_STAGE_RECEIPT_INVALID.
    let bad_schema = repo.path().join("bad-schema.json");
    fs::write(
        &bad_schema,
        serde_json::to_string(&json!({
            "workId": work_id,
            "upstreamBrief": "brief.md",
            "approvedFlow": false
        }))
        .unwrap(),
    )
    .unwrap();
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            bad_schema.to_str().unwrap(),
            "--actor",
            "product-owner",
            "--session",
            "s-open",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body}"
    );

    // 5. Receipt for a DIFFERENT workId is refused with WORK_STAGE_RECEIPT_INVALID (cross-work replay blocked).
    let wrong_id = repo.path().join("wrong-id.json");
    fs::write(
        &wrong_id,
        serde_json::to_string(&json!({
            "workId": "different-work-999",
            "upstreamBrief": "brief.md",
            "approvedFlow": true
        }))
        .unwrap(),
    )
    .unwrap();
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            wrong_id.to_str().unwrap(),
            "--actor",
            "product-owner",
            "--session",
            "s-open",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body}"
    );

    // 6. Valid receipt succeeds, seals digest + schema in `workflowPlan`, and unlocks `works check-dispatch`.
    let good_mockup = repo.path().join("good-mockup.json");
    fs::write(
        &good_mockup,
        serde_json::to_string(&json!({
            "workId": work_id,
            "upstreamBrief": "docs/design.md#login",
            "approvedFlow": true
        }))
        .unwrap(),
    )
    .unwrap();
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            good_mockup.to_str().unwrap(),
            "--actor",
            "product-owner",
            "--session",
            "s-open",
        ],
    );
    assert_eq!(code, 0, "valid mockup hand failed: {body}");

    let (code, get_body) = run_json(repo.path(), &["works", "get", &work_id]);
    assert_eq!(code, 0, "{get_body}");
    let mockup_stage = get_body["data"]["workflowPlan"]["stages"]
        .as_array()
        .expect("stages")
        .iter()
        .find(|s| s["stage"] == "mockup")
        .expect("mockup stage");
    assert_eq!(mockup_stage["roundCount"], 1, "{mockup_stage}");
    assert_eq!(mockup_stage["maxRounds"], 3, "{mockup_stage}");
    assert!(
        mockup_stage["receipt"]["sha256"]
            .as_str()
            .is_some_and(|s| s.starts_with("sha256:")),
        "{mockup_stage}"
    );
    assert_eq!(
        mockup_stage["receipt"]["schema"], ".canon/schemas/mockup-entry.schema.json",
        "{mockup_stage}"
    );

    let (code, check_body) = run_json(
        repo.path(),
        &[
            "works",
            "check-dispatch",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
        ],
    );
    assert_eq!(code, 0, "{check_body}");
    assert_eq!(check_body["data"]["allowed"], true, "{check_body}");
    assert_eq!(check_body["data"]["receiptSealed"], true, "{check_body}");

    // 7. Advance to approval -> build, then test close receipt enforcement.
    claim_work(repo.path(), &work_id, "team/design-alpha", "s-design-1");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "secretariat",
            "--stage",
            "approval",
            "--file",
            &brief,
            "--actor",
            "team/design-alpha",
            "--session",
            "s-design-1",
        ],
    );
    assert_eq!(code, 0, "{body}");
    claim_work(repo.path(), &work_id, "secretariat", "s-sec-1");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "product-owner",
            "--stage",
            "build",
            "--file",
            &brief,
            "--actor",
            "secretariat",
            "--session",
            "s-sec-1",
        ],
    );
    assert_eq!(code, 0, "{body}");

    // 8. `works close` without `--receipt` is refused with WORK_STAGE_INPUT_REQUIRED.
    claim_work(repo.path(), &work_id, "product-owner", "s-close");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "close",
            &work_id,
            "--delivered",
            "code=docs/design.md",
            "--delivered",
            "tests=docs/design.md",
            "--delivered",
            "review=docs/design.md",
            "--what-changed",
            "Implemented login screen",
            "--actor",
            "product-owner",
            "--session",
            "s-close",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED", "{body}");
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING",
        "{body}"
    );

    // 9. `works close` with invalid schema receipt is refused with WORK_STAGE_RECEIPT_INVALID.
    let bad_close = repo.path().join("bad-close.json");
    fs::write(
        &bad_close,
        serde_json::to_string(&json!({
            "workId": work_id,
            "learningRecorded": false
        }))
        .unwrap(),
    )
    .unwrap();
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "close",
            &work_id,
            "--delivered",
            "code=docs/design.md",
            "--delivered",
            "tests=docs/design.md",
            "--delivered",
            "review=docs/design.md",
            "--what-changed",
            "Implemented login screen",
            "--receipt",
            bad_close.to_str().unwrap(),
            "--actor",
            "product-owner",
            "--session",
            "s-close",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body}"
    );

    // 10. `works close` with valid close receipt succeeds cleanly.
    let good_close = repo.path().join("good-close.json");
    fs::write(
        &good_close,
        serde_json::to_string(&json!({
            "workId": work_id,
            "learningRecorded": true
        }))
        .unwrap(),
    )
    .unwrap();
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "close",
            &work_id,
            "--delivered",
            "code=docs/design.md",
            "--delivered",
            "tests=docs/design.md",
            "--delivered",
            "review=docs/design.md",
            "--what-changed",
            "Implemented login screen",
            "--receipt",
            good_close.to_str().unwrap(),
            "--actor",
            "product-owner",
            "--session",
            "s-close",
        ],
    );
    assert_eq!(code, 0, "valid close failed: {body}");
}

#[test]
fn stage_round_cap_blocks_fourth_internal_round_and_resets_after_human_answer() {
    let repo = write_082_stage_repo();
    let work_id = open_screen_work(repo.path(), "design#payment");
    let brief = write_handoff_brief(repo.path());

    let receipt = repo.path().join("mockup-receipt.json");
    fs::write(
        &receipt,
        serde_json::to_string(&json!({
            "workId": work_id,
            "upstreamBrief": "docs/design.md#payment",
            "approvedFlow": true
        }))
        .unwrap(),
    )
    .unwrap();
    let receipt_str = receipt.to_str().unwrap();

    // Rounds 1, 2, 3 succeed.
    for round in 1..=3 {
        let (caller, session) = if round == 1 {
            ("product-owner", "s-open".to_string())
        } else {
            let s = format!("s-round-{round}");
            claim_work(repo.path(), &work_id, "team/design-alpha", &s);
            ("team/design-alpha", s)
        };
        let (code, body) = run_json(
            repo.path(),
            &[
                "works",
                "hand",
                &work_id,
                "--receiver",
                "team/design-alpha",
                "--stage",
                "mockup",
                "--file",
                &brief,
                "--receipt",
                receipt_str,
                "--actor",
                caller,
                "--session",
                &session,
            ],
        );
        assert_eq!(code, 0, "round {round} failed: {body}");
    }

    // Proof A: 4th internal mockup round without human answer is refused with WORK_STAGE_ROUND_CONFLICT
    // and the hint gives the exact next-stage command (`--stage approval`).
    claim_work(repo.path(), &work_id, "team/design-alpha", "s-round-4");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            receipt_str,
            "--actor",
            "team/design-alpha",
            "--session",
            "s-round-4",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_ROUND_CONFLICT", "{body}");
    let hint = body["error"]["hint"]
        .as_str()
        .or_else(|| body["error"]["hint"]["text"].as_str())
        .unwrap_or("");
    assert!(
        hint.contains(&format!(
            "canon works hand {work_id} --receiver secretariat --stage approval"
        )),
        "expected exact approval hand command in hint, got: {body}"
    );

    // Proof B: Human answer (`works ask` + `works settle`) resets the round counter to 0,
    // so the 4th mockup hand now succeeds cleanly!
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "ask",
            &work_id,
            "--whom",
            "human-reviewer",
            "--note",
            "Presenting two mockup variants with review notes",
            "--actor",
            "team/design-alpha",
            "--session",
            "s-round-4",
        ],
    );
    assert_eq!(code, 0, "works ask failed: {body}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "settle",
            &work_id,
            "--note",
            "Human requested a simpler header layout",
            "--actor",
            "team/design-alpha",
            "--session",
            "s-round-4",
        ],
    );
    assert_eq!(code, 0, "works settle failed: {body}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            receipt_str,
            "--actor",
            "team/design-alpha",
            "--session",
            "s-round-4",
        ],
    );
    assert_eq!(
        code, 0,
        "4th mockup hand after human answer should succeed: {body}"
    );

    // Proof C: Forward advance (`mockup -> approval`) blocks unprompted backward rework,
    // but allows backward rework (`approval -> mockup`) once a human answer is settled!
    claim_work(repo.path(), &work_id, "team/design-alpha", "s-to-approval");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "secretariat",
            "--stage",
            "approval",
            "--file",
            &brief,
            "--actor",
            "team/design-alpha",
            "--session",
            "s-to-approval",
        ],
    );
    assert_eq!(code, 0, "{body}");

    claim_work(repo.path(), &work_id, "secretariat", "s-sec-review");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            receipt_str,
            "--actor",
            "secretariat",
            "--session",
            "s-sec-review",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_ROLE_DENIED", "{body}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "ask",
            &work_id,
            "--whom",
            "human-reviewer",
            "--note",
            "Review mockup before build",
            "--actor",
            "secretariat",
            "--session",
            "s-sec-review",
        ],
    );
    assert_eq!(code, 0, "{body}");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "settle",
            &work_id,
            "--note",
            "Human requested another mockup pass",
            "--actor",
            "secretariat",
            "--session",
            "s-sec-review",
        ],
    );
    assert_eq!(code, 0, "{body}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "team/design-alpha",
            "--stage",
            "mockup",
            "--file",
            &brief,
            "--receipt",
            receipt_str,
            "--actor",
            "secretariat",
            "--session",
            "s-sec-review",
        ],
    );
    assert_eq!(
        code, 0,
        "backward rework approval -> mockup after human answer should succeed: {body}"
    );
}

#[test]
fn unique_directive_work_and_single_assignee_enforcement() {
    let repo = init_temp_repo();
    let brief = write_handoff_brief(repo.path());
    let canon_yaml = r"storage:
  mode: local
workflows:
  unique_directive_work: true
  single_assignee: true
";
    fs::write(repo.path().join("canon.yaml"), canon_yaml).expect("write canon.yaml");
    fs::create_dir_all(repo.path().join("docs")).expect("mkdir docs");
    fs::write(
        repo.path().join("docs/design.md"),
        "# Design {#design}\n\n## Login {#login}\n\nLogin screen.\n\n## Payment {#payment}\n\nPayment screen.\n",
    )
    .expect("write design doc");
    git(repo.path(), &["add", "-A"]);
    git(
        repo.path(),
        &["commit", "-qm", "configure directive & assignee guards"],
    );

    let db_path = repo.path().join(".canon/works.sqlite");
    let place_json = serde_json::to_string(&json!({
        "db": db_path.to_string_lossy(),
        "here": "acme/ops",
        "repositories": [{
            "name": "acme/ops",
            "readable": true,
            "writable": true,
            "withoutCode": true
        }]
    }))
    .expect("place json");
    let envs = [("CANON_WORKS", place_json.as_str())];
    let run = |args: &[&str]| run_json_env(repo.path(), &envs, args);

    // 1. Single owner (`alice`) + separate reviewer (`bob`) succeeds cleanly.
    let (code, body) = run(&[
        "works",
        "open",
        "directive:41",
        "--for-repository",
        "none",
        "--work-kind",
        "build",
        "--deliver",
        "code=alice",
        "--deliver",
        "tests=alice",
        "--deliver",
        "text=none",
        "--deliver",
        "measurement=none",
        "--deliver",
        "release=none",
        "--deliver",
        "review=bob",
        "--closest",
        "code=docs/design.md",
        "--closest",
        "tests=docs/design.md",
        "--closest",
        "review=docs/design.md",
        "--actor",
        "alice",
        "--session",
        "s-1",
    ]);
    assert_eq!(code, 0, "work A open failed: {body}");
    let work_a = body["data"]["id"].as_str().unwrap().to_string();

    // 2. Multi-actor `--deliver` value is refused with WORK_PERFORMER_CONFLICT.
    let (code, body) = run(&[
        "works",
        "open",
        "url:https://example.invalid/login",
        "--for-repository",
        "none",
        "--work-kind",
        "fix",
        "--deliver",
        "code=alice,carol",
        "--actor",
        "alice",
        "--session",
        "s-2",
    ]);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_PERFORMER_CONFLICT", "{body}");

    // 3. Two distinct non-review performers on one work are refused with WORK_PERFORMER_CONFLICT.
    let (code, body) = run(&[
        "works",
        "open",
        "url:https://example.invalid/login",
        "--for-repository",
        "none",
        "--work-kind",
        "build",
        "--deliver",
        "code=alice",
        "--deliver",
        "tests=carol",
        "--deliver",
        "text=none",
        "--deliver",
        "measurement=none",
        "--deliver",
        "release=none",
        "--deliver",
        "review=bob",
        "--closest",
        "code=docs/design.md",
        "--closest",
        "tests=docs/design.md",
        "--closest",
        "review=docs/design.md",
        "--actor",
        "alice",
        "--session",
        "s-3",
    ]);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_PERFORMER_CONFLICT", "{body}");

    // 4. Duplicate open work targeting `--item directive:41` is hard-refused with WORK_DIRECTIVE_CONFLICT
    // even when `--answer separately:<work_a>` is passed.
    let (code, body) = run(&[
        "works",
        "open",
        "directive:41",
        "--for-repository",
        "none",
        "--work-kind",
        "fix",
        "--answer",
        &format!("separately:{work_a}"),
        "--reason",
        "attempting duplicate work on same directive",
        "--actor",
        "carol",
        "--session",
        "s-4",
    ]);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_DIRECTIVE_CONFLICT", "{body}");

    // 5. Distinct numbered directive parts (`42/1` and `42/2`) both open cleanly.
    let (code, body) = run(&[
        "works",
        "open",
        "directive:42/1",
        "--for-repository",
        "none",
        "--work-kind",
        "fix",
        "--actor",
        "alice",
        "--session",
        "s-5",
    ]);
    assert_eq!(code, 0, "part 1 failed: {body}");
    let (code, body) = run(&[
        "works",
        "open",
        "directive:42/2",
        "--for-repository",
        "none",
        "--work-kind",
        "fix",
        "--actor",
        "carol",
        "--session",
        "s-6",
    ]);
    assert_eq!(code, 0, "part 2 failed: {body}");

    // 6. Citing `--directive 41` on a different target (standing principle citation) is NEVER blocked,
    // and emits `WORK_DIRECTIVE_SHARED` advisory warning.
    let (code, body) = run(&[
        "works",
        "open",
        "url:https://example.invalid/payment",
        "--for-repository",
        "none",
        "--work-kind",
        "fix",
        "--directive",
        "41",
        "--actor",
        "carol",
        "--session",
        "s-7",
    ]);
    assert_eq!(code, 0, "citation-only open should succeed: {body}");
    let warnings = body["meta"]["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        warnings
            .iter()
            .any(|w| w["code"] == "WORK_DIRECTIVE_SHARED"),
        "expected WORK_DIRECTIVE_SHARED warning, got: {body}"
    );

    // 7. `works check-directive --directive 41 --receiver carol` denies dispatch under unique_directive_work: true.
    let (code, body) = run(&[
        "works",
        "check-directive",
        "--directive",
        "41",
        "--receiver",
        "carol",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], false, "{body}");
    assert_eq!(body["data"]["enforced"], true, "{body}");
    assert_eq!(
        body["data"]["directiveConflicts"][0]["workId"], work_a,
        "{body}"
    );

    // 8. `works check-directive --directive 41 --receiver alice` (existing holder) is allowed (advisory).
    let (code, body) = run(&[
        "works",
        "check-directive",
        "--directive",
        "41",
        "--receiver",
        "alice",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], true, "{body}");
    assert_eq!(body["data"]["enforced"], true, "{body}");

    // 9. Multi-actor `--receiver` is rejected by both `works check-dispatch` and `works hand`.
    let (code, body) = run(&[
        "works",
        "check-dispatch",
        &work_a,
        "--receiver",
        "alice,carol",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], false, "{body}");

    let (code, body) = run(&[
        "works",
        "hand",
        &work_a,
        "--receiver",
        "alice,carol",
        "--file",
        &brief,
        "--actor",
        "alice",
        "--session",
        "s-1",
    ]);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_PERFORMER_CONFLICT", "{body}");

    // 10. With `unique_directive_work: false`, `works check-directive --directive 41 --receiver carol`
    // stays advisory-only (`allowed: true`, `enforced: false`) while still reporting the open work.
    let advisory_yaml = r"storage:
  mode: local
workflows:
  unique_directive_work: false
  single_assignee: false
";
    fs::write(repo.path().join("canon.yaml"), advisory_yaml).expect("write advisory canon.yaml");
    let (code, body) = run(&[
        "works",
        "check-directive",
        "--directive",
        "41",
        "--receiver",
        "carol",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], true, "{body}");
    assert_eq!(body["data"]["enforced"], false, "{body}");
    assert_eq!(
        body["data"]["directiveConflicts"][0]["workId"], work_a,
        "{body}"
    );
}

#[test]
fn stage_zero_receipt_schema_unclaimed_claim_and_unauthorized_actor_precedence() {
    let repo = init_temp_repo();
    let canon_yaml = r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  root: .canon/workflows
  required: false
  work_stages:
    screen:
      require_order: true
      stages:
        - id: flow
          allowed_actors:
            - "^product-owner$"
          require_receipt_schema: .canon/schemas/flow-entry.schema.json
        - id: build
          allowed_actors:
            - "^product-owner$"
"#;
    fs::write(repo.path().join("canon.yaml"), canon_yaml).expect("write canon.yaml");
    fs::create_dir_all(repo.path().join(".canon/schemas")).expect("mkdir schemas");
    fs::write(
        repo.path().join(".canon/schemas/flow-entry.schema.json"),
        serde_json::to_string_pretty(&json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["workId"],
            "properties": { "workId": { "type": "string", "minLength": 1 } }
        }))
        .expect("serialize schema"),
    )
    .expect("write schema");
    fs::create_dir_all(repo.path().join("docs")).expect("mkdir docs");
    fs::write(
        repo.path().join("docs/design.md"),
        "# Design {#design}\n\n## Login {#login}\n\nLogin.\n",
    )
    .expect("write design doc");
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "stage zero schema repo"]);

    // 1. Open with `--no-claim`: stage 0 (`flow`) requires a receipt schema, yet remains claimable
    // by its authorized initial stage actor without deadlocking on WORK_STAGE_INPUT_REQUIRED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ord-1",
            "--no-claim",
            "--stage-owner",
            "flow=product-owner",
            "--stage-owner",
            "build=product-owner",
            "--actor",
            "product-owner",
            "--session",
            "s-open",
        ],
    );
    assert_eq!(code, 0, "open --no-claim failed: {body}");
    let work_id = body["data"]["id"].as_str().expect("work id").to_string();

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &work_id,
            "--actor",
            "product-owner",
            "--session",
            "s-claim-1",
        ],
    );
    assert_eq!(
        code, 0,
        "initial stage claim on unclaimed --no-claim work must succeed: {body}"
    );

    // 2. Now the work is claimed on stage 0 with an unsealed receipt. An unauthorized actor
    // attempting `works take-over` must receive WORK_STAGE_ROLE_DENIED, never WORK_STAGE_INPUT_REQUIRED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "take-over",
            &work_id,
            "--reason",
            "attempt unauthorized take-over",
            "--actor",
            "intruder",
            "--session",
            "s-intruder",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_ROLE_DENIED", "{body}");
}
