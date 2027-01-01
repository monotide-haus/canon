//! Integration tests for Canon 0.84.0 prior-art receipt validation:
//! - Empty-shell prior-art receipts (`{}` or all values empty/null) are always refused with
//!   `WORK_STAGE_RECEIPT_INVALID` at `/priorArtReceipt`, even without an explicit schema.
//! - `require_prior_art_receipt_schema` on `workflows.work_stages.<profile>` enforces Draft 2020-12
//!   JSON Schema validation on `canon works open --prior-art-receipt <path>` and seals `schema` +
//!   `schema_sha256` on `WorkReceipt`.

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
        "# Design\n\n## Investigation {#trial}\n\nDetails.\n",
    )
    .expect("write design.md");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "init"]);
    dir
}

#[test]
fn empty_shell_prior_art_receipt_is_refused_without_schema() {
    let repo = init_repo_with_yaml(
        r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  required: false
  work_stages:
    experiment:
      work_kinds: [experiment]
      require_prior_art_receipt: true
"#,
    );

    let shell_path = repo.path().join("empty-shell.json");
    fs::write(
        &shell_path,
        json!({
            "query": "",
            "prior_art": [],
            "irrelevant_note": ""
        })
        .to_string(),
    )
    .expect("write empty-shell.json");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--prior-art-receipt",
            shell_path.to_str().expect("path"),
            "--actor",
            "researcher",
            "--session",
            "s-empty-shell",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body:#}"
    );
    assert_eq!(body["error"]["field"], "/priorArtReceipt", "{body:#}");

    let bare_empty = repo.path().join("bare-empty.json");
    fs::write(&bare_empty, "{}").expect("write bare-empty.json");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--prior-art-receipt",
            bare_empty.to_str().expect("path"),
            "--actor",
            "researcher",
            "--session",
            "s-bare-empty",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body:#}"
    );
    assert_eq!(body["error"]["field"], "/priorArtReceipt", "{body:#}");

    // Even a work matching no profile rejects an empty-shell `--prior-art-receipt`.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "build",
            "--surface",
            "none",
            "--deliver",
            "code=builder",
            "--closest",
            "code=docs/design.md",
            "--prior-art-receipt",
            shell_path.to_str().expect("path"),
            "--actor",
            "builder",
            "--session",
            "s-unmatched",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body:#}"
    );
    assert_eq!(body["error"]["field"], "/priorArtReceipt", "{body:#}");
}

#[test]
fn require_prior_art_receipt_schema_validates_and_records_schema_digest() {
    let repo = init_repo_with_yaml(
        r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  root: .canon/workflows
  required: false
  work_stages:
    experiment:
      work_kinds: [experiment]
      require_prior_art_receipt_schema: .canon/schemas/prior-art-receipt.schema.json
"#,
    );

    fs::create_dir_all(repo.path().join(".canon/workflows")).expect("mkdir workflows");
    fs::create_dir_all(repo.path().join(".canon/schemas")).expect("mkdir schemas");
    let schema_path = repo
        .path()
        .join(".canon/schemas/prior-art-receipt.schema.json");
    let schema_bytes = serde_json::to_vec_pretty(&json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "additionalProperties": false,
        "required": ["query", "sources", "findings"],
        "properties": {
            "query": { "type": "string", "minLength": 3 },
            "sources": {
                "type": "array",
                "minItems": 1,
                "items": { "type": "string", "minLength": 1 }
            },
            "findings": {
                "type": "array",
                "items": { "type": "string" }
            }
        }
    }))
    .expect("serialize schema");
    fs::write(&schema_path, &schema_bytes).expect("write schema");
    let expected_schema_sha256 = canon_model::sha256_digest(&schema_bytes);

    // 1. `canon workflows check` accepts the valid schema path.
    let (code, check_body) = run_json(repo.path(), &["workflows", "check"]);
    assert_eq!(code, 0, "{check_body:#}");

    // 2. Omitting `--prior-art-receipt` when `require_prior_art_receipt_schema` is configured
    //    refuses with WORK_STAGE_INPUT_REQUIRED / WORK_STAGE_RECEIPT_MISSING.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--actor",
            "researcher",
            "--session",
            "s-missing",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED",
        "{body:#}"
    );
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING",
        "{body:#}"
    );
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains(".canon/schemas/prior-art-receipt.schema.json"),
        "{body:#}"
    );

    // 3. A non-empty receipt violating the schema is refused with WORK_STAGE_RECEIPT_INVALID.
    let invalid_receipt = repo.path().join("invalid-prior-art.json");
    fs::write(
        &invalid_receipt,
        json!({
            "query": "session timeout retries",
            "sources": [],
            "findings": []
        })
        .to_string(),
    )
    .expect("write invalid receipt");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--prior-art-receipt",
            invalid_receipt.to_str().expect("path"),
            "--actor",
            "researcher",
            "--session",
            "s-invalid",
        ],
    );
    assert_eq!(code, 2, "{body:#}");
    assert_eq!(
        body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID",
        "{body:#}"
    );
    assert_eq!(body["error"]["field"], "/priorArtReceipt", "{body:#}");

    // 4. A valid receipt passes validation and records `schema` + `schema_sha256` on WorkReceipt.
    let valid_receipt = repo.path().join("valid-prior-art.json");
    let valid_bytes = serde_json::to_vec_pretty(&json!({
        "query": "session timeout retries",
        "sources": ["docs/design.md"],
        "findings": ["No prior retry backoff design found"]
    }))
    .expect("serialize valid receipt");
    fs::write(&valid_receipt, &valid_bytes).expect("write valid receipt");
    let expected_receipt_sha256 = canon_model::sha256_digest(&valid_bytes);

    let (code, open_body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--prior-art-receipt",
            valid_receipt.to_str().expect("path"),
            "--actor",
            "researcher",
            "--session",
            "s-valid",
        ],
    );
    assert_eq!(code, 0, "{open_body:#}");
    let work_id = open_body["data"]["id"]
        .as_str()
        .expect("opened work id")
        .to_string();

    let (code, got) = run_json(repo.path(), &["works", "get", &work_id]);
    assert_eq!(code, 0, "{got:#}");
    let receipt = &got["data"]["workflowPlan"]["priorArtReceipt"];
    assert_eq!(receipt["sha256"], expected_receipt_sha256, "{got:#}");
    assert_eq!(
        receipt["schema"], ".canon/schemas/prior-art-receipt.schema.json",
        "{got:#}"
    );
    assert_eq!(receipt["schema_sha256"], expected_schema_sha256, "{got:#}");
}
