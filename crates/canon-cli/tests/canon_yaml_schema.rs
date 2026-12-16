//! 0.57 (#237): `canon.yaml` is validated against `crates/canon-model/schemas/canon-yaml.schema.json` in the entry gate
//! of every command that needs it, and `canon init-check` reports the same problems as its `schema` section. Against the
//! built binary; machine values only (codes, reasons, exits, the location named).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .env("CANON_ACTOR", "tester")
        .output()
        .expect("spawn canon binary")
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// A git work tree set up by `canon init`.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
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
        assert!(out.status.success(), "git {args:?}");
    }
    let out = run(repo, &["init", "--no-harness"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    dir
}

/// `canon.yaml` of `repo` with `extra` appended.
fn append(repo: &Path, extra: &str) {
    let path = repo.join("canon.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, format!("{text}{extra}")).unwrap();
}

/// `canon status` refused: exit, code, reason, message.
fn refused(repo: &Path) -> (Option<i32>, String, String, String) {
    let out = run(repo, &["status"]);
    let body = json(&out);
    let text = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
    (
        out.status.code(),
        text("code"),
        text("reason"),
        text("message"),
    )
}

/// The `schema` section of `canon init-check`, with its exit.
fn schema_section(repo: &Path) -> (Option<i32>, Value) {
    let out = run(repo, &["init-check"]);
    let body = json(&out);
    let section = body["data"]["sections"]
        .as_array()
        .and_then(|sections| sections.iter().find(|s| s["section"] == "schema"))
        .cloned()
        .unwrap_or_else(|| panic!("no schema section: {body}"));
    (out.status.code(), section)
}

/// format.files.07 (F4, failure path): the `canon.yaml` `canon init` writes, and this repository's, pass; a value the
/// schema does not allow is refused at entry with `CONFIG_INVALID` reason `CANON_YAML`, naming its location.
#[test]
fn format_files_07_a_value_the_schema_does_not_allow_is_refused_at_entry_naming_its_location() {
    let dir = repo();
    let repo = dir.path();
    assert!(run(repo, &["status"]).status.success());
    assert_eq!(schema_section(repo).1["status"], "pass");

    let own =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../canon.yaml")).unwrap();
    let copy = TempDir::new().unwrap();
    std::fs::write(copy.path().join("canon.yaml"), own).unwrap();
    assert_eq!(schema_section(copy.path()).1["status"], "pass");

    let path = repo.join("canon.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    let sometimes = text.replace("  promote: auto\n", "  promote: sometimes\n");
    assert_ne!(sometimes, text, "init writes write.promote: auto");
    std::fs::write(&path, sometimes).unwrap();
    let (code, error, reason, message) = refused(repo);
    assert_eq!(
        (code, error.as_str(), reason.as_str()),
        (Some(2), "CONFIG_INVALID", "CANON_YAML"),
        "{message}"
    );
    assert!(message.contains("/write/promote"), "{message}");
}

/// format.files.08 (F4, failure path): an unknown top-level key is refused naming the known keys, a bad `storage`
/// value with reason `STORAGE`, an unknown key inside `learn:` with reason `CANON_YAML`; `canon init-check` on the
/// same file fails its `schema` section with exit 1.
#[test]
fn format_files_08_unknown_keys_and_bad_values_are_refused_with_the_reason_of_their_section() {
    let dir = repo();
    let repo = dir.path();
    let original = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();

    append(repo, "langauge: ko\n");
    let (code, error, reason, message) = refused(repo);
    assert_eq!(
        (code, error.as_str(), reason.as_str()),
        (Some(2), "CONFIG_INVALID", "CANON_YAML"),
        "{message}"
    );
    assert!(message.contains("langauge"), "{message}");
    assert!(
        message.contains("language"),
        "the known keys are listed: {message}"
    );
    let (exit, section) = schema_section(repo);
    assert_eq!(
        (exit, section["status"].as_str()),
        (Some(1), Some("fail")),
        "{section}"
    );

    let storage = original.replace("mode: local", "mode: cloud");
    assert_ne!(storage, original, "init writes storage.mode: local");
    std::fs::write(repo.join("canon.yaml"), storage).unwrap();
    let (code, error, reason, message) = refused(repo);
    assert_eq!(
        (code, error.as_str(), reason.as_str()),
        (Some(2), "CONFIG_INVALID", "STORAGE"),
        "{message}"
    );
    assert!(message.contains("/storage/mode"), "{message}");

    std::fs::write(repo.join("canon.yaml"), &original).unwrap();
    append(repo, "learn:\n  rooot: .canon/learn\n");
    let (code, error, reason, message) = refused(repo);
    assert_eq!(
        (code, error.as_str(), reason.as_str()),
        (Some(2), "CONFIG_INVALID", "CANON_YAML"),
        "{message}"
    );
    assert!(message.contains("/learn"), "{message}");
}
