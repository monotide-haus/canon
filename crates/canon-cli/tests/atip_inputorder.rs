//! The order of spec 11.7 for `--input` (`canon-0-35-input-order`, scenarios `atip.inputorder.*`), against the
//! built binary: framing without comments, every problem of a document in its key order, enumerations as
//! `INPUT_INVALID`, the command line's own parse failure before the conflict check, integers compared by the
//! number they denote, and an environment variable that never touches a key the document gives.
//!
//! Tests are named by scenario id (`atip_inputorder_01_…` proves `atip.inputorder.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

fn canon_with(dir: &Path, args: &[&str], stdin: Option<&str>, env: &[(&str, &str)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "atip-inputorder")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in env {
        command.env(name, value);
    }
    let mut child = command.spawn().expect("spawn canon");
    let mut pipe = child.stdin.take().expect("stdin");
    if let Some(text) = stdin {
        pipe.write_all(text.as_bytes()).expect("write stdin");
    }
    drop(pipe);
    child.wait_with_output().expect("canon runs")
}

fn canon(dir: &Path, args: &[&str]) -> Output {
    canon_with(dir, args, None, &[])
}

fn json_of(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is one JSON document ({e}): {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn ok(dir: &Path, args: &[&str]) {
    let out = canon(dir, args);
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `(exit, code, reason, field)` of a refusal and the whole answer.
fn refusal(output: &Output) -> (Option<i32>, String, Option<String>, Option<String>, Value) {
    let body = json_of(output);
    let error = &body["error"];
    (
        output.status.code(),
        error["code"].as_str().unwrap_or_default().to_string(),
        error["reason"].as_str().map(str::to_string),
        error["field"].as_str().map(str::to_string),
        body,
    )
}

/// A git repo holding the story of the examples: scenario `auth.login.01`, change `add-login`, finding 1.
fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = dir.path();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(repo)
            .args([
                "-c",
                "user.name=canon",
                "-c",
                "user.email=canon@example.invalid",
            ])
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    ok(repo, &["init", "--no-harness"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "fixture"]);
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
    ok(
        repo,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "1",
            "--seq",
            "1",
            "--severity",
            "note",
            "--actor",
            "bob",
            "--summary",
            "Naming nit",
        ],
    );
    dir
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == ".git" || rel.starts_with(".canon/progress.db") {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(rel, std::fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

const SUBJECT: &str = r#"{"id":"NAME","domain":"dev","title":"T"}"#;

fn subject_doc(name: &str) -> String {
    SUBJECT.replace("NAME", name)
}

#[test]
fn atip_inputorder_01_the_non_empty_lines_of_an_ndjson_file_are_all_documents() {
    let dir = fixture();
    let repo = dir.path();
    std::fs::write(
        repo.join("batch.ndjson"),
        format!(
            "\n{}\n\n\n{}\n  \n{}\n",
            subject_doc("one"),
            subject_doc("two"),
            subject_doc("three")
        ),
    )
    .unwrap();
    let out = canon(
        repo,
        &["subjects", "create", "--input", "batch.ndjson", "--json"],
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");
    let items = body["data"]["items"].as_array().expect("a batch report");
    assert_eq!(
        items
            .iter()
            .map(|item| item["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["written", "written", "written"],
        "{body}"
    );
    assert_eq!(
        items
            .iter()
            .map(|item| item["data"]["subject_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["one", "two", "three"],
        "{body}"
    );
}

#[test]
fn atip_inputorder_02_a_hash_line_is_not_json_and_the_other_framing_refusals_stay() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    let line = subject_doc("x");
    for (name, content) in [
        ("first.ndjson", format!("# subjects\n{line}\n")),
        ("middle.ndjson", format!("{line}\n# between\n{line}\n")),
        ("only.ndjson", "# nothing but a comment\n".to_string()),
    ] {
        std::fs::write(repo.join(name), content).unwrap();
        let out = canon(repo, &["subjects", "create", "--input", name, "--json"]);
        let (exit, code, reason, field, body) = refusal(&out);
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (Some(2), "INPUT_INVALID", Some("NOT_JSON"), Some("")),
            "{name}: {body}"
        );
    }
    let stdin = canon_with(
        repo,
        &["subjects", "create", "--input", "-", "--json"],
        Some(&format!("{line}\n# comment\n")),
        &[],
    );
    let (exit, code, reason, field, body) = refusal(&stdin);
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("NOT_JSON"), Some("")),
        "stdin: {body}"
    );

    std::fs::write(repo.join("number.json"), "5\n").unwrap();
    std::fs::write(repo.join("blank.ndjson"), "\n  \n").unwrap();
    std::fs::write(
        repo.join("big.ndjson"),
        format!("{}\n", "x".repeat(8 * 1024 * 1024 + 1)),
    )
    .unwrap();
    for (what, args, expected) in [
        (
            "a bare number",
            vec!["--input", "number.json"],
            ("INPUT_INVALID", Some("NOT_OBJECT")),
        ),
        (
            "a file that is not there",
            vec!["--input", "missing.ndjson"],
            ("INPUT_INVALID", Some("UNREADABLE")),
        ),
        (
            "a source with no line",
            vec!["--input", "blank.ndjson"],
            ("INPUT_INVALID", Some("EMPTY")),
        ),
        (
            "a source over the byte limit",
            vec!["--input", "big.ndjson"],
            ("INPUT_TOO_LARGE", Some("TOO_MANY_BYTES")),
        ),
    ] {
        let mut argv = vec!["subjects", "create"];
        argv.extend(args);
        argv.push("--json");
        let (exit, code, reason, _, body) = refusal(&canon(repo, &argv));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref()),
            (Some(2), expected.0, expected.1),
            "{what}: {body}"
        );
    }
    for name in [
        "number.json",
        "blank.ndjson",
        "big.ndjson",
        "first.ndjson",
        "middle.ndjson",
        "only.ndjson",
    ] {
        std::fs::remove_file(repo.join(name)).unwrap();
    }
    assert_eq!(
        tree(repo)
            .into_iter()
            .filter(|(path, _)| !path.ends_with(".ndjson") && !path.ends_with(".json"))
            .collect::<BTreeMap<_, _>>(),
        before
            .into_iter()
            .filter(|(path, _)| !path.ends_with(".ndjson") && !path.ends_with(".json"))
            .collect::<BTreeMap<_, _>>(),
        "a refused document writes nothing"
    );
}

#[test]
fn atip_inputorder_03_every_problem_of_a_document_is_reported_in_its_key_order() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    let details = |body: &Value| {
        body["error"]["details"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["field"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };

    // the unknown key is the first problem and the error's field, then the wrong values
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_1","disposition":"x","reasonn":1}"#,
            "--json",
        ],
    );
    let (_, code, reason, field, body) = refusal(&out);
    assert_eq!(
        (code.as_str(), reason.as_deref(), field.as_deref()),
        ("INPUT_INVALID", Some("UNKNOWN_ARGUMENT"), Some("/reasonn")),
        "{body}"
    );
    assert_eq!(details(&body), ["/reasonn", "/disposition"], "{body}");

    // the unknown keys are listed by name, whatever order the document wrote them in
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"zeta":1,"alpha":2,"id":"add-login_1_1","disposition":"fixed"}"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    assert_eq!(details(&body), ["/alpha", "/zeta"], "{body}");

    // in a batch too, each item in its own prefix
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"[{"id":"add-login_1_1","bogus":1,"disposition":"x"}]"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    assert_eq!(body["error"]["field"], "/0/bogus", "{body}");
    assert_eq!(details(&body), ["/0/bogus", "/0/disposition"], "{body}");
    assert_eq!(tree(repo), before);

    // the text form lists them too
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_1","disposition":"x","reasonn":1}"#,
        ],
    );
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        text.contains("problem: /reasonn") && text.contains("problem: /disposition"),
        "{text}"
    );
}

#[test]
fn atip_inputorder_04_one_problem_has_no_details_and_a_right_document_is_not_refused() {
    let dir = fixture();
    let repo = dir.path();
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_1","disposition":"fixed","roundd":1}"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
    assert!(
        body["error"].get("details").is_none(),
        "one problem is the error alone: {body}"
    );

    // every key right: no document problem (the invocation then runs)
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_1","disposition":"fixed"}"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    assert_eq!(out.status.code(), Some(0), "{body}");

    // a null and an unknown key: two problems, the unknown key first
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_2","disposition":null,"bogus":1}"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    let details = body["error"]["details"].as_array().expect("two problems");
    assert_eq!(
        details
            .iter()
            .map(|d| (d["field"].as_str().unwrap(), d["reason"].as_str().unwrap()))
            .collect::<Vec<_>>(),
        [
            ("/bogus", "UNKNOWN_ARGUMENT"),
            ("/disposition", "INVALID_VALUE")
        ],
        "{body}"
    );
    assert_eq!(body["error"]["field"], "/bogus", "{body}");

    // a control key is answered alone, at its pointer
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_2","disposition":null,"bogus":1,"commit":true}"#,
            "--json",
        ],
    );
    let (exit, code, reason, field, body) = refusal(&out);
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (
            Some(2),
            "INPUT_INVALID",
            Some("CONTROL_IN_DOCUMENT"),
            Some("/commit")
        ),
        "{body}"
    );
    assert!(body["error"].get("details").is_none(), "{body}");

    // a value of the wrong type for an operand
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":[],"disposition":"fixed"}"#,
            "--json",
        ],
    );
    let (exit, code, reason, field, body) = refusal(&out);
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("INVALID_VALUE"), Some("/id")),
        "{body}"
    );
}

#[test]
fn atip_inputorder_05_a_value_outside_an_enumeration_is_invalid_input_and_on_argv_is_usage() {
    let dir = fixture();
    let repo = dir.path();
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "nope",
            "--json",
        ],
    );
    let (exit, code, _, field, body) = refusal(&out);
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("/disposition")),
        "{body}"
    );

    // the value of another type than a string, and in a batch
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_1_1","disposition":3}"#,
            "--json",
        ],
    );
    let (_, code, reason, field, body) = refusal(&out);
    assert_eq!(
        (code.as_str(), reason.as_deref(), field.as_deref()),
        ("INPUT_INVALID", Some("INVALID_VALUE"), Some("/disposition")),
        "{body}"
    );
    // preflight takes the elements in order: element 0 is whole, element 1 holds the problem
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"[{"id":"add-login_1_1","disposition":"fixed"},{"id":"add-login_1_1","disposition":"nope"}]"#,
            "--json",
        ],
    );
    let (exit, code, reason, field, body) = refusal(&out);
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (
            Some(2),
            "INPUT_INVALID",
            Some("INVALID_VALUE"),
            Some("/1/disposition")
        ),
        "{body}"
    );
}

#[test]
fn atip_inputorder_06_the_command_line_that_does_not_parse_answers_before_the_conflict_check() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    for (argv, field) in [
        (
            vec![
                "findings",
                "create",
                "--round",
                "abc",
                "--input",
                r#"[{"round":1}]"#,
                "--json",
            ],
            "/round",
        ),
        (
            vec![
                "findings",
                "close",
                "add-login_1_1",
                "--disposition",
                "bogus",
                "--input",
                r#"{"disposition":"fixed"}"#,
                "--json",
            ],
            "/disposition",
        ),
    ] {
        let (exit, code, reason, found, body) = refusal(&canon(repo, &argv));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), found.as_deref()),
            (Some(2), "INPUT_INVALID", Some("INVALID_VALUE"), Some(field)),
            "{argv:?}: {body}"
        );
    }
    // an unknown option answers first as well, and the earliest argv position answers among several
    let (_, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "create",
            "--bogus",
            "--round",
            "abc",
            "--input",
            r#"{"round":1}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (code.as_str(), field.as_deref()),
        ("INPUT_INVALID", Some("/bogus")),
        "{body}"
    );
    // the command line is parsed before the document is read: its own fault answers whatever the document holds
    for argv in [vec![
        "findings",
        "create",
        "--round",
        "abc",
        "--input",
        r#"{"seq":"x"}"#,
        "--json",
    ]] {
        let (exit, code, reason, field, body) = refusal(&canon(repo, &argv));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (
                Some(2),
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/round")
            ),
            "{argv:?}: {body}"
        );
    }
    // an option given no value makes the command line malformed (canon-0-63-atip-check-018 F1)
    for argv in [
        [
            "findings",
            "create",
            "--round",
            "--input",
            r#"{"seq":"x"}"#,
            "--json",
        ],
        [
            "findings",
            "create",
            "--input",
            r#"{"seq":"x"}"#,
            "--round",
            "--json",
        ],
    ] {
        let (exit, code, reason, field, body) = refusal(&canon(repo, &argv));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (Some(2), "INPUT_INVALID", Some("SYNTAX"), Some("")),
            "{argv:?}: {body}"
        );
    }
    assert_eq!(tree(repo), before);
}

#[test]
fn atip_inputorder_07_a_value_given_two_ways_that_differ_is_a_conflict_at_the_document_pointer() {
    let dir = fixture();
    let repo = dir.path();
    let (_, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "rejected",
            "--input",
            r#"{"disposition":"fixed"}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (code.as_str(), field.as_deref()),
        ("INPUT_CONFLICT", Some("/disposition")),
        "{body}"
    );
    let create = [
        "findings",
        "create",
        "--change",
        "add-login",
        "--round",
        "1",
        "--seq",
        "7",
        "--severity",
        "note",
        "--actor",
        "bob",
        "--summary",
        "m",
    ];
    let mut argv = create.to_vec();
    argv.extend(["--input", r#"[{"round":2}]"#, "--json"]);
    let (_, code, _, field, body) = refusal(&canon(repo, &argv));
    assert_eq!(
        (code.as_str(), field.as_deref()),
        ("INPUT_CONFLICT", Some("/0/round")),
        "{body}"
    );

    // the same value on both sides, the argv alone and the document alone are not a conflict
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "fixed",
            "--input",
            r#"{"disposition":"fixed"}"#,
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "fixed",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            &json!({"id": "add-login_1_1", "disposition":"fixed"}).to_string(),
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
}

#[test]
fn atip_inputorder_08_integers_are_compared_by_the_number_they_denote() {
    let dir = fixture();
    let repo = dir.path();
    // argv 1 against 1 and 1.0
    let mut seq = 10;
    for doc in [r#"{"round":1}"#, r#"{"round":1.0}"#] {
        seq += 1;
        let seq = seq.to_string();
        let out = canon(
            repo,
            &[
                "findings",
                "create",
                "--change",
                "add-login",
                "--round",
                "1",
                "--seq",
                &seq,
                "--severity",
                "note",
                "--actor",
                "bob",
                "--summary",
                "m",
                "--input",
                doc,
                "--json",
            ],
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "--round 1 with {doc}: {}",
            json_of(&out)
        );
    }
    // zero, which `ingest-records --interval-secs` takes (`--round` starts at 1): -0 and 0 are one value
    for doc in [r#"{"intervalSecs":-0}"#, r#"{"intervalSecs":0}"#] {
        for argv_zero in ["0", "-0"] {
            let interval = format!("--interval-secs={argv_zero}");
            let out = canon(
                repo,
                &[
                    "ingest-records",
                    "--dry-run",
                    &interval,
                    "--input",
                    doc,
                    "--json",
                ],
            );
            let body = json_of(&out);
            assert_ne!(
                body["error"]["code"], "INPUT_CONFLICT",
                "--interval-secs {argv_zero} with {doc}: {body}"
            );
            assert_ne!(
                body["error"]["code"], "INPUT_INVALID",
                "--interval-secs {argv_zero} with {doc}: {body}"
            );
        }
    }
    // `+1` and `01` are no integers on argv
    for spelling in ["+1", "01"] {
        let (exit, code, reason, field, body) = refusal(&canon(
            repo,
            &[
                "findings",
                "create",
                "--change",
                "add-login",
                "--round",
                spelling,
                "--seq",
                "30",
                "--severity",
                "note",
                "--actor",
                "bob",
                "--summary",
                "m",
                "--json",
            ],
        ));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (
                Some(2),
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/round")
            ),
            "--round {spelling}: {body}"
        );
    }
    // a different integer is still a conflict
    let (_, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "ingest-records",
            "--dry-run",
            "--interval-secs",
            "0",
            "--input",
            r#"{"intervalSecs":1.0}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (code.as_str(), field.as_deref()),
        ("INPUT_CONFLICT", Some("/intervalSecs")),
        "{body}"
    );
}

#[test]
fn atip_inputorder_09_an_integer_spelling_the_contract_does_not_know_is_invalid_input() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    let rest = r#""change":"add-login","seq":40,"severity":"note","actor":"bob","summary":"m""#;
    for round in [
        r#""1""#,
        r#""+1""#,
        r#""0x1""#,
        r#"" 1""#,
        r#""1 ""#,
        r#""01""#,
        r#""1.0""#,
        "9007199254740992",
        "-9007199254740992",
        "true",
        "[1]",
    ] {
        let doc = format!(r#"{{"round":{round},{rest}}}"#);
        let (exit, code, reason, field, body) = refusal(&canon(
            repo,
            &["findings", "create", "--input", &doc, "--json"],
        ));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (
                Some(2),
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/round")
            ),
            "{doc}: {body}"
        );
    }
    assert_eq!(tree(repo), before);
    // 1.0 and 1e3 are the integers 1 and 1000; round 1000 is past the starter policy's review round cap (0.61), so it names an escalation
    for (round, extra, id) in [
        ("1.0", "", "add-login_1_40"),
        (
            "1e3",
            r#","escalation":"guillotine#1""#,
            "add-login_1000_40",
        ),
    ] {
        let doc = format!(r#"{{"round":{round},{rest}{extra}}}"#);
        let out = canon(repo, &["findings", "create", "--input", &doc, "--json"]);
        let body = json_of(&out);
        assert_eq!(
            (out.status.code(), body["data"]["id"].as_str()),
            (Some(0), Some(id)),
            "{doc}: {body}"
        );
    }
    // the largest exact integer is a number of the document; the command's own domain then speaks, not the input
    let (_, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "divergences",
            "add",
            "auth.login.01",
            "--actor",
            "alice",
            "--role",
            "reviewer",
            "--input",
            r#"{"round":9007199254740991}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (code.as_str(), field.as_deref()),
        ("INPUT_INVALID", Some("/round")),
        "{body}"
    );
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            "9007199254740992",
            "--seq",
            "41",
            "--severity",
            "note",
            "--actor",
            "bob",
            "--summary",
            "m",
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("/round")),
        "{body}"
    );
    // a number is not a string
    let (_, code, reason, field, body) = refusal(&canon(
        repo,
        &[
            "subjects",
            "create",
            "--input",
            r#"{"id":"a","domain":"dev","title":5}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (code.as_str(), reason.as_deref(), field.as_deref()),
        ("INPUT_INVALID", Some("INVALID_VALUE"), Some("/title")),
        "{body}"
    );
}

#[test]
fn atip_inputorder_10_the_environment_never_touches_a_key_the_document_gives() {
    let dir = fixture();
    let repo = dir.path();
    let feature = ".canon/specs/kind=feature/area=auth/login.feature";
    let with_actor =
        json!({"id": "auth.login.02", "title": "Two", "feature": feature, "actor": "alice"})
            .to_string();
    // an environment value no write would take (a newline in an actor) is never read for a key the document gives
    let out = canon_with(
        repo,
        &["scenarios", "create", "--input", &with_actor, "--json"],
        None,
        &[("CANON_ACTOR", "not\nan actor")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
    let without_actor =
        json!({"id": "auth.login.03", "title": "Three", "feature": feature}).to_string();
    let out = canon_with(
        repo,
        &["scenarios", "create", "--input", &without_actor, "--json"],
        None,
        &[("CANON_ACTOR", "bob")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
    let text = std::fs::read_to_string(repo.join(feature)).unwrap();
    let provenance = |tag: &str| {
        let at = text
            .find(&format!("@{tag}"))
            .unwrap_or_else(|| panic!("{tag} is in the feature:\n{text}"));
        text[..at]
            .lines()
            .rev()
            .find(|line| line.contains("# canon:"))
            .unwrap()
            .to_string()
    };
    assert!(
        provenance("auth.login.02").contains(r#""agent_id":"alice""#),
        "the document's actor: {}",
        provenance("auth.login.02")
    );
    assert!(
        provenance("auth.login.03").contains(r#""agent_id":"bob""#),
        "the environment fills what the document lacks: {}",
        provenance("auth.login.03")
    );
    // the same without a document, for the contrast: the environment is the actor
    let out = canon_with(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.04",
            "--title",
            "Four",
            "--feature",
            feature,
            "--json",
        ],
        None,
        &[("CANON_ACTOR", "carol")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
    // and the environment does not conflict with the argv's explicit value either
    let out = canon_with(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "auth.login.05",
            "--title",
            "Five",
            "--feature",
            feature,
            "--actor",
            "dave",
            "--input",
            r#"{"actor":"dave"}"#,
            "--json",
        ],
        None,
        &[("CANON_ACTOR", "carol")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
}

#[test]
fn atip_inputorder_11_an_environment_value_the_document_cannot_give_still_refuses_the_call() {
    let dir = fixture();
    let repo = dir.path();
    let feature = ".canon/specs/kind=feature/area=auth/login.feature";
    // The document leaves `as` unset, so the invalid environment role still reaches validation.
    let document = json!({"id": "auth.login.02", "title": "Two", "feature": feature, "actor": "alice", "session": "s1"}).to_string();
    let before = tree(repo);
    let out = canon_with(
        repo,
        &["scenarios", "create", "--input", &document, "--json"],
        None,
        &[("CANON_ROLE", "bogus")],
    );
    let (exit, code, _, field, body) = refusal(&out);
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "ROLE_INVALID", None),
        "{body}"
    );
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("CANON_ROLE")),
        "{body}"
    );
    assert_eq!(tree(repo), before, "nothing is written");
    // the same document with a role in the environment is exit 0
    let out = canon_with(
        repo,
        &["scenarios", "create", "--input", &document, "--json"],
        None,
        &[("CANON_ROLE", "implementer")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", json_of(&out));
}
