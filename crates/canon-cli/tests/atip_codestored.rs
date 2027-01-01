//! `canon-0-36-codes-stored` (scenarios `atip.codestored.01-08`, `.12`, `.13`): a failure to read a file or state is told by its cause, not by "unreadable".
//!
//! - a path the caller named that is not there is `NOT_FOUND`, a read the system refuses is `DENIED`, a file a person edits that is wrong is
//!   `INVALID`, state canon wrote that is broken is `CORRUPT`, and only an operating-system error a repeat can pass is `UNAVAILABLE`, the one
//!   code of these that is retryable (atip/1 spec 7.2.2, 7.2.3, 8.3 and the contract author's 1.3 rules);
//! - a target that cannot be written is `WRITE_DENIED` or `WRITE_INVALID`, known before anything is changed.
//!
//! Tests are named by scenario id (`atip_codestored_01_…` proves `atip.codestored.01`). A test that needs a read-only file says that it is skipped
//! as root, which ignores file modes, and does not pass without running.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/policy.rs"]
mod policy;
#[path = "support/records.rs"]
mod records;
mod support;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

fn canon(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "code-stored")
        .output()
        .expect("spawn canon binary")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn ok(dir: &Path, args: &[&str]) -> Output {
    let out = canon(dir, args);
    assert!(out.status.success(), "{args:?}: {}", text(&out));
    out
}

fn git(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap()
            .success(),
        "git {args:?}"
    );
}

/// A repo with a subject, a change with a brief, a feature and a scenario, committed.
fn scratch_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    ok(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        repo,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    ok(
        repo,
        &[
            "features",
            "create",
            "--id",
            "auth.login",
            "--title",
            "Login",
        ],
    );
    ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.01",
            "--title",
            "Sign in",
            "--feature",
            ".canon/specs/kind=feature/area=auth/login.feature",
        ],
    );
    ok(repo, &["inventory", "sync"]);
    git(repo, &["init", "-q"]);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// A mode set on a path for the length of a test; the original comes back when it is dropped, so the temp dir can be removed.
struct Mode {
    path: PathBuf,
    original: fs::Permissions,
}

impl Mode {
    fn set(path: &Path, mode: u32) -> Self {
        let original = fs::metadata(path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .permissions();
        let mut changed = original.clone();
        changed.set_mode(mode);
        fs::set_permissions(path, changed).unwrap();
        Self {
            path: path.to_path_buf(),
            original,
        }
    }
}

impl Drop for Mode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.original.clone());
    }
}

/// Whether this process is stopped by a mode (root is not); says so when it is not, so a skip is visible.
fn enforces_modes() -> bool {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("probe");
    fs::write(&file, b"x").unwrap();
    let _guard = Mode::set(&file, 0o000);
    let enforced = fs::read(&file).is_err();
    if !enforced {
        eprintln!(
            "skipped: this process can read a file whose mode is 000 (running as root?), so a refused read cannot be shown"
        );
    }
    enforced
}

/// Every file and directory under `root` with the bytes of each file, but `.git` and the derived record index.
fn listing(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().display().to_string();
            if relative == ".git" || records::is_derived_index(&path) {
                continue;
            }
            if path.is_dir() {
                found.insert(relative, None);
                walk(root, &path, found);
            } else {
                found.insert(relative, fs::read(&path).ok());
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

/// The refusal `out` is: exit 2, the code and retryable value the registry gives it, no data, and a message and a hint.
fn assert_refusal(out: &Output, code: &str, retryable: bool) -> Value {
    let document = json(out);
    assert_eq!(out.status.code(), Some(2), "{document}");
    assert_eq!(document["ok"], false, "{document}");
    assert_eq!(document["error"]["code"], code, "{document}");
    assert_eq!(document["error"]["retryable"], retryable, "{document}");
    assert!(
        document.get("data").is_none(),
        "a refusal carries no data: {document}"
    );
    assert!(
        document["error"]["hint"]["text"]
            .as_str()
            .is_some_and(|hint| !hint.is_empty()),
        "the refusal says what to do: {document}"
    );
    document
}

// ------------------------------------------------------------------ F1: a file read by its cause

/// atip.codestored.01: a brief that cannot be read is `BRIEF_DENIED` (the system refuses), `BRIEF_INVALID` (not UTF-8 text, or a directory stands
/// where the file belongs) or `BRIEF_NOT_FOUND` (the change has none); each exits 2, is not retryable and writes nothing; the same call passes
/// once the brief is back.
#[test]
fn atip_codestored_01_an_unreadable_brief_is_denied_invalid_or_not_found_by_its_cause() {
    let dir = scratch_repo();
    let repo = dir.path();
    let brief = repo.join(".canon/changes/add-login/brief.md");
    let original = fs::read(&brief).unwrap();

    // The same call on a brief that is there passes.
    ok(repo, &["briefs", "get", "add-login", "--body", "--json"]);

    // A change that has no brief is NOT_FOUND.
    assert_refusal(
        &canon(repo, &["briefs", "get", "no-such-change", "--json"]),
        "BRIEF_NOT_FOUND",
        false,
    );

    // Not UTF-8 text is INVALID: the file is the person's to fix.
    fs::write(&brief, [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let before = listing(repo);
    for args in [
        &["briefs", "get", "add-login", "--body", "--json"][..],
        &["briefs", "check", "add-login", "--json"][..],
    ] {
        assert_refusal(&canon(repo, args), "BRIEF_INVALID", false);
    }
    assert_eq!(listing(repo), before, "a refused read writes nothing");

    // A directory where the file belongs is INVALID (EISDIR), not UNAVAILABLE: a repeat cannot pass.
    fs::remove_file(&brief).unwrap();
    fs::create_dir(&brief).unwrap();
    assert_refusal(
        &canon(repo, &["briefs", "check", "add-login", "--json"]),
        "BRIEF_INVALID",
        false,
    );
    fs::remove_dir(&brief).unwrap();

    // A read the system refuses is DENIED.
    fs::write(&brief, &original).unwrap();
    if enforces_modes() {
        let guard = Mode::set(&brief, 0o000);
        let before = listing(repo);
        assert_refusal(
            &canon(repo, &["briefs", "check", "add-login", "--json"]),
            "BRIEF_DENIED",
            false,
        );
        assert_eq!(listing(repo), before, "a refused read writes nothing");
        drop(guard);
    }
    ok(repo, &["briefs", "get", "add-login", "--body", "--json"]);
}

/// atip.codestored.02: canon.yaml that cannot be read is `CONFIG_DENIED` (the system refuses) or `CONFIG_INVALID` (it does not parse: a file the
/// user edits is a value the user gave); each exits 2, is not retryable and writes nothing. The signature file, the spec root and the plan
/// document are the next tests.
#[test]
fn atip_codestored_02_a_config_is_told_by_its_cause() {
    let dir = scratch_repo();
    let repo = dir.path();

    // canon.yaml that does not parse: INVALID. The word `CONFIG_UNREADABLE` is gone from every error.
    let canon_yaml = repo.join("canon.yaml");
    let good = fs::read(&canon_yaml).unwrap();
    fs::write(&canon_yaml, "storage: [not, a, mapping\n").unwrap();
    let before = listing(repo);
    let invalid = assert_refusal(
        &canon(repo, &["inventory", "sync", "--json"]),
        "CONFIG_INVALID",
        false,
    );
    assert!(
        !invalid.to_string().contains("CONFIG_UNREADABLE"),
        "{invalid}"
    );
    assert_eq!(listing(repo), before, "a refused read writes nothing");
    fs::write(&canon_yaml, &good).unwrap();

    // canon.yaml the system refuses: DENIED.
    if enforces_modes() {
        let guard = Mode::set(&canon_yaml, 0o000);
        assert_refusal(
            &canon(repo, &["inventory", "sync", "--json"]),
            "CONFIG_DENIED",
            false,
        );
        drop(guard);
    }
    ok(repo, &["inventory", "sync", "--json"]);
}

/// atip.codestored.02: a spec root directory of canon.yaml the system refuses is `SPEC_ROOT_DENIED` and one that is no directory
/// `SPEC_ROOT_INVALID` (`brief check` of a building change reads it); a malformed `specs:` section is `CONFIG_INVALID` with the reason `SPECS`
/// from `brief check` and from `inventory sync` alike, never a `SPEC_ROOT_*` code; each exits 2, is not retryable and writes nothing.
#[test]
fn atip_codestored_02_a_spec_root_on_disk_is_denied_or_invalid_and_a_malformed_specs_section_is_the_configs()
 {
    let dir = approved_repo();
    let repo = dir.path();
    let check = ["briefs", "check", "c-checkout", "--json"];
    assert_eq!(
        json(&ok(repo, &check))["data"]["phase"],
        "building",
        "the brief is judged against its flow scenarios"
    );
    let before = listing(repo);
    let specs = repo.join("specs");

    // A spec root directory the system refuses is DENIED.
    if enforces_modes() {
        let guard = Mode::set(&specs, 0o000);
        assert_refusal(&canon(repo, &check), "SPEC_ROOT_DENIED", false);
        drop(guard);
    }

    // A file where the spec root directory belongs is INVALID (ENOTDIR), and a repeat cannot pass it.
    let moved = repo.join("specs.moved");
    fs::rename(&specs, &moved).unwrap();
    fs::write(&specs, "not a directory").unwrap();
    assert_refusal(&canon(repo, &check), "SPEC_ROOT_INVALID", false);
    fs::remove_file(&specs).unwrap();
    fs::rename(&moved, &specs).unwrap();
    assert_eq!(listing(repo), before, "a refused read writes nothing");
    ok(repo, &check);

    // A malformed `specs:` section is the config's, from every command that reads it.
    let canon_yaml = repo.join("canon.yaml");
    let good = fs::read_to_string(&canon_yaml).unwrap();
    assert!(good.contains("      root: specs"), "{good}");
    fs::write(
        &canon_yaml,
        good.replace("      root: specs", "      root: [x]"),
    )
    .unwrap();
    let before = listing(repo);
    for args in [&check[..], &["inventory", "sync", "--json"][..]] {
        let refusal = assert_refusal(&canon(repo, args), "CONFIG_INVALID", false);
        assert_eq!(refusal["error"]["reason"], "SPECS", "{args:?}: {refusal}");
    }
    assert_eq!(listing(repo), before, "a refused read writes nothing");
}

/// atip.codestored.02: a plan document `task done` cannot read is `PLAN_CORPUS_DENIED` (the system refuses it); a plan document with no row for
/// the task is `PLAN_DOCUMENT_INVALID`; each exits 2, is not retryable and writes nothing, and the same call passes the document check once the
/// row is back (it goes on to its own check of the task's evidence).
#[test]
fn atip_codestored_02_a_plan_document_that_cannot_be_read_is_denied_and_one_without_the_row_is_invalid()
 {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    fs::write(repo.join("canon.yaml"), "storage:\n  mode: local\n").unwrap();
    fs::create_dir_all(repo.join(".canon/changes/widget")).unwrap();
    fs::write(
        repo.join(".canon/changes/widget/brief.md"),
        "## Why\n\nWidgets.\n",
    )
    .unwrap();
    let tasks = repo.join(".canon/changes/widget/tasks.md");
    fs::write(&tasks, "- [ ] 1 wire it\n").unwrap();
    let done = ["tasks", "done", "1", "--parent", "widget", "--json"];

    // The row is there: the call gets past the document and asks for the task's evidence.
    let first = canon(repo, &done);
    assert_eq!(
        json(&first)["error"]["code"],
        "TASK_EVIDENCE_REQUIRED",
        "{}",
        text(&first)
    );
    let before = listing(repo);

    // The document the system refuses is DENIED.
    if enforces_modes() {
        let guard = Mode::set(&tasks, 0o000);
        assert_refusal(&canon(repo, &done), "PLAN_CORPUS_DENIED", false);
        drop(guard);
    }

    // No row for the task is INVALID: the document is a file people edit.
    fs::write(&tasks, "- [ ] 2 wire something else\n").unwrap();
    assert_refusal(&canon(repo, &done), "PLAN_DOCUMENT_INVALID", false);
    fs::write(&tasks, "- [ ] 1 wire it\n").unwrap();
    assert_eq!(listing(repo), before, "a refused call writes nothing");
    assert_eq!(
        json(&canon(repo, &done))["error"]["code"],
        "TASK_EVIDENCE_REQUIRED"
    );
}

// ------------------------------------------------------------------ F2: state canon wrote

const REGIME: &str = "dev/canon/join-spine/9c93d024b1a2";

/// atip.codestored.03: a dispatch manifest canon wrote that is broken, or whose run id differs from its file name, is
/// `DISPATCH_MANIFEST_CORRUPT` (exit 2); one the system refuses is `DISPATCH_MANIFEST_DENIED`; the same state is a warning of the old name when a
/// command only lists runs; mending the manifest lets the next call through.
#[test]
fn atip_codestored_03_a_broken_dispatch_manifest_is_corrupt_and_mending_it_lets_the_call_through() {
    let dir = scratch_repo();
    let repo = dir.path();
    let begun = json(&ok(
        repo,
        &[
            "runs", "create", "--role", "dev", "--regime", REGIME, "--json",
        ],
    ));
    let run_id = begun["data"]["runId"]
        .as_str()
        .expect("the run id")
        .to_string();
    let manifest = repo.join(".canon/dispatch").join(format!("{run_id}.json"));
    let good = fs::read(&manifest).unwrap();

    // Not a Run record: CORRUPT, nothing is written.
    fs::write(&manifest, "{ not json").unwrap();
    let before = listing(repo);
    assert_refusal(
        &canon(
            repo,
            &[
                "runs",
                "end",
                &run_id,
                "--run-outcome",
                "succeeded",
                "--json",
            ],
        ),
        "DISPATCH_MANIFEST_CORRUPT",
        false,
    );
    assert_eq!(listing(repo), before, "a refused end writes nothing");

    // A command that only lists runs warns under the name the warning keeps.
    let listed = canon(repo, &["runs", "diff", "--json"]);
    assert!(
        json(&listed)["meta"]["warnings"]
            .to_string()
            .contains("DISPATCH_MANIFEST_UNREADABLE"),
        "{}",
        text(&listed)
    );
    assert_eq!(listed.status.code(), Some(0), "{}", text(&listed));

    // A manifest filed under another run id is CORRUPT too.
    let mut other: Value = serde_json::from_slice(&good).unwrap();
    other["run_id"] = Value::String("01ARZ3NDEKTSV4RRFFQ69G5FAV".to_string());
    fs::write(&manifest, serde_json::to_vec(&other).unwrap()).unwrap();
    assert_refusal(
        &canon(
            repo,
            &[
                "runs",
                "end",
                &run_id,
                "--run-outcome",
                "succeeded",
                "--json",
            ],
        ),
        "DISPATCH_MANIFEST_CORRUPT",
        false,
    );

    // A manifest that is no run record in another way is CORRUPT too, judged before anything is written: bytes that are not UTF-8 text, a
    // directory where the file belongs.
    let end = [
        "runs",
        "end",
        &run_id,
        "--run-outcome",
        "succeeded",
        "--json",
    ];
    fs::write(&manifest, [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let before = listing(repo);
    assert_refusal(&canon(repo, &end), "DISPATCH_MANIFEST_CORRUPT", false);
    assert_eq!(listing(repo), before, "a refused end writes nothing");
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();
    assert_refusal(&canon(repo, &end), "DISPATCH_MANIFEST_CORRUPT", false);
    fs::remove_dir(&manifest).unwrap();

    // A manifest the system refuses is DENIED, not WRITE_DENIED: the read is judged before the writability of the manifest, whatever its mode
    // (000 refuses the read and the write, 200 only the read), and so is a `.canon/dispatch` directory this user may not enter.
    fs::write(&manifest, &good).unwrap();
    if enforces_modes() {
        for mode in [0o000, 0o200] {
            let guard = Mode::set(&manifest, mode);
            assert_refusal(&canon(repo, &end), "DISPATCH_MANIFEST_DENIED", false);
            drop(guard);
        }
        let guard = Mode::set(&repo.join(".canon/dispatch"), 0o000);
        assert_refusal(&canon(repo, &end), "DISPATCH_MANIFEST_DENIED", false);
        drop(guard);
        assert_eq!(
            fs::read(&manifest).unwrap(),
            good,
            "a refused end leaves the manifest as it was"
        );
    }

    // The mended manifest ends the run.
    ok(
        repo,
        &[
            "runs",
            "end",
            &run_id,
            "--run-outcome",
            "succeeded",
            "--json",
        ],
    );
}

const POLICY_WITH_REVIEW: &str = "lint:\n  rules:\n    review-missing: error\n    open-blocker: error\n    blocker-unverified: error\n    case-missing: { level: error, options: { cases: [failure] } }\n";

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The shippable conformance repo, with its policy written and approved by a human.
fn approved_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../conformance/cases/subject-ship-allowed/repo"),
        dir.path(),
    );
    policy::put(dir.path(), POLICY_WITH_REVIEW);
    ok(
        dir.path(),
        &[
            "policy",
            "approve",
            "--approver",
            "human",
            "--note",
            "reviewed",
        ],
    );
    dir
}

/// atip.codestored.04: a policy approval file that does not parse refuses the ship and the reopen with `POLICY_APPROVAL_CORRUPT` at exit 2, one the
/// system refuses with `POLICY_APPROVAL_DENIED`, and `--override-reason` passes neither; `gate check` still answers with its own exit 1.
#[test]
fn atip_codestored_04_a_broken_policy_approval_refuses_the_ship_with_exit_2_and_no_override_passes_it()
 {
    let dir = approved_repo();
    let repo = dir.path();
    let approval = repo.join(".canon/policy.approval.json");
    let good = fs::read(&approval).unwrap();

    fs::write(&approval, "{ not json").unwrap();
    for extra in [&[][..], &["--override-reason", "ship it"][..]] {
        let mut args = vec!["subjects", "move", "checkout", "--to", "shipped", "--json"];
        args.extend_from_slice(extra);
        assert_refusal(&canon(repo, &args), "POLICY_APPROVAL_CORRUPT", false);
    }
    let gate = canon(repo, &["gate", "check"]);
    assert_eq!(
        gate.status.code(),
        Some(1),
        "the check's own answer stays exit 1: {}",
        text(&gate)
    );
    let shown = canon(repo, &["subjects", "get", "checkout"]);
    assert!(
        text(&shown).contains("verifying"),
        "the refused ship left the subject verifying"
    );

    fs::write(&approval, &good).unwrap();
    if enforces_modes() {
        let guard = Mode::set(&approval, 0o000);
        assert_refusal(
            &canon(
                repo,
                &[
                    "subjects",
                    "move",
                    "checkout",
                    "--to",
                    "shipped",
                    "--override-reason",
                    "ship it",
                    "--json",
                ],
            ),
            "POLICY_APPROVAL_DENIED",
            false,
        );
        drop(guard);
    }

    // The approval back in place: the ship goes on to its own checks (the approved policy requires a review the repo lacks).
    let ship = canon(
        repo,
        &["subjects", "move", "checkout", "--to", "shipped", "--json"],
    );
    assert_eq!(
        json(&ship)["error"]["code"],
        "SUBJECT_APPROVAL_REQUIRED",
        "{}",
        text(&ship)
    );
}

/// atip.codestored.05: a `--repo` that is no repository is `REPO_INVALID` and a ledger the system refuses `REPO_DENIED`; each exits 2, is not
/// retryable and writes nothing. There is no code for a ledger record that does not parse: every reader skips such a record and `status` warns
/// (`LEDGER_RECORDS_UNREADABLE`), so no command refuses on one, and the registry holds no `LEDGER_CORRUPT`.
#[test]
fn atip_codestored_05_a_repository_that_cannot_be_read_is_invalid_or_denied() {
    let dir = scratch_repo();
    let repo = dir.path();

    // The path given as the repository does not exist.
    let missing = repo.join("no-such-repo");
    let out = canon(
        repo,
        &[
            "dashboard",
            "--repo",
            missing.to_str().unwrap(),
            "--port",
            "0",
            "--json",
        ],
    );
    assert_refusal(&out, "REPO_INVALID", false);
    assert!(!missing.exists(), "the refused repo was created");

    let subject_dir = repo.join(".canon/ledger/kind=subject");

    // The ledger the system refuses is DENIED.
    if enforces_modes() {
        let before = listing(repo);
        let guard = Mode::set(&subject_dir, 0o000);
        let out = canon(repo, &["subjects", "get", "demo", "--json"]);
        assert_refusal(&out, "REPO_DENIED", false);
        drop(guard);
        assert_eq!(listing(repo), before, "a refused read writes nothing");
    }
    ok(repo, &["subjects", "get", "demo", "--json"]);
}

// ------------------------------------------------------------------ F3: the repository write lock

/// atip.codestored.06: a write that waited for the repository write lock to the end starts nothing and answers `REPO_LOCK_UNAVAILABLE` (exit 2,
/// retryable); once the lock is free the same call writes.
#[test]
fn atip_codestored_06_a_write_that_waits_in_vain_for_the_lock_is_unavailable_and_retryable() {
    let dir = scratch_repo();
    let repo = dir.path();
    let args = [
        "subjects", "create", "--id", "second", "--domain", "dev", "--title", "Second", "--json",
    ];
    let held = canon_store::file_lock::FileLock::acquire(
        &repo.join(".canon/repo-write.lock"),
        std::time::Duration::ZERO,
    )
    .expect("take the lock");

    let before = listing(repo);
    let short = hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "code-stored")
        .env("CANON_TEST_REPO_LOCK_WAIT_MS", "200")
        .output()
        .unwrap();
    assert_refusal(&short, "REPO_LOCK_UNAVAILABLE", true);
    assert_eq!(
        listing(repo),
        before,
        "a write that waited in vain started nothing"
    );

    drop(held);
    ok(repo, &args);
}

// ------------------------------------------------------------------ the refusals the codes-refusals review folded in

/// atip.codestored.02 (the refusals of `inventory sync`, `plugin sync` and the retention stores): an unreadable canon.yaml is `CONFIG_DENIED` and one
/// that does not parse `CONFIG_INVALID` for `inventory sync` and `plugin sync`; a purge or export says `RETENTION_STORE_DENIED` for a canon.yaml the
/// system refuses and `RETENTION_STORE_INVALID` for one that does not parse (never the retryable `RETENTION_STORE_UNAVAILABLE`); `policy approve` on
/// a policy this user may not read is `POLICY_DENIED`. Each exits 2 and writes nothing.
#[test]
fn atip_codestored_02_sync_retention_and_policy_approve_tell_a_refused_read_from_a_broken_file() {
    let dir = scratch_repo();
    let repo = dir.path();
    let canon_yaml = repo.join("canon.yaml");
    let good = fs::read(&canon_yaml).unwrap();
    let export = [
        "export", "--kind", "subject", "--output", "out.json", "--json",
    ];
    let purge = [
        "purge",
        "--kind",
        "trajectory",
        "--before",
        "2099-01-01T00:00:00Z",
        "--json",
    ];
    let sync = ["plugins", "sync", "porting", "--json"];
    let inventory = ["inventory", "sync", "--json"];

    fs::write(&canon_yaml, "storage: [\n").unwrap();
    let before = listing(repo);
    for args in [&inventory[..], &sync[..]] {
        assert_refusal(&canon(repo, args), "CONFIG_INVALID", false);
    }
    for args in [&export[..], &purge[..]] {
        assert_refusal(&canon(repo, args), "RETENTION_STORE_INVALID", false);
    }
    assert_eq!(listing(repo), before, "a refused read writes nothing");
    fs::write(&canon_yaml, &good).unwrap();

    if enforces_modes() {
        let before = listing(repo);
        let guard = Mode::set(&canon_yaml, 0o000);
        for args in [&inventory[..], &sync[..]] {
            assert_refusal(&canon(repo, args), "CONFIG_DENIED", false);
        }
        for args in [&export[..], &purge[..]] {
            assert_refusal(&canon(repo, args), "RETENTION_STORE_DENIED", false);
        }
        drop(guard);

        let policy = repo.join(".canon/policy.yaml");
        let guard = Mode::set(&policy, 0o000);
        assert_refusal(
            &canon(
                repo,
                &["policy", "approve", "--approver", "human", "--json"],
            ),
            "POLICY_DENIED",
            false,
        );
        drop(guard);
        assert_eq!(listing(repo), before, "a refused read writes nothing");
    }
}

// ------------------------------------------------------------------ F4: a target that cannot be written

/// atip.codestored.08: a target that cannot be written is `WRITE_DENIED` when it is read-only and `WRITE_INVALID` when its directory is missing or no
/// directory, both exit 2, not retryable, known before anything changes.
#[test]
fn atip_codestored_08_an_unwritable_target_is_denied_or_invalid() {
    let dir = scratch_repo();
    let repo = dir.path();

    // The directory of the output file is missing, and a file stands where it belongs.
    let before = listing(repo);
    assert_refusal(
        &canon(
            repo,
            &[
                "export",
                "--kind",
                "subject",
                "--output",
                "missing-dir/out.json",
                "--json",
            ],
        ),
        "WRITE_INVALID",
        false,
    );
    fs::write(repo.join("a-file"), "x").unwrap();
    assert_refusal(
        &canon(
            repo,
            &[
                "export",
                "--kind",
                "subject",
                "--output",
                "a-file/out.json",
                "--json",
            ],
        ),
        "WRITE_INVALID",
        false,
    );
    fs::remove_file(repo.join("a-file")).unwrap();
    assert_eq!(listing(repo), before, "a refused write changes nothing");

    // A read-only directory is DENIED.
    if enforces_modes() {
        let out_dir = repo.join("out");
        fs::create_dir(&out_dir).unwrap();
        let before = listing(repo);
        let guard = Mode::set(&out_dir, 0o555);
        assert_refusal(
            &canon(
                repo,
                &[
                    "export",
                    "--kind",
                    "subject",
                    "--output",
                    "out/out.json",
                    "--json",
                ],
            ),
            "WRITE_DENIED",
            false,
        );
        drop(guard);
        assert_eq!(listing(repo), before, "a refused write changes nothing");
    }
}

// ------------------------------------------------------------------ a fault in canon.yaml, and a path in the wrong state

/// atip.codestored.12: a fault in a section of the user-edited canon.yaml is the config's, never the repository's: a canon.yaml that is a directory is
/// `CONFIG_INVALID` (a wrong path is the file's to
/// fix, not a missing file); a change directory this user may not enter is `BRIEF_DENIED`, not `BRIEF_NOT_FOUND`. Each exits 2, is not retryable
/// and writes nothing.
#[test]
fn atip_codestored_12_a_fault_in_canon_yaml_is_the_configs_and_a_path_in_the_wrong_state_is_told_as_what_it_is()
 {
    let dir = scratch_repo();
    let repo = dir.path();
    let canon_yaml = repo.join("canon.yaml");
    let good = fs::read_to_string(&canon_yaml).unwrap();

    // canon.yaml that is a directory.
    fs::remove_file(&canon_yaml).unwrap();
    fs::create_dir(&canon_yaml).unwrap();
    for args in [
        &["subjects", "get", "demo", "--json"][..],
        &["status", "--json"][..],
    ] {
        assert_refusal(&canon(repo, args), "CONFIG_INVALID", false);
    }
    fs::remove_dir(&canon_yaml).unwrap();
    fs::write(&canon_yaml, &good).unwrap();
    ok(repo, &["subjects", "get", "demo", "--json"]);

    // A change directory the system refuses: the brief is there, so the answer is DENIED.
    if enforces_modes() {
        let before = listing(repo);
        let guard = Mode::set(&repo.join(".canon/changes/add-login"), 0o000);
        for args in [
            &["briefs", "get", "add-login", "--json"][..],
            &["briefs", "check", "add-login", "--json"][..],
        ] {
            assert_refusal(&canon(repo, args), "BRIEF_DENIED", false);
        }
        drop(guard);
        assert_eq!(listing(repo), before, "a refused read writes nothing");
    }
    ok(repo, &["briefs", "get", "add-login", "--json"]);
}

// ------------------------------------------------------------------ the stores of a purge or an export

/// atip.codestored.13: a stored Parquet file of `.canon/learn` that does not decode is `RETENTION_STORE_CORRUPT`, not retryable; it exits 2 with a hint
/// that says what to do and writes nothing.
#[test]
fn atip_codestored_13_a_stored_object_that_does_not_decode_is_corrupt() {
    let dir = scratch_repo();
    let repo = dir.path();
    // A trajectory file canon wrote that is not a Parquet file.
    fs::create_dir_all(repo.join(".canon/learn/trajectories")).unwrap();
    fs::write(
        repo.join(".canon/learn/trajectories/broken.parquet"),
        "not parquet",
    )
    .unwrap();
    let before = listing(repo);
    assert_refusal(
        &canon(
            repo,
            &[
                "purge",
                "--kind",
                "trajectory",
                "--before",
                "2099-01-01T00:00:00Z",
                "--json",
            ],
        ),
        "RETENTION_STORE_CORRUPT",
        false,
    );
    assert_eq!(listing(repo), before, "a refused purge writes nothing");
}
