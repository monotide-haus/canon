//! 0.54 (`canon-0-54-openspec-end`): the end of OpenSpec support, through the built binary.
//!
//! A `canon.yaml` that still names the removed plan dialect is refused where `plans.sources` is read, with one answer per command
//! (`plans.release054.01`); the one-shot `--dialect` value is refused where the flag is read and the removed-spellings table holds the
//! value (`plans.release054.02`); no live file but the allowlist below spells the word (`plans.release054.03`); `canon migrate` reads
//! no `plans:` (`migrate.release054.04`); a brief's `source` no longer comes from an external proposal (`plans.release054.05`); a
//! retired scenario leaves the gate clean (`gate.release054.06`).
//!
//! This file and the scaffold fixtures it names are on the allowlist: they spell the removed dialect on purpose, to test its refusal.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const STORAGE: &str = "storage:\n  mode: local\n  attachments: git\n";
const REMOVED_SOURCE: &str = "plans:\n  sources:\n    - dialect: openspec\n      root: plans\n";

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

fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// A committed git repository whose `canon.yaml` is `STORAGE` plus `plans`, holding canon's own change `demo` with one task row.
fn repo_with(plans: &str) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "canon.yaml", &format!("{STORAGE}{plans}"));
    write(
        repo,
        ".canon/changes/demo/brief.md",
        "# demo\n\n## Why\n\nTo be read.\n",
    );
    write(repo, ".canon/changes/demo/tasks.md", "- [ ] 1 Do it\n");
    write(repo, "plans/.gitkeep", "");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// Every file of the work tree (the git directory left out) and its bytes.
fn tree(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![repo.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(
                    path.strip_prefix(repo).unwrap().to_path_buf(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    out
}

fn warning_codes(doc: &Value) -> Vec<String> {
    doc["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w["code"].as_str().map(str::to_string))
        .collect()
}

/// The refusal every command that reads `plans.sources` gives for an entry that names the removed dialect.
fn assert_dialect_refusal(out: &Output, what: &str) {
    let doc = body(out);
    assert_eq!(out.status.code(), Some(2), "{what}: {doc}");
    assert_eq!(doc["ok"], false, "{what}: {doc}");
    let error = &doc["error"];
    assert_eq!(error["code"], "CONFIG_INVALID", "{what}: {doc}");
    assert_eq!(error["reason"], "PLANS", "{what}: {doc}");
    assert_eq!(error["refused"], true, "{what}: {doc}");
    assert_eq!(
        error["expected"],
        serde_json::json!(["superpowers"]),
        "{what}: {doc}"
    );
    assert!(
        error.get("field").is_none() && error.get("received").is_none(),
        "{what}: a canon.yaml entry names no field and echoes no value: {doc}"
    );
    assert!(error["hint"]["text"].is_string(), "{what}: {doc}");
    assert!(doc.get("data").is_none(), "{what}: {doc}");
}

// ── plans.release054.01 ──

/// plans.release054.01: with only a `superpowers` source configured, `status`, `ingest-plans`, `tasks done` on canon's own task and
/// `briefs get` answer as 0.52.1 did.
#[test]
fn plans_release054_01_a_superpowers_only_plans_section_answers_as_before() {
    let dir = repo_with("plans:\n  sources:\n    - dialect: superpowers\n      root: plans\n");
    let repo = dir.path();
    write(
        repo,
        "plans/side-plan.md",
        "# Side Implementation Plan\n\n**Goal:** A side plan.\n\n### Task 1: Do it\n- [ ] step\n",
    );

    let status = canon(repo, &["status"]);
    assert_eq!(status.status.code(), Some(0), "{}", body(&status));
    let codes = warning_codes(&body(&status));
    assert!(
        !codes
            .iter()
            .any(|c| c == "REFERENCES_UNCHECKED" || c == "CONFIG_UNREADABLE"),
        "{codes:?}"
    );

    let ingest = canon(repo, &["ingest-plans"]);
    assert_eq!(ingest.status.code(), Some(0), "{}", body(&ingest));
    assert_eq!(
        body(&ingest)["data"]["changesPersisted"],
        2,
        "canon's `demo` and the side plan"
    );

    let done = canon(repo, &["tasks", "done", "1", "--parent", "demo"]);
    let doc = body(&done);
    assert_eq!(
        doc["error"]["code"], "TASK_EVIDENCE_REQUIRED",
        "canon's own task is found and asks for its evidence: {doc}"
    );

    let brief = canon(repo, &["briefs", "get", "demo"]);
    assert_eq!(brief.status.code(), Some(0), "{}", body(&brief));
}

/// plans.release054.01 (failure paths): `tasks done`, `runs create --task`, `evidence add --task` and `ingest-plans` refuse the entry
/// that names the removed dialect, each as `CONFIG_INVALID`/`PLANS`, refused, exit 2, with `expected` `superpowers` and no `field` or
/// `received`; nothing is written.
#[test]
fn plans_release054_01_the_commands_that_read_plans_refuse_the_removed_dialect() {
    let dir = repo_with(REMOVED_SOURCE);
    let repo = dir.path();
    let before = tree(repo);
    let calls: [(&str, &[&str]); 4] = [
        ("tasks done", &["tasks", "done", "1", "--parent", "demo"]),
        (
            "runs create --task",
            &[
                "runs",
                "create",
                "--role",
                "implementer",
                "--regime",
                "implementer/app/api/abcdef012345",
                "--actor",
                "impl054",
                "--task",
                "demo#1",
            ],
        ),
        (
            "evidence add --task",
            &[
                "evidence",
                "add",
                "--task",
                "demo#1",
                "--class",
                "test-run",
                "--ref",
                "cargo test",
                "--role",
                "implementer",
            ],
        ),
        ("ingest-plans", &["ingest-plans"]),
    ];
    for (what, args) in calls {
        assert_dialect_refusal(&canon(repo, args), what);
        assert_eq!(tree(repo), before, "{what}: a refusal writes nothing");
    }
}

/// plans.release054.01 (failure path): the entry may stand anywhere in the list; the answer names its position and is the same.
#[test]
fn plans_release054_01_a_second_entry_naming_the_removed_dialect_is_refused_the_same() {
    let dir = repo_with(
        "plans:\n  sources:\n    - dialect: superpowers\n      root: plans\n    - dialect: openspec\n      root: plans\n",
    );
    let out = canon(dir.path(), &["ingest-plans"]);
    assert_dialect_refusal(&out, "ingest-plans");
    let message = body(&out)["error"]["message"].as_str().unwrap().to_string();
    assert!(message.contains("plans.sources[1]"), "{message}");
}

/// plans.release054.01 (failure paths): `init-check` fails its `plans` section; `status`, `search` and `query` go on with the
/// references unchecked, and `status` no longer warns `CONFIG_UNREADABLE`.
#[test]
fn plans_release054_01_init_check_fails_and_the_readers_go_on_with_references_unchecked() {
    let dir = repo_with(REMOVED_SOURCE);
    let repo = dir.path();

    let check = canon(repo, &["init-check"]);
    let doc = body(&check);
    assert_eq!(check.status.code(), Some(1), "{doc}");
    assert_eq!(doc["error"]["code"], "CONFIG_CHECK_FAILED", "{doc}");
    let plans = doc["data"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["section"] == "plans")
        .unwrap_or_else(|| panic!("a plans section: {doc}"));
    assert_eq!(plans["status"], "fail", "{doc}");

    let status = canon(repo, &["status"]);
    assert_eq!(status.status.code(), Some(0), "{}", body(&status));
    let codes = warning_codes(&body(&status));
    assert!(
        codes.iter().any(|c| c == "REFERENCES_UNCHECKED"),
        "{codes:?}"
    );
    assert!(!codes.iter().any(|c| c == "CONFIG_UNREADABLE"), "{codes:?}");

    let search = canon(repo, &["search", "demo"]);
    assert_eq!(search.status.code(), Some(0), "{}", body(&search));
    assert!(
        warning_codes(&body(&search))
            .iter()
            .any(|c| c == "REFERENCES_UNCHECKED"),
        "{}",
        body(&search)
    );

    let query = canon(repo, &["query", "--kind", "subject"]);
    let doc = body(&query);
    assert_eq!(query.status.code(), Some(0), "{doc}");
    assert!(
        doc["data"]["dangling"]["unchecked"].is_string(),
        "the reason the references went unchecked is in data.dangling.unchecked: {doc}"
    );
}

/// plans.release054.01 (failure path): the commands that never read `plans:` are not touched by the entry: `canon migrate` previews,
/// commits and leaves `canon.yaml` as it was, and `briefs get` reads the brief.
#[test]
fn plans_release054_01_commands_that_never_read_plans_go_on() {
    let dir = repo_with(REMOVED_SOURCE);
    let repo = dir.path();

    let brief = canon(repo, &["briefs", "get", "demo"]);
    assert_eq!(brief.status.code(), Some(0), "{}", body(&brief));

    let canon_yaml = std::fs::read(repo.join("canon.yaml")).unwrap();
    let preview = canon(repo, &["migrate"]);
    assert_eq!(preview.status.code(), Some(0), "{}", body(&preview));
    let digest = body(&preview)["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let committed = canon(repo, &["migrate", "--commit", "--plan-digest", &digest]);
    assert_eq!(committed.status.code(), Some(0), "{}", body(&committed));
    assert_eq!(
        std::fs::read(repo.join("canon.yaml")).unwrap(),
        canon_yaml,
        "migrate reads no `plans:` and writes none"
    );
}

// ── plans.release054.02 ──

/// plans.release054.02: the generated spec (`docs/cli/canon.cli.json`) lists the value row in `removed`.
#[test]
fn plans_release054_02_the_removed_table_holds_the_value_row() {
    let doc = canon_cli::spec::generate();
    let rows = doc["removed"].as_array().expect("a removed section");
    let row = rows
        .iter()
        .find(|row| row["kind"] == "value")
        .unwrap_or_else(|| panic!("a value row: {doc}"));
    assert_eq!(row["old"], "openspec", "{row}");
    assert_eq!(row["new"], "none", "{row}");
    assert_eq!(row["since"], "0.54.0", "{row}");
}

/// plans.release054.02 (failure path): the one-shot `--dialect` value is refused as an invalid value, naming the option, listing the
/// dialects that remain, with no `received`, and nothing is written.
#[test]
fn plans_release054_02_the_one_shot_dialect_value_is_refused() {
    let dir = repo_with("");
    let repo = dir.path();
    let before = tree(repo);
    let out = canon(
        repo,
        &[
            "ingest-plans",
            "--dialect",
            "openspec",
            "--plan-source",
            "plans",
        ],
    );
    let doc = body(&out);
    assert_eq!(out.status.code(), Some(2), "{doc}");
    let error = &doc["error"];
    assert_eq!(error["code"], "INPUT_INVALID", "{doc}");
    assert_eq!(error["reason"], "INVALID_VALUE", "{doc}");
    assert_eq!(error["field"], "/dialect", "{doc}");
    assert_eq!(error["refused"], true, "{doc}");
    assert_eq!(
        error["expected"],
        serde_json::json!(["superpowers"]),
        "{doc}"
    );
    assert!(error.get("received").is_none(), "{doc}");
    assert!(error["hint"]["text"].is_string(), "{doc}");
    assert_eq!(tree(repo), before, "a refusal writes nothing");
}

// ── plans.release054.03 ──

/// The files a repository's own history holds, by directory: the ledger, the archive and the evidence artifacts are records
/// (they are only ever added to), and the approved briefs of earlier releases are signed.
const HISTORY_DIRS: &[&str] = &[
    ".canon/artifacts/",
    ".canon/archive/",
    ".canon/ledger/",
    ".canon/changes/canon-0-30-plans-cutover/",
    ".canon/changes/canon-0-52/",
    ".canon/changes/canon-0-54-openspec-end/",
    "docs/research/",
    "docs/design/ledger-layout.md",
];

/// The conformance case that holds the refusal's input and its expected output, and the cases that print the removed-spellings table
/// (the value row spells the dialect, being the constant of that table).
const ALLOWED_DIRS: &[&str] = &[
    "conformance/cases/plans-openspec-removed/",
    "conformance/cases/usage-removed-spellings/expected/",
    "conformance/cases/atip-1-1-schema-documents/expected/",
];

/// The pinned ledger/archive records inside the conformance cases (`canon-plan-import-openspec` actor, content-addressed file names):
/// a case keeps the records an earlier canon wrote, so they are history too, and editing one in place would break its name.
const CASE_LEDGER: &str = "/repo/.canon/ledger/";
const CASE_ARCHIVE: &str = "/repo/.canon/archive/";

/// The live files that keep the word, each for one reason. A path here that no longer holds the word fails the test, so the list
/// cannot outlive its reasons.
const ALLOWLIST: &[(&str, &str)] = &[
    // The removed-spellings table's value row, and the refusal that names the dialect.
    (
        "crates/canon-cli/src/removed_028.rs",
        "the value row of the removed-spellings table",
    ),
    (
        "crates/canon-cli/src/cli_error.rs",
        "the `PLANS` and `ARTIFACTS` reasons of CONFIG_INVALID",
    ),
    (
        "crates/canon-cli/src/artifact_ingest.rs",
        "the refusal of the removed `artifacts.openspec_root` key",
    ),
    (
        "crates/canon-cli/src/scaffold_comments.rs",
        "the old scaffold lines a migrate removes",
    ),
    // The handoff record's field name, kept (question 3 of the brief).
    (
        "crates/canon-model/src/handoff.rs",
        "reads and writes `openspec_change_slug`",
    ),
    (
        "crates/canon-ingest/src/artifact_adapters/handoff.rs",
        "reads `openspec_change_slug`",
    ),
    (
        "crates/canon-cli/src/search/graph.rs",
        "reads `openspec_change_slug`",
    ),
    (
        "crates/canon-vocab/src/handoff_compile.rs",
        "reads `openspec_change_slug`",
    ),
    (
        "crates/canon-ingest/tests/handoff_fixture.rs",
        "the field's fixture test",
    ),
    (
        "crates/canon-cli/tests/artifact_ingest.rs",
        "builds a handoff with the field",
    ),
    (
        "crates/canon-cli/tests/dry_run.rs",
        "builds a handoff with the field",
    ),
    (
        "crates/canon-cli/tests/query_plugin.rs",
        "builds a handoff with the field",
    ),
    (
        "crates/canon-cli/tests/support/mod.rs",
        "builds a handoff with the field",
    ),
    // The one comment of the policy file the human approved (question 4 of the brief).
    (".canon/policy.yaml", "line 1 comment"),
    // An approved brief names the removed `artifacts:` key its change keeps refusing; editing it would void the approval.
    (
        ".canon/changes/canon-0-57-artifact-schemas/brief.md",
        "names the removed `artifacts:` key",
    ),
    // Inputs that spell the removed dialect on purpose, to test its refusal or its scaffold lines.
    (
        "crates/canon-cli/tests/plans_openspec_removed.rs",
        "this file",
    ),
    (
        "crates/canon-cli/tests/fixtures/v0_48/canon.yaml.fixture",
        "the scaffold `canon init` 0.48.1 wrote",
    ),
    (
        "crates/canon-cli/tests/fixtures/v0_50/canon.yaml.fixture",
        "the scaffold `canon init` 0.50.0 wrote",
    ),
    (
        "crates/canon-cli/tests/fixtures/ledger-0.29/canon.yaml",
        "the scaffold of a 0.29 ledger",
    ),
    (
        "crates/canon-cli/tests/fixtures/v0_27/repo/AGENTS.md",
        "a block an old release wrote, pinned",
    ),
    (
        "crates/canon-cli/tests/fixtures/v0_27/skill/reference/role-planner.md",
        "a reference file an old release wrote, pinned",
    ),
    (
        "crates/canon-cli/tests/fixtures/v0_48/AGENTS.md.fixture",
        "a block an old release wrote, pinned",
    ),
    // The generated documents that print the removed-spellings table.
    (
        "docs/cli/canon.cli.json",
        "the `removed` section of the generated command contract",
    ),
    ("CHANGELOG.md", "the release notes"),
    (
        "canon/skills/reference/canon-plan-import.md",
        "says in one sentence that the dialect was removed",
    ),
    // This change's scenarios say the dialect's name.
    (
        ".canon/specs/kind=feature/area=plans/release054.feature",
        "the scenarios of this change",
    ),
    // A handoff's `openspec_change_slug` in a conformance case's expected output (the 0.17.0 scaffold input of scenario 04 is a fixture).
    (
        "conformance/cases/context-json-policy-summary/expected/1.out",
        "prints a handoff with `openspec_change_slug`",
    ),
    // The website's generated copy of the removed-spellings table.
    (
        "packages/website/src/content/docs/cli.mdx",
        "the generated `removed-054` block",
    ),
    (
        "packages/website/src/content/docs/ko/cli.mdx",
        "the generated `removed-054` block",
    ),
    // The other two files of this change's scenarios.
    (
        ".canon/specs/kind=feature/area=migrate/release054.feature",
        "the scenarios of this change (flow tag)",
    ),
    (
        ".canon/specs/kind=feature/area=gate/release054.feature",
        "the scenarios of this change (flow tag)",
    ),
    // Schemas and fixtures of the handoff record (the field name stays).
    (
        "crates/canon-model/schemas/handoff.schema.json",
        "the handoff schema",
    ),
    (
        "crates/canon-model/fixtures/malformed/unregistered-handoff-domain.json",
        "a handoff fixture",
    ),
    (
        "crates/canon-model/fixtures/well-formed/handoff.json",
        "a handoff fixture",
    ),
    (
        "crates/canon-ingest/tests/fixtures/handoffs/abandoned.json",
        "a handoff fixture",
    ),
    (
        "crates/canon-ingest/tests/fixtures/handoffs/done.json",
        "a handoff fixture",
    ),
    (
        "crates/canon-ingest/tests/fixtures/handoffs/in-progress-claimed.json",
        "a handoff fixture",
    ),
    (
        "crates/canon-ingest/tests/fixtures/handoffs/pending-never-claimed.json",
        "a handoff fixture",
    ),
];

/// A path under one of the history directories, an allowed directory, or a pinned ledger/archive record of a conformance case.
fn is_history(path: &str) -> bool {
    HISTORY_DIRS.iter().any(|dir| path.starts_with(dir))
        || ALLOWED_DIRS.iter().any(|dir| path.starts_with(dir))
        || (path.starts_with("conformance/cases/")
            && (path.contains(CASE_LEDGER) || path.contains(CASE_ARCHIVE)))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/canon-cli sits two levels under the repository root")
        .to_path_buf()
}

fn files_with_the_word(root: &Path) -> Vec<String> {
    let out = Command::new("git")
        .args(["grep", "-il", "openspec", "--", "."])
        .current_dir(root)
        .output()
        .expect("git on PATH");
    assert!(
        out.status.code() == Some(0) || out.status.code() == Some(1),
        "git grep: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

/// plans.release054.03: `canon init` writes a `canon.yaml` and an `AGENTS.md` block that do not spell the removed dialect.
#[test]
fn plans_release054_03_what_canon_init_writes_has_no_openspec() {
    let dir = tempfile::tempdir().unwrap();
    let out = canon(
        dir.path(),
        &["init", "--repo", ".", "--no-harness", "--no-policy"],
    );
    assert_eq!(out.status.code(), Some(0), "{}", body(&out));
    for file in ["canon.yaml", "AGENTS.md"] {
        let text = std::fs::read_to_string(dir.path().join(file)).unwrap();
        assert!(!text.to_lowercase().contains("openspec"), "{file}: {text}");
    }
}

/// plans.release054.03 (failure path): the word is in no live file outside the allowlist. A file that spells it again fails here by
/// its path, and an allowlist entry that no longer holds the word fails too, so the list stays exact.
#[test]
fn plans_release054_03_no_live_file_outside_the_allowlist_spells_openspec() {
    let root = repo_root();
    let found = files_with_the_word(&root);
    assert!(!found.is_empty(), "the allowlist files are in the tree");
    let allowed: Vec<&str> = ALLOWLIST.iter().map(|(path, _)| *path).collect();
    let stray: Vec<&String> = found
        .iter()
        .filter(|path| !is_history(path) && !allowed.contains(&path.as_str()))
        .collect();
    assert!(
        stray.is_empty(),
        "these live files spell the removed dialect; remove the word, or add the path to ALLOWLIST with its reason: {stray:#?}"
    );
    let missing: Vec<&str> = allowed
        .iter()
        .copied()
        .filter(|path| !found.iter().any(|f| f == path))
        .collect();
    assert!(
        missing.is_empty(),
        "these allowlist entries no longer spell the word; remove them: {missing:#?}"
    );
}

/// plans.release054.03 (failure path): a handoff-field file keeps only the field's name: every use of the word in the files that
/// read or write `openspec_change_slug` is that name.
#[test]
fn plans_release054_03_the_handoff_files_keep_only_the_field_name() {
    let root = repo_root();
    for path in [
        "crates/canon-model/src/handoff.rs",
        "crates/canon-ingest/src/artifact_adapters/handoff.rs",
        "crates/canon-cli/src/search/graph.rs",
        "crates/canon-vocab/src/handoff_compile.rs",
        "crates/canon-ingest/tests/handoff_fixture.rs",
        "crates/canon-cli/tests/artifact_ingest.rs",
        "crates/canon-cli/tests/dry_run.rs",
        "crates/canon-cli/tests/query_plugin.rs",
        "crates/canon-cli/tests/support/mod.rs",
    ] {
        let text = std::fs::read_to_string(root.join(path)).unwrap();
        let rest = text
            .replace("openspec_change_slug", "")
            .replace("openspecChangeSlug", "");
        assert!(
            !rest.to_lowercase().contains("openspec"),
            "{path} spells the word beyond the field name"
        );
    }
}

// ── migrate.release054.04 ──

/// migrate.release054.04 (failure path): a repository with an old change tree under the removed dialect's directory migrates like any
/// other: `migrate` moves nothing of it, names no change, refuses nothing, and leaves the tree and the `plans:` entry as they were.
#[test]
fn migrate_release054_04_an_old_change_tree_is_left_where_it_is() {
    let dir = repo_with(REMOVED_SOURCE);
    let repo = dir.path();
    write(
        repo,
        "openspec/changes/old/proposal.md",
        "## Why\n\nHistory.\n",
    );
    write(
        repo,
        "openspec/changes/old/tasks.md",
        "- [ ] 1 Done long ago\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "an old change tree"]);
    let canon_yaml = std::fs::read(repo.join("canon.yaml")).unwrap();
    let old_tree: BTreeMap<_, _> = tree(repo)
        .into_iter()
        .filter(|(path, _)| path.starts_with("openspec"))
        .collect();

    let preview = canon(repo, &["migrate"]);
    let doc = body(&preview);
    assert_eq!(preview.status.code(), Some(0), "{doc}");
    assert!(
        !doc.to_string().contains("openspec"),
        "the plan names nothing of the old tree: {doc}"
    );
    let digest = doc["data"]["planDigest"].as_str().unwrap().to_string();
    let committed = canon(repo, &["migrate", "--commit", "--plan-digest", &digest]);
    assert_eq!(committed.status.code(), Some(0), "{}", body(&committed));
    let after = tree(repo);
    let old_after: BTreeMap<_, _> = after
        .iter()
        .filter(|(path, _)| path.starts_with("openspec"))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect();
    assert_eq!(
        old_after, old_tree,
        "the old tree is where it was, byte for byte"
    );
    assert_eq!(after[Path::new("canon.yaml")], canon_yaml);
}

// ── plans.release054.05 ──

/// plans.release054.05: `status --json` still carries the `Source:` line of a canon brief as `briefs[].source`; a change that has
/// only an external proposal has no canon brief, so it reads as `briefExists: false` with no `source`, and the proposal's own
/// `Approved:` line is never looked for.
#[test]
fn plans_release054_05_a_brief_source_is_the_canon_briefs_source_line_only() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "canon.yaml", STORAGE);
    for args in [
        &[
            "subjects", "create", "--id", "s1", "--domain", "d", "--title", "S1",
        ][..],
        &[
            "subjects", "create", "--id", "s2", "--domain", "d", "--title", "S2",
        ][..],
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "c1",
            "--subject",
            "s1",
            "--title",
            "One",
        ][..],
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "c2",
            "--subject",
            "s2",
            "--title",
            "Two",
        ][..],
        &["subjects", "move", "s1", "--to", "specced"][..],
        &["subjects", "move", "s2", "--to", "specced"][..],
        &["subjects", "move", "s1", "--to", "building"][..],
        &["subjects", "move", "s2", "--to", "building"][..],
    ] {
        let out = canon(repo, args);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", body(&out));
    }
    let briefs = |repo: &Path, subject: &str| -> Vec<Value> {
        let doc = body(&canon(repo, &["status"]));
        doc["data"]["subjects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == subject)
            .unwrap_or_else(|| panic!("{doc}"))["briefs"]
            .as_array()
            .unwrap_or_else(|| panic!("{doc}"))
            .clone()
    };

    // The canon brief of `c1` points at an external plan.
    write(
        repo,
        ".canon/changes/c1/brief.md",
        "Source: docs/plans/c1.md\n\n## Why\n\nAn external plan.\n",
    );
    let all = briefs(repo, "s1");
    let c1 = all
        .iter()
        .find(|b| b["change"] == "c1")
        .unwrap_or_else(|| panic!("{all:?}"));
    assert_eq!(c1["source"], "docs/plans/c1.md", "{c1}");
    assert_eq!(c1["briefExists"], true, "{c1}");

    // `c2` has no canon brief, only a proposal under the removed dialect's directory.
    std::fs::remove_file(repo.join(".canon/changes/c2/brief.md")).unwrap();
    write(
        repo,
        "openspec/changes/c2/proposal.md",
        "## Why\n\nExternal.\n\nApproved: ana 2026-10-12 — \"go\"\n",
    );
    let all = briefs(repo, "s2");
    let c2 = all
        .iter()
        .find(|b| b["change"] == "c2")
        .unwrap_or_else(|| panic!("{all:?}"));
    assert_eq!(c2["briefExists"], false, "{c2}");
    assert!(
        c2.get("source").is_none(),
        "no source is found for it: {c2}"
    );
    assert_eq!(c2["enforced"], false, "{c2}");
}
