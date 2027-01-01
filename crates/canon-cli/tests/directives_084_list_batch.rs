//! Integration tests for Canon 0.84.0 batch `canon directives list <id>...` resilience:
//! - Mixed batches containing registered and unregistered ids return `ok: true` with known
//!   directives intact in `data.directives` and unregistered ids reported in `data.notFound`.
//! - When all requested ids are registered, `data.notFound` is omitted.
//! - Human text mode prints `not found: <ids>` alongside the known directives.
//! - Single-id `canon directives get <id>` still strictly refuses unregistered ids with
//!   `DIRECTIVE_NOT_FOUND`.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::{Command, Output};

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

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ROLE", "implementer")
        .env("CANON_ACTOR", "ada")
        .env("CANON_SESSION", "s-directives-batch")
        .output()
        .expect("spawn canon")
}

fn run_json(repo: &Path, args: &[&str]) -> (i32, Value) {
    let mut full = args.to_vec();
    full.push("--json");
    let out = run(repo, &full);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let body: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "expected JSON from {args:?} (exit {code}): {e}\nstdout:\n{stdout}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, body)
}

fn init_repo() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "{body:#}");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "init"]);
    dir
}

#[test]
fn directives_list_batch_reports_unregistered_ids_in_not_found_without_aborting() {
    let repo = init_repo();

    for (id, source_ref) in [("801", "chat:msg-801"), ("802", "chat:msg-802")] {
        let (code, body) = run_json(
            repo.path(),
            &[
                "directives",
                "register",
                "--id",
                id,
                "--source-ref",
                source_ref,
                "--at",
                "2027-01-01T00:00:00Z",
            ],
        );
        assert_eq!(code, 0, "{body:#}");
    }

    // Mixed batch returns registered directives intact and lists unregistered ids in `notFound`.
    let (code, mixed) = run_json(
        repo.path(),
        &["directives", "list", "801", "99999", "802", "99998"],
    );
    assert_eq!(code, 0, "{mixed:#}");
    assert_eq!(mixed["ok"], true, "{mixed:#}");
    let items = mixed["data"]["directives"]
        .as_array()
        .expect("directives array");
    let returned_ids: Vec<&str> = items
        .iter()
        .filter_map(|item| item["directive"].as_str())
        .collect();
    assert_eq!(returned_ids, vec!["801", "802"], "{mixed:#}");
    assert_eq!(items[0]["state"], "open", "{mixed:#}");
    assert_eq!(items[1]["state"], "open", "{mixed:#}");
    assert_eq!(
        mixed["data"]["notFound"],
        json!(["99999", "99998"]),
        "{mixed:#}"
    );

    // Batch with only unregistered ids succeeds with empty `directives` and populated `notFound`.
    let (code, missing_only) = run_json(repo.path(), &["directives", "list", "99999"]);
    assert_eq!(code, 0, "{missing_only:#}");
    assert_eq!(
        missing_only["data"]["directives"],
        json!([]),
        "{missing_only:#}"
    );
    assert_eq!(
        missing_only["data"]["notFound"],
        json!(["99999"]),
        "{missing_only:#}"
    );

    // Batch where all requested ids exist omits `notFound`.
    let (code, all_found) = run_json(repo.path(), &["directives", "list", "801", "802"]);
    assert_eq!(code, 0, "{all_found:#}");
    assert!(all_found["data"].get("notFound").is_none(), "{all_found:#}");

    // Human output prints known directives and `not found: ...` for missing ones.
    let human = run(repo.path(), &["directives", "list", "801", "99999"]);
    assert!(
        human.status.success(),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
    let human_stdout = String::from_utf8_lossy(&human.stdout);
    assert!(human_stdout.contains("801  open"), "{human_stdout}");
    assert!(human_stdout.contains("not found: 99999"), "{human_stdout}");

    // Single-id `directives get` still strictly refuses unregistered ids.
    let (code, missing_get) = run_json(repo.path(), &["directives", "get", "99999"]);
    assert_eq!(code, 2, "{missing_get:#}");
    assert_eq!(
        missing_get["error"]["code"], "DIRECTIVE_NOT_FOUND",
        "{missing_get:#}"
    );
}
