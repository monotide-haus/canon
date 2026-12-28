//! 0.54 `gate.release054.06`: a scenario is retired by deleting its lines from its `.feature` file and running `canon inventory
//! sync`, which records the removal in the ledger (the ledger only ever grows, so the scenario's evidence stays). `canon gate check`
//! is clean either way, and retiring the last failure scenario of a surface fails the gate on that surface.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .arg("--json")
        .current_dir(repo)
        .env("CANON_ROLE", "implementer")
        .env("CANON_ACTOR", "impl054")
        .output()
        .expect("spawn canon")
}

fn body(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = canon(repo, args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {}", body(&out));
    body(&out)
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

const FEATURE: &str = ".canon/specs/kind=feature/area=demo/one.feature";

/// A committed repository whose surface `demo.one` has a happy scenario (`01`), a failure scenario (`02`) and evidence for both.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(
        repo.join("canon.yaml"),
        "storage:\n  mode: local\n  attachments: git\nspecs:\n  roots:\n    - id: root\n      root: .canon/specs\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.join(".canon")).unwrap();
    policy::put(repo, "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "init"]);
    for (id, case) in [("demo.one.01", "happy"), ("demo.one.02", "failure")] {
        ok(
            repo,
            &[
                "scenarios",
                "create",
                "--id",
                id,
                "--title",
                id,
                "--case",
                case,
            ],
        );
    }
    ok(repo, &["inventory", "sync"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "scenarios"]);
    for id in ["demo.one.01", "demo.one.02"] {
        ok(
            repo,
            &[
                "evidence",
                "add",
                "--scenario",
                id,
                "--project",
                "root",
                "--class",
                "test-run",
                "--ref",
                "cargo test",
                "--role",
                "implementer",
                "--promote",
            ],
        );
    }
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "evidence"]);
    ok(repo, &["gate", "check"]);
    dir
}

/// The `.feature` text without the scenario `id`: its provenance comment, tags, title and steps, up to the blank line after it.
fn without_scenario(text: &str, id: &str) -> String {
    let tag = format!("@{id}");
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let at = lines
        .iter()
        .position(|line| line.trim() == tag)
        .unwrap_or_else(|| panic!("{id} is in the feature"));
    let mut start = at;
    while start > 0 && {
        let before = lines[start - 1].trim_start();
        before.starts_with('@') || before.starts_with("# canon:")
    } {
        start -= 1;
    }
    let mut end = at;
    while end < lines.len() && !lines[end].trim().is_empty() {
        end += 1;
    }
    if end < lines.len() {
        end += 1;
    }
    lines[..start].concat() + &lines[end..].concat()
}

fn removed_records(repo: &Path, id: &str) -> usize {
    let mut found = 0;
    let mut stack = vec![repo.join(".canon/ledger")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                if text.contains(id) && text.contains("\"removed\": true")
                    || text.contains(id) && text.contains("\"removed\":true")
                {
                    found += 1;
                }
            }
        }
    }
    found
}

/// gate.release054.06: deleting the lines of a retired scenario and running `canon inventory sync` adds a `removed: true` record to
/// the ledger and leaves its old evidence there; `canon gate check` is clean with or without the sync.
#[test]
fn gate_release054_06_a_retired_scenario_leaves_the_gate_clean_and_its_evidence_in_the_ledger() {
    let dir = repo();
    let repo = dir.path();
    let text = std::fs::read_to_string(repo.join(FEATURE)).unwrap();
    std::fs::write(repo.join(FEATURE), without_scenario(&text, "demo.one.01")).unwrap();
    let evidence_before = removed_evidence_files(repo);

    // Without the sync the gate already reads the scenario as gone.
    ok(repo, &["gate", "check"]);
    assert_eq!(
        removed_records(repo, "demo.one.01"),
        0,
        "nothing is recorded before the sync"
    );

    ok(repo, &["inventory", "sync"]);
    assert_eq!(
        removed_records(repo, "demo.one.01"),
        1,
        "the sync adds one removed record for the retired scenario"
    );
    ok(repo, &["gate", "check"]);
    assert_eq!(
        removed_evidence_files(repo),
        evidence_before,
        "the retired scenario's evidence stays in the ledger"
    );
}

fn removed_evidence_files(repo: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![repo.join(".canon/ledger")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.to_string_lossy().contains("kind=evidence") {
                out.push(path.strip_prefix(repo).unwrap().display().to_string());
            }
        }
    }
    out.sort();
    out
}

/// gate.release054.06 (failure path): retiring the last failure scenario of a surface fails the gate on that surface, named, with or
/// without the sync.
#[test]
fn gate_release054_06_retiring_the_last_failure_scenario_of_a_surface_fails_the_gate() {
    let dir = repo();
    let repo = dir.path();
    let text = std::fs::read_to_string(repo.join(FEATURE)).unwrap();
    std::fs::write(repo.join(FEATURE), without_scenario(&text, "demo.one.02")).unwrap();

    for sync in [false, true] {
        if sync {
            ok(repo, &["inventory", "sync"]);
        }
        let out = canon(repo, &["gate", "check"]);
        let doc = body(&out);
        assert_eq!(out.status.code(), Some(1), "sync {sync}: {doc}");
        assert!(
            doc["data"]["violations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("demo.one"))),
            "sync {sync}: the surface is named: {doc}"
        );
    }
}
