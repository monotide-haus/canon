//! One refusal for each malformed command line (`canon-0-63-atip-check-018`, scenarios `atip.argv.01-02`).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// Runs `canon <args> --json` in `dir`: the exit status and the envelope.
fn canon(dir: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .output()
        .expect("spawn canon");
    let body = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&out.stderr)));
    (out.status.code(), body)
}

/// atip.argv.01 (F1): each malformed command line is refused before anything is read, with the contract's code, reason and
/// field, and no value the caller gave is repeated.
#[test]
fn atip_argv_01_each_malformed_command_line_has_one_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let syntax: [&[&str]; 8] = [
        &["query", "--kind"],
        &["query", "--kind", "change", "--kind", "zqx"],
        &["status", "--json=zqx"],
        &["findings", "create", "--summary", "-zqx"],
        &["status", "-zqx"],
        &["status", "-f=zqx"],
        &["status", "zqx"],
        &["query", "--limit", "-1"],
    ];
    for args in syntax {
        let (exit, body) = canon(dir.path(), args);
        let error = &body["error"];
        assert_eq!(
            (
                exit,
                error["code"].as_str(),
                error["reason"].as_str(),
                error["field"].as_str()
            ),
            (Some(2), Some("INPUT_INVALID"), Some("SYNTAX"), Some("")),
            "{args:?}: {body}"
        );
        assert_eq!(error["hint"]["operation"], "schema", "{args:?}: {body}");
        assert!(!body.to_string().contains("zqx"), "{args:?}: {body}");
    }
    // an option the operation does not take is an unknown argument, a letter as much as a word
    let (exit, body) = canon(dir.path(), &["status", "-z"]);
    let error = &body["error"];
    assert_eq!(
        (exit, error["reason"].as_str(), error["field"].as_str()),
        (Some(2), Some("UNKNOWN_ARGUMENT"), Some("/z")),
        "{body}"
    );
    // it answers ahead of an operand too many, wherever the two stand (ATIP-0033 2.5)
    for args in [
        &["status", "zqx", "--bogus-xyz"][..],
        &["changes", "get", "a", "zqx", "--bogus-xyz"],
    ] {
        let (exit, body) = canon(dir.path(), args);
        let error = &body["error"];
        assert_eq!(
            (exit, error["reason"].as_str(), error["field"].as_str()),
            (Some(2), Some("UNKNOWN_ARGUMENT"), Some("/bogusXyz")),
            "{args:?}: {body}"
        );
    }
    let (exit, body) = canon(dir.path(), &["--zqx"]);
    assert_eq!(
        (exit, body["error"]["code"].as_str()),
        (Some(2), Some("OPERATION_REQUIRED")),
        "{body}"
    );
}

/// atip.argv.02 (F1, failure path): a switch given twice is not malformed: it means what it means once.
#[test]
fn atip_argv_02_a_switch_given_twice_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status()
        .expect("spawn git");
    assert!(git.success());
    let (exit, body) = canon(
        dir.path(),
        &["init", "--no-harness", "--no-policy", "--no-policy"],
    );
    assert_eq!(exit, Some(0), "{body}");
}
