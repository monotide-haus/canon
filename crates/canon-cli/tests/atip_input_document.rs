//! The 1.3 rules of `--input` (`canon-0-36-input-1-3`, scenarios `atip.input13.*`), against the built binary: step 3 reads argv
//! alone so a document may supply a required argument, a batch runs its items in order and the code of the item that failed says
//! whether it had an effect, an integer outside ±(2^53-1) is refused however it is spelled, the next page is the `meta.next`
//! arguments with only `--limit` (`--all`) and `--fields` changed, `[]` for a repeatable option is the same as omitting it, and
//! several problems answer with the first `details` entry as `field`.
//!
//! Tests are named by scenario id (`atip_input13_01_…` proves `atip.input13.01`).

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/step.rs"]
mod step;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

fn canon_in(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = hermetic::canon();
    command
        .args(args)
        .current_dir(dir)
        .env_remove("CANON_ROLE")
        .env("CANON_ACTOR", "atip-input13")
        .stdin(Stdio::null());
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("spawn canon")
}

fn canon(dir: &Path, args: &[&str]) -> Output {
    canon_in(dir, args, &[])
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

/// A git repo with subject `demo`, change `add-login` and three findings (round 1, seq 1-3), all open. Committed before the findings.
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
    for seq in ["1", "2", "3"] {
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
                seq,
                "--severity",
                "note",
                "--actor",
                "bob",
                "--summary",
                &format!("Nit {seq}"),
            ],
        );
    }
    dir
}

/// Every file of the repo but `.git` and the progress store's SQLite files, with its bytes.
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

/// `(exit, code, reason, field)` of a refusal, and the whole answer.
type Refusal = (Option<i32>, String, Option<String>, Option<String>, Value);

fn refusal(output: &Output) -> Refusal {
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

/// The `(seq, disposition)` of every finding of `add-login`, as `finding list` reports them.
fn dispositions(repo: &Path) -> Vec<(u64, String)> {
    let body = json_of(&canon(
        repo,
        &[
            "findings",
            "list",
            "--change",
            "add-login",
            "--all",
            "--json",
        ],
    ));
    body["data"]["items"]
        .as_array()
        .expect("findings")
        .iter()
        .map(|finding| {
            (
                finding["seq"].as_u64().unwrap(),
                finding["disposition"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn close(seq: u64, disposition: &str) -> Value {
    let mut item = json!({"id": format!("add-login_1_{seq}"), "disposition": disposition});
    if matches!(disposition, "rejected" | "deferred") {
        item["reason"] = json!("decided in review");
        item["role"] = json!("reviewer");
    }
    item
}

fn run_batch(repo: &Path, leaf: &[&str], items: &[Value]) -> (Option<i32>, Value) {
    let doc = Value::Array(items.to_vec()).to_string();
    let mut argv: Vec<&str> = leaf.to_vec();
    argv.extend(["--input", &doc, "--json"]);
    let out = canon(repo, &argv);
    (out.status.code(), json_of(&out))
}

fn statuses(body: &Value) -> Vec<&str> {
    body["data"]["items"]
        .as_array()
        .expect("a batch report")
        .iter()
        .map(|item| item["status"].as_str().unwrap())
        .collect()
}

/// Whether `code` is a refusal in the registry `canon schema --errors` prints.
fn registry_refused(repo: &Path, code: &str) -> bool {
    let body = json_of(&canon(repo, &["schema", "--errors", "--json"]));
    body["data"]["errors"]
        .as_array()
        .expect("the registry")
        .iter()
        .find(|row| row["code"] == code)
        .unwrap_or_else(|| panic!("{code} is registered"))["refused"]
        == true
}

// ------------------------------------------------------------------------------------------------ F1: step 3

#[test]
fn atip_input13_01_a_document_supplies_the_required_options_and_argv_gives_the_operand() {
    let dir = fixture();
    let repo = dir.path();
    // The required `--disposition` is the document's; argv holds the operand only.
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--input",
            r#"{"disposition":"deferred","reason":"decided in review","role":"reviewer"}"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    assert_eq!(
        (out.status.code(), body["ok"].as_bool()),
        (Some(0), Some(true)),
        "{body}"
    );
    assert_eq!(
        dispositions(repo),
        [
            (1, "deferred".to_string()),
            (2, "open".to_string()),
            (3, "open".to_string())
        ]
    );
    // The operand may be the document's too, and argv's own explicit value that equals the document's merges.
    let out = canon(
        repo,
        &[
            "findings",
            "close",
            "--disposition",
            "rejected",
            "--input",
            r#"{"id":"add-login_1_2","disposition":"rejected","reason":"decided in review","role":"reviewer"}"#,
            "--json",
        ],
    );
    let body = json_of(&out);
    assert_eq!(
        (out.status.code(), body["ok"].as_bool()),
        (Some(0), Some(true)),
        "{body}"
    );
    assert_eq!(dispositions(repo)[1], (2, "rejected".to_string()));
}

#[test]
fn atip_input13_02_an_argument_that_differs_from_the_document_is_input_conflict_at_the_key() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    let document = r#"{"disposition":"deferred","reason":"decided in review"}"#;
    // The contract names a value at fault in a document by its pointer (10.8), and the checker's L2.input-conflict reads the document pointer.
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "fixed",
            "--input",
            document,
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_CONFLICT", Some("/disposition")),
        "{body}"
    );
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "other_1_1",
            "--input",
            &json!({"id": "add-login_1_1", "disposition":"fixed"}).to_string(),
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_CONFLICT", Some("/id")),
        "{body}"
    );
    assert_eq!(tree(repo), before, "a refused call writes nothing");
}

#[test]
fn atip_input13_03_a_fault_of_argv_alone_answers_before_the_document_and_a_required_argument_neither_gives_is_missing(
) {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    let document = r#"{"disposition":"deferred","reason":"decided in review"}"#;
    // Argv is read alone at step 3: an unknown option or a malformed value is refused with its usual code, though the document is fine.
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--bogus",
            "--input",
            document,
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("/bogus")),
        "{body}"
    );
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--disposition",
            "nope",
            "--input",
            document,
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("/disposition")),
        "{body}"
    );
    // What neither gives is judged after the merge, with the code a call without a document has: the operand is missing.
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"disposition":"fixed"}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("/id")),
        "{body}"
    );
    // The merged call is checked as one call: a value the document gave breaks the rule an argv value would break.
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":"add-login_0_1","disposition":"fixed"}"#,
            "--json",
        ],
    ));
    let (_, plain_code, _, plain_field, _) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_0_1",
            "--disposition",
            "fixed",
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field),
        (Some(2), plain_code.as_str(), plain_field),
        "{body}"
    );
    assert_eq!(tree(repo), before, "a refused call writes nothing");
}

// ------------------------------------------------------------------------------------------------ F2: batch

#[test]
fn atip_input13_04_a_batch_checks_every_item_before_it_runs_one() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    // The last item has the wrong type: the two before it are not run, the answer is exit 2 at `/2/…` with no data.
    let (exit, body) = run_batch(
        repo,
        &["findings", "close"],
        &[
            close(1, "deferred"),
            close(2, "rejected"),
            json!({"id": "add-login_1_3", "disposition": 5}),
        ],
    );
    assert_eq!(exit, Some(2), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some("INPUT_INVALID"), Some("/2/disposition")),
        "{body}"
    );
    assert!(
        body.get("data").is_none(),
        "a preflight refusal has no data: {body}"
    );
    assert_eq!(tree(repo), before, "no item ran");
    assert_eq!(
        dispositions(repo),
        [
            (1, "open".to_string()),
            (2, "open".to_string()),
            (3, "open".to_string())
        ]
    );
    // A fault that needs no state in the last item (a conflict with argv) is the same: nothing ran.
    let doc = Value::Array(vec![
        close(1, "deferred"),
        json!({"id": "add-login_1_2", "disposition":"fixed"}),
    ])
    .to_string();
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "add-login_1_1",
            "--input",
            &doc,
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), field.as_deref()),
        (Some(2), "INPUT_CONFLICT", Some("/1/id")),
        "{body}"
    );
    assert_eq!(tree(repo), before, "no item ran");
}

#[test]
fn atip_input13_05_the_item_that_fails_when_it_runs_stops_the_batch_and_its_code_tells_whether_it_had_an_effect(
) {
    let dir = fixture();
    let repo = dir.path();
    // Item 1 names a finding no ledger has: it passes the checks that read no state and fails when it runs.
    let (exit, body) = run_batch(
        repo,
        &["findings", "close"],
        &[
            close(1, "deferred"),
            close(9, "fixed"),
            close(2, "rejected"),
        ],
    );
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["field"].as_str()
        ),
        (Some("BATCH_INCOMPLETE"), Some("/1")),
        "{body}"
    );
    assert_eq!(statuses(&body), ["written", "failed", "skipped"], "{body}");
    let items = body["data"]["items"].as_array().unwrap();
    assert!(
        items[1].get("data").is_none()
            && items[2].get("data").is_none()
            && items[2].get("error").is_none(),
        "{body}"
    );
    // The exit of the failed item's code is the answer to "did it have an effect": a refusal had no effect: nothing of that item was written.
    let failed = items[1]["error"]["code"]
        .as_str()
        .expect("the failed item's own code");
    assert!(
        registry_refused(repo, failed),
        "{failed} is a refusal in the registry"
    );
    assert_eq!(
        dispositions(repo),
        [
            (1, "deferred".to_string()),
            (2, "open".to_string()),
            (3, "open".to_string())
        ],
        "item 0 ran, item 1 had no effect, item 2 was skipped"
    );
}

#[test]
fn atip_input13_06_every_item_is_one_entry_of_the_report_in_the_order_submitted() {
    let dir = fixture();
    let repo = dir.path();
    let submitted = [
        close(1, "deferred"),
        close(2, "rejected"),
        close(3, "fixed"),
    ];
    let (exit, body) = run_batch(repo, &["findings", "close"], &submitted);
    assert_eq!(exit, Some(0), "{body}");
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|item| item["index"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 1, 2],
        "{body}"
    );
    assert_eq!(
        items
            .iter()
            .map(|item| item["data"]["seq"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 3],
        "one entry per item, in the order it was submitted: {body}"
    );
    // The same batch with the third item out of order of the ledger fails at its index and still lists all four.
    let (exit, body) = run_batch(
        repo,
        &["findings", "close"],
        &[
            close(3, "deferred"),
            close(1, "deferred"),
            close(7, "fixed"),
            close(2, "fixed"),
        ],
    );
    assert_eq!(exit, Some(1), "{body}");
    assert_eq!(
        statuses(&body),
        ["written", "unchanged", "failed", "skipped"],
        "{body}"
    );
    assert_eq!(body["error"]["field"], "/2", "{body}");
}

// ------------------------------------------------------------------------------------------------ F3: integers out of range

const MAX_SAFE: &str = "9007199254740991";

#[test]
fn atip_input13_07_the_largest_safe_integer_passes_the_integer_check_and_the_next_two_do_not_in_either_spelling(
) {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    // The largest value is no integer fault: it reaches the argument's own domain (`--round` is at most 4294967295).
    let document = format!(
        r#"{{"change":"add-login","round":{MAX_SAFE},"seq":1,"severity":"note","actor":"bob","summary":"m"}}"#
    );
    let (exit, code, reason, field, body) = refusal(&canon(
        repo,
        &["findings", "create", "--input", &document, "--json"],
    ));
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (
            Some(2),
            "INPUT_INVALID",
            Some("INVALID_VALUE"),
            Some("/round")
        ),
        "{body}"
    );
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("outside the domain")),
        "it is judged by the domain: {body}"
    );
    // The two after it, and the least, are refused as numbers, at the value's pointer, with the value as written (no rounding).
    for value in ["9007199254740992", "9007199254740993", "-9007199254740992"] {
        let document = format!(
            r#"{{"change":"add-login","round":{value},"seq":1,"severity":"note","actor":"bob","summary":"m"}}"#
        );
        let (exit, code, reason, field, body) = refusal(&canon(
            repo,
            &["findings", "create", "--input", &document, "--json"],
        ));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (
                Some(2),
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/round")
            ),
            "{value} as a number: {body}"
        );
        assert!(
            body["error"].get("received").is_none(),
            "{value} as a number: the value is not repeated: {body}"
        );
        assert!(
            body["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("2^53")),
            "{value}: the refusal names the range: {body}"
        );
    }
    // A number is a JSON number: its digits in a string are refused, whatever they spell.
    for value in [
        MAX_SAFE,
        "9007199254740992",
        "9007199254740993",
        "-9007199254740992",
    ] {
        let document = format!(
            r#"{{"change":"add-login","round":"{value}","seq":1,"severity":"note","actor":"bob","summary":"m"}}"#
        );
        let (exit, code, reason, field, body) = refusal(&canon(
            repo,
            &["findings", "create", "--input", &document, "--json"],
        ));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (
                Some(2),
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/round")
            ),
            "{value} as a string: {body}"
        );
        assert!(
            body["error"].get("received").is_none(),
            "{value} as a string: the value is not repeated: {body}"
        );
    }
    // In a batch the pointer carries the index.
    let batch = r#"[{"change":"add-login","round":1,"seq":9,"severity":"note","actor":"bob","summary":"m"},{"change":"add-login","round":1,"seq":9007199254740993,"severity":"note","actor":"bob","summary":"m"}]"#;
    let (exit, code, reason, field, body) = refusal(&canon(
        repo,
        &["findings", "create", "--input", batch, "--json"],
    ));
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (
            Some(2),
            "INPUT_INVALID",
            Some("INVALID_VALUE"),
            Some("/1/seq")
        ),
        "{body}"
    );
    assert_eq!(
        tree(repo),
        before,
        "every refusal left the repository as it was"
    );
}

#[test]
fn atip_input13_08_argv_refuses_the_same_integers_as_the_same_spelling_in_a_document() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    for value in ["9007199254740992", "9007199254740993", "-9007199254740993"] {
        // joined to its option: a separate word that starts with `-` is no value
        let round = format!("--round={value}");
        let (exit, code, _, field, body) = refusal(&canon(
            repo,
            &[
                "findings",
                "create",
                "--change",
                "add-login",
                &round,
                "--seq",
                "1",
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
            "{value}: {body}"
        );
        assert!(body["error"].get("received").is_none(), "{value}: {body}");
        assert!(
            !body.to_string().contains(value.trim_start_matches('-')),
            "{value}: the value is not repeated: {body}"
        );
    }
    // The largest safe integer is not refused as out of range on argv either: it reaches the domain.
    let (exit, code, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "create",
            "--change",
            "add-login",
            "--round",
            MAX_SAFE,
            "--seq",
            "1",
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
    assert_eq!(
        tree(repo),
        before,
        "every refusal left the repository as it was"
    );
}

// ------------------------------------------------------------------------------------------------ F4: the next page

/// The first page of `finding list` (`--limit 1`) and the argv `meta.next[0]` gives for the next.
fn first_page(repo: &Path, extra: &[&str], env: &[(&str, &str)]) -> Vec<String> {
    let mut args = vec![
        "findings",
        "list",
        "--change",
        "add-login",
        "--limit",
        "1",
        "--json",
    ];
    args.extend(extra);
    let document = json_of(&canon_in(repo, &args, env));
    assert_eq!(document["ok"], true, "{document}");
    step::argv(&document["meta"]["next"][0])
}

fn run_argv(repo: &Path, argv: &[String], env: &[(&str, &str)]) -> Output {
    let words: Vec<&str> = argv.iter().map(String::as_str).collect();
    canon_in(repo, &words, env)
}

fn without(argv: &[String], prefix: &str) -> Vec<String> {
    argv.iter()
        .filter(|word| !word.starts_with(prefix))
        .cloned()
        .collect()
}

fn seqs(output: &Output) -> Vec<u64> {
    let body = json_of(output);
    assert_eq!(body["ok"], true, "{body}");
    body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["seq"].as_u64().unwrap())
        .collect()
}

#[test]
fn atip_input13_09_the_next_page_is_the_next_arguments_as_given_and_only_the_page_size_and_the_projection_change(
) {
    let dir = fixture();
    let repo = dir.path();
    let next = first_page(repo, &[], &[]);
    // The step holds the controls as flags and every other argument as the one `--input` document (ATIP-0034 4).
    assert_eq!(
        (
            &next[..2],
            next.iter()
                .any(|word| word == r#"--input={"change":"add-login"}"#)
        ),
        (&["findings".to_string(), "list".to_string()][..], true),
        "{next:?}"
    );
    // As given: the second finding.
    assert_eq!(seqs(&run_argv(repo, &next, &[])), [2]);
    // Another page size, the rest of the listing with `--all`, and a projection: each still continues from the same place.
    let mut wider = without(&next, "--limit=");
    wider.push("--limit=2".to_string());
    assert_eq!(seqs(&run_argv(repo, &wider, &[])), [2, 3]);
    let mut all = without(&next, "--limit=");
    all.push("--all".to_string());
    assert_eq!(seqs(&run_argv(repo, &all, &[])), [2, 3]);
    let mut projected = next;
    projected.push("--fields=summary".to_string());
    let body = json_of(&run_argv(repo, &projected, &[]));
    let kept = body["data"]["items"][0].clone();
    assert_eq!(
        (
            body["ok"].as_bool(),
            kept["seq"].clone(),
            kept["summary"].clone(),
            kept.get("severity").is_some()
        ),
        (Some(true), json!(2), json!("Nit 2"), false),
        "{body}"
    );
}

#[test]
fn atip_claim20_08_findings_keep_their_ids_across_output_pages() {
    let dir = fixture();
    let repo = dir.path();
    let full = json_of(&canon(
        repo,
        &["findings", "list", "--change", "add-login", "--json"],
    ));
    let page = json_of(&canon(
        repo,
        &[
            "findings",
            "list",
            "--change",
            "add-login",
            "--limit",
            "1",
            "--json",
        ],
    ));
    assert_eq!(
        full["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["add-login_1_1", "add-login_1_2", "add-login_1_3"]
    );
    assert_eq!(page["data"]["items"][0]["id"], "add-login_1_1");
    assert!(page["meta"]["page"]["nextCursor"].is_string(), "{page}");
}

#[test]
fn atip_claim20_09_a_cursor_for_different_filters_is_refused_without_writes() {
    let dir = fixture();
    let repo = dir.path();
    let mut next = first_page(repo, &[], &[]);
    let before = tree(repo);
    next.push("--open".to_string());
    let (exit, code, reason, field, body) = refusal(&run_argv(repo, &next, &[]));
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (
            Some(2),
            "CURSOR_INVALID",
            Some("ARGUMENTS_CHANGED"),
            Some("/cursor")
        ),
        "{body}"
    );
    assert_eq!(tree(repo), before);
}

#[test]
fn atip_input13_10_a_changed_filter_an_explicit_default_or_a_changed_environment_is_cursor_invalid_at_the_cursor(
) {
    let dir = fixture();
    let repo = dir.path();
    let next = first_page(repo, &[], &[]);
    let before = tree(repo);
    let refused = |what: &str, argv: Vec<String>, env: &[(&str, &str)]| {
        let (exit, code, reason, field, body) = refusal(&run_argv(repo, &argv, env));
        assert_eq!(
            (exit, code.as_str(), reason.as_deref(), field.as_deref()),
            (
                Some(2),
                "CURSOR_INVALID",
                Some("ARGUMENTS_CHANGED"),
                Some("/cursor")
            ),
            "{what}: {body}"
        );
    };
    refused(
        "another change",
        next.iter()
            .map(|word| word.replace("add-login", "add-logout"))
            .collect(),
        &[],
    );
    // An explicit default is an argument the cursor was not issued for: canon's choice (the contract leaves it to the tool) is to refuse it.
    let mut explicit = next.clone();
    explicit.push("--repo=.".to_string());
    refused("--repo given with its default", explicit, &[]);
    // The environment the cursor was issued under.
    refused("CANON_ROLE set", next, &[("CANON_ROLE", "reviewer")]);
    let issued_under_role = first_page(repo, &[], &[("CANON_ROLE", "reviewer")]);
    refused("CANON_ROLE dropped", issued_under_role.clone(), &[]);
    refused(
        "CANON_ROLE changed",
        issued_under_role.clone(),
        &[("CANON_ROLE", "planner")],
    );
    assert_eq!(
        seqs(&run_argv(
            repo,
            &issued_under_role,
            &[("CANON_ROLE", "reviewer")]
        )),
        [2],
        "the same environment continues"
    );
    assert_eq!(tree(repo), before, "a refused cursor writes nothing");
}

// ------------------------------------------------------------------------------------------------ F5: []

/// Every leaf that takes `--input`, as the words of its command and the properties of its input schema (`name`, `repeatable`).
type InputLeaf = (Vec<String>, Vec<(String, bool)>);

fn leaves_with_input(_repo: &Path) -> Vec<InputLeaf> {
    let catalog = &canon_cli::spec::projection().catalog;
    catalog
        .operations
        .iter()
        .map(|(id, doc)| {
            let words: Vec<String> = id.split('.').map(str::to_string).collect();
            let input = catalog.input_schema(doc);
            let properties = input["properties"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, schema)| (name.clone(), schema["type"] == "array"))
                .collect();
            (words, properties)
        })
        .collect()
}

#[test]
fn atip_input13_11_an_empty_repeatable_argument_is_equivalent_to_omission() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);

    // Both requests use an unknown spec root, so neither can record evidence.
    let leaf = ["evidence", "add"];
    let omitted = json!({"scenario": "missing.case.01", "project": "unknown-root", "class": "test-run", "ref": "fixture", "role": "implementer"});
    let mut empty = omitted.clone();
    empty["artifact"] = json!([]);
    let call = |doc: &Value| {
        let input = doc.to_string();
        refusal(&canon(
            repo,
            &["evidence", "add", "--input", &input, "--json"],
        ))
    };
    let omitted_reply = call(&omitted);
    let empty_reply = call(&empty);
    assert_eq!(empty_reply.0, Some(2), "{}", empty_reply.4);
    assert_eq!(
        empty_reply.4["error"], omitted_reply.4["error"],
        "empty lists do not supply an argument"
    );
    let (empty_exit, empty_batch) = run_batch(repo, &leaf, &[empty]);
    let (omitted_exit, omitted_batch) = run_batch(repo, &leaf, &[omitted]);
    assert_eq!(empty_exit, omitted_exit);
    assert_eq!(empty_batch["error"], omitted_batch["error"]);
    assert_eq!(
        tree(repo),
        before,
        "the refusal writes nothing in either request form"
    );
}

#[test]
fn atip_input13_12_an_empty_array_for_an_option_that_is_not_repeatable_is_refused_too() {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    let mut checked = 0;
    for (words, properties) in leaves_with_input(repo) {
        // One key of each leaf that is no array and no flag-only: its value must not be an array.
        let Some((key, _)) = properties.iter().find(|(key, repeatable)| {
            !*repeatable
                && !matches!(
                    key.as_str(),
                    "operands" | "all" | "cursor" | "limit" | "fields" | "commit" | "planDigest"
                )
        }) else {
            continue;
        };
        let mut argv: Vec<&str> = words.iter().map(String::as_str).collect();
        let document = json!({ key.clone(): [] }).to_string();
        argv.extend(["--input", &document, "--json"]);
        let (exit, code, _, _, body) = refusal(&canon(repo, &argv));
        assert_eq!(
            (exit, code.as_str()),
            (Some(2), "INPUT_INVALID"),
            "{words:?}: {body}"
        );
        let error = &body["error"];
        let pointer = format!("/{key}");
        let invalid =
            |fault: &Value| fault["field"] == pointer && fault["reason"] == "INVALID_VALUE";
        assert!(
            invalid(error)
                || error["details"]
                    .as_array()
                    .is_some_and(|faults| faults.iter().any(invalid)),
            "{words:?} {key}: {body}"
        );
        checked += 1;
    }
    assert!(
        checked > 0,
        "a key of every leaf that takes a document was tried ({checked})"
    );
    // The operands are refused the same way (they were before).
    let (exit, code, reason, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "close",
            "--input",
            r#"{"id":[],"disposition":"fixed"}"#,
            "--json",
        ],
    ));
    assert_eq!(
        (exit, code.as_str(), reason.as_deref(), field.as_deref()),
        (Some(2), "INPUT_INVALID", Some("INVALID_VALUE"), Some("/id")),
        "{body}"
    );
    assert_eq!(tree(repo), before, "every refusal wrote nothing");
}

// ------------------------------------------------------------------------------------------------ F6: several problems

#[test]
fn atip_input13_13_with_several_problems_field_is_the_first_details_entry_and_one_problem_has_no_details(
) {
    let dir = fixture();
    let repo = dir.path();
    let before = tree(repo);
    // The unknown key is met first, followed by argument faults in declaration order, independent of JSON member order.
    let whole = r#""change":"add-login","round":1,"actor":"bob","summary":"m""#;
    for document in [
        format!(r#"{{"roundd":1,{whole},"seq":"x","severity":"nope"}}"#),
        format!(r#"{{"severity":"nope","seq":"x",{whole},"roundd":1}}"#),
    ] {
        let (exit, code, _, field, body) = refusal(&canon(
            repo,
            &["findings", "create", "--input", &document, "--json"],
        ));
        assert_eq!((exit, code.as_str()), (Some(2), "INPUT_INVALID"), "{body}");
        let details: Vec<&str> = body["error"]["details"]
            .as_array()
            .expect("details")
            .iter()
            .map(|detail| detail["field"].as_str().unwrap())
            .collect();
        assert_eq!(
            details,
            ["/roundd", "/seq", "/severity"],
            "every problem in validation order: {body}"
        );
        assert_eq!(
            field.as_deref(),
            Some(details[0]),
            "field is the first details entry: {body}"
        );
    }
    // In a batch the same rule holds with the index in every pointer.
    // The document is written as text: a `json!` object would sort its keys.
    let document = format!(
        r#"[{{"change":"add-login","round":1,"seq":9,"severity":"note","actor":"bob","summary":"m"}},{{"seq":"x","roundd":1,{whole},"severity":"note"}}]"#
    );
    let out = canon(
        repo,
        &["findings", "create", "--input", &document, "--json"],
    );
    let (exit, body) = (out.status.code(), json_of(&out));
    assert_eq!(exit, Some(2), "{body}");
    let details: Vec<&str> = body["error"]["details"]
        .as_array()
        .expect("details")
        .iter()
        .map(|detail| detail["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        (details, body["error"]["field"].as_str()),
        (vec!["/1/roundd", "/1/seq"], Some("/1/roundd")),
        "{body}"
    );
    // One problem: no `details`.
    let (_, _, _, field, body) = refusal(&canon(
        repo,
        &[
            "findings",
            "create",
            "--input",
            &format!(r#"{{"seq":"x",{whole},"severity":"note"}}"#),
            "--json",
        ],
    ));
    assert_eq!(field.as_deref(), Some("/seq"), "{body}");
    assert!(
        body["error"].get("details").is_none(),
        "one problem has no details: {body}"
    );
    assert_eq!(tree(repo), before);
}
