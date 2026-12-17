//! 0.50 (`canon-0-50-atip-0-7`): the one break of the release (#170, a non-object batch element is `NOT_OBJECT` at its own index) and the
//! pins of the atip crate and the checker (#169). Against the built binary; machine values only.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::process::Output;

use serde_json::Value;

fn run(input: &str) -> (Output, Value) {
    let dir = tempfile::tempdir().unwrap();
    let out = hermetic::canon()
        .args(["findings", "close", "--json", "--input", input])
        .current_dir(dir.path())
        .output()
        .unwrap();
    let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    });
    (out, body)
}

fn refusal(input: &str) -> (Option<i32>, String, String, Option<String>) {
    let (out, body) = run(input);
    let text = |key: &str| body["error"][key].as_str().map(str::to_string);
    (
        out.status.code(),
        text("code").unwrap_or_default(),
        text("reason").unwrap_or_default(),
        text("field"),
    )
}

#[test]
fn atip_release050_01_a_non_object_batch_element_is_not_object_at_its_own_index() {
    assert_eq!(
        refusal("[{}, 1]"),
        (
            Some(2),
            "INPUT_INVALID".into(),
            "NOT_OBJECT".into(),
            Some("/1".into())
        )
    );
    // A newline-delimited file is a batch too.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("batch.ndjson");
    std::fs::write(&file, "{}\n1\n").unwrap();
    assert_eq!(
        refusal(file.to_str().unwrap()),
        (
            Some(2),
            "INPUT_INVALID".into(),
            "NOT_OBJECT".into(),
            Some("/1".into())
        )
    );
}

#[test]
fn atip_release050_02_a_document_that_is_no_object_keeps_the_root_and_an_empty_batch_is_empty() {
    // A file that holds a bare number is no object.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("number.json");
    std::fs::write(&file, "1").unwrap();
    assert_eq!(
        refusal(file.to_str().unwrap()),
        (
            Some(2),
            "INPUT_INVALID".into(),
            "NOT_OBJECT".into(),
            Some(String::new())
        )
    );
    assert_eq!(
        refusal("[1, 2]"),
        (
            Some(2),
            "INPUT_INVALID".into(),
            "NOT_OBJECT".into(),
            Some("/0".into())
        )
    );
    let (code, error, reason, _) = refusal("[]");
    assert_eq!(
        (code, error.as_str(), reason.as_str()),
        (Some(2), "INPUT_INVALID", "EMPTY")
    );
}

fn repo_file(path: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path),
    )
    .unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The version `name` is locked at in `Cargo.lock`.
fn locked(name: &str) -> String {
    let lock = repo_file("Cargo.lock");
    let at = lock
        .find(&format!("name = \"{name}\"\n"))
        .unwrap_or_else(|| panic!("{name} is not in Cargo.lock"));
    lock[at..]
        .lines()
        .nth(1)
        .and_then(|line| line.strip_prefix("version = \""))
        .and_then(|line| line.strip_suffix('"'))
        .expect("a version line")
        .to_string()
}

#[test]
fn atip_release050_04_every_place_that_names_the_checker_or_the_crate_names_the_same_version() {
    let crate_version = locked("atip");
    assert!(
        repo_file("Cargo.toml").contains(&format!("\natip = \"{crate_version}\"\n")),
        "Cargo.toml and Cargo.lock name different atip versions"
    );
    let manifest: Value =
        serde_json::from_str(&repo_file("tools/atip-check/package.json")).unwrap();
    let checker = manifest["dependencies"]["@monotide/atip-check"]
        .as_str()
        .expect("the checker is pinned in package.json")
        .to_string();
    assert!(
        checker.chars().all(|c| c.is_ascii_digit() || c == '.'),
        "an exact version, not a range: {checker}"
    );
    let lock = repo_file("tools/atip-check/bun.lock");
    assert!(
        lock.contains(&format!("\"@monotide/atip-check\": \"{checker}\"")),
        "bun.lock pins another checker than package.json"
    );
    assert!(
        lock.contains(&format!("@monotide/atip-check@{checker}\"")),
        "bun.lock resolves another checker than package.json"
    );
    assert!(
        repo_file(".github/workflows/test.yml")
            .contains(&format!("@monotide/atip-check {checker}")),
        "test.yml names another checker"
    );
}
