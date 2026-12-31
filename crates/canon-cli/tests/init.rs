//! Integration tests for `canon init [--repo <dir>]` + `canon init
//! --check-config [--repo <dir>]` (s19 `canon-init-scaffold` spec) —
//! invokes the actually-built `canon` binary (`env!("CARGO_BIN_EXE_canon")`),
//! zero network, no credentials.
//!
//! Covers every scenario spec.md names: a fresh repo's `init` writes a
//! working skeleton plus the 0.14 starter policy, AGENTS.md block and
//! commented plans examples (0.17 D2: no plans
//! source); a rerun keeps `canon.yaml`/`policy.yaml` and refreshes only
//! the AGENTS.md block (refusing when `--no-agents-md` leaves nothing to
//! do);
//! `init` immediately followed by `inventory sync` (with one added
//! `.feature` file) succeeds with zero further edits; `init` immediately
//! followed by `ingest plans` exits `0` as a clean no-op; `check-config`
//! on the fresh skeleton reports all sections PASS; `check-config` on a
//! missing file fails loud; `check-config` surfaces one malformed
//! section while still reporting the other two PASS; `check-config`
//! treats an absent `plans:` key as "not configured", not FAIL.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

fn run_canon(args: &[&str], cwd: &Path) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn canon binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write(dir: &Path, rel: &str, content: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

// ── canon init scaffolds a working config, refuses to overwrite ──

#[test]
fn init_scaffolds_a_working_config_in_a_fresh_repo() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert!(out.status.success(), "canon init failed: {}", stderr(&out));
    assert!(
        stdout(&out).contains("canon skills-install"),
        "init must name the skills install next step: {}",
        stdout(&out)
    );

    let text = std::fs::read_to_string(dir.path().join("canon.yaml")).unwrap();
    assert!(
        text.contains("storage:\n  mode: local\n  attachments: git\n"),
        "{text}"
    );
    for old in ["tiers:", "routing:", "aging:", "artifact_store:"] {
        assert!(
            !text.lines().any(|line| line.starts_with(old)),
            "the removed key `{old}` is not written: {text}"
        );
    }
    assert!(text.contains("specs:"), "{text}");
    assert!(text.contains("root: .canon/specs"), "{text}");
    assert!(text.contains("plans:\n"), "{text}");
    assert!(
        text.contains("  sources: []\n"),
        "init configures no plans source: {text}"
    );
    assert!(
        text.contains("  #   - dialect: superpowers") && text.contains(".canon/changes/<slug>/"),
        "the plans block shows commented external examples and names canon's own changes dir: {text}"
    );

    let policy = std::fs::read_to_string(dir.path().join(".canon/policy.yaml")).unwrap();
    for line in [
        "lint:",
        "evidence-missing: { level: error, options: { scope: all } }",
        "case-missing: { level: error, options: { cases: [failure] } }",
        "review-missing: error",
    ] {
        assert!(
            policy.contains(line),
            "starter policy is missing `{line}`: {policy}"
        );
    }

    let agents = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("<!-- canon:begin -->\n") && agents.ends_with("<!-- canon:end -->\n"),
        "{agents}"
    );
    assert!(
        agents.contains("canon status"),
        "the block must point at `canon status`: {agents}"
    );

    let gitignore = std::fs::read_to_string(dir.path().join(".gitignore")).unwrap();
    assert!(
        gitignore
            .lines()
            .any(|line| line.trim() == ".canon/progress.db*"),
        "expected the progress store's db+WAL+SHM glob in .gitignore: {gitignore}"
    );
}

#[test]
fn init_rerun_keeps_canon_yaml_and_policy_and_refreshes_only_the_agents_md_block() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "canon.yaml",
        "# a hand-authored config\nstorage:\n  mode: local\n",
    );
    write(
        dir.path(),
        ".canon/policy.yaml",
        "# hand-written\ntrust_required:\n  test-run: agent\n",
    );
    write(
        dir.path(),
        "AGENTS.md",
        "# Rules\n\n<!-- canon:begin -->\nold block\n<!-- canon:end -->\n\nTrailing text.\n",
    );
    let canon_yaml = std::fs::read(dir.path().join("canon.yaml")).unwrap();
    let policy = std::fs::read(dir.path().join(".canon/policy.yaml")).unwrap();

    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert!(
        out.status.success(),
        "a rerun refreshes the AGENTS.md block: {}",
        stderr(&out)
    );
    assert_eq!(
        std::fs::read(dir.path().join("canon.yaml")).unwrap(),
        canon_yaml,
        "canon.yaml must be byte-identical"
    );
    assert_eq!(
        std::fs::read(dir.path().join(".canon/policy.yaml")).unwrap(),
        policy,
        "policy.yaml must be byte-identical"
    );

    let agents = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("# Rules\n\n<!-- canon:begin -->\n"),
        "bytes before the block must be kept: {agents}"
    );
    assert!(
        agents.ends_with("<!-- canon:end -->\n\nTrailing text.\n"),
        "bytes after the block must be kept: {agents}"
    );
    assert!(!agents.contains("old block"), "{agents}");

    let again = run_canon(&["init", "--repo", "."], dir.path());
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        agents,
        "a second rerun must be byte-identical"
    );
}

#[test]
fn init_rerun_with_no_agents_md_leaves_an_existing_canon_yaml_alone_and_reports_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "canon.yaml",
        "# a hand-authored config\nstorage:\n  mode: local\n",
    );
    write(dir.path(), ".gitignore", CANON_GITIGNORE);
    let before = std::fs::read(dir.path().join("canon.yaml")).unwrap();

    let out = run_canon(&["init", "--repo", ".", "--no-agents-md"], dir.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "with nothing to refresh, a rerun is a no-op: {}",
        stderr(&out)
    );
    let json = run_canon(
        &["init", "--repo", ".", "--no-agents-md", "--json"],
        dir.path(),
    );
    let body: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(body["data"]["unchanged"], true, "{body}");
    assert_eq!(
        std::fs::read(dir.path().join("canon.yaml")).unwrap(),
        before,
        "the existing file's bytes must be byte-identical before and after the rerun"
    );
    assert!(!dir.path().join("AGENTS.md").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".gitignore")).unwrap(),
        CANON_GITIGNORE
    );
}

/// Every canon `.gitignore` line, as a repo set up by `canon init` 0.17+ has them.
const CANON_GITIGNORE: &str = ".canon/progress.db*\n.canon/audit/\n.canon/ledger/kind=scenario/\n.canon/archive/kind=scenario/\n.canon/scenario-index.lock\n.canon/artifact-store.lock\n.canon/repo-write.lock\n.canon/dashboard-snapshot/\n.canon/learn/\n.canon/migrate-backup/\n.canon/migrate/\n.canon/index/\n.canon/works.db*\n";

/// authoring.init.97 (#35): `canon init` re-run on a repo an older canon
/// set up adds the canon `.gitignore` lines it lacks, each once, and keeps
/// the rest of the file and `canon.yaml` byte-identical; with
/// `--no-agents-md` that is all it does, and a second run with nothing
/// missing is the old overwrite refusal.
#[test]
fn authoring_init_97_a_rerun_adds_the_missing_canon_gitignore_lines() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "canon.yaml",
        "# a 0.15 config\nstorage:\n  mode: local\n",
    );
    write(dir.path(), ".gitignore", "target/\n.canon/progress.db*");
    let canon_yaml = std::fs::read(dir.path().join("canon.yaml")).unwrap();

    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let gitignore = std::fs::read_to_string(dir.path().join(".gitignore")).unwrap();
    assert!(
        gitignore.starts_with("target/\n.canon/progress.db*\n"),
        "the existing lines are kept: {gitignore}"
    );
    for line in CANON_GITIGNORE.lines() {
        assert_eq!(
            gitignore.lines().filter(|have| have.trim() == line).count(),
            1,
            "{line} once: {gitignore}"
        );
    }
    assert_eq!(
        std::fs::read(dir.path().join("canon.yaml")).unwrap(),
        canon_yaml
    );

    let other = tempfile::tempdir().unwrap();
    write(
        other.path(),
        "canon.yaml",
        "# a 0.15 config\nstorage:\n  mode: local\n",
    );
    let out = run_canon(&["init", "--repo", ".", "--no-agents-md"], other.path());
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!other.path().join("AGENTS.md").exists());
    assert_eq!(
        std::fs::read_to_string(other.path().join(".gitignore"))
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        CANON_GITIGNORE.lines().collect::<Vec<_>>()
    );
    let again = run_canon(&["init", "--repo", ".", "--no-agents-md"], other.path());
    assert_eq!(
        again.status.code(),
        Some(0),
        "nothing left to refresh is a no-op: {}",
        stdout(&again)
    );
}

#[test]
fn init_appends_the_block_to_an_existing_agents_md_without_touching_its_text() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "AGENTS.md",
        "# House rules\n\nRun the formatter.",
    );
    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let agents = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("# House rules\n\nRun the formatter.\n\n<!-- canon:begin -->\n"),
        "{agents}"
    );
    assert!(agents.ends_with("<!-- canon:end -->\n"), "{agents}");
}

/// The block an earlier canon wrote: no blank line after the opening marker, which every Markdown formatter puts back.
fn old_block(block: &str) -> String {
    block.replacen("<!-- canon:begin -->\n\n", "<!-- canon:begin -->\n", 1)
}

/// Prettier 3.10.3 and oxfmt 0.85.0, with their defaults, leave the block as `init` writes it: the one line they add to the
/// block of an earlier canon is the blank line after the opening marker.
#[test]
fn authoring_init_105_the_block_init_writes_is_as_markdown_formatters_leave_it() {
    let pointer = "remote:\n  url: https://canon.example.test\n  repository: acme/app\n";
    for settings in [None, Some(pointer)] {
        let dir = tempfile::tempdir().unwrap();
        if let Some(settings) = settings {
            write(dir.path(), "canon.yaml", settings);
        }
        let init = || {
            let out = run_canon(&["init", "--repo", ".", "--no-harness"], dir.path());
            assert!(out.status.success(), "{}", stderr(&out));
            std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap()
        };
        let written = init();
        assert_eq!(
            written.contains(canon_cli::guide::on_a_server()),
            settings.is_some(),
            "{written}"
        );
        assert!(
            written.starts_with("<!-- canon:begin -->\n\n## Canon\n"),
            "{written}"
        );
        assert_eq!(init(), written);

        let old = old_block(&written);
        assert_ne!(old, written);
        write(dir.path(), "AGENTS.md", &old);
        assert_eq!(init(), written, "an old block is written again");
        // what a formatter made of the old block is the block of today: nothing is written over it
        assert_eq!(init(), written);
    }
}

/// What a checkout keeps under `.canon/` after its records went to a server, one of each: git ignored it when the pointer
/// deleted the rest.
const LEFTOVERS: [(&str, &str); 6] = [
    (
        ".canon/ledger/kind=change/add-login__0123456789ab.json",
        "{}",
    ), // named by canon 0.29
    (".canon/changes/add-login/approval-relay.json", "{}"), // before format 0.58
    (
        ".canon/ledger/kind=evidence/root_a.b.01_a068eeaa.json",
        "{}",
    ), // one file for each record, before 0.63.1
    (
        canon_model::paths::LEGACY_PROGRESS_DB,
        "a progress database of canon 0.50",
    ),
    (".canon/progress.db", "what is left of a progress database"),
    (".canon/format", "9999.0"),
];

const LOCAL_COMMANDS: [&[&str]; 3] = [
    &["init", "--no-harness"],
    &["skills-check"],
    &["init-check"],
];

#[test]
fn authoring_init_107_what_an_old_checkout_left_stops_no_command_once_the_records_are_on_a_server()
{
    for (path, text) in LEFTOVERS {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "canon.yaml",
            "remote:\n  url: https://canon.example.test\n  repository: acme/app\n",
        );
        write(dir.path(), path, text);
        for command in LOCAL_COMMANDS {
            let out = run_canon(command, dir.path());
            assert!(
                out.status.success(),
                "{command:?} over {path}: {}{}",
                stdout(&out),
                stderr(&out)
            );
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join(path)).unwrap(),
            text,
            "{path} is left as it was"
        );
    }
}

#[test]
fn authoring_init_108_a_checkout_that_holds_its_records_is_still_told_to_migrate() {
    for (path, text) in &LEFTOVERS[1..3] {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "canon.yaml", "storage:\n  mode: local\n");
        write(dir.path(), path, text);
        for server in [None, Some("https://canon.example.test")] {
            let mut canon = hermetic::canon();
            canon
                .args(["init", "--no-harness", "--json"])
                .current_dir(dir.path());
            if let Some(server) = server {
                canon
                    .env("CANON_SERVER", server)
                    .env("CANON_REPOSITORY", "acme/app");
            }
            let out = canon.output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{path}: {}", stdout(&out));
            let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(answer["error"]["code"], "MIGRATION_REQUIRED", "{answer}");
        }
        assert!(!dir.path().join("AGENTS.md").exists(), "nothing is written");
    }
}

#[test]
fn authoring_init_106_rewriting_an_old_block_leaves_every_byte_outside_it() {
    let dir = tempfile::tempdir().unwrap();
    let before = "# Rules\n\n*  kept   as it is\n\n";
    let after = "\n## After\ntrailing  spaces  \n\n\n";
    let block = canon_cli::init::AGENTS_BLOCK;
    let existing = format!("{before}{}{after}", old_block(block));
    write(dir.path(), "AGENTS.md", &existing);
    let out = run_canon(&["init", "--repo", ".", "--no-harness"], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        format!("{before}{block}{after}")
    );
}

#[test]
fn init_refuses_an_agents_md_with_an_unclosed_canon_block_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "AGENTS.md",
        "<!-- canon:begin -->\nno end marker\n",
    );
    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    assert!(
        stderr(&out).contains("<!-- canon:end -->"),
        "{}",
        stderr(&out)
    );
    assert!(
        !dir.path().join("canon.yaml").exists(),
        "a refused init writes nothing"
    );
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["AGENTS.md"],
        "no other file or directory exists after the refusal"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        "<!-- canon:begin -->\nno end marker\n"
    );
}

#[test]
fn init_refuses_a_duplicate_begin_marker_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let agents = "<!-- canon:begin -->\nfirst\n<!-- canon:begin -->\nsecond\n<!-- canon:end -->\n";
    write(dir.path(), "AGENTS.md", agents);
    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    assert!(
        !dir.path().join("canon.yaml").exists(),
        "a refused init writes nothing"
    );
    assert!(
        !dir.path().join(".canon").exists(),
        "a refused init writes nothing"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        agents
    );

    // The same refusal on a rerun leaves the existing canon.yaml alone too.
    write(dir.path(), "canon.yaml", "# hand-authored\n");
    let rerun = run_canon(&["init", "--repo", "."], dir.path());
    assert_eq!(rerun.status.code(), Some(2), "{}", stdout(&rerun));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        agents
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("canon.yaml")).unwrap(),
        "# hand-authored\n"
    );
}

#[test]
fn init_treats_markers_inside_a_code_fence_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let agents = "# Docs\n\nCanon owns this block:\n\n```md\n<!-- canon:begin -->\nexample\n<!-- canon:end -->\n```\n";
    write(dir.path(), "AGENTS.md", agents);
    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let merged = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(
        merged.starts_with(&format!("{agents}\n<!-- canon:begin -->\n")),
        "the fenced sample must be kept and the block appended: {merged}"
    );
    assert!(merged.ends_with("<!-- canon:end -->\n"), "{merged}");

    let rerun = run_canon(&["init", "--repo", "."], dir.path());
    assert!(rerun.status.success(), "{}", stderr(&rerun));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        merged
    );
}

#[test]
fn init_no_agents_md_and_no_policy_skip_those_files() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(
        &["init", "--repo", ".", "--no-agents-md", "--no-policy"],
        dir.path(),
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(dir.path().join("canon.yaml").is_file());
    assert!(!dir.path().join("AGENTS.md").exists());
    assert!(!dir.path().join(".canon/policy.yaml").exists());
}

#[test]
fn init_keeps_an_existing_policy_yaml_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        ".canon/policy.yaml",
        "trust_required:\n  test-run: agent\n",
    );
    let out = run_canon(&["init", "--repo", "."], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".canon/policy.yaml")).unwrap(),
        "trust_required:\n  test-run: agent\n"
    );
}

/// The starter policy is live: on a fresh init the gate has nothing to
/// examine (`unverifiable`, never clean) and is red on an unevidenced
/// scenario, with no advisory that coverage is off.
#[test]
fn init_starter_policy_makes_the_gate_report_an_unevidenced_scenario() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run_canon(&["init", "--repo", "."], dir.path())
            .status
            .success()
    );
    let empty = run_canon(&["gate", "check"], dir.path());
    assert_eq!(
        empty.status.code(),
        Some(1),
        "{}{}",
        stdout(&empty),
        stderr(&empty)
    );
    approve_policy(dir.path());

    let scenario = run_canon(
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.01",
            "--title",
            "An out-of-stock item is refused",
            "--case",
            "failure",
        ],
        dir.path(),
    );
    assert!(scenario.status.success(), "{}", stderr(&scenario));
    assert!(
        run_canon(&["inventory", "sync"], dir.path())
            .status
            .success()
    );
    let red = run_canon(&["gate", "check"], dir.path());
    assert_eq!(red.status.code(), Some(1), "{}", stdout(&red));
    assert!(stdout(&red).contains("cart.add.01"), "{}", stdout(&red));
}

// ── starter policy levels (0.16 D3) ──

/// A rule judges what is written after a person approved it (0.73).
fn approve_policy(dir: &Path) {
    let out = run_canon(&["policy", "approve", "--approver", "owner"], dir);
    assert!(out.status.success(), "{}", stderr(&out));
}

fn status_level(dir: &Path) -> serde_json::Value {
    let out = run_canon(&["status", "--json"], dir);
    assert!(out.status.success(), "{}", stderr(&out));
    let report: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    report["data"]["policy"]["level"].clone()
}

/// The policy's keys, comments dropped.
fn policy_keys(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(".canon/policy.yaml"))
        .unwrap()
        .lines()
        .filter(|line| !line.trim_start().starts_with('#') && !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// authoring.init.30: the default level is strict, whose rules the starter writes
/// under a level line.
#[test]
fn authoring_init_30_default_init_writes_the_strict_starter_under_a_level_line() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init"], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let policy = std::fs::read_to_string(dir.path().join(".canon/policy.yaml")).unwrap();
    assert!(
        policy.starts_with("# canon policy level: strict\n"),
        "{policy}"
    );
    assert_eq!(
        policy_keys(dir.path()),
        [
            "lint:",
            "  rules:",
            "    evidence-missing: { level: error, options: { scope: all } }",
            "    evidence-divergent: { level: error, options: { scope: all } }",
            "    review-rounds: { level: error, options: { max_rounds: 3 } }",
            "    case-missing: { level: error, options: { cases: [failure] } }",
            "    review-missing: error",
            "    open-blocker: error",
            "    blocker-unverified: error"
        ]
    );
    assert_eq!(status_level(dir.path()), "strict");
    let human = stdout(&run_canon(&["status"], dir.path()));
    assert!(human.contains("\n  level: strict\n"), "{human}");

    let explicit = tempfile::tempdir().unwrap();
    assert!(
        run_canon(&["init", "--policy", "strict"], explicit.path())
            .status
            .success()
    );
    assert_eq!(
        std::fs::read_to_string(explicit.path().join(".canon/policy.yaml")).unwrap(),
        policy,
        "--policy strict is the default"
    );
}

/// authoring.init.31
#[test]
fn authoring_init_31_light_starter_requires_evidence_only() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init", "--policy", "light"], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let policy = std::fs::read_to_string(dir.path().join(".canon/policy.yaml")).unwrap();
    assert!(
        policy.starts_with("# canon policy level: light\n"),
        "{policy}"
    );
    assert_eq!(
        policy_keys(dir.path()),
        [
            "lint:",
            "  rules:",
            "    evidence-missing: { level: error, options: { scope: all } }",
            "    evidence-divergent: { level: error, options: { scope: all } }",
            "    review-rounds: { level: error, options: { max_rounds: 3 } }"
        ]
    );
    for line in [
        "    # case-missing: { level: error, options: { cases: [failure] } }",
        "    # review-missing: error",
        "canon policy approve --approver <who>",
    ] {
        assert!(
            policy.contains(line),
            "the light starter is missing `{line}`: {policy}"
        );
    }
    approve_policy(dir.path());

    let scenario = run_canon(
        &[
            "scenarios",
            "create",
            "--id",
            "cart.add.01",
            "--title",
            "An item is added",
            "--case",
            "happy",
        ],
        dir.path(),
    );
    assert!(scenario.status.success(), "{}", stderr(&scenario));
    assert!(
        run_canon(&["inventory", "sync"], dir.path())
            .status
            .success()
    );
    let gate = stdout(&run_canon(&["gate", "check"], dir.path()));
    assert!(gate.contains("cart.add.01"), "{gate}");
    assert!(
        !gate.contains("@case:failure"),
        "light asks no surface for a failure case: {gate}"
    );

    assert_eq!(status_level(dir.path()), "light");
    let human = stdout(&run_canon(&["status"], dir.path()));
    assert!(human.contains("\n  level: light"), "{human}");
}

/// authoring.init.32
#[test]
fn authoring_init_32_standard_starter_adds_a_failure_case() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init", "--policy", "standard"], dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let policy = std::fs::read_to_string(dir.path().join(".canon/policy.yaml")).unwrap();
    assert!(
        policy.starts_with("# canon policy level: standard\n"),
        "{policy}"
    );
    assert_eq!(
        policy_keys(dir.path()),
        [
            "lint:",
            "  rules:",
            "    evidence-missing: { level: error, options: { scope: all } }",
            "    evidence-divergent: { level: error, options: { scope: all } }",
            "    review-rounds: { level: error, options: { max_rounds: 3 } }",
            "    case-missing: { level: error, options: { cases: [failure] } }"
        ]
    );
    for line in ["    # strict:\n", "    # review-missing: error\n"] {
        assert!(
            policy.contains(line),
            "the standard starter must say how to raise it to strict and that a human approves the edit; missing {line:?}: {policy}"
        );
    }

    assert_eq!(status_level(dir.path()), "standard");
    let human = stdout(&run_canon(&["status"], dir.path()));
    assert!(human.contains("\n  level: standard"), "{human}");
}

/// authoring.init.33
#[test]
fn authoring_init_33_an_unknown_policy_level_is_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init", "--policy", "extreme"], dir.path());
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("light, standard, strict"),
        "{}",
        stderr(&out)
    );
    assert!(!dir.path().join("canon.yaml").exists());
    assert!(!dir.path().join(".canon").exists());
}

/// authoring.init.34
#[test]
fn authoring_init_34_a_policy_level_with_no_policy_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init", "--policy", "light", "--no-policy"], dir.path());
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("field: /noPolicy"),
        "{}",
        stderr(&out)
    );
    assert!(!dir.path().join("canon.yaml").exists());
    assert!(!dir.path().join(".canon").exists());
}

// ── the scaffolded config resolves cleanly through every existing loader ──

#[test]
fn init_then_inventory_sync_succeeds_with_zero_further_edits() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run_canon(&["init", "--repo", "."], dir.path())
            .status
            .success()
    );

    let prov = "  # canon: {\"schema\":1,\"at\":\"2026-07-10T00:00:00Z\",\"actor\":{\"agent_id\":\"a-human\"}}";
    let feature_text = format!(
        "Feature: world hotdeal\n{prov}\n\n  @world.hotdeal.01\n  Scenario: Apply a hotdeal coupon\n{prov}\n    Given a step\n"
    );
    write(
        dir.path(),
        ".canon/specs/kind=feature/area=world/hotdeal.feature",
        &feature_text,
    );

    let out = run_canon(&["inventory", "sync", "--repo", "."], dir.path());
    assert!(
        out.status.success(),
        "canon inventory sync must succeed against a freshly-init'd repo with zero further config edits: {}",
        stderr(&out)
    );
}

#[test]
fn init_then_ingest_plans_exits_0_as_a_clean_no_op() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run_canon(&["init", "--repo", "."], dir.path())
            .status
            .success()
    );
    // Top-level dirs no plan source may mistake for changes.
    write(dir.path(), "specs/README.md", "specs\n");
    write(dir.path(), "src/main.rs", "fn main() {}\n");

    let out = run_canon(&["ingest-plans", "--repo", ".", "--json"], dir.path());
    assert!(
        out.status.success(),
        "canon ingest-plans right after init must be a clean no-op: {}",
        stderr(&out)
    );
    let body: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let payload = &body["data"];
    assert_eq!(body["meta"]["operation"], "ingest-plans", "{body}");
    assert_eq!(
        payload["unchanged"], true,
        "a clean no-op says so in data, and names no next step: {body}"
    );
    assert!(body["meta"].get("next").is_none(), "{body}");
    assert_eq!(
        payload["sources"].as_array().map(Vec::len),
        Some(0),
        "no external source and no .canon/changes yet: {payload}"
    );
    assert_eq!(payload["changesPersisted"], 0, "{payload}");
}

// ── canon init --check-config ──

#[test]
fn check_config_on_the_freshly_scaffolded_config_reports_all_sections_pass() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run_canon(&["init", "--repo", "."], dir.path())
            .status
            .success()
    );

    let out = run_canon(&["init-check", "--repo", "."], dir.path());
    assert!(
        out.status.success(),
        "check-config on the fresh skeleton must exit 0: {}",
        stderr(&out)
    );
    let report = stdout(&out);
    assert!(
        report.contains("[PASS] storage") && report.contains("[PASS] progress-store"),
        "{report}"
    );
    assert!(report.contains("[PASS] specs"), "{report}");
    assert!(report.contains("[PASS] plans"), "{report}");
}

#[test]
fn check_config_on_a_missing_canon_yaml_fails_loud() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_canon(&["init-check", "--repo", "."], dir.path());
    assert!(!out.status.success());
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("canon.yaml"), "{}", stderr(&out));
    assert!(
        stdout(&out).is_empty(),
        "no per-section report on a missing file: {}",
        stdout(&out)
    );
}

#[test]
fn check_config_surfaces_a_malformed_section_without_hiding_the_others() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "canon.yaml",
        "storage:\n  mode: local\nspecs:\n  roots:\n    - id: root\n      root: specs\nplans:\n  sources:\n    - dialect: not-a-real-dialect\n      root: plans-src\n",
    );

    let out = run_canon(&["init-check", "--repo", "."], dir.path());
    assert!(
        !out.status.success(),
        "a malformed plans section must fail the whole check nonzero"
    );
    let report = stdout(&out);
    assert!(report.contains("[PASS] storage"), "{report}");
    assert!(report.contains("[PASS] specs"), "{report}");
    assert!(report.contains("[FAIL] plans"), "{report}");
    assert!(
        report.contains("not-a-real-dialect"),
        "must name the unregistered dialect id: {report}"
    );
}

#[test]
fn check_config_treats_an_absent_plans_key_as_not_configured_not_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "canon.yaml",
        "storage:\n  mode: local\nspecs:\n  roots:\n    - id: root\n      root: specs\n",
    );

    let out = run_canon(&["init-check", "--repo", "."], dir.path());
    assert!(
        out.status.success(),
        "an absent `plans:` key must not fail the check: {}",
        stderr(&out)
    );
    let report = stdout(&out);
    assert!(report.contains("[not configured] plans"), "{report}");
}

/// ingest.removal.14 (F2): spec.md "Fresh init writes without docker" — the s32 headline
/// scenario: a bare `canon init` repo (no docker, no `CANON_*` env)
/// immediately runs a Run-writing command (`canon dispatch begin`)
/// cleanly, persisting into the scaffolded sqlite progress store.
#[test]
fn ingest_removal_14_init_then_dispatch_begin_writes_the_sqlite_progress_tier_with_zero_env_or_services()
 {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run_canon(&["init", "--repo", "."], dir.path())
            .status
            .success()
    );
    assert!(
        !dir.path().join(".canon/progress.db").exists(),
        "canon init itself must not eagerly create the progress store's db file"
    );

    let out = hermetic::canon()
        .args([
            "runs",
            "create",
            "--role",
            "implementer",
            "--regime",
            "implementer/app/api/abcdef012345",
            "--actor",
            "a",
        ])
        .current_dir(dir.path())
        .output()
        .expect("spawn canon binary");

    assert!(
        out.status.success(),
        "canon runs create against a fresh sqlite-progress init must exit 0 with zero services: {}",
        stderr(&out)
    );
    assert!(
        dir.path().join(".canon/progress.db").exists(),
        "expected the sqlite progress store's db file to be written by the dispatch pass"
    );
}

// ── harness choice (0.17 D5) ──

/// A canonical skill source under `dir/source`.
fn skill_source(dir: &Path) -> std::path::PathBuf {
    let source = dir.join("source");
    write(
        &source,
        "SKILL.src.md",
        "---\nname: canon\ndescription: umbrella\n---\n\n# Canon\n",
    );
    write(&source, "reference/topic.md", "# topic\n");
    source
}

/// `canon init` in `repo` (piped stdin, so never a terminal) with the
/// default skill source at `source`.
fn init_with_source(args: &[&str], repo: &Path, source: &Path) -> Output {
    hermetic::canon()
        .arg("init")
        .args(args)
        .current_dir(repo)
        .env("CANON_SKILLS_SOURCE", source)
        .output()
        .expect("spawn canon binary")
}

const PROJECTIONS: [&str; 4] = [
    ".claude/skills/canon",
    ".agents/skills/canon",
    ".omp/skills/canon",
    ".pi/skills/canon",
];

fn projected(repo: &Path) -> Vec<&'static str> {
    PROJECTIONS
        .into_iter()
        .filter(|dir| repo.join(dir).join("SKILL.md").is_file())
        .collect()
}

/// authoring.init.90: without a terminal or `--harness`, init installs
/// for the detected harnesses only and records them.
#[test]
fn authoring_init_90_non_tty_init_installs_only_the_detected_harness_and_records_it() {
    let tmp = tempfile::tempdir().unwrap();
    let source = skill_source(tmp.path());
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join(".omp")).unwrap();
    std::fs::create_dir_all(repo.join(".agents")).unwrap();

    let out = init_with_source(&[], &repo, &source);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("./.omp/skills/canon"),
        "{}",
        stdout(&out)
    );
    assert_eq!(
        projected(&repo),
        vec![".omp/skills/canon"],
        ".agents alone selects nothing"
    );
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    assert!(
        config.ends_with("skills:\n  providers: [omp]\n"),
        "{config}"
    );
    let lock = std::fs::read_to_string(repo.join(".canon/skills/.install-lock.json")).unwrap();
    assert!(
        lock.contains("\"omp\"") && !lock.contains("\"codex\""),
        "{lock}"
    );

    let check = run_canon(&["init-check"], &repo);
    assert!(
        stdout(&check).contains("[PASS] skills (providers: omp)\n"),
        "{}",
        stdout(&check)
    );
    let doctor = hermetic::canon()
        .args(["skills-doctor"])
        .current_dir(&repo)
        .env("CANON_SKILLS_SOURCE", &source)
        .output()
        .unwrap();
    let doctor_out = stdout(&doctor);
    assert!(
        doctor_out.starts_with("providers: omp") && doctor_out.contains("\nstatus: healthy\n"),
        "{doctor_out}"
    );
    assert!(
        doctor_out.ends_with(&format!(
            "{}\n",
            canon_cli::skills::owned_paths_lines(&[canon_cli::skills::Provider::Omp]).join("\n")
        )),
        "{doctor_out}"
    );
}

/// authoring.init.96: with a terminal on stdin and stderr (a pty from `script`) and no `--harness`, init prints no question, waits for no answer
/// and takes the detected harnesses, as it does off a terminal (spec 5.5: a tool never prompts).
#[cfg(unix)]
#[test]
fn authoring_init_96_on_a_terminal_init_asks_nothing_and_takes_the_detected_harnesses() {
    use std::process::Stdio;
    let tmp = tempfile::tempdir().unwrap();
    let source = skill_source(tmp.path());
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join(".claude")).unwrap();
    std::fs::create_dir_all(repo.join(".omp")).unwrap();
    let exe = env!("CARGO_BIN_EXE_canon");
    let mut command = Command::new("script");
    hermetic::scrub(&mut command);
    if cfg!(target_os = "macos") {
        command.args(["-q", "/dev/null", exe, "init"]);
    } else {
        command.args([
            "-qec",
            &format!("'{}' init", exe.replace('\'', r"'\''")),
            "/dev/null",
        ]);
    }
    // `script` copies its own stdin to the pty: with a pipe that stays open, a prompt would wait for an answer, and the test would time out, not pass.
    let mut child = command
        .current_dir(&repo)
        .env("CANON_SKILLS_SOURCE", &source)
        .env_remove("CANON_ROLE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("`script` gives canon a terminal; install it to run this case");
    let _held_open = child.stdin.take();
    let out = child.wait_with_output().unwrap();
    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{shown}");
    assert_eq!(
        projected(&repo),
        vec![".claude/skills/canon", ".omp/skills/canon"]
    );
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    assert!(
        config.ends_with("skills:\n  providers: [claude, omp]\n"),
        "{config}"
    );
}

/// authoring.init.91: `--harness codex` answers without a prompt and
/// installs only `.agents/skills/canon`, whatever markers exist.
#[test]
fn authoring_init_91_providers_codex_installs_only_the_agents_projection() {
    let tmp = tempfile::tempdir().unwrap();
    let source = skill_source(tmp.path());
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join(".claude")).unwrap();

    let out = init_with_source(&["--harness", "codex"], &repo, &source);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(projected(&repo), vec![".agents/skills/canon"]);
    assert!(!repo.join(".codex").exists() && !repo.join(".claude/skills").exists());
    assert!(
        std::fs::read_to_string(repo.join("canon.yaml"))
            .unwrap()
            .ends_with("skills:\n  providers: [codex]\n")
    );
    assert!(
        repo.join("AGENTS.md").is_file() && repo.join(".canon/policy.yaml").is_file(),
        "the other writes still happen"
    );

    // A rerun keeps canon.yaml and says --harness is not applied there.
    let rerun = init_with_source(&["--harness", "claude"], &repo, &source);
    assert_eq!(rerun.status.code(), Some(0), "{}", stderr(&rerun));
    assert_eq!(projected(&repo), vec![".agents/skills/canon"]);
}

/// authoring.init.92: a bare repo with no harness marker gets no skill
/// and no `skills:` key, and init names the flag that chooses.
#[test]
fn authoring_init_92_a_bare_repo_installs_nothing_and_names_the_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let source = skill_source(tmp.path());
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();

    let out = init_with_source(&[], &repo, &source);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("canon skills-install --no-harness"),
        "{}",
        stdout(&out)
    );
    assert!(projected(&repo).is_empty());
    assert!(!repo.join(".canon/skills").exists(), "no install lock");
    let config = std::fs::read_to_string(repo.join("canon.yaml")).unwrap();
    assert!(
        config.ends_with("# skills:\n#   providers: [claude, codex]\n"),
        "only a commented example: {config}"
    );
    let check = run_canon(&["init-check"], &repo);
    assert!(
        stdout(&check).contains("[not configured] skills"),
        "{}",
        stdout(&check)
    );
}

/// authoring.init.93: `--no-harness` is an explicit empty choice,
/// recorded as `providers: []`, with nothing installed; an empty `--harness=`
/// names no provider and is refused (0.38 `canon-0-38-provider-option`).
#[test]
fn authoring_init_93_an_explicit_empty_choice_is_recorded() {
    let tmp = tempfile::tempdir().unwrap();
    let source = skill_source(tmp.path());
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join(".claude")).unwrap();

    let out = init_with_source(&["--no-harness"], &repo, &source);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("canon skills-install --no-harness"),
        "{}",
        stdout(&out)
    );
    assert!(projected(&repo).is_empty());
    assert!(
        std::fs::read_to_string(repo.join("canon.yaml"))
            .unwrap()
            .ends_with("skills:\n  providers: []\n")
    );
    let check = hermetic::canon()
        .args(["skills-check"])
        .current_dir(&repo)
        .env("CANON_SKILLS_SOURCE", &source)
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(0), "{}", stdout(&check));
    assert!(
        stdout(&check).starts_with("providers: none"),
        "{}",
        stdout(&check)
    );

    let empty = tmp.path().join("empty-flag");
    std::fs::create_dir_all(empty.join(".omp")).unwrap();
    let out = init_with_source(&["--harness="], &empty, &source);
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    assert!(
        !empty.join("canon.yaml").exists(),
        "a refused list writes nothing"
    );
    assert!(projected(&empty).is_empty());
}

/// authoring.init.94: an unknown `--harness` name is refused before
/// anything is written, as `USAGE` naming the four names.
#[test]
fn authoring_init_94_an_unknown_provider_is_refused_and_nothing_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let source = skill_source(tmp.path());
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();

    let out = init_with_source(
        &["--harness", "claude", "--harness", "gemini"],
        &repo,
        &source,
    );
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    let refusal = stderr(&out);
    assert!(refusal.starts_with("canon: INPUT_INVALID: "), "{refusal}");
    assert!(
        refusal.lines().any(|line| line == "  field: /harness")
            && refusal
                .lines()
                .any(|line| line == "  expected: claude, codex, omp, pi"),
        "{refusal}"
    );
    let json = init_with_source(
        &["--harness", "claude", "--harness", "gemini", "--json"],
        &repo,
        &source,
    );
    let document: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("one JSON document");
    assert_eq!(
        (
            document["error"]["code"].as_str(),
            document["error"]["field"].as_str(),
            document["error"].get("received")
        ),
        (Some("INPUT_INVALID"), Some("/harness"), None),
        "{document}"
    );
    assert_eq!(
        document["error"]["expected"],
        serde_json::json!(["claude", "codex", "omp", "pi"]),
        "{document}"
    );
    assert_eq!(
        std::fs::read_dir(&repo).unwrap().count(),
        0,
        "nothing is written"
    );
}

/// authoring.init.95: when the skill source is missing, init still
/// records the choice, then exits 1 with `INIT_INCOMPLETE` (the refusal
/// `canon skills install` gives before its work is the reason) naming
/// the install to run.
#[test]
fn authoring_init_95_a_missing_skill_source_override_is_reported_with_the_retry() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join(".pi")).unwrap();

    let out = init_with_source(&[], &repo, &tmp.path().join("missing"));
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(
        stderr(&out).starts_with("canon: INIT_INCOMPLETE: "),
        "{}",
        stderr(&out)
    );
    assert!(
        std::fs::read_to_string(repo.join("canon.yaml"))
            .unwrap()
            .ends_with("skills:\n  providers: [pi]\n")
    );
    assert!(projected(&repo).is_empty());

    // Without the override directory the retry installs the stub the binary carries.
    let retry = hermetic::canon()
        .args(["skills-install"])
        .current_dir(&repo)
        .env_remove("CANON_SKILLS_SOURCE")
        .output()
        .unwrap();
    assert_eq!(retry.status.code(), Some(0), "{}", stderr(&retry));
    assert_eq!(projected(&repo), vec![".pi/skills/canon"]);
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.email=a@b.c", "-c", "user.name=n"])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    stdout(&out)
}

const DERIVED_DIRS: [&str; 2] = [".canon/dashboard-snapshot/", ".canon/learn/"];

/// authoring.init.98 (#105, #107): after `canon init` and a commit,
/// `canon report --snapshot` at the default directory (what `canon
/// dashboard` regenerates) leaves the snapshot directory on disk and `git
/// status` empty; without the managed line it is untracked. The report seeds
/// its empty learn source in a scratch directory (0.27), so it
/// creates no directory of its own.
#[test]
fn authoring_init_98_the_derived_directories_dashboard_and_report_write_stay_out_of_git() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    assert!(
        run_canon(&["init", "--repo", ".", "--no-policy"], repo)
            .status
            .success()
    );
    let gitignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    for dir in DERIVED_DIRS {
        assert_eq!(
            gitignore.lines().filter(|line| line.trim() == dir).count(),
            1,
            "{dir} once in:\n{gitignore}"
        );
    }
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "init"]);

    let out = run_canon(
        &[
            "report",
            "snapshot",
            ".canon/dashboard-snapshot",
            "--repo",
            ".",
        ],
        repo,
    );
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
    assert!(
        repo.join(".canon/dashboard-snapshot/manifest.json")
            .exists(),
        "the snapshot is written by the run, or this test proves nothing"
    );
    assert!(
        !repo.join(".canon/learn").exists(),
        "a report only reads: .canon/learn is not created"
    );
    assert_eq!(
        git(repo, &["status", "--porcelain", "-uall"]),
        "",
        "nothing untracked after the snapshot run"
    );

    let without: String = gitignore
        .lines()
        .filter(|line| {
            !DERIVED_DIRS.contains(&line.trim())
                && !line.starts_with("# the snapshot `canon dashboard`")
                && !line.starts_with("# canon's learn scratch")
        })
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(repo.join(".gitignore"), without).unwrap();
    let status = git(repo, &["status", "--porcelain", "-uall"]);
    assert!(
        status.contains(".canon/dashboard-snapshot/"),
        "the snapshot directory is untracked without its line: {status}"
    );
}

/// authoring.init.99 (#105, #107): `canon init --check-config` names a
/// missing managed gitignore line and the fix as a `[WARN]`, never as a
/// failure (exit 0); a directory that is no git checkout and has no
/// `.gitignore` draws none.
#[test]
fn authoring_init_99_check_config_warns_about_a_missing_gitignore_line_and_names_the_fix() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    assert!(
        run_canon(&["init", "--repo", ".", "--no-policy"], repo)
            .status
            .success()
    );
    let clean = run_canon(&["init-check", "--repo", "."], repo);
    assert!(
        clean.status.success() && !stdout(&clean).contains("[WARN]"),
        "{}",
        stdout(&clean)
    );

    let gitignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    std::fs::write(
        repo.join(".gitignore"),
        gitignore.replace(".canon/index/\n", ""),
    )
    .unwrap();
    let out = run_canon(&["init-check", "--repo", "."], repo);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a missing ignore line is advice, not a config failure: {}{}",
        stdout(&out),
        stderr(&out)
    );
    let warn = stdout(&out)
        .lines()
        .find(|line| line.starts_with("[WARN] gitignore"))
        .unwrap_or_else(|| panic!("{}", stdout(&out)))
        .to_string();
    assert!(
        warn.contains(".canon/index/") && warn.contains("`canon migrate`"),
        "{warn}"
    );
    assert!(
        !warn.contains(".canon/learn/"),
        "only the missing line is named: {warn}"
    );

    let json = run_canon(&["init-check", "--repo", ".", "--json"], repo);
    let body: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
    assert!(
        body["data"]["sections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["section"] == "gitignore" && s["status"] == "warn"),
        "{body}"
    );

    let preview = run_canon(&["migrate", "--repo", "."], repo);
    let digest = stdout(&preview)
        .lines()
        .find_map(|line| line.strip_prefix("planDigest "))
        .and_then(|rest| rest.split(';').next())
        .expect("a preview prints its planDigest")
        .to_string();
    let migrated = run_canon(
        &[
            "migrate",
            "--repo",
            ".",
            "--commit",
            "--plan-digest",
            &digest,
        ],
        repo,
    );
    assert!(
        migrated.status.success(),
        "{}{}",
        stdout(&migrated),
        stderr(&migrated)
    );
    assert!(!stdout(&run_canon(&["init-check", "--repo", "."], repo)).contains("[WARN]"));

    let plain = tempfile::tempdir().unwrap();
    write(plain.path(), "canon.yaml", "storage:\n  mode: local\n");
    let out = run_canon(&["init-check", "--repo", "."], plain.path());
    assert!(
        !stdout(&out).contains("[WARN]"),
        "no git checkout and no .gitignore: {}",
        stdout(&out)
    );
}

/// authoring.init.100 (review finding 9): the archive of superseded scenario
/// index versions is derived like the index, so a scenario edit followed by
/// an index refresh leaves only the edited `.feature` in `git status`.
#[test]
fn authoring_init_100_a_scenario_edit_and_a_reader_run_leave_only_the_feature_modified() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    assert!(
        run_canon(&["init", "--repo", ".", "--no-policy"], repo)
            .status
            .success()
    );
    let gitignore = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    assert!(
        gitignore
            .lines()
            .any(|line| line.trim() == ".canon/archive/kind=scenario/"),
        "{gitignore}"
    );

    let feature = |step: &str| {
        format!(
            "Feature: cart add\n  # canon: {{\"schema\":1,\"at\":\"2026-10-12T00:00:00Z\",\"actor\":{{\"agent_id\":\"canon\"}}}}\n\n  # canon: {{\"schema\":1,\"at\":\"2026-10-12T00:00:00Z\",\"actor\":{{\"agent_id\":\"canon\"}}}}\n  @cart.add.01\n  Scenario: Adding an item\n    When the shopper adds an item\n    Then {step}\n"
        )
    };
    let path = ".canon/specs/kind=feature/area=cart/add.feature";
    write(repo, path, &feature("the cart holds it"));
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "seed"]);

    let first = run_canon(&["inventory", "sync", "--repo", "."], repo);
    assert!(
        first.status.success(),
        "{}{}",
        stdout(&first),
        stderr(&first)
    );
    assert_eq!(
        git(repo, &["status", "--porcelain", "-uall"]),
        "",
        "the first refresh indexes the scenario and leaves git clean"
    );

    write(repo, path, &feature("the cart holds one of it"));
    let second = run_canon(&["inventory", "sync", "--repo", "."], repo);
    assert!(
        second.status.success(),
        "{}{}",
        stdout(&second),
        stderr(&second)
    );
    assert!(
        repo.join(".canon/archive/kind=scenario").exists(),
        "the rewrite archived the superseded version, or this test proves nothing"
    );
    assert_eq!(
        git(repo, &["status", "--porcelain", "-uall"]),
        format!(" M {path}\n")
    );
}

/// `git check-ignore -q <path>` in `repo`: `true` when git ignores the path (exit 0), `false` when it does not (exit 1).
fn ignored(repo: &Path, path: &str) -> bool {
    let out = Command::new("git")
        .args([
            "-c",
            "core.excludesFile=/dev/null",
            "check-ignore",
            "-q",
            path,
        ])
        .current_dir(repo)
        .output()
        .expect("spawn git");
    match out.status.code() {
        Some(0) => true,
        Some(1) => false,
        other => panic!(
            "git check-ignore {path}: {other:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        ),
    }
}

const CHANGE_STATE_RECORD: &str = ".canon/ledger/kind=change_state/demo__0123abcd.json";

/// change.drop.23 (F7, the `.gitignore` half): this repository's `.gitignore` ignores `.canon/ledger/*` and re-includes the kinds it tracks; the
/// `change_state` records are among them (a decision left local would leave CI and every other clone requiring the closed change), while a staged
/// record and the derived kinds stay ignored.
#[test]
fn change_drop_23_this_repos_gitignore_does_not_ignore_change_state_records() {
    let dir = tempfile::tempdir().unwrap();
    let own =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.gitignore"))
            .expect("the repository's .gitignore");
    assert!(
        own.lines().any(|line| line.trim() == ".canon/ledger/*"),
        "this repository ignores the ledger and re-includes per kind"
    );
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );
    write(dir.path(), ".gitignore", &own);

    assert!(
        !ignored(dir.path(), CHANGE_STATE_RECORD),
        "a change_state record is tracked: `!.canon/ledger/kind=change_state/`"
    );
    assert!(
        own.lines()
            .any(|line| line.trim() == "!.canon/ledger/kind=change_state/")
    );
    assert!(
        ignored(
            dir.path(),
            ".canon/ledger/_staging/kind=change_state/demo__0123abcd.json"
        ),
        "a staged record stays local"
    );
    assert!(
        ignored(dir.path(), ".canon/ledger/kind=run/demo__0123abcd.json"),
        "a kind that is not re-included stays ignored"
    );
    assert!(
        !ignored(dir.path(), ".canon/ledger/kind=finding/demo__0123abcd.json"),
        "the kinds re-included before are unchanged"
    );
    assert!(
        !ignored(
            dir.path(),
            ".canon/ledger/kind=preservation_event/01MA1000000000000000000001_0123abcd.json"
        ),
        "a preservation_event record is tracked: `!.canon/ledger/kind=preservation_event/`"
    );
    assert!(
        own.lines()
            .any(|line| line.trim() == "!.canon/ledger/kind=preservation_event/")
    );
    assert!(
        ignored(
            dir.path(),
            ".canon/ledger/_staging/kind=preservation_event/01MA1000000000000000000001.json"
        ),
        "a staged preservation_event record stays local"
    );
    assert!(
        !ignored(
            dir.path(),
            ".canon/ledger/kind=scenario_state/canon_auth.login.01_0123abcd.json"
        ),
        "a scenario_state record is tracked: `!.canon/ledger/kind=scenario_state/`"
    );
    assert!(
        own.lines()
            .any(|line| line.trim() == "!.canon/ledger/kind=scenario_state/")
    );
    assert!(
        ignored(
            dir.path(),
            ".canon/ledger/_staging/kind=scenario_state/canon_auth.login.01_0123abcd.json"
        ),
        "a staged scenario_state record stays local"
    );
}

/// change.drop.23 (failure path): a `.gitignore` that ignores `.canon/ledger/*` without re-including `change_state` hides its records; that is why the
/// release notes tell such a repository to add the one line. A repository `canon init` made ignores no ledger directory, so its records are committed.
#[test]
fn change_drop_23_a_gitignore_without_the_reinclude_ignores_the_records_and_init_made_repos_do_not()
{
    let hand = tempfile::tempdir().unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(hand.path())
            .status()
            .unwrap()
            .success()
    );
    write(
        hand.path(),
        ".gitignore",
        ".canon/ledger/*\n!.canon/ledger/kind=evidence/\n!.canon/ledger/kind=subject/\n",
    );
    assert!(
        ignored(hand.path(), CHANGE_STATE_RECORD),
        "no re-include: the record is ignored"
    );
    write(
        hand.path(),
        ".gitignore",
        ".canon/ledger/*\n!.canon/ledger/kind=evidence/\n!.canon/ledger/kind=change_state/\n",
    );
    assert!(
        !ignored(hand.path(), CHANGE_STATE_RECORD),
        "the one line the notes name re-includes it"
    );

    let made = tempfile::tempdir().unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(made.path())
            .status()
            .unwrap()
            .success()
    );
    let out = run_canon(&["init", "--repo", ".", "--no-harness"], made.path());
    assert!(out.status.success(), "{}", stderr(&out));
    let gitignore = std::fs::read_to_string(made.path().join(".gitignore")).unwrap();
    assert!(
        !gitignore.contains("change_state"),
        "`canon init`'s .gitignore does not change: {gitignore}"
    );
    assert!(
        !gitignore
            .lines()
            .any(|line| line.trim() == ".canon/ledger/*"),
        "init ignores no whole ledger: {gitignore}"
    );
    assert!(
        !ignored(made.path(), CHANGE_STATE_RECORD),
        "a change_state record of a repo init made is not ignored: {gitignore}"
    );
}

const WORK_RECORD: &str =
    ".canon/ledger/kind=work_event/work=w1/w1_01m9zzn98kg7c8rr2wp9j5vpk8_0123abcd.json";
const WORK_LINE: &str = "!.canon/ledger/kind=work_event/";
const ITEM_RECORD: &str =
    ".canon/ledger/kind=item_event/design_login_01m9zzn98kg7c8rr2wp9j5vpk9_0123abcd.json";
const ITEM_LINE: &str = "!.canon/ledger/kind=item_event/";
const DIRECTIVE_RECORD: &str =
    ".canon/ledger/kind=directive_event/41_settled_01m9zzn98kg7c8rr2wp9j5vpka_0123abcd.json";
const DIRECTIVE_LINE: &str = "!.canon/ledger/kind=directive_event/";

/// Proves the scenario `directives.mark.09`.
#[test]
fn directives_mark_09_only_a_repository_with_a_line_about_a_directive_is_told_to_keep_them() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    let init = ["init", "--repo", ".", "--no-policy"];
    assert!(run_canon(&init, repo).status.success());
    let kept = format!(".canon/ledger/*\n{WORK_LINE}\n{ITEM_LINE}\n");
    let mut text = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    text.push_str(&kept);
    write(repo, ".gitignore", &text);
    let check = || {
        let checked = stdout(&run_canon(&["init-check", "--repo", "."], repo));
        let mut lines = checked.lines();
        let said = lines.find(|line| line.contains("gitignore"));
        said.unwrap_or_default().to_string()
    };
    assert!(!check().contains(DIRECTIVE_LINE), "{}", check());
    assert!(run_canon(&init, repo).status.success());
    let read = || std::fs::read_to_string(repo.join(".gitignore")).unwrap();
    assert_eq!(read(), text, "nothing is added");

    write(repo, DIRECTIVE_RECORD, "{}");
    assert!(check().contains(DIRECTIVE_LINE), "{}", check());
    assert!(run_canon(&init, repo).status.success());
    assert!(!ignored(repo, DIRECTIVE_RECORD), "{}", read());
}

/// A `.gitignore` that names the kinds it keeps gets the kind of the works, by `canon init` and by `canon migrate`; this
/// repository's own has it.
#[test]
fn a_gitignore_that_names_the_kinds_it_keeps_gets_the_works() {
    let old = ".canon/ledger/*\n!.canon/ledger/kind=evidence/\n";
    for command in ["init", "migrate"] {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q"]);
        assert!(
            run_canon(&["init", "--repo", ".", "--no-policy"], repo)
                .status
                .success()
        );
        write(repo, ".gitignore", old);
        assert!(ignored(repo, WORK_RECORD));
        let checked = stdout(&run_canon(&["init-check", "--repo", "."], repo));
        let warned = checked
            .lines()
            .find(|line| line.starts_with("[WARN] gitignore"))
            .unwrap_or_else(|| panic!("{checked}"));
        assert!(
            warned.contains(&format!(
                "{WORK_LINE}, {ITEM_LINE}, so git ignores the works"
            )),
            "{warned}"
        );
        if command == "init" {
            let out = run_canon(&["init", "--repo", ".", "--no-policy"], repo);
            assert!(out.status.success(), "{}", stderr(&out));
        } else {
            let preview = run_canon(&["migrate", "--json"], repo);
            let preview: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
            let digest = preview["data"]["planDigest"].as_str().unwrap();
            let out = run_canon(&["migrate", "--commit", "--plan-digest", digest], repo);
            assert!(out.status.success(), "{}", stderr(&out));
        }
        let text = std::fs::read_to_string(repo.join(".gitignore")).unwrap();
        assert!(text.starts_with(old), "{text}");
        assert_eq!(text.lines().filter(|line| *line == WORK_LINE).count(), 1);
        assert_eq!(text.lines().filter(|line| *line == ITEM_LINE).count(), 1);
        assert!(!ignored(repo, WORK_RECORD), "{command}: {text}");
        assert!(!ignored(repo, ITEM_RECORD), "{command}: {text}");
    }

    let own =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.gitignore"));
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    write(dir.path(), ".gitignore", &own.unwrap());
    assert!(!ignored(dir.path(), WORK_RECORD));
    assert!(!ignored(dir.path(), ITEM_RECORD));
    assert!(!ignored(dir.path(), DIRECTIVE_RECORD));
}
