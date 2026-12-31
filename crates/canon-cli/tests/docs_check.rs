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

#[test]
fn docs_check_changed_since_grandfathers_unchanged_sections_until_expiry() {
    let dir = TempDir::new().unwrap();
    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?} failed: {out:?}");
    };
    run_git(&["init", "-q"]);
    let doc = dir.path().join("design.md");
    let gen_doc = dir.path().join("index.gen.md");
    let header = "---\nschema: design-doc/1\ndoc_id: DOC-TEST-01\nkind: design-doc\nentity: checkout\nowner: team\n---\n\n\
        ## Scope {#scope}\n\nCheckout scope.\n\n\
        ## Terms {#terms}\n\n- Cart: shopping cart.\n\n\
        ## Open Questions {#open-questions}\n\n| ID | Question | Owner | Due |\n|---|---|---|---|\n\n";
    let legacy = "## Legacy {#legacy}\n\nJust prose.\n";
    std::fs::write(&doc, format!("{header}{legacy}")).unwrap();
    std::fs::write(&gen_doc, "## Generated {#generated}\n\nJust prose.\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-qm", "base"]);

    // Add a new broken section while leaving Legacy unchanged.
    std::fs::write(
        &doc,
        format!("{header}{legacy}\n## NewWork {{#new-work}}\n\nBroken prose.\n"),
    )
    .unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-qm", "add new broken section"]);

    let doc_str = doc.to_str().unwrap();
    let gen_str = gen_doc.to_str().unwrap();
    let (code, body) = run_json(&[
        "docs",
        "check",
        doc_str,
        gen_str,
        "--changed-since",
        "HEAD~1",
        "--until",
        "2099-01-01T00:00:00Z",
        "--approval-ref",
        "approve-1",
        "--json",
    ]);
    assert_eq!(code, 1, "{body}");
    assert_eq!(
        body["data"]["filesChecked"], 1,
        "should skip .gen.md: {body}"
    );
    assert!(
        body["data"]["grandfatheredViolations"].as_u64().unwrap() >= 1,
        "{body}"
    );
    assert!(body["data"]["changedSinceExpired"].is_null(), "{body}");
    assert_eq!(body["data"]["approval"], "approve-1", "{body}");

    // Fix NewWork so only unchanged Legacy has errors -> passes before --until.
    std::fs::write(
        &doc,
        format!(
            "{header}{legacy}\n## NewWork {{#new-work}}\n\n\
             - Normal flow: completes.\n\
             - Leave/cancel: cancels.\n\
             - Failure: reports error.\n\
             - Timeout/expiry: expires.\n"
        ),
    )
    .unwrap();
    let (code, body) = run_json(&[
        "docs",
        "check",
        doc_str,
        "--changed-since",
        "HEAD~1",
        "--until",
        "2099-01-01T00:00:00Z",
        "--approval-ref",
        "approve-1",
        "--json",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["clean"], true, "{body}");
    assert!(
        body["data"]["grandfatheredViolations"].as_u64().unwrap() >= 1,
        "{body}"
    );

    // Once --until has passed, grandfathered errors are no longer suppressed.
    let (code, body) = run_json(&[
        "docs",
        "check",
        doc_str,
        "--changed-since",
        "HEAD~1",
        "--until",
        "2020-01-01T00:00:00Z",
        "--approval-ref",
        "approve-1",
        "--json",
    ]);
    assert_eq!(code, 1, "{body}");
    assert_eq!(body["data"]["changedSinceExpired"], true, "{body}");
    assert_eq!(body["data"]["grandfatheredViolations"], 0, "{body}");
}
