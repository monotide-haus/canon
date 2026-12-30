//! Integration tests for `canon docs check`.

#[path = "support/hermetic.rs"]
mod hermetic;

use serde_json::Value;
use tempfile::TempDir;

fn run_json(args: &[&str]) -> (i32, Value) {
    let out = hermetic::canon().args(args).output().expect("spawn canon");
    let code = out.status.code().unwrap_or(-1);
    let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "expected JSON from {args:?} (exit {code}): {e}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, body)
}

#[test]
fn docs_check_emits_clean_report_for_valid_section_doc() {
    let dir = TempDir::new().unwrap();
    let doc = dir.path().join("design.md");
    std::fs::write(
        &doc,
        "## Checkout {#checkout}\n\n\
         - Normal flow: completes payment.\n\
         - Leave/cancel: cancels checkout.\n\
         - Failure: reports declined payment.\n\
         - Timeout/expiry: expires held cart.\n",
    )
    .unwrap();

    let path = doc.to_str().unwrap();
    let (code, body) = run_json(&["docs", "check", path, "--section-only", "--json"]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(body["data"]["clean"], true, "{body}");
    assert_eq!(body["data"]["filesChecked"], 1, "{body}");
    assert_eq!(body["data"]["errors"], 0, "{body}");
}

#[test]
fn docs_check_emits_verdict_failure_when_rules_fail() {
    let dir = TempDir::new().unwrap();
    let doc = dir.path().join("broken.md");
    std::fs::write(&doc, "## Checkout {#checkout}\n\nJust prose.\n").unwrap();

    let path = doc.to_str().unwrap();
    let (code, body) = run_json(&["docs", "check", path, "--section-only", "--json"]);
    assert_eq!(code, 1, "{body}");
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["error"]["code"], "DOCS_CHECK_FAILED", "{body}");
    assert_eq!(body["error"]["reason"], "ERRORS", "{body}");
    assert_eq!(body["data"]["clean"], false, "{body}");
}

#[test]
fn docs_check_refuses_missing_file_with_file_not_found() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("missing.md");
    let path = missing.to_str().unwrap();

    let (code, body) = run_json(&["docs", "check", path, "--json"]);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["error"]["code"], "FILE_NOT_FOUND", "{body}");
    assert_eq!(body["error"]["refused"], true, "{body}");
}
