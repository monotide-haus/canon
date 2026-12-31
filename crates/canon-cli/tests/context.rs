//! Integration test for `canon context [--repo][--json]` (S12
//! `context-authoring-surface`), invoking the actually-built `canon`
//! binary — never `canon_cli::context`'s library functions in-process,
//! same discipline as `fmt_check.rs`/`tier_age.rs`/`query.rs`.
//!
//! Byte-stability, JSON/outline agreement, and the same-registry proof are
//! covered as library-level unit tests in `src/context.rs` (they need no
//! subprocess); this file covers invariant 1 (capability query, not
//! validation) specifically, which needs the real binary boundary — `canon
//! context`'s exit code, spawned as its own process, against a corpus a
//! sibling `canon fmt --check` run (also spawned) proves has real
//! violations.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
use std::path::{Path, PathBuf};
use std::process::Output;

/// The exact corpus `fmt_check.rs`'s own
/// `fmt_check_exits_nonzero_and_lists_audited_gap_categories` test proves
/// fails `canon fmt --check` (40 violations across 8 failure classes) —
/// reused here rather than a second fixture, so this test's "the corpus has
/// real diagnostics" premise is never just asserted, it is the same corpus
/// already exercised by that test.
fn violating_corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../canon-fmt/fixtures/consumer-corpus/pre/spec")
}

fn run_canon(args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .output()
        .expect("spawn canon binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Invariant 1 (capability query, not validation): `canon context` exits 0
/// and emits a full surface (every one of the thirteen registered kinds,
/// every enum domain, every join key) even though the SAME corpus fails
/// `canon fmt --check` with real violations.
#[test]
fn context_exits_zero_with_a_full_surface_even_when_the_corpus_fails_fmt_check() {
    let corpus = violating_corpus();

    let fmt_output = run_canon(&["fmt", "--check", &corpus.to_string_lossy()]);
    assert!(
        !fmt_output.status.success(),
        "sanity check: this corpus must still fail `canon fmt --check`"
    );

    let context_output = run_canon(&["context", "--repo", &corpus.to_string_lossy()]);
    assert!(
        context_output.status.success(),
        "canon context must exit 0 regardless of corpus diagnostics; stderr: {}",
        String::from_utf8_lossy(&context_output.stderr)
    );

    let text = stdout(&context_output);
    assert!(
        text.contains("\n\ncapabilityVersion:"),
        "expected the outline body to lead with capabilityVersion: after the header:\n{text}"
    );
    assert!(
        text.contains("kinds ("),
        "expected the record kinds regardless of corpus violations:\n{text}"
    );
    assert!(
        text.contains("enums ("),
        "expected the enums section present:\n{text}"
    );
    assert!(
        text.contains("joinKeys ("),
        "expected the joinKeys section present:\n{text}"
    );
    assert!(
        text.contains("cel:"),
        "expected the S13 CEL binding section present in the default outline:\n{text}"
    );

    let json_output = run_canon(&["context", "--repo", &corpus.to_string_lossy(), "--json"]);
    assert!(
        json_output.status.success(),
        "canon context --json must also exit 0 against a violating corpus"
    );
    let json: serde_json::Value =
        serde_json::from_slice(&json_output.stdout).expect("--json output must parse as JSON");
    let json = json["data"].clone();
    assert!(
        json["kinds"]
            .as_object()
            .is_some_and(|kinds| !kinds.is_empty()),
        "JSON surface must list the kinds"
    );
    assert!(
        json["cel"].as_object().is_some_and(|cel| !cel.is_empty()),
        "JSON surface must carry a per-kind cel section"
    );
    let task_cel = &json["cel"]["task"];
    assert!(
        task_cel["fields"]
            .as_object()
            .is_some_and(|f| !f.is_empty()),
        "cel.task.fields must be non-empty: {json}"
    );
    assert!(
        task_cel["functions"]
            .as_array()
            .is_some_and(|f| !f.is_empty()),
        "cel.task.functions must be non-empty: {json}"
    );
}

/// `--repo` defaults to `.` — a bare `canon context` from a directory with
/// no `canon.yaml`/`.canon/policy.yaml` at all still resolves and exits 0
/// (policy degrades to documented defaults, matching the library-level
/// `resolve_surface_never_fails_on_a_repo_with_no_canon_state_at_all` test).
#[test]
fn context_with_no_repo_flag_defaults_to_cwd_and_still_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let output = hermetic::canon()
        .arg("context")
        .current_dir(dir.path())
        .output()
        .expect("spawn canon binary");
    assert!(
        output.status.success(),
        "canon context with no --repo must default to `.` and still exit 0"
    );
    assert!(stdout(&output).contains("kinds ("));
}

/// D7/task 1.4: `canon context` invoked from a SUBDIRECTORY of a fixture
/// repo — no `--repo` flag, so clap's `.` default applies — resolves the
/// nearest ANCESTOR `canon.yaml` as the project root, matching `canon
/// fmt`/`canon gate`'s own root convention, and surfaces THAT root's real
/// `.canon/policy.yaml` (`trust_required: p1: human`), never a
/// subdirectory-relative default (the "no canon state at all" degraded
/// policy `context_with_no_repo_flag_defaults_to_cwd_and_still_exits_zero`
/// exercises above).
#[test]
fn context_from_a_subdirectory_resolves_the_ancestor_repo_root_policy() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(
        repo.path().join("canon.yaml"),
        "tiers:\n  local: { backend: git, root: .canon/ledger }\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.path().join(".canon")).unwrap();
    std::fs::write(
        repo.path().join(".canon/policy.yaml"),
        "trust_required:\n  p1: human\n",
    )
    .unwrap();

    let subdir = repo.path().join("nested").join("deep");
    std::fs::create_dir_all(&subdir).unwrap();

    let output = hermetic::canon()
        .args(["context", "--json"])
        .current_dir(&subdir)
        .output()
        .expect("spawn canon binary");
    assert!(
        output.status.success(),
        "canon context from a subdirectory must still exit 0; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("--json output must parse as JSON");
    let json = json["data"].clone();
    assert_eq!(
        json["policy"]["clean"].as_bool(),
        Some(true),
        "the repo root's own policy.yaml must load cleanly (walk-up found it), not degrade to defaults:\n{json}"
    );
    assert_eq!(
        json["policy"]["trust_required"]["p1"]["value"],
        serde_json::json!("human"),
        "the repo ROOT's trust_required.p1 must surface from the subdirectory invocation:\n{json}"
    );
}

/// 0.14 D7: the outline opens with a pointer to `canon status` and a blank
/// line, then the unchanged body; `--json` gains no field.
#[test]
fn context_outline_opens_with_a_status_pointer_and_leaves_json_unchanged() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(
        repo.path().join("canon.yaml"),
        "tiers:\n  local: { backend: git, root: .canon/ledger }\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.path().join(".canon")).unwrap();
    policy::put(
        repo.path(),
        "lint:\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    evidence-divergent: { level: error, options: { scope: all } }\n",
    );
    let path = repo.path().to_string_lossy().into_owned();

    let text = stdout(&run_canon(&["context", "--repo", &path]));
    assert!(
        text.lines()
            .next()
            .is_some_and(|line| line.starts_with("status: ") && line.contains("`canon status`")),
        "an enforcing policy gets the pointer alone:\n{text}"
    );
    assert!(
        text.contains("\n\ncapabilityVersion: 7\n"),
        "the pointer is followed by a blank line and the body:\n{text}"
    );

    let json: serde_json::Value =
        serde_json::from_slice(&run_canon(&["context", "--repo", &path, "--json"]).stdout).unwrap();
    let mut keys: Vec<&str> = json["data"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "capabilityVersion",
            "cel",
            "commands",
            "enums",
            "families",
            "joinKeys",
            "kinds",
            "policy",
            "review",
            "vocab"
        ],
        "the header adds nothing to JSON"
    );
    assert_eq!(json["data"]["capabilityVersion"], 7);
}

/// 0.14 D7: with no policy file, the header's second line says the gate
/// enforces nothing here, before the schema.
#[test]
fn context_header_warns_when_no_policy_enforces_coverage() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(
        repo.path().join("canon.yaml"),
        "tiers:\n  local: { backend: git, root: .canon/ledger }\n",
    )
    .unwrap();
    let text = stdout(&run_canon(&[
        "context",
        "--repo",
        &repo.path().to_string_lossy(),
    ]));
    let header: Vec<&str> = text.lines().take(4).collect();
    assert!(
        header[0].starts_with("status: ") && header[0].contains("`canon status`"),
        "{text}"
    );
    assert!(
        header[1].starts_with("warning: ")
            && header[1].contains(".canon/policy.yaml")
            && header[1].contains("`canon gate check`"),
        "{text}"
    );
    assert_eq!(header[2..], ["", "capabilityVersion: 7"], "{text}");
}
