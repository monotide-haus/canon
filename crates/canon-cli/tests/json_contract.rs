//! The `--json` contract (0.20 D2), against the built binary and over every
//! leaf command `canon schema` lists: each one accepts `--json`, writes
//! exactly one JSON value to stdout (a refusal counts), and a non-zero exit
//! carries a registered `error.code`.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::Output;

use serde_json::Value;
use tempfile::TempDir;

/// Leaf commands the sweep does not run, and why. A new leaf must either run
/// or be named here.
const SKIPPED: &[(&str, &str)] = &[(
    "dashboard",
    "binds a port and serves until the process is stopped",
)];

fn canon(dir: &Path, args: &[String]) -> Output {
    use std::io::Write as _;
    let mut command = hermetic::canon();
    // a token `login` keeps goes to a directory of this test, never to the caller's configuration
    static CONFIG: std::sync::LazyLock<TempDir> =
        std::sync::LazyLock::new(|| TempDir::new().expect("a configuration directory"));
    command
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "json-contract")
        .env("XDG_CONFIG_HOME", CONFIG.path());
    if args.first().is_none_or(|word| word != "login") {
        return command.output().expect("spawn canon binary");
    }
    // `login --token-stdin` reads its token from stdin
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn canon binary");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"0123456789abcdef0123456789abcdef01234567\n")
        .expect("write the token");
    child.wait_with_output().expect("wait for canon")
}

fn run(dir: &Path, args: &[&str]) -> Output {
    canon(
        dir,
        &args
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>(),
    )
}

fn ok(dir: &Path, args: &[&str]) {
    let out = run(dir, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo with a subject and a change, so the write commands have something
/// to act on and the read commands something to read.
fn scratch_repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    ok(repo, &["init", "--no-harness"]);
    // A rule asks nothing of a scenario written before a person approved it.
    ok(repo, &["policy", "approve", "--approver", "owner"]);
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
    dir
}

#[test]
fn every_leaf_command_answers_json_with_one_document_and_a_coded_error() {
    let repo = scratch_repo();
    let catalog = &canon_cli::spec::projection().catalog;
    let registry: Vec<&str> = canon_cli::cli_error::all_codes()
        .iter()
        .map(|info| info.code)
        .collect();
    let skipped: Vec<&str> = SKIPPED.iter().map(|(command, _)| *command).collect();
    let mut problems = Vec::new();
    let mut usage = Vec::new();
    assert!(!catalog.operations.is_empty());
    for (id, doc) in &catalog.operations {
        if skipped.contains(&id.as_str()) {
            continue;
        }
        // The call is the operation's own example, turned into a command line (ATIP-0034 4), in JSON mode.
        let example = doc["examples"][0]
            .as_object()
            .unwrap_or_else(|| panic!("`{id}` has an example"))
            .clone();
        let args = atip::Step::new(id.as_str(), example).to_argv();
        let fresh = TempDir::new().unwrap();
        let dir = if id == "init" {
            fresh.path()
        } else {
            repo.path()
        };
        let out = canon(dir, &args);
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let body: Value = match serde_json::from_slice(&out.stdout) {
            Ok(body) => body,
            Err(e) => {
                problems.push(format!(
                    "{args:?}: stdout is not exactly one JSON value ({e}): {stdout:?}"
                ));
                continue;
            }
        };
        if out.status.success() {
            continue;
        }
        match body["error"]["code"].as_str() {
            Some("INPUT_INVALID") => usage.push(id.clone()),
            Some(code) if registry.contains(&code) => {}
            other => problems.push(format!(
                "{args:?}: exit {:?} without a registered error.code ({other:?}): {stdout}",
                out.status.code()
            )),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // An input error means the sweep built the wrong command line, not that the command was exercised; none may hide behind it.
    assert!(
        usage.is_empty(),
        "the sweep's arguments are wrong for: {usage:?}"
    );
}

#[test]
fn gate_check_reports_its_violations_as_json_and_keeps_its_exit_code() {
    let repo = scratch_repo();
    let out = run(repo.path(), &["gate", "check", "--json"]);
    let body: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)));
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(body["error"]["code"], "GATE_CHECK_FAILED");
    assert_eq!(body["meta"]["operation"], "gate.check");
    let violations = body["data"]["violations"].as_array().expect("violations[]");
    assert!(!violations.is_empty(), "{body}");
    for violation in violations {
        assert!(
            violation["class"].is_string()
                && violation["subject"].is_string()
                && violation["message"].is_string(),
            "{violation}"
        );
    }
    assert!(body["data"]["advisories"].is_array());
    assert_eq!(body["data"]["clean"], false);
    // The human form still prints the report on stdout and exits the same way.
    let human = run(repo.path(), &["gate", "check"]);
    assert_eq!(human.status.code(), Some(1));
    assert!(!human.stdout.is_empty());
}

#[test]
fn a_clean_gate_is_data_with_exit_zero() {
    let dir = TempDir::new().unwrap();
    ok(dir.path(), &["init", "--no-harness"]);
    ok(
        dir.path(),
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    let out = run(dir.path(), &["gate", "check", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(body["data"]["clean"], true);
    assert_eq!(body["data"]["violations"].as_array().unwrap().len(), 0);
    assert_eq!(body["meta"]["operation"], "gate.check");
    assert_eq!(
        body["meta"]["coverage"]["subjects"], 1,
        "the gate says what it examined: {body}"
    );
}

#[test]
fn progress_and_refresh_notices_stay_off_stdout_in_json_mode() {
    let repo = scratch_repo();
    // `scenario new` and `inventory sync` both narrate in human mode.
    let out = run(
        repo.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.02",
            "--title",
            "Sign out",
            "--feature",
            ".canon/specs/kind=feature/area=auth/login.feature",
            "--json",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let body: Value = serde_json::from_slice(&out.stdout).expect("one document");
    assert_eq!(body["data"]["scenarioId"], "auth.login.02");
    assert!(
        out.stderr.is_empty(),
        "JSON mode writes nothing to stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let human = run(
        repo.path(),
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.03",
            "--title",
            "Sign off",
            "--feature",
            ".canon/specs/kind=feature/area=auth/login.feature",
        ],
    );
    assert!(
        String::from_utf8_lossy(&human.stdout).contains("@auth.login.03")
            || String::from_utf8_lossy(&human.stderr).contains("@auth.login.03"),
        "human mode still narrates"
    );

    let out = run(repo.path(), &["inventory", "sync", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let body: Value = serde_json::from_slice(&out.stdout).expect("one document");
    assert_eq!(body["data"]["clean"], true);
    assert_eq!(body["meta"]["operation"], "inventory.sync");
}

#[test]
fn a_failing_format_check_is_an_error_with_the_violations_as_data() {
    let dir = TempDir::new().unwrap();
    ok(dir.path(), &["init", "--no-harness"]);
    std::fs::create_dir_all(dir.path().join("corpus/kind=feature")).unwrap();
    std::fs::write(
        dir.path().join("corpus/kind=feature/bad.feature"),
        "Feature: no provenance\n  Scenario: s\n    Given x\n",
    )
    .unwrap();
    let out = run(dir.path(), &["format", "corpus", "--json"]);
    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(1), "{body}");
    assert_eq!(body["error"]["code"], "FORMAT_CHECK_FAILED");
    assert!(
        !body["data"]["violations"].as_array().unwrap().is_empty(),
        "{body}"
    );
}
