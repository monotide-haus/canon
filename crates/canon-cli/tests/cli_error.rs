//! The shared error contract (0.20 D3, atip/1 L0 since 0.33): every refusal
//! and operational failure carries a stable `code`, in the same two shapes.
//! Human mode puts `canon: <CODE>: <message>` on stderr (then indented
//! `field:`, `expected:`, `hint:` lines); `--json` puts
//! `{"error":{"code","message","retryable",…}}` on stdout. Exit codes come
//! only from the registry row. Against the actually-built `canon` binary.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

/// Makes `repo` a git work tree with one commit, which every revision-bound
/// write needs.
fn git_seed(repo: &Path) {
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
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

fn ok(repo: &Path, args: &[&str]) {
    let out = run(repo, args);
    assert!(out.status.success(), "{args:?}: {}", stderr(&out));
}

/// The `error` object of a `--json` failure, with the whole shape asserted.
fn json_error(out: &Output) -> Value {
    let body: Value = serde_json::from_str(&stdout(out))
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", stdout(out)));
    let error = body
        .get("error")
        .unwrap_or_else(|| panic!("no `error` object: {body}"))
        .clone();
    let problem = atip::check::contract_problem(atip::schema::Shape::Error, &error);
    assert!(problem.is_none(), "{problem:?}: {error}");
    error
}

/// The code a human-mode failure puts on its first stderr line:
/// `canon: <CODE>: <message>`.
fn human_code(out: &Output) -> String {
    let err = stderr(out);
    assert!(
        stdout(out).is_empty(),
        "a human-mode failure leaves stdout empty: {}",
        stdout(out)
    );
    let line = err
        .lines()
        .next()
        .unwrap_or_else(|| panic!("nothing on stderr"));
    let rest = line
        .strip_prefix("canon: ")
        .unwrap_or_else(|| panic!("first stderr line is not `canon: <CODE>: <message>`: {err}"));
    let (code, _) = rest
        .split_once(": ")
        .unwrap_or_else(|| panic!("no `: ` after the code: {line}"));
    assert!(
        code.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'),
        "{code}"
    );
    code.to_string()
}

fn brief_path(repo: &Path) -> std::path::PathBuf {
    repo.join(".canon/changes/add-login/brief.md")
}

/// A repo with subject `demo`, change `add-login` (a placeholder-free brief
/// that is not yet approved) and one task, so `evidence add` and `gate task`
/// have something to refuse.
fn repo_with_unapproved_brief() -> TempDir {
    let dir = TempDir::new().unwrap();
    git_seed(dir.path());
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
    let tasks = repo.join(".canon/changes/add-login/tasks.md");
    let mut text =
        std::fs::read_to_string(&tasks).unwrap_or_else(|_| "# Tasks: Add login\n".to_string());
    text.push_str("\n- [ ] 1 Write the failure-path scenarios\n");
    std::fs::write(&tasks, text).unwrap();
    ok(repo, &["ingest-plans"]);
    assert!(brief_path(repo).is_file());
    dir
}

#[test]
fn evidence_add_on_an_unapproved_brief_is_refused_with_its_code_and_the_next_step() {
    let dir = repo_with_unapproved_brief();
    let out = run(
        dir.path(),
        &[
            "evidence",
            "add",
            "--task",
            "add-login#1",
            "--class",
            "test-run",
            "--ref",
            "npm test",
            "--role",
            "implementer",
            "--actor",
            "impl",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(human_code(&out), "BRIEF_APPROVAL_REQUIRED");
    assert!(
        stderr(&out).contains("\n  hint: "),
        "the next step is its own hint line: {}",
        stderr(&out)
    );
}

#[test]
fn gate_task_without_evidence_is_blocked_with_its_code() {
    let dir = repo_with_unapproved_brief();
    let out = run(dir.path(), &["tasks", "done", "1", "--parent", "add-login"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(human_code(&out), "TASK_EVIDENCE_REQUIRED");
}

#[test]
fn finding_close_of_an_unknown_seq_is_refused() {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("canon.yaml"), "storage:\n  mode: local\n").unwrap();
    let out = run(
        dir.path(),
        &[
            "findings",
            "close",
            "some-change_1_9",
            "--disposition",
            "rejected",
            "--as",
            "reviewer",
            "--reason",
            "by design",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(human_code(&out), "FINDING_NOT_FOUND");
}

#[test]
fn query_scope_errors_and_unknown_kinds_have_codes_in_json_mode() {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);

    // A flag that does not apply to the kind: canon's own refusal.
    let out = run(
        repo,
        &[
            "query",
            "--kind",
            "subject",
            "--change",
            "add-login",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(json_error(&out)["code"], "QUERY_ARGUMENT_INVALID");

    // A kind that does not exist: clap rejects it, and `--json` still gets JSON.
    let out = run(repo, &["query", "--kind", "no-such-kind", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(json_error(&out)["code"], "INPUT_INVALID");
}

#[test]
fn init_over_a_finished_repo_is_unchanged_and_demo_init_over_it_is_refused() {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    let out = run(repo, &["init", "--no-harness", "--no-agents-md", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let shown: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(shown["data"]["unchanged"], true, "{shown}");
    assert!(
        shown["meta"].get("unchanged").is_none(),
        "unchanged moved from meta into data: {shown}"
    );
    let out = run(repo, &["demo-init", "--repo", "."]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(human_code(&out), "CONFIG_EXISTS");
}

#[test]
fn an_unknown_flag_is_a_usage_error_named_by_its_pointer_with_and_without_json() {
    let dir = TempDir::new().unwrap();
    let out = run(dir.path(), &["status", "--no-such-flag", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let error = json_error(&out);
    assert_eq!(
        (error["code"].as_str(), error["field"].as_str()),
        (Some("INPUT_INVALID"), Some("/noSuchFlag")),
        "{error}"
    );
    assert!(
        !error.to_string().contains("--no-such-flag"),
        "the option is named only by its pointer: {error}"
    );

    let out = run(dir.path(), &["status", "--no-such-flag"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stdout(&out).is_empty()
            && stderr(&out).contains("field: /noSuchFlag")
            && !stderr(&out).contains("--no-such-flag"),
        "{}",
        stderr(&out)
    );

    // Help is text for people: without --json it exits 0, and with --json it is refused (atip_helpjson_*).
    let out = run(dir.path(), &["status", "--help"]);
    assert_eq!(out.status.code(), Some(0));
    let out = run(dir.path(), &["status", "--help", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let error = json_error(&out);
    assert_eq!(
        (error["field"].as_str(), error["reason"].as_str()),
        (Some(""), Some("SYNTAX")),
        "{error}"
    );
}

#[test]
fn json_failures_from_a_command_with_its_own_flag_carry_code_message_hint_and_retryable() {
    let dir = repo_with_unapproved_brief();
    let repo = dir.path();

    let out = run(
        repo,
        &[
            "briefs",
            "approve",
            "--approver",
            "Ana",
            "--note",
            " ",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let error = json_error(&out);
    assert_eq!(
        (error["code"].as_str(), error["retryable"].as_bool()),
        (Some("APPROVAL_INVALID"), Some(false)),
        "{error}"
    );
    assert!(
        error["hint"]["text"]
            .as_str()
            .is_some_and(|hint| hint.contains("--note")),
        "{error}"
    );
    assert!(
        stderr(&out).is_empty(),
        "JSON mode writes nothing to stderr: {}",
        stderr(&out)
    );
    let human = run(
        repo,
        &["briefs", "approve", "--approver", "Ana", "--note", " "],
    );
    assert_eq!(
        human_code(&human),
        "APPROVAL_INVALID",
        "human mode says the same thing on stderr: {}",
        stderr(&human)
    );

    // Exits come from the registry: a missing brief is exit 2.
    let out = run(repo, &["briefs", "check", "no-such-change", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", stdout(&out));
    assert_eq!(json_error(&out)["code"], "BRIEF_NOT_FOUND");

    let out = run(
        repo,
        &[
            "subjects",
            "move",
            "no-such-subject",
            "--to",
            "specced",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(json_error(&out)["code"], "SUBJECT_NOT_FOUND");
}

// ───────────────────────────── the registry ─────────────────────────────

#[test]
fn every_code_declares_its_exit_and_retryability_and_the_d4_families_map_to_two() {
    for info in canon_cli::cli_error::all_codes() {
        assert!(
            !info.meaning.trim().is_empty(),
            "{} has no meaning",
            info.code
        );
        if info.code.ends_with("_NOT_FOUND")
            || info.code.ends_with("_UNREADABLE")
            || info.code.ends_with("_INVALID_ARGUMENT")
        {
            assert!(
                info.refused,
                "{} names a missing, unreadable or invalid input, so it is a refusal (exit 2)",
                info.code
            );
        }
    }
    let exit_of = |code: &str| {
        exit_of(
            canon_cli::cli_error::code_info(code)
                .unwrap_or_else(|| panic!("{code} is not registered")),
        )
    };
    assert_eq!(
        exit_of("BRIEF_CHECK_FAILED"),
        1,
        "`brief check` finding blockers is a finding"
    );
    assert_eq!(
        exit_of("BRIEF_INVALID"),
        2,
        "`brief approve` declining on blockers is a refusal: one code, one exit (D4)"
    );
    assert_eq!(exit_of("GATE_CHECK_FAILED"), 1);
    assert_eq!(exit_of("CONFIG_REQUIRED"), 2);
    assert_eq!(exit_of("INPUT_INVALID"), 2);
    assert_eq!(
        exit_of("POLICY_APPROVAL_CORRUPT"),
        2,
        "a broken approval refuses the ship before it runs (codes-stored): exit 2, like every refusal"
    );
    assert!(
        canon_cli::cli_error::code_info("DISPATCH_RUN_UNAVAILABLE")
            .unwrap()
            .retryable,
        "a concurrent close is the retryable case"
    );
    assert!(
        !canon_cli::cli_error::code_info("INPUT_INVALID")
            .unwrap()
            .retryable
    );
}

#[test]
fn a_cli_error_takes_its_exit_and_retryability_from_the_registry() {
    use canon_cli::cli_error::{CliErrorExt as _, failed, refused};
    assert_eq!(refused("BRIEF_NOT_FOUND", "x").exit(), 2);
    assert_eq!(
        failed("BRIEF_NOT_FOUND", "x").exit(),
        2,
        "the constructor does not choose the exit"
    );
    assert_eq!(failed("GATE_CHECK_FAILED", "x").exit(), 1);
    assert!(refused("DISPATCH_RUN_UNAVAILABLE", "x").retryable());
}

/// The exit of a registry row: 2 when the code is a refusal, 1 when the command ran and stopped.
fn exit_of(info: &canon_cli::cli_error::CodeInfo) -> u8 {
    if info.refused {
        atip::EXIT_REFUSED
    } else {
        atip::EXIT_FAILED
    }
}
